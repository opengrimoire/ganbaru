<!--
  @component
  Top row shared by every builder view: the way back to the player (a round back button on mobile, a close button at the end on desktop), one tab per view, and the actions of the current
  view. When the row runs out of room the tabs keep their labels and scroll sideways, centering the active one so its
  neighbors stay in view.
-->
<script lang="ts">
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import ListMusic from "@lucide/svelte/icons/list-music";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import X from "@lucide/svelte/icons/x";
  import type { Snippet } from "svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectMusicBuilderDestinationItems } from "$lib/music/builder/navigation";
  import type { MusicBuilderDestination, MusicBuilderPrimaryDestinationKind } from "$lib/music/builder/routing";

  let {
    destination,
    reviewCount,
    showShortcuts = true,
    includeSoundscapes = true,
    locked = false,
    presentation = "desktop",
    onNavigate,
    onOpenPlayer,
    actions,
  }: {
    destination: MusicBuilderDestination;
    reviewCount: number;
    /** Names each view's shortcut in its tooltip; off where there is no keyboard. */
    showShortcuts?: boolean;
    includeSoundscapes?: boolean;
    /** Disables the row while a surface below must be finished first. */
    locked?: boolean;
    /** Mobile puts a round back button first; desktop closes from the end of the row. */
    presentation?: "desktop" | "mobile";
    onNavigate: (destination: MusicBuilderDestination) => void;
    onOpenPlayer: () => void;
    actions?: Snippet;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const items = $derived(projectMusicBuilderDestinationItems(destination, reviewCount, includeSoundscapes));
  let tabButtons = $state<HTMLButtonElement[]>([]);
  let tabList = $state<HTMLDivElement>();
  let overflowStart = $state(false);
  let overflowEnd = $state(false);
  const activeIndex = $derived(items.findIndex((item) => item.active));

  /** Records which edges of the tab strip hide tabs, so those edges can fade. */
  function measureOverflow(): void {
    if (!tabList) return;
    const { scrollLeft, scrollWidth, clientWidth } = tabList;
    const start = Math.abs(scrollLeft);
    overflowStart = start > 1;
    overflowEnd = start + clientWidth < scrollWidth - 1;
  }

  /** Scrolls the strip only, never its ancestors, so the active tab and its neighbors are visible. */
  function revealActiveTab(behavior: ScrollBehavior): void {
    const list = tabList;
    const tab = tabButtons[activeIndex];
    if (!list || !tab || list.scrollWidth <= list.clientWidth) return;
    const listBox = list.getBoundingClientRect();
    const tabBox = tab.getBoundingClientRect();
    const target = list.scrollLeft + tabBox.left - listBox.left - (list.clientWidth - tabBox.width) / 2;
    list.scrollTo({ left: target, behavior });
  }

  let revealedOnce = false;
  $effect(() => {
    void activeIndex;
    const reducedMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    revealActiveTab(revealedOnce && !reducedMotion ? "smooth" : "instant");
    revealedOnce = true;
    measureOverflow();
  });

  $effect(() => {
    const list = tabList;
    if (!list || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      revealActiveTab("instant");
      measureOverflow();
    });
    observer.observe(list);
    return () => observer.disconnect();
  });

  function label(kind: MusicBuilderPrimaryDestinationKind): string {
    if (kind === "review") return t("music.builder.review");
    if (kind === "playlists") return t("music.builder.playlists");
    if (kind === "sources") return t("music.builder.sources");
    return t("music.builder.soundscapes");
  }

  function tooltip(kind: MusicBuilderPrimaryDestinationKind, shortcut: string): string {
    return showShortcuts && shortcut ? t("common.withShortcut", label(kind), formatShortcut(shortcut)) : label(kind);
  }

  /** Moves between tabs with the arrow, Home, and End keys, as a tab list does. */
  function handleTabKeydown(event: KeyboardEvent, index: number): void {
    const last = items.length - 1;
    const next = event.key === "ArrowRight" ? (index === last ? 0 : index + 1)
      : event.key === "ArrowLeft" ? (index === 0 ? last : index - 1)
        : event.key === "Home" ? 0
          : event.key === "End" ? last
            : null;
    if (next === null) return;
    event.preventDefault();
    tabButtons[next]?.focus();
    const item = items[next];
    if (item) onNavigate({ kind: item.kind });
  }
</script>

