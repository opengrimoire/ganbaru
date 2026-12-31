<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import ImageOff from "@lucide/svelte/icons/image-off";
  import { moveRovingIndex } from "$lib/calendar/event-panel-utils";
  import type { ColorEntry } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { focusFromKeyboard } from "$lib/modal-focus";
  import { QUICK_NOTE_BACKGROUNDS, type QuickNoteBackground } from "$lib/quick-notes/types";
  import QuickNoteBackgroundArt from "./QuickNoteBackgroundArt.svelte";

  /**
   * The background designs as round tiles drawn in the note's color, led by a tile for no background. Arrow keys, Home,
   * and End move focus between tiles; Enter or Space picks the focused one.
   */
  let {
    selected,
    colors,
    widthRem,
    fill = false,
    onSelect,
  }: {
    selected: QuickNoteBackground | null;
    /** The note color the tiles preview on. */
    colors: ColorEntry;
    /** Width of the color swatch grid above, so both sections line up. */
    widthRem: number;
    /** Fills the host width, with `widthRem` as the cap, so the tiles grow with the swatch grid above. */
    fill?: boolean;
    onSelect: (background: QuickNoteBackground | null) => void;
  } = $props();

  const COLUMNS = 5;
  const OPTIONS: readonly (QuickNoteBackground | null)[] = [null, ...QUICK_NOTE_BACKGROUNDS];

  const { t } = getLocalization();
  let grid = $state<HTMLDivElement | undefined>();
  let focusIndex = $state<number | null>(null);
  const selectedIndex = $derived(OPTIONS.indexOf(selected));
  const tabIndexTarget = $derived(focusIndex ?? Math.max(0, selectedIndex));

  function optionLabel(option: QuickNoteBackground | null): string {
    return option === null ? t("quickNotes.appearance.none") : t(`quickNotes.appearance.design.${option}`);
  }

  function handleKeydown(event: KeyboardEvent, index: number): void {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const next = moveRovingIndex({
      currentIndex: index,
      itemCount: OPTIONS.length,
      key: event.key,
      orientation: "grid",
      columns: COLUMNS,
    });
    if (next === index || next < 0) return;
    event.preventDefault();
    event.stopPropagation();
    focusIndex = next;
    focusFromKeyboard(grid?.querySelector<HTMLButtonElement>(`[data-background-index="${next}"]`));
  }
</script>

<div
  bind:this={grid}
  class="mx-auto grid max-w-full gap-1.5"
  style:width={fill ? "100%" : `${widthRem}rem`}
  style:max-width={fill ? `${widthRem}rem` : undefined}
  style:grid-template-columns={`repeat(${COLUMNS}, minmax(0, 1fr))`}
  role="group"
  aria-label={t("quickNotes.appearance.background")}
>
  {#each OPTIONS as option, index (option ?? "none")}
    {@const picked = option === selected}
    <button
      type="button"
      class="background-tile relative isolate flex aspect-square w-full items-center justify-center overflow-hidden rounded-full border border-current/15 focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      style:background-color={colors.bg}
      style:color={colors.text}
      data-background-index={index}
      tabindex={tabIndexTarget === index ? 0 : -1}
      aria-label={optionLabel(option)}
      title={optionLabel(option)}
      aria-pressed={picked}
      data-app-tooltip-focus-disabled="true"
      onfocus={() => (focusIndex = index)}
      onkeydown={(event) => handleKeydown(event, index)}
      onclick={(event) => {
        event.stopPropagation();
        onSelect(option);
      }}
    >
      {#if option !== null}
        <QuickNoteBackgroundArt design={option} {colors} preview />
      {/if}
      {#if picked}
        <span class="flex size-6 items-center justify-center rounded-full bg-current/15">
          <Check class="size-4" strokeWidth={2.5} aria-hidden="true" />
        </span>
      {:else if option === null}
        <ImageOff class="size-4 opacity-70" strokeWidth={1.5} aria-hidden="true" />
      {/if}
    </button>
  {/each}
</div>

<style>
  .background-tile {
    transition: transform 120ms ease-out;
  }

  @media (hover: hover) {
    .background-tile:hover {
      transform: scale(1.06);
    }
  }

  .background-tile:active {
    transform: scale(0.94);
  }

  @media (prefers-reduced-motion: reduce) {
    .background-tile {
      transition: none;
    }
  }
</style>
