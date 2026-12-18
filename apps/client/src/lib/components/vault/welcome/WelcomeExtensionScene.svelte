<script lang="ts" module>
  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  export const EXTENSION_SCENE_MIN_WIDTH = 340;
  export const EXTENSION_SCENE_MAX_WIDTH = 760;
  export const EXTENSION_SCENE_MIN_HEIGHT = 340;
  export const EXTENSION_SCENE_MAX_HEIGHT = 440;
</script>

<script lang="ts">
  import Folder from "@lucide/svelte/icons/folder";
  import appIconUrl from "../../../../../src-tauri/icons/64x64.png";
  import DefaultThemePalette from "$lib/components/ui/DefaultThemePalette.svelte";
  import { BROWSER_EXTENSIONS_PAGE } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM } from "$lib/platform";
  import { WELCOME_CURSOR_BROWSER_SIZE_PX } from "$lib/vault/welcome-cursor";
  import { EXTENSION_CURSOR, EXTENSION_CURSOR_TARGETS, extensionSceneFrame } from "$lib/vault/welcome-extension-scene";
  import { filmPressTransform } from "$lib/vault/welcome-film";
  import WelcomeCursor from "./WelcomeCursor.svelte";

  /**
   * One frame of the welcome scene about the browser extension: a plain sketch of a browser's extensions page, in the
   * default light or dark theme, where the pointer follows the same steps the screen lists and Ganbaru joins the
   * extensions already there, drawn as placeholders. Every style is a function of `elapsed`, with no CSS transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const { t } = getLocalization();

  /** The window's frame, matching the other welcome scenes. */
  const BEZEL = 6;
  /** From this canvas width, the page lists its extensions in two columns. */
  const TWO_COLUMNS_MIN_W = 500;
  /** The open height of the row with the load button, in rem like the buttons in it, since WebKit does not zoom rem sizes. */
  const ACTIONS_H = 2.5;
  /** How far down Ganbaru's card starts before it settles into the list, in pixels. */
  const CARD_RISE = 8;
  /** Apple's windows keep their controls on the left; other systems keep them on the right. */
  const CONTROLS_LEADING = BUILD_PLATFORM === "macos" || BUILD_PLATFORM === "ios";
  /** The folder the steps ask to load, named as it is on disk. */
  const EXTENSION_FOLDER = "extension";

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);
  const twoColumns = $derived(canvasW >= TWO_COLUMNS_MIN_W);
  /** The other extensions, which leave the last place of the grid to Ganbaru. */
  const others = $derived(twoColumns ? [0, 1, 2] : [0]);
  const frame = $derived(extensionSceneFrame(elapsed));
</script>