{#snippet destinationIcon(kind: MusicBuilderPrimaryDestinationKind)}
  {#if kind === "review"}<ListChecks size={13} class="shrink-0" />
  {:else if kind === "playlists"}<ListMusic size={13} class="shrink-0" />
  {:else if kind === "sources"}<RadioTower size={13} class="shrink-0" />
  {:else}<AudioLines size={13} class="shrink-0" />{/if}
{/snippet}

<header class:builder-header-locked={locked} class:builder-header-desktop={presentation === "desktop"} class="builder-header flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 px-3 py-2" inert={locked} aria-disabled={locked}>
  <div class="flex min-w-0 flex-1 items-center gap-2">
    {#if presentation === "mobile"}<span class="shrink-0 rounded-full bg-secondary/55 p-0.5"><button type="button" onclick={onOpenPlayer} class="header-back grid size-8 place-items-center rounded-full" aria-label={t("music.backToPlayer")} title={t("music.backToPlayer")} data-music-focus-key="builder:back-to-player"><ChevronLeft size={18} /></button></span>{/if}
    <div bind:this={tabList} onscroll={measureOverflow} class:overflow-start={overflowStart} class:overflow-end={overflowEnd} class="header-tabs flex min-w-0 items-center gap-0.5 overflow-x-auto rounded-full bg-secondary/55 p-0.5" role="tablist" aria-label={t("music.builder.compactNavigation")}>
      {#each items as item, index (item.kind)}
        <button
          bind:this={tabButtons[index]}
          type="button"
          role="tab"
          aria-selected={item.active}
          tabindex={item.active ? 0 : -1}
          class:active-tab={item.active}
          class="header-tab inline-flex h-8 min-w-0 shrink-0 items-center gap-1.5 rounded-full px-3 text-panel font-medium"
          title={tooltip(item.kind, item.shortcut)}
          onclick={() => onNavigate({ kind: item.kind })}
          onkeydown={(event) => handleTabKeydown(event, index)}
        >
          {@render destinationIcon(item.kind)}
          <span class="header-tab-label truncate">{label(item.kind)}</span>
          {#if item.badge !== null}<span class="header-tab-badge shrink-0 rounded-full px-1.5 py-0.5 text-panel-detail font-semibold leading-none tabular-nums">{formatNumber(localization.locale, item.badge)}</span>{/if}
        </button>
      {/each}
    </div>
  </div>
  {#if actions}<div class="ml-auto flex min-w-0 shrink-0 items-center justify-end gap-1.5">{@render actions()}</div>{/if}
  {#if presentation === "desktop"}<button type="button" onclick={onOpenPlayer} class="header-close grid size-8 shrink-0 place-items-center rounded-lg" aria-label={t("music.backToPlayer")} title={t("music.backToPlayer")} data-music-focus-key="builder:back-to-player"><X size={16} /></button>{/if}
</header>

<style>
  .builder-header { container: builder-header / inline-size; border-bottom: 1px solid color-mix(in srgb, var(--border) 46%, transparent); }
  .builder-header-locked { cursor: not-allowed; opacity: 0.38; }
  .builder-header-locked :global(*) { cursor: not-allowed !important; }
  .header-tab { color: var(--muted-foreground); transition: background-color 120ms ease, color 120ms ease; }
  .header-tab:hover { color: var(--foreground); }
  .header-tab.active-tab { background: var(--background); color: var(--foreground) }
  .header-tab-badge { background: color-mix(in srgb, var(--primary) 14%, transparent); color: var(--foreground); }
  .header-tabs { scrollbar-width: none; overscroll-behavior-x: contain; --fade-start: 0px; --fade-end: 0px; mask-image: linear-gradient(to right, transparent, #000 var(--fade-start), #000 calc(100% - var(--fade-end)), transparent); }
  .header-tabs::-webkit-scrollbar { display: none; }
  .header-tabs.overflow-start { --fade-start: 1.5rem; }
  .header-tabs.overflow-end { --fade-end: 1.5rem; }
  .header-back { background: var(--background); color: var(--foreground); }
  .header-close { color: var(--muted-foreground); }
  .header-close:hover { background: var(--secondary); color: var(--foreground); }
  /* Desktop has a pointer, so the row is a little shorter than the touch row on mobile. */
  .builder-header-desktop { padding-block: 0.375rem; }
  .builder-header-desktop .header-tab, .builder-header-desktop .header-close, .builder-header-desktop :global(.toolbar-icon) { height: 1.75rem; }
  .builder-header-desktop .header-close, .builder-header-desktop :global(.toolbar-icon) { width: 1.75rem; }
  @media (prefers-reduced-motion: reduce) { .header-tab { transition: none; } }
</style>
