<!--
  @component
  The Share entry of a shareable item: an avatar stack of the other people with access and the button that opens the
  Share dialog. It reads the item's access itself, hides where this device can't share the item, and shows a failed
  read in the button's place with a retry.
-->
<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import Share2 from "@lucide/svelte/icons/share-2";
  import { loadScopeAccess, normalizeCollaborationError, onCollaborationChanged, type ScopeRef } from "$lib/api/collaboration";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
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
    /** Shows the word Share beside the icon, for a settings section rather than a toolbar. */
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
  let dialogOpen = $state(false);
  let shareButton = $state<HTMLButtonElement | null>(null);

  function load(target: ScopeRef): void {
    const token = ++nextToken;
    read = beginAccessRead(read, target, token);
    loadScopeAccess(target).then(
      (access) => { read = settleAccessRead(read, target, token, { ok: true, access }); },
      (error: unknown) => { read = settleAccessRead(read, target, token, { ok: false, code: normalizeCollaborationError(error).code }); },
    );
  }

  function closeDialog(): void {
    dialogOpen = false;
    load(scope);
  }

  $effect(() => {
    const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
    untrack(() => {
      if (read.phase !== "idle" && sameScope(read.scope, target)) return;
      dialogOpen = false;
      load(target);
    });
  });

  // A change from another device or the inbox, such as someone joining, updates the stack while the dialog is closed.
  let disposed = false;
  let unlisten: (() => void) | null = null;
  onCollaborationChanged(() => { if (!dialogOpen) load(scope); }).then(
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
    <ul class="flex shrink-0 items-center -space-x-1.5 px-0.5" aria-label={t("collaboration.indicators.peopleWithAccess")}>
      {#each view.people as person (person.personKey)}
        {@const name = person.name ?? t("collaboration.share.unknownPerson")}
        <li class="rounded-full ring-2 ring-background" title={name}>
          <SharePersonAvatar personKey={person.personKey} {name} hue={person.hue} size={AVATAR_SIZE} />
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
    class={cn(buttonClass(dialogOpen), labeled && "gap-1.5")}
    aria-label={labeled ? undefined : t("collaboration.share.title")}
    data-app-tooltip={labeled ? undefined : t("collaboration.share.title")}
    aria-haspopup="dialog"
    aria-expanded={dialogOpen}
    data-share-entry
    onclick={() => { dialogOpen = !dialogOpen; }}
  >
    <Share2 size={iconSize} strokeWidth={iconStrokeWidth} />
    {#if labeled}<span>{t("collaboration.share.title")}</span>{/if}
  </button>
{:else if failureMessage !== null}
  <button
    type="button"
    class={cn(buttonClass(false), "text-muted-foreground", labeled && "gap-1.5")}
    aria-label={t("collaboration.indicators.retryShare", failureMessage)}
    data-app-tooltip={t("collaboration.indicators.retryShare", failureMessage)}
    onclick={() => load(scope)}
  >
    <RotateCw size={iconSize} strokeWidth={iconStrokeWidth} />
    {#if labeled}<span>{t("collaboration.share.retry")}</span>{/if}
  </button>
{/if}

{#if dialogOpen}
  <ShareDialog anchor={shareButton} target={{ scope, title, parent }} {mobileLayout} onClose={closeDialog} />
{/if}
