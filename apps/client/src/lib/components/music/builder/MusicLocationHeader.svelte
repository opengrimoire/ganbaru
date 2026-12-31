<script lang="ts" module>
  /** One step of the path, from the top level to the place shown. */
  export interface MusicLocationCrumb {
    key: string;
    label: string;
    /** Whether a long label keeps only its start and end; the whole label is then its tooltip. */
    shorten?: boolean;
    onSelect: () => void;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { middleTruncate } from "$lib/utils/middle-truncate";

  /**
   * Header of a place inside the builder, like the one of a file browser: back, forward, and refresh, then the path.
   * `trailing` renders at the right, and on its own row when the builder is narrow.
   */
  let {
    label,
    crumbs,
    canGoBack,
    canGoForward,
    onStep,
    refreshLabel,
    refreshDisabled = false,
    refreshing = false,
    onRefresh,
    trailing,
  }: {
    /** Accessible name of the path. */
    label: string;
    crumbs: readonly MusicLocationCrumb[];
    canGoBack: boolean;
    canGoForward: boolean;
    onStep: (direction: -1 | 1) => void;
    refreshLabel: string;
    refreshDisabled?: boolean;
    refreshing?: boolean;
    onRefresh: () => void;
    trailing?: Snippet;
  } = $props();

  const { t } = getLocalization();

  /** Longest name shown whole in the path among the crumbs that shorten. */
  const CRUMB_MAX_CODE_POINTS = 24;
  let pathList = $state<HTMLElement>();
  let pathOverflowStart = $state(false);
  let pathOverflowEnd = $state(false);

  /** Records which edges of the path hide crumbs, so those edges can fade. */
  function measurePathOverflow(): void {
    if (!pathList) return;
    const { scrollLeft, scrollWidth, clientWidth } = pathList;
    const start = Math.abs(scrollLeft);
    pathOverflowStart = start > 1;
    pathOverflowEnd = start + clientWidth < scrollWidth - 1;
  }

  /** Brings the current place, the end of the path, into view. */
  function revealCurrentPlace(): void {
    if (!pathList) return;
    pathList.scrollLeft = pathList.scrollWidth;
    measurePathOverflow();
  }

  const pathKey = $derived(JSON.stringify(crumbs.map((crumb) => [crumb.key, crumb.label])));
  $effect(() => {
    void pathKey;
    revealCurrentPlace();
  });

  $effect(() => {
    const list = pathList;
    if (!list || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(revealCurrentPlace);
    observer.observe(list);
    return () => observer.disconnect();
  });
</script>

<div class="@container shrink-0">
  <header class="flex min-w-0 flex-wrap items-center gap-2 border-b border-border/45 py-2 pl-2 pr-4">
    <div class="flex shrink-0 items-center">
      <button type="button" onclick={() => onStep(-1)} disabled={!canGoBack} class="history-button" aria-label={t("music.builder.sourcesBack")}><ChevronLeft size={16} /></button>
      <button type="button" onclick={() => onStep(1)} disabled={!canGoForward} class="history-button" aria-label={t("music.builder.sourcesForward")}><ChevronRight size={16} /></button>
      <button type="button" onclick={onRefresh} disabled={refreshDisabled} class="history-button" aria-label={refreshLabel} title={refreshLabel}><RefreshCw size={15} class={refreshing ? "animate-spin motion-reduce:animate-none" : undefined} /></button>
    </div>
    <nav bind:this={pathList} onscroll={measurePathOverflow} class:overflow-start={pathOverflowStart} class:overflow-end={pathOverflowEnd} class="path flex min-w-0 flex-1 items-center gap-1 overflow-x-auto text-sm" aria-label={label}>
      {#each crumbs as crumb, index (crumb.key)}
        {@const current = index === crumbs.length - 1}
        {#if index > 0}<ChevronRight size={13} class="shrink-0 text-muted-foreground" />{/if}
        <button type="button" onclick={crumb.onSelect} class="crumb" class:crumb-current={current} aria-current={current ? "page" : undefined} title={crumb.shorten ? crumb.label : undefined}>{crumb.shorten ? middleTruncate(crumb.label, CRUMB_MAX_CODE_POINTS) : crumb.label}</button>
      {/each}
    </nav>
    {#if trailing}<div class="w-full min-w-0 pl-2 @lg:w-56 @lg:pl-0 @2xl:w-72">{@render trailing()}</div>{/if}
  </header>
</div>

<style>
  .history-button { display: grid; height: 2rem; width: 2rem; place-items: center; border-radius: 999px; color: var(--foreground); }
  .history-button:hover:not(:disabled) { background: var(--secondary); }
  .history-button:disabled { cursor: default; opacity: 0.32; }
  .path { scrollbar-width: none; overscroll-behavior-x: contain; --fade-start: 0px; --fade-end: 0px; mask-image: linear-gradient(to right, transparent, #000 var(--fade-start), #000 calc(100% - var(--fade-end)), transparent); }
  .path::-webkit-scrollbar { display: none; }
  .path.overflow-start { --fade-start: 1.5rem; }
  .path.overflow-end { --fade-end: 1.5rem; }
  .crumb { flex: 0 0 auto; white-space: nowrap; border-radius: 0.375rem; color: var(--muted-foreground); }
  .crumb:hover { color: var(--foreground); }
  .crumb-current { font-weight: 600; color: var(--foreground); }
</style>
