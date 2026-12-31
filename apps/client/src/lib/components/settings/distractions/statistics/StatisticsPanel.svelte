<script lang="ts">
  import type { Snippet } from "svelte";

  /** One titled card of the statistics dashboard. */
  let {
    title,
    subtitle,
    wide = false,
    fill = false,
    aside,
    children,
  }: {
    title: string;
    /** One line under the title that says what the figures mean. */
    subtitle?: string;
    /** Whether the card takes the whole row. */
    wide?: boolean;
    /** Whether the card takes the height that a column of cards has left, which its content then fills. */
    fill?: boolean;
    /** Sits at the right of the title, such as a legend. */
    aside?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class={["flex min-w-0 flex-col gap-2.5 rounded-floating border border-border bg-card px-3 py-2.5", wide && "col-span-full", fill && "flex-1"]}>
  <header class="flex min-w-0 flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
    <div class="min-w-0">
      <h3 class="panel-heading truncate">{title}</h3>
      {#if subtitle}<p class="text-panel-detail text-muted-foreground">{subtitle}</p>{/if}
    </div>
    {#if aside}{@render aside()}{/if}
  </header>
  {@render children()}
</section>
