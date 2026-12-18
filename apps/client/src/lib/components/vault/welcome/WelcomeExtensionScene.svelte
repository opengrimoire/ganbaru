<script lang="ts" module>
  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  export const EXTENSION_SCENE_MIN_WIDTH = 340;
  export const EXTENSION_SCENE_MAX_WIDTH = 820;
  export const EXTENSION_SCENE_MIN_HEIGHT = 360;
  export const EXTENSION_SCENE_MAX_HEIGHT = 440;
</script>

<script lang="ts">
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Folder from "@lucide/svelte/icons/folder";
  import Menu from "@lucide/svelte/icons/menu";
  import Plus from "@lucide/svelte/icons/plus";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import appIconUrl from "../../../../../src-tauri/icons/64x64.png";
  import DefaultThemePalette from "$lib/components/ui/DefaultThemePalette.svelte";
  import { BROWSER_EXTENSION_NAME, BROWSER_EXTENSIONS_PAGE } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM } from "$lib/platform";
  import { WELCOME_CURSOR_BROWSER_SIZE_PX, welcomeCursorOn } from "$lib/vault/welcome-cursor";
  import { EXTENSION_CURSOR, EXTENSION_CURSOR_TARGETS, extensionSceneFrame } from "$lib/vault/welcome-extension-scene";
  import { filmPressTransform } from "$lib/vault/welcome-film";
  import WelcomeCursor from "./WelcomeCursor.svelte";

  /**
   * One frame of the welcome scene about the browser extension: the extensions page of a browser drawn as in the
   * blocker's scenes, in the default light or dark theme, where the pointer follows the same steps the screen lists and
   * Ganbaru joins the extensions already there, drawn as placeholders. Every style is a function of `elapsed`, with no
   * CSS transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const { t } = getLocalization();

  /**
   * The spacing and corner tokens in pixels. WebKit leaves rem lengths out of the scene's zoom, so with the app's rem
   * tokens the paddings and controls would stay small beside text and geometry that grow.
   */
  const PIXEL_TOKENS = "--spacing: 4px; --radius: 8px; --radius-2xl: 16px; --radius-3xl: 24px;";
  /** The window's frame, matching the other welcome scenes. */
  const BEZEL = 6;
  /** The fixed heights of the tab strip, the address bar, the page's title bar, and the open row with the load button. */
  const TABS_H = 32;
  const ADDRESS_H = 32;
  const TITLE_H = 44;
  const ACTIONS_H = 40;
  /** The canvas widths from which the page lists its extensions in two and in three columns, always over two rows. */
  const TWO_COLUMNS_MIN_W = 440;
  const THREE_COLUMNS_MIN_W = 640;
  const ROWS = 2;
  /** From this canvas width, the title bar has room for the page's search field. */
  const SEARCH_MIN_W = 540;
  /** How far down Ganbaru's card starts before it settles into the list, in pixels. */
  const CARD_RISE = 8;
  /** The widths of the other extensions' names, as fractions of their room. */
  const NAME_WIDTHS = [0.55, 0.4, 0.7, 0.5, 0.62];
  /** Apple's windows keep their controls on the left; other systems keep them on the right. */
  const CONTROLS_LEADING = BUILD_PLATFORM === "macos" || BUILD_PLATFORM === "ios";
  /** The folder the steps ask to load, and the one beside it, named as they are on disk. */
  const EXTENSION_FOLDER = "extension";
  const HOST_FOLDER = "host";

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);
  const columns = $derived(canvasW >= THREE_COLUMNS_MIN_W ? 3 : canvasW >= TWO_COLUMNS_MIN_W ? 2 : 1);
  /** The other extensions, which leave the last place of the grid to Ganbaru. */
  const others = $derived(NAME_WIDTHS.slice(0, columns * ROWS - 1));
  /** The list keeps the height it has once the load button's row is open, so the cards move down without resizing. */
  const listH = $derived(canvasH - TABS_H - ADDRESS_H - TITLE_H - ACTIONS_H);
  const frame = $derived(extensionSceneFrame(elapsed));
  const hovered = (target: string) => welcomeCursorOn(EXTENSION_CURSOR, elapsed, target);
</script>

