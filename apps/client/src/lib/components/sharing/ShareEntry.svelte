<!--
  @component
  The Share entry of a shareable item: an avatar stack of the other people with access and the button that opens the
  Share dialog. It reads the item's access itself and hides where this device can't share the item. A failed read
  shows its message with a retry in place: a notice in a settings section, and in a toolbar a button that opens the
  same notice beside it. The Share dialog loads on its first open, and a failed load shows its notice with a retry
  beside the Share button.
-->
<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Share2 from "@lucide/svelte/icons/share-2";
  import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef, type ScopeSharingState } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { expectsShareEntry, recallScopeAccess, rememberScopeAccess } from "./access-memory";
  import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, shareEntryView, type AccessRead } from "./access-read";
  import { sameScope } from "./scope-codes";
  import { ENTRY_CLOSED, ENTRY_FAILURE, openShareDialog, settleShareDialog, showsDialogLoadFailure, type EntryOpen } from "./entry-open";
  import { loadShareDialog, readShareDialog, type ShareDialogComponent } from "./share-dialog-registry";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";
  import { offersShareEntry, type ShareParent } from "./sharing-flow";

  let {
    scope,
    title,
    parent = null,
    mobileLayout = false,
    labeled = false,
    buttonClass,
    iconSize = 16,
    iconStrokeWidth = 1.75,
    avatars = !mobileLayout,
    visible = $bindable(false),
    sharing = $bindable(null),
  }: {
    scope: ScopeRef;
    /** The name the invitee sees before joining. */
    title: string;
    parent?: ShareParent | null;
    mobileLayout?: boolean;
    /** Shows the word Share beside the icon and a failure as an inline notice, for a settings section rather than a toolbar. */
    labeled?: boolean;
    /** The surrounding toolbar's button class, given whether the dialog is open. */
    buttonClass: (open: boolean) => string;
    iconSize?: number;
    iconStrokeWidth?: number;
    /** Whether the avatar stack shows; phone top bars leave it out for room. */
    avatars?: boolean;
    /** Whether the entry shows anything, so a surrounding section can hide its heading with it. */
    visible?: boolean;
    /** The item's sharing state as the entry last read it; null before an answer, so a section can wait on it. */
    sharing?: ScopeSharingState | null;
  } = $props();

  const AVATAR_SIZE = 20;
  const localization = getLocalization();
  const { t } = localization;

  let read = $state<AccessRead>(IDLE_ACCESS_READ);
  let nextToken = 0;
  let open = $state.raw<EntryOpen<ShareDialogComponent>>(ENTRY_CLOSED);
  let shareButton = $state<HTMLButtonElement | null>(null);
  let failureButton = $state<HTMLButtonElement | null>(null);
  let failurePanel = $state<HTMLDivElement | null>(null);
  let dialogLoadPanel = $state<HTMLDivElement | null>(null);

  /**
   * Opens the Share dialog for the current scope, importing it on the first open. The wait keeps the scope and request
   * id, so an import that lands after the entry closed or moved to another item is dropped. Resolves whether the
   * dialog opened, for the failure notice's retry feedback.
   */
  async function showDialog(retry = false): Promise<boolean> {
    const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
    const next = openShareDialog(open, target, retry ? null : readShareDialog());
    open = next;
    if (next.kind !== "dialog" || next.load.status !== "loading") return next.kind === "dialog";
    const requestId = next.load.requestId;
    try {
      const component = await loadShareDialog(retry);
      open = settleShareDialog(open, target, requestId, { ok: true, component });
      return open.kind === "dialog" && open.load.status === "ready";
    } catch (error: unknown) {
      console.error("Load the Share dialog failed", error);
      open = settleShareDialog(open, target, requestId, { ok: false, error });
      if (!retry) {
        await tick();
        dialogLoadPanel?.focus();
      }
      return false;
    }
  }

  function toggleDialog(): void {
    if (open.kind === "dialog") open = ENTRY_CLOSED;
    else void showDialog();
  }

  function dismissDialogLoad(): void {
    open = ENTRY_CLOSED;
    shareButton?.focus();
  }

  /** Reads `target`'s access; resolves whether this read landed an answer, for the notice's retry feedback. */
  function load(target: ScopeRef): Promise<boolean> {
    const token = ++nextToken;
    const remember = rememberScopeAccess(target);
    read = beginAccessRead(read, target, token);
    return loadScopeAccess(target).then(
      (access) => {
        remember(access, offersShareEntry(access));
        read = settleAccessRead(read, target, token, { ok: true, access });
        // The failure notice belongs to the failed read, so an answer that lands closes it.
        if (read.phase === "loaded" && open.kind === "failure") open = ENTRY_CLOSED;
        return read.phase === "loaded";
      },
      (error: unknown) => {
        read = settleAccessRead(read, target, token, { ok: false, code: normalizeCollaborationError(error).code });
        return false;
      },
    );
  }

  /** Retries from a failure notice; on success the notice closes and focus moves to the Share button that replaces it. */
  async function retryInPlace(): Promise<boolean> {
    const landed = await load(scope);
    if (landed) {
      open = ENTRY_CLOSED;
      await tick();
      shareButton?.focus();
    }
    return landed;
  }

  /** Opens the failure notice and moves focus into it, since the portal puts it outside the toolbar's tab order. */
  async function toggleFailure(): Promise<void> {
    open = open.kind === "failure" ? ENTRY_CLOSED : ENTRY_FAILURE;
    if (open.kind !== "failure") return;
    await tick();
    failurePanel?.focus();
  }

  function closeFailure(): void {
    open = ENTRY_CLOSED;
    failureButton?.focus();
  }

  function closeDialog(): void {
    open = ENTRY_CLOSED;
    void load(scope);
  }

  $effect(() => {
    const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
    untrack(() => {
      if (read.phase !== "idle" && sameScope(read.scope, target)) return;
      open = ENTRY_CLOSED;
      const last = recallScopeAccess(target);
      read = last === null ? IDLE_ACCESS_READ : { phase: "loaded", scope: target, access: last };
      void load(target);
    });
  });

  // A change from another device or the inbox, such as someone joining, updates the stack while the dialog is closed.
  let disposed = false;
  let unlisten: (() => void) | null = null;
  onCollaborationChanged(() => { if (open.kind !== "dialog") void load(scope); }).then(
    (stop) => { if (disposed) stop(); else unlisten = stop; },
    (error: unknown) => console.error("Listen for sharing changes failed", error),
  );
  onDestroy(() => {
    disposed = true;
    unlisten?.();
  });

  const view = $derived(shareEntryView(read));
  /**
   * Whether the button shows: a toolbar item read for the first time keeps the button's place, so the answer moves
   * nothing beside it. Phones start no share, so they expect none before an answer.
   */
  const showButton = $derived(view.showButton || (!labeled && view.access === null && view.failure === null && read.phase !== "failed"
    && expectsShareEntry(scope.kind, BUILD_PLATFORM_PROFILE.shell !== "mobile")));
  const failureMessage = $derived(view.failure === null ? null : t(`collaboration.share.error.${view.failure}`));
  $effect(() => { visible = view.showButton || failureMessage !== null; });
  $effect(() => { sharing = view.access?.sharing ?? null; });
