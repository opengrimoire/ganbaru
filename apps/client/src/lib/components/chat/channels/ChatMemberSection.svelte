<script lang="ts" generics="Row">
  import type { Snippet } from "svelte";
  import MemberList from "$lib/components/contacts/MemberList.svelte";

  /**
   * One section of a channel's members, People or Agents: a heading with the section's add button, and its rows as a
   * shared member list that summarizes a long section.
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
    footer = null,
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
    /** Shown after the rows, for actions that belong to the whole section. */
    footer?: Snippet | null;
  } = $props();

  const headingId = $props.id();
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
    <MemberList title={heading} {rows} {key} {rowName} {others} {avatarSize} {row} {footer} flush />
  {/if}
</section>

<style>
  .field-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
  .section-empty { margin: 0; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
</style>
