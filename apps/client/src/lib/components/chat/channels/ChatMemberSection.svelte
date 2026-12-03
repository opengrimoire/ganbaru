<script lang="ts" generics="Row">
  import { tick, type Snippet } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import { splitMemberSection } from "$lib/chat/channel-people";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";

  /**
   * One section of a channel's members, People or Agents: a heading with the section's add button, and its rows. A
   * long section shows its first rows, then a summary row that names the next one and opens the full list in a modal
   * with the same row controls.
   */
  let {
    heading,
    rows,
    key,
    rowName,
    others,
    avatarSize,
    action,
    row,
    status = null,
    empty = null,
  }: {
    heading: string;
    /** The rows in the order to show them. */
    rows: readonly Row[];
    key: (row: Row) => string;
    /** The name the summary row gives the first row it stands for. */
    rowName: (row: Row) => string;
    /** Names how many more rows the summary stands for, such as "2 other members". */
    others: (count: number) => string;
    avatarSize: number;
    /** The section's add button, right of the heading. */
    action: Snippet;
    /** Renders one row, a `MemberRow`. */
    row: Snippet<[Row]>;
    /** Shown in place of the rows while they load or after their read failed. */
    status?: Snippet | null;
    /** Shown in place of the rows when the section has none, saying what that means for the channel. */
    empty?: string | null;
  } = $props();

  const { t } = getLocalization();
  const headingId = $props.id();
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

<section class="grid gap-1" aria-labelledby={`${headingId}-heading`}>
  <div class="flex items-center justify-between gap-2">
    <span id={`${headingId}-heading`} class="field-label">{heading}</span>
    {@render action()}
  </div>
  {#if status}
    {@render status()}
  {:else if rows.length === 0 && empty}
    <p class="section-empty">{empty}</p>
  {:else}
    <ul class="member-list member-list-flush">
      {#each split.kind === "all" ? split.rows : split.shown as entry (key(entry))}
        {@render row(entry)}
      {/each}
      {#if split.kind === "summarized"}
        <li class="member-summary" data-member-summary>
          <span class="summary-badge" style:width="{avatarSize}px" style:height="{avatarSize}px" aria-hidden="true">{t("chat.organization.hiddenCount", split.hiddenCount)}</span>
          <span class="min-w-0 flex-1 truncate">
            <span dir="auto">{t("chat.organization.summaryLead", rowName(split.next))}</span>
            <button type="button" class="text-foreground underline underline-offset-2 hover:text-primary" aria-haspopup="dialog" onclick={() => { fullListOpen = true; }}>{others(split.hiddenCount - 1)}</button>
          </span>
        </li>
      {/if}
    </ul>
  {/if}
</section>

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
      aria-labelledby={`${headingId}-full`}
      tabindex="-1"
      data-member-full-list
      onclick={(event) => event.stopPropagation()}
    >
      <header class="flex items-center justify-between gap-3 px-4 pt-3 pb-1">
        <h2 id={`${headingId}-full`} class="truncate text-[0.933333rem] font-semibold">{heading}</h2>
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
  .field-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
  .member-list { display: grid; }
  .member-list:empty { display: none; }
  .section-empty { margin: 0; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
  .member-summary { display: flex; min-height: 2.25rem; min-width: 0; align-items: center; gap: 0.6rem; padding-inline: 0 0.375rem; }
  /* The section aligns its avatars with its heading and the dialog fields above it. */
  .member-list-flush :global(.member-row) { padding-inline-start: 0; }
  .summary-badge { display: grid; flex: 0 0 auto; place-items: center; border-radius: 9999px; background: var(--muted); color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 600; }
  .full-list { max-height: min(32rem, 100%); }
  .full-list-close { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .full-list-close:hover { background: var(--accent); color: var(--foreground); }
  @media (pointer: coarse) { .full-list-close { width: 2.5rem; height: 2.5rem; } }
</style>