</script>

{#if showButton}
  {#if avatars && view.people.length > 0}
    <ul class="flex shrink-0 items-center -space-x-1.5 px-0.5" aria-label={t("collaboration.indicators.peopleWithAccess")} data-share-avatars>
      {#each view.people as person (person.personKey)}
        {@const name = person.name ?? t("collaboration.share.unknownPerson")}
        <li class="rounded-full ring-2 ring-background" title={name}>
          <SharePersonAvatar personKey={person.personKey} {name} hue={person.hue} size={AVATAR_SIZE} />
          <span class="sr-only">{name}</span>
        </li>
      {/each}
      {#if view.morePeople > 0}
        <li class="relative grid h-5 min-w-5 place-items-center rounded-full bg-muted px-1 text-[0.666667rem] text-muted-foreground ring-2 ring-background">
          {t("collaboration.indicators.morePeople", formatNumber(localization.locale, view.morePeople))}
        </li>
      {/if}
    </ul>
  {/if}
  <button
    bind:this={shareButton}
    type="button"
    class={cn(buttonClass(open.kind === "dialog"), labeled && "gap-1.5")}
    aria-label={labeled ? undefined : t("collaboration.share.title")}
    data-app-tooltip={labeled ? undefined : t("collaboration.share.title")}
    aria-haspopup="dialog"
    aria-expanded={open.kind === "dialog"}
    data-share-entry
    onclick={toggleDialog}
  >
    <Share2 size={iconSize} strokeWidth={iconStrokeWidth} />
    {#if labeled}<span>{t("collaboration.share.title")}</span>{/if}
  </button>
{:else if failureMessage !== null && labeled}
  <Notice class="basis-full" message={failureMessage} onRetry={retryInPlace} retryLabel={t("collaboration.share.retry")} copy={false} />
{:else if failureMessage !== null}
  <button
    bind:this={failureButton}
    type="button"
    class={cn(buttonClass(open.kind === "failure"), "text-muted-foreground")}
    aria-label={t("collaboration.indicators.shareFailed")}
    data-app-tooltip={t("collaboration.indicators.shareFailed")}
    aria-haspopup="dialog"
    aria-expanded={open.kind === "failure"}
    data-share-entry-failed
    onclick={toggleFailure}
  >
    <CircleAlert size={iconSize} strokeWidth={iconStrokeWidth} />
  </button>
  {#if open.kind === "failure" && failureButton !== null}
    <div
      use:portal={failureButton.closest<HTMLElement>("[data-floating-root]") ?? "body"}
      use:anchoredPopover={{ anchor: failureButton, horizontalAlign: "end", onOutside: () => { open = ENTRY_CLOSED; } }}
      class="surface-floating surface-floating-body fixed z-90 w-floating"
      role="dialog"
      aria-label={t("collaboration.indicators.shareFailed")}
      tabindex="-1"
      data-share-entry-failure
      bind:this={failurePanel}
      onkeydown={(event) => {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        closeFailure();
      }}
    >
      <Notice message={failureMessage} onRetry={retryInPlace} retryLabel={t("collaboration.share.retry")} copy={false} onDismiss={closeFailure} />
    </div>
  {/if}
{/if}

{#if open.kind === "dialog" && open.load.status === "ready"}
  {@const ShareDialog = open.load.component}
  <ShareDialog anchor={shareButton} target={{ scope, title, parent }} {mobileLayout} onClose={closeDialog} />
{:else if showsDialogLoadFailure(open) && shareButton !== null}
  <div
    use:portal={shareButton.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    use:anchoredPopover={{ anchor: shareButton, horizontalAlign: "end", onOutside: () => { open = ENTRY_CLOSED; } }}
    class="surface-floating surface-floating-body fixed z-90 w-floating"
    role="dialog"
    aria-label={t("collaboration.share.title")}
    tabindex="-1"
    data-share-dialog-load-failure
    bind:this={dialogLoadPanel}
    onkeydown={(event) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      dismissDialogLoad();
    }}
  >
    <Notice
      message={t("common.viewLoadFailed", t("collaboration.share.title"))}
      onRetry={() => showDialog(true)}
      retryLabel={t("collaboration.share.retry")}
      copy={false}
      onDismiss={dismissDialogLoad}
    />
  </div>
{/if}
