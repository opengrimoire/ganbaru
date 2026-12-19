<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * One member of a space: avatar, name, an optional muted detail, and trailing role or action controls. `stacked`
   * puts the detail on its own line under the name, as Notion and Google Docs put the email, so a narrow row keeps the
   * name readable. `subtitle` is a second name line under the name, such as the full name a contact shares. `below`
   * renders row-owned content under the row, such as an inline editor or the row's error. `highlighted`
   * marks the row a notification or link opened, and `anchor` names it so the list can scroll to it.
   */
  let {
    name,
    detail = null,
    subtitle = null,
    stacked = false,
    avatar,
    trailing,
    below,
    highlighted = false,
    anchor = null,
  }: {
    name: string;
    detail?: string | null;
    subtitle?: string | null;
    stacked?: boolean;
    avatar: Snippet;
    trailing?: Snippet;
    below?: Snippet;
    highlighted?: boolean;
    anchor?: string | null;
  } = $props();
</script>

<li class={["member-item", highlighted && "rounded-md bg-primary/10"]} data-row-anchor={anchor ?? undefined}>
  <div class="member-row" class:member-row-stacked={stacked || subtitle !== null}>
    {@render avatar()}
    {#if stacked || subtitle}
      <span class="member-text" class:member-text-inline={!stacked}>
        <span class="member-name" dir="auto">{name}</span>
        {#if subtitle}<span class="member-detail" dir="auto">{subtitle}</span>{/if}
        {#if stacked && detail}<span class="member-detail" dir="auto">{detail}</span>{/if}
      </span>
      {#if !stacked && detail}<span class="member-detail">{detail}</span>{/if}
    {:else}
      <span class="member-name" dir="auto">{name}</span>
      {#if detail}<span class="member-detail">{detail}</span>{/if}
    {/if}
    {#if trailing}<span class="member-trailing">{@render trailing()}</span>{/if}
  </div>
  {#if below}{@render below()}{/if}
</li>

<style>
  .member-item { display: flex; min-width: 0; flex-direction: column; }
  .member-row { display: flex; min-height: 2.25rem; align-items: center; gap: 0.6rem; padding-inline: 0.375rem; }
  .member-row-stacked { padding-block: 0.25rem; }
  .member-text { display: flex; min-width: 0; flex: 1; flex-direction: column; }
  .member-row:has(> .member-detail) .member-text-inline { flex: 0 1 auto; }
  .member-name { min-width: 0; flex: 0 1 auto; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .member-detail { min-width: 0; flex: 1; overflow: hidden; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); text-overflow: ellipsis; white-space: nowrap; }
  .member-row:not(:has(.member-detail)) .member-name { flex: 1; }
  .member-trailing { display: flex; flex: 0 0 auto; align-items: center; gap: 0.125rem; margin-inline-start: auto; }
</style>
