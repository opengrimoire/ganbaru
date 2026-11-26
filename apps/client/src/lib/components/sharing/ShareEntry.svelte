<!--
  @component
  The Share entry of a shareable item: an avatar stack of the other people with access and the button that opens the
  Share dialog. It reads the item's access itself and hides where this device can't share the item. A failed read
  shows its message with a retry in place: a notice in a settings section, and in a toolbar a button that opens the
  same notice beside it.
-->
<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Share2 from "@lucide/svelte/icons/share-2";
  import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, shareEntryView, type AccessRead } from "./access-read";
  import { sameScope } from "./scope-codes";
  import ShareDialog from "./ShareDialog.svelte";
  import SharePersonAvatar from "./SharePersonAvatar.svelte";
  import type { ShareParent } from "./sharing-flow";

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
  } = $props();

  const AVATAR_SIZE = 20;
  const localization = getLocalization();
  const { t } = localization;

  let read = $state<AccessRead>(IDLE_ACCESS_READ);
  let nextToken = 0;
  /** What the entry has open: the Share dialog, or the notice of a failed read in a toolbar. */
  type EntryOpen = "none" | "dialog" | "failure";
  let open = $state<EntryOpen>("none");
  let shareButton = $state<HTMLButtonElement | null>(null);
  let failureButton = $state<HTMLButtonElement | null>(null);
  let failurePanel = $state<HTMLDivElement | null>(null);

  /** Reads `target`'s access; resolves whether this read landed an answer, for the notice's retry feedback. */
  function load(target: ScopeRef): Promise<boolean> {
    const token = ++nextToken;
    read = beginAccessRead(read, target, token);
    return loadScopeAccess(target).then(
      (access) => {
        read = settleAccessRead(read, target, token, { ok: true, access });
        // The failure notice belongs to the failed read, so an answer that lands closes it.
        if (read.phase === "loaded" && open === "failure") open = "none";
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
      open = "none";
      await tick();
      shareButton?.focus();
    }
    return landed;
  }

  /** Opens the failure notice and moves focus into it, since the portal puts it outside the toolbar's tab order. */
  async function toggleFailure(): Promise<void> {
    open = open === "failure" ? "none" : "failure";
    if (open !== "failure") return;
    await tick();
    failurePanel?.focus();
  }

  function closeFailure(): void {
    open = "none";
    failureButton?.focus();
  }

  function closeDialog(): void {
    open = "none";
    void load(scope);
  }

  $effect(() => {
    const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
    untrack(() => {
      if (read.phase !== "idle" && sameScope(read.scope, target)) return;
      open = "none";
      void load(target);
    });
  });

  // A change from another device or the inbox, such as someone joining, updates the stack while the dialog is closed.
  let disposed = false;
  let unlisten: (() => void) | null = null;
  onCollaborationChanged(() => { if (open !== "dialog") void load(scope); }).then(
    (stop) => { if (disposed) stop(); else unlisten = stop; },
    (error: unknown) => console.error("Listen for sharing changes failed", error),
  );
  onDestroy(() => {
    disposed = true;
    unlisten?.();
  });

  const view = $derived(shareEntryView(read));
  const failureMessage = $derived(view.failure === null ? null : t(`collaboration.share.error.${view.failure}`));
  $effect(() => { visible = view.showButton || failureMessage !== null; });
</script>

{#if view.showButton}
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
    class={cn(buttonClass(open === "dialog"), labeled && "gap-1.5")}
    aria-label={labeled ? undefined : t("collaboration.share.title")}
    data-app-tooltip={labeled ? undefined : t("collaboration.share.title")}
    aria-haspopup="dialog"
    aria-expanded={open === "dialog"}
    data-share-entry
    onclick={() => { open = open === "dialog" ? "none" : "dialog"; }}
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
    class={cn(buttonClass(open === "failure"), "text-muted-foreground")}
    aria-label={t("collaboration.indicators.shareFailed")}
    data-app-tooltip={t("collaboration.indicators.shareFailed")}
    aria-haspopup="dialog"
    aria-expanded={open === "failure"}
    data-share-entry-failed
    onclick={toggleFailure}
  >
    <CircleAlert size={iconSize} strokeWidth={iconStrokeWidth} />
  </button>
  {#if open === "failure" && failureButton !== null}
    <div
      use:portal={failureButton.closest<HTMLElement>("[data-floating-root]") ?? "body"}
      use:anchoredPopover={{ anchor: failureButton, horizontalAlign: "end", onOutside: () => { open = "none"; } }}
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

{#if open === "dialog"}
  <ShareDialog anchor={shareButton} target={{ scope, title, parent }} {mobileLayout} onClose={closeDialog} />
{/if}
