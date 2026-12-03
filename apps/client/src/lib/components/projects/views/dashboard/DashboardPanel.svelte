<script lang="ts">
  import type { Snippet } from "svelte";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  let {
    title,
    subtitle,
    count,
    aside,
    children,
    scroll = true,
    class: className = "",
  }: {
    title: string;
    /** One line under the title, such as what a chart concludes. */
    subtitle?: string;
    /** Formatted number shown beside the title. */
    count?: string;
    /** Content at the end of the header, such as a legend. */
    aside?: Snippet;
    children: Snippet;
    /** Whether the body scrolls; a chart fills its body instead. */
    scroll?: boolean;
    class?: string;
  } = $props();
</script>

<section class="dashboard-panel flex min-h-0 min-w-0 flex-col rounded-floating border border-border bg-card {className}">
  <header class="flex min-w-0 shrink-0 flex-wrap items-center gap-x-2 gap-y-1 px-3 pt-2.5 pb-1">
    <div class="flex min-w-0 items-baseline gap-2">
      <h2 class="panel-heading truncate">{title}</h2>
      {#if count !== undefined}<span class="text-panel-detail tabular-nums text-muted-foreground">{count}</span>{/if}
    </div>
    {#if aside}<div class="ml-auto flex min-w-0 shrink items-center gap-3">{@render aside()}</div>{/if}
    {#if subtitle}<p class="w-full truncate text-panel-detail text-muted-foreground">{subtitle}</p>{/if}
  </header>
  {#if scroll}
    <div use:scrollEdgeFadeAction class="dashboard-panel-body min-h-0 flex-1 overflow-y-auto overscroll-contain px-1.5 pb-1.5">
      {@render children()}
    </div>
  {:else}
    <div class="dashboard-panel-chart min-h-0 flex-1 px-3 pb-2.5">
      {@render children()}
    </div>
  {/if}
</section>