{#snippet controls()}
  <span class="flex shrink-0 gap-1">
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
  </span>
{/snippet}

{#snippet toggle(on: number)}
  <span class="relative h-3.5 w-6 shrink-0 overflow-hidden rounded-full bg-foreground/20">
    <span class="absolute inset-0 bg-primary" style:opacity={on}></span>
    <span class="absolute top-0.5 left-0.5 size-2.5 rounded-full bg-background" style:transform={`translateX(${on * 100}%)`}></span>
  </span>
{/snippet}

<div class="rounded-3xl bg-foreground/6 p-1.5" style:width={`${width}px`} style:height={`${height}px`}>
  <DefaultThemePalette>
    <div
      class="relative flex flex-col overflow-hidden rounded-2xl bg-background text-foreground"
      style:width={`${canvasW}px`}
      style:height={`${canvasH}px`}
    >
      <div class="flex h-8 shrink-0 items-center gap-2 border-b border-border px-3">
        {#if CONTROLS_LEADING}{@render controls()}{/if}
        <span class="min-w-0 flex-1 truncate rounded-full bg-foreground/6 px-2.5 py-0.5 text-center text-[11px] text-muted-foreground">
          {BROWSER_EXTENSIONS_PAGE}
        </span>
        {#if !CONTROLS_LEADING}{@render controls()}{/if}
      </div>

      <div class="flex h-11 shrink-0 items-center justify-between gap-3 px-4">
        <span class="truncate text-[14px] font-semibold">{t("vaultSetup.extension.scene.title")}</span>
        <span class="flex shrink-0 items-center gap-2 text-[11px]">
          {t("vaultSetup.extension.scene.developerMode")}
          <span class="flex" data-cursor={EXTENSION_CURSOR_TARGETS.developer}>{@render toggle(frame.developer)}</span>
        </span>
      </div>

      <!-- The row that developer mode opens, with the button that loads a folder and placeholders for its neighbors. -->
      <div class="shrink-0 overflow-hidden bg-foreground/4" style:height={`${frame.actions * ACTIONS_H}rem`}>
        <div class="flex items-center gap-2 px-4" style:height={`${ACTIONS_H}rem`}>
          <span
            class="flex h-6.5 items-center rounded-full border border-primary/50 px-3 text-[11px] font-medium whitespace-nowrap text-primary"
            style:transform={filmPressTransform(frame.loadPress)}
            data-cursor={EXTENSION_CURSOR_TARGETS.load}
          >
            {t("vaultSetup.extension.scene.loadUnpacked")}
          </span>
          <span class="h-6.5 w-16 rounded-full border border-border"></span>
          <span class="h-6.5 w-12 rounded-full border border-border"></span>
        </div>
      </div>

      <div
        class={["grid min-h-0 flex-1 content-start gap-3 p-4", twoColumns ? "grid-cols-2" : "grid-cols-1"]}
        data-cursor={EXTENSION_CURSOR_TARGETS.page}
      >
        {#each others as other (other)}
          <div class="flex h-20 gap-3 rounded-lg border border-border p-3">
            <span class="size-8 shrink-0 rounded-lg bg-foreground/10"></span>
            <span class="flex min-w-0 flex-1 flex-col gap-2 pt-1">
              <span class="h-2 w-2/5 rounded-full bg-foreground/20"></span>
              <span class="h-1.5 w-full rounded-full bg-foreground/10"></span>
              <span class="h-1.5 w-3/5 rounded-full bg-foreground/10"></span>
            </span>
            <span class="flex self-end">{@render toggle(1)}</span>
          </div>
        {/each}
        <div
          class="flex h-20 gap-3 rounded-lg border border-primary/50 bg-primary/5 p-3"
          style:opacity={frame.card}
          style:transform={`translateY(${(1 - frame.card) * CARD_RISE}px)`}
        >
          <img src={appIconUrl} alt="" class="size-8 shrink-0 rounded-[22%]" draggable="false" />
          <span class="flex min-w-0 flex-1 flex-col gap-2">
            <span class="truncate text-[13px] leading-4 font-semibold">{t("common.appName")}</span>
            <span class="h-1.5 w-full rounded-full bg-foreground/10"></span>
            <span class="h-1.5 w-3/5 rounded-full bg-foreground/10"></span>
          </span>
          <span class="flex self-end">{@render toggle(1)}</span>
        </div>
      </div>

      <!-- The folder dialog stays in the layout while hidden, so the pointer can find its button. -->
      <div class="absolute inset-0 flex items-center justify-center bg-black/30" style:opacity={frame.dialog}>
        <div class="flex w-60 flex-col gap-3 rounded-xl border border-border bg-background p-3.5 shadow-lg">
          <span class="flex h-8 items-center gap-2 rounded-md bg-primary/12 px-2.5 text-[12px] font-medium">
            <Folder size={14} strokeWidth={1.8} class="shrink-0 text-primary" fill="currentColor" fill-opacity="0.3" />
            {EXTENSION_FOLDER}
          </span>
          <span
            class="flex h-7 items-center self-end rounded-md bg-primary px-4 text-[11px] font-medium text-primary-foreground"
            style:transform={filmPressTransform(frame.openPress)}
            data-cursor={EXTENSION_CURSOR_TARGETS.open}
          >
            {t("vaultSetup.extension.scene.open")}
          </span>
        </div>
      </div>
      <WelcomeCursor script={EXTENSION_CURSOR} {elapsed} width={canvasW} size={WELCOME_CURSOR_BROWSER_SIZE_PX} />
    </div>
  </DefaultThemePalette>
</div>