{#snippet controls()}
  <span class="flex h-6 shrink-0 items-center gap-1 px-1">
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
  </span>
{/snippet}

{#snippet toggle(on: number)}
  <span class="relative block h-3.5 w-6 shrink-0 overflow-hidden rounded-full bg-foreground/20">
    <span class="absolute inset-0 bg-primary" style:opacity={on}></span>
    <span class="absolute top-0.5 left-0.5 size-2.5 rounded-full bg-background" style:transform={`translateX(${on * 100}%)`}></span>
  </span>
{/snippet}

<!-- The foot of an extension's card: placeholders for its two buttons, and its switch. -->
{#snippet cardFoot()}
  <span class="flex items-center gap-1.5">
    <span class="h-3.5 w-10 rounded-full border border-border"></span>
    <span class="h-3.5 w-10 rounded-full border border-border"></span>
    <span class="flex-1"></span>
    {@render toggle(1)}
  </span>
{/snippet}

<div
  class="rounded-3xl bg-foreground/6"
  style={PIXEL_TOKENS}
  style:padding={`${BEZEL}px`}
  style:width={`${width}px`}
  style:height={`${height}px`}
>
  <DefaultThemePalette>
    <div
      class="relative flex flex-col overflow-hidden rounded-2xl bg-background text-foreground"
      style:width={`${canvasW}px`}
      style:height={`${canvasH}px`}
    >
      <div class="flex shrink-0 items-end gap-1 bg-foreground/5 px-1.5" style:height={`${TABS_H}px`}>
        {#if CONTROLS_LEADING}{@render controls()}{/if}
        <span class="flex h-6 max-w-32 min-w-0 flex-1 items-center gap-1.5 rounded-t-md bg-background px-2 text-[10px]">
          <Puzzle size={11} strokeWidth={1.8} class="shrink-0" />
          <span class="min-w-0 flex-1 truncate">{t("vaultSetup.extension.scene.title")}</span>
          <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
        </span>
        <span class="mb-1 grid size-5 shrink-0 place-items-center text-muted-foreground"><Plus size={12} strokeWidth={1.8} /></span>
        <span class="flex-1"></span>
        {#if !CONTROLS_LEADING}{@render controls()}{/if}
      </div>

      <div
        class="flex shrink-0 items-center gap-2 border-b border-border px-2.5 text-muted-foreground"
        style:height={`${ADDRESS_H}px`}
      >
        <ArrowLeft size={12} strokeWidth={1.8} class="shrink-0" />
        <ArrowRight size={12} strokeWidth={1.8} class="shrink-0 opacity-50" />
        <RotateCw size={11} strokeWidth={1.8} class="shrink-0" />
        <span class="flex h-5 min-w-0 flex-1 items-center rounded-full bg-foreground/6 px-2.5 text-[10px] text-foreground">
          <span class="truncate">{BROWSER_EXTENSIONS_PAGE}</span>
        </span>
        <Puzzle size={12} strokeWidth={1.8} class="shrink-0" />
        <Menu size={12} strokeWidth={1.8} class="shrink-0" />
      </div>

      <div class="flex shrink-0 items-center justify-between gap-4 px-4" style:height={`${TITLE_H}px`}>
        <span class="truncate text-[14px] font-semibold">{t("vaultSetup.extension.scene.title")}</span>
        {#if canvasW >= SEARCH_MIN_W}
          <span class="flex h-6 max-w-56 flex-1 items-center gap-2 rounded-full bg-foreground/6 px-2.5 text-muted-foreground">
            <Search size={11} strokeWidth={1.8} class="shrink-0" />
            <span class="h-1.5 w-20 rounded-full bg-foreground/12"></span>
          </span>
        {/if}
        <span class="flex shrink-0 items-center gap-2 text-[11px]">
          {t("vaultSetup.extension.scene.developerMode")}
          <span class="flex" data-cursor={EXTENSION_CURSOR_TARGETS.developer}>{@render toggle(frame.developer)}</span>
        </span>
      </div>

      <!-- The row that developer mode opens, with the button that loads a folder and placeholders for its neighbors. -->
      <div class="shrink-0 overflow-hidden bg-foreground/4" style:height={`${frame.actions * ACTIONS_H}px`}>
        <div class="flex items-center gap-2 px-4" style:height={`${ACTIONS_H}px`}>
          <span
            class={[
              "flex h-6 items-center rounded-full border border-foreground/30 px-3 text-[11px] font-medium whitespace-nowrap",
              hovered(EXTENSION_CURSOR_TARGETS.load) && "bg-foreground/8",
            ]}
            style:transform={filmPressTransform(frame.loadPress)}
            data-cursor={EXTENSION_CURSOR_TARGETS.load}
          >
            {t("vaultSetup.extension.scene.loadUnpacked")}
          </span>
          <span class="h-6 w-20 rounded-full border border-border"></span>
          <span class="h-6 w-14 rounded-full border border-border"></span>
        </div>
      </div>

      <div class="min-h-0 flex-1 overflow-hidden" data-cursor={EXTENSION_CURSOR_TARGETS.page}>
        <div
          class="grid gap-3 p-4 pt-3"
          style:height={`${listH}px`}
          style:grid-template-columns={`repeat(${columns}, minmax(0, 1fr))`}
          style:grid-template-rows={`repeat(${ROWS}, minmax(0, 1fr))`}
        >
          {#each others as nameWidth, index (index)}
            <div class="flex min-h-0 flex-col justify-between rounded-lg border border-border p-2.5">
              <span class="flex gap-2.5">
                <span class="size-8 shrink-0 rounded-lg bg-foreground/10"></span>
                <span class="flex min-w-0 flex-1 flex-col gap-1.5 pt-1">
                  <span class="h-2 rounded-full bg-foreground/20" style:width={`${nameWidth * 100}%`}></span>
                  <span class="h-1.5 w-full rounded-full bg-foreground/10"></span>
                  <span class="h-1.5 w-3/5 rounded-full bg-foreground/10"></span>
                </span>
              </span>
              {@render cardFoot()}
            </div>
          {/each}
          <div
            class="flex min-h-0 flex-col justify-between rounded-lg border border-foreground/30 bg-foreground/4 p-2.5"
            style:opacity={frame.card}
            style:transform={`translateY(${(1 - frame.card) * CARD_RISE}px)`}
          >
            <span class="flex gap-2.5">
              <img src={appIconUrl} alt="" class="size-8 shrink-0 rounded-[22%]" draggable="false" />
              <span class="flex min-w-0 flex-1 flex-col gap-1.5">
                <span class="truncate text-[12px] leading-4 font-semibold">{BROWSER_EXTENSION_NAME}</span>
                <span class="h-1.5 w-full rounded-full bg-foreground/10"></span>
              </span>
            </span>
            {@render cardFoot()}
          </div>
        </div>
      </div>

      <!-- The folder dialog stays in the layout while hidden, so the pointer can find its controls. -->
      <div class="absolute inset-0 flex items-center justify-center bg-black/30" style:opacity={frame.dialog}>
        <div class="flex w-72 flex-col overflow-hidden rounded-xl border border-border bg-background shadow-lg">
          <span class="flex h-8 items-center gap-2 border-b border-border bg-foreground/4 px-3">
            <ArrowLeft size={12} strokeWidth={1.8} class="shrink-0 text-muted-foreground" />
            <span class="h-1.5 w-24 rounded-full bg-foreground/15"></span>
          </span>
          <span class="flex h-28 flex-col gap-0.5 p-2 text-[11px]">
            {#each [EXTENSION_FOLDER, HOST_FOLDER] as name (name)}
              {@const target = name === EXTENSION_FOLDER}
              <span
                class={[
                  "flex h-7 shrink-0 items-center gap-2 rounded-md px-2",
                  target && (frame.picked ? "bg-foreground/12 font-medium" : hovered(EXTENSION_CURSOR_TARGETS.folder) && "bg-foreground/6"),
                ]}
                data-cursor={target ? EXTENSION_CURSOR_TARGETS.folder : undefined}
              >
                <Folder size={14} strokeWidth={1.8} class="shrink-0 text-primary" fill="currentColor" fill-opacity="0.3" />
                {name}
              </span>
            {/each}
          </span>
          <span class="flex h-11 items-center justify-end gap-2 border-t border-border px-3">
            <span class="h-6.5 w-16 rounded-md border border-border"></span>
            <span
              class={[
                "flex h-6.5 min-w-16 items-center justify-center rounded-md px-3 text-[11px] font-medium text-primary-foreground",
                hovered(EXTENSION_CURSOR_TARGETS.open) ? "bg-primary/90" : "bg-primary",
              ]}
              style:opacity={frame.picked ? 1 : 0.5}
              style:transform={filmPressTransform(frame.openPress)}
              data-cursor={EXTENSION_CURSOR_TARGETS.open}
            >
              {t("vaultSetup.extension.scene.open")}
            </span>
          </span>
        </div>
      </div>
      <WelcomeCursor script={EXTENSION_CURSOR} {elapsed} width={canvasW} size={WELCOME_CURSOR_BROWSER_SIZE_PX} />
    </div>
  </DefaultThemePalette>
</div>
