<script lang="ts" generics="Row">
  import { tick, type Snippet } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import AvatarCountTile from "$lib/components/profile/AvatarCountTile.svelte";
  import { splitMemberSection } from "$lib/chat/channel-people";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";

  /**
   * The rows of a member list, shared by a channel's members and a project's members. A long list shows its first
   * rows, then a summary row that names the next one and opens the full list in a modal with the same row controls.
   * `footer` renders after the last row or the summary, for actions that belong to the whole list.
   */
  let {
    title,
    rows,
    key,
    rowName,
    others,
    avatarSize,
    flush = false,
    row,
    footer = null,
  }: {
    /** Titles the full list's modal, usually the section heading. */
    title: string;
    /** The rows in the order to show them. */
    rows: readonly Row[];
    key: (row: Row) => string;
    /** The name the summary row gives the first row it stands for. */
    rowName: (row: Row) => string;
    /** Names how many more rows the summary stands for, such as "2 other members". */
    others: (count: number) => string;
    avatarSize: number;
    /** Aligns the avatars with the surrounding fields instead of insetting them like menu rows. */
    flush?: boolean;
    /** Renders one row, a `MemberRow`. */
    row: Snippet<[Row]>;
    footer?: Snippet | null;
  } = $props();

  const { t } = getLocalization();
  const titleId = $props.id();
  const split = $derived(splitMemberSection(rows));
  const backdropPress = createBackdropPress();

  let fullListOpen = $state(false);
  let fullList = $state<HTMLDivElement | null>(null);

  function closeFullList(): void {
    fullListOpen = false;
  }

  function handleFullListKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && fullList) {
      trapModalTabKey(fullList, event);
      return;
    }
    if (event.key !== "Escape") return;
    event.preventDefault();
    closeFullList();
  }

  $effect(() => {
    if (!fullListOpen) return;
    const deactivateKeyboard = activateModalKeyboardLayer(handleFullListKeydown);
    let deactivateFocus = (): void => undefined;
    let active = true;
    void tick().then(() => {
      if (active && fullList) deactivateFocus = activateModalFocus(fullList);
    });
    return () => {
      active = false;
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<div class="flex flex-col" class:member-list-flush={flush}>
  <ul class="member-list">
    {#each split.kind === "all" ? split.rows : split.shown as entry (key(entry))}
      {@render row(entry)}
    {/each}
    {#if split.kind === "summarized"}
      <li class="member-summary" data-member-summary>
        <AvatarCountTile label={t("chat.organization.hiddenCount", split.hiddenCount)} size={avatarSize} />
        <span class="min-w-0 flex-1 truncate">
          <span dir="auto">{t("chat.organization.summaryLead", rowName(split.next))}</span>
          <button type="button" class="text-foreground underline underline-offset-2 hover:text-primary" aria-haspopup="dialog" onclick={() => { fullListOpen = true; }}>{others(split.hiddenCount - 1)}</button>
        </span>
      </li>
    {/if}
  </ul>
  {#if footer}{@render footer()}{/if}
</div>

{#if fullListOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:portal
    class="fixed inset-0 z-100 flex items-center justify-center p-4"
    onpointerdown={backdropPress.start}
    onclick={(event) => { if (backdropPress.isClick(event)) closeFullList(); }}
  >
    <div class="surface-backdrop absolute inset-0"></div>
    <div
      bind:this={fullList}
      class="full-list surface-dialog relative z-10 flex max-h-full w-full max-w-sm flex-col outline-none"
      role="dialog"
      aria-modal="true"
      aria-labelledby={`${titleId}-full`}
      tabindex="-1"
      data-member-full-list
      data-floating-root
      onclick={(event) => event.stopPropagation()}
    >
      <header class="flex items-center justify-between gap-3 px-4.5 pt-3 pb-1">
        <h2 id={`${titleId}-full`} class="truncate text-[0.933333rem] font-semibold">{title}</h2>
        <button type="button" class="full-list-close" aria-label={t("common.close")} onclick={closeFullList}><X size={16} /></button>
      </header>
      <ul class="member-list min-h-0 overflow-y-auto px-3 pb-3 text-panel">
        {#each rows as entry (key(entry))}
          {@render row(entry)}
        {/each}
      </ul>
    </div>
  </div>
{/if}

<style>
  .member-list { display: grid; }
  .member-list:empty { display: none; }
  .member-summary { display: flex; min-height: 2.25rem; min-width: 0; align-items: center; gap: 0.6rem; padding-inline: 0.375rem; }
  /* A flush list aligns its avatars with the heading and the dialog fields above it. */
  .member-list-flush > .member-list :global(.member-row), .member-list-flush > .member-list > .member-summary { padding-inline-start: 0; }
  .full-list { max-height: min(32rem, 100%); }
  .full-list-close { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .full-list-close:hover { background: var(--accent); color: var(--foreground); }
  @media (pointer: coarse) { .full-list-close { width: 2.5rem; height: 2.5rem; } }
</style>
