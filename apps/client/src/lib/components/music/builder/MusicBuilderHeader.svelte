<!--
  @component
  Top row shared by every builder view: the way back to the player, one tab per view, and the actions of the current
  view. Tab labels give way to icons, keeping the active one, when the row runs out of room.
-->
<script lang="ts">
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import ListMusic from "@lucide/svelte/icons/list-music";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import type { Snippet } from "svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectMusicBuilderDestinationItems } from "$lib/music/builder/navigation";
  import type { MusicBuilderDestination, MusicBuilderPrimaryDestinationKind } from "$lib/music/builder/routing";

  let {
    destination,
    reviewCount,
    showShortcuts = true,
    includeSoundscapes = true,
    locked = false,
    onNavigate,
    onOpenPlayer,
    actions,
  }: {
    destination: MusicBuilderDestination;
    reviewCount: number;
    /** Names each view's number key in its tooltip; off where there is no keyboard. */
    showShortcuts?: boolean;
    includeSoundscapes?: boolean;
    /** Disables the row while a surface below must be finished first. */
    locked?: boolean;
    onNavigate: (destination: MusicBuilderDestination) => void;
    onOpenPlayer: () => void;
    actions?: Snippet;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const items = $derived(projectMusicBuilderDestinationItems(destination, reviewCount, includeSoundscapes));
  let tabButtons = $state<HTMLButtonElement[]>([]);

  function label(kind: MusicBuilderPrimaryDestinationKind): string {
    if (kind === "review") return t("music.builder.review");
    if (kind === "playlists") return t("music.builder.playlists");
    if (kind === "sources") return t("music.builder.sources");
    return t("music.builder.soundscapes");
  }

  function tooltip(kind: MusicBuilderPrimaryDestinationKind, shortcut: string): string {
    return showShortcuts && shortcut ? `${label(kind)} ${t("common.pressKey", shortcut)}` : label(kind);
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
  {#if kind === "review"}<ListChecks size={14} class="shrink-0" />
  {:else if kind === "playlists"}<ListMusic size={14} class="shrink-0" />
  {:else if kind === "sources"}<RadioTower size={14} class="shrink-0" />
  {:else}<AudioLines size={14} class="shrink-0" />{/if}
{/snippet}

<header class:builder-header-locked={locked} class="builder-header flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 px-3 py-2" inert={locked} aria-disabled={locked}>
  <div class="flex min-w-0 flex-1 items-center gap-2">
    <button type="button" onclick={onOpenPlayer} class="header-back inline-flex h-8 shrink-0 items-center gap-1 rounded-full bg-secondary pl-1.5 pr-2.5 text-[0.7rem]" aria-label={t("music.backToPlayer")} title={t("music.backToPlayer")} data-music-focus-key="builder:back-to-player"><ChevronLeft size={14} class="shrink-0" /><span class="header-back-label">{t("music.backToPlayer")}</span></button>
    <div class="header-tabs flex min-w-0 items-center gap-0.5 rounded-full bg-secondary/55 p-0.5" role="tablist" aria-label={t("music.builder.compactNavigation")}>
      {#each items as item, index (item.kind)}
        <button
          bind:this={tabButtons[index]}
          type="button"
          role="tab"
          aria-selected={item.active}
          tabindex={item.active ? 0 : -1}
          class:active-tab={item.active}
          class="header-tab inline-flex h-7 min-w-0 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-[0.7rem] font-medium"
          title={tooltip(item.kind, item.shortcut)}
          onclick={() => onNavigate({ kind: item.kind })}
          onkeydown={(event) => handleTabKeydown(event, index)}
        >
          {@render destinationIcon(item.kind)}
          <span class="header-tab-label truncate">{label(item.kind)}</span>
          {#if item.badge !== null}<span class="header-tab-badge shrink-0 rounded-full px-1.5 text-[0.6rem] font-semibold leading-4 tabular-nums">{formatNumber(localization.locale, item.badge)}</span>{/if}
        </button>
      {/each}
    </div>
  </div>
  {#if actions}<div class="ml-auto flex min-w-0 shrink-0 items-center justify-end gap-1.5">{@render actions()}</div>{/if}
</header>

<style>
  .builder-header { container: builder-header / inline-size; border-bottom: 1px solid color-mix(in srgb, var(--border) 46%, transparent); }
  .builder-header-locked { cursor: not-allowed; opacity: 0.38; }
  .builder-header-locked :global(*) { cursor: not-allowed !important; }
  .header-tab { color: var(--muted-foreground); transition: background-color 120ms ease, color 120ms ease; }
  .header-tab:hover { color: var(--foreground); }
  .header-tab.active-tab { background: var(--background); color: var(--foreground); box-shadow: 0 1px 2px color-mix(in srgb, var(--foreground) 12%, transparent); }
  .header-tab-badge { background: color-mix(in srgb, var(--primary) 14%, transparent); color: var(--foreground); }
  @container builder-header (width < 760px) {
    .header-tab:not(.active-tab) .header-tab-label, .header-tab:not(.active-tab) .header-tab-badge { display: none; }
    .header-tab:not(.active-tab) { padding-inline: 0.5rem; }
  }
  @container builder-header (width < 460px) {
    .header-back-label { display: none; }
    .header-back { width: 2rem; justify-content: center; padding-inline: 0; }
  }
  @media (prefers-reduced-motion: reduce) { .header-tab { transition: none; } }
</style>
