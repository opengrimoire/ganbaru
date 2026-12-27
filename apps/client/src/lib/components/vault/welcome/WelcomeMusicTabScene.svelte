<script lang="ts" module>
  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  export const MUSIC_TAB_SCENE_MIN_WIDTH = 340;
  export const MUSIC_TAB_SCENE_MAX_WIDTH = 760;
  export const MUSIC_TAB_SCENE_MIN_HEIGHT = 320;
  export const MUSIC_TAB_SCENE_MAX_HEIGHT = 420;
</script>

<script lang="ts">
  import Globe from "@lucide/svelte/icons/globe";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import X from "@lucide/svelte/icons/x";
  import appIconUrl from "../../../../../src-tauri/icons/64x64.png";
  import type { MusicTabService } from "$lib/api/music";
  import { BROWSER_EXTENSION_NAME } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { WELCOME_CURSOR_BROWSER_SIZE_PX, welcomeCursorOn } from "$lib/vault/welcome-cursor";
  import { MUSIC_TAB_CURSOR, MUSIC_TAB_CURSOR_TARGETS, musicTabSceneFrame } from "$lib/vault/welcome-music-tab-scene";
  import WelcomeBrowserPage from "./WelcomeBrowserPage.svelte";
  import WelcomeBrowserWindow, { BROWSER_ADDRESS_H, BROWSER_BEZEL, BROWSER_TABS_H } from "./WelcomeBrowserWindow.svelte";
  import WelcomeCursor from "./WelcomeCursor.svelte";
  import WelcomeExtensionPopup from "./WelcomeExtensionPopup.svelte";

  /**
   * One frame of the scene that turns on one music service in the browser extension: a browser drawn as in the scene that
   * installs the extension, with its extensions menu, the extension's popup, and the question the browser asks. Every
   * style is a function of `elapsed`, with no CSS transitions.
   */
  let { service, elapsed, width, height }: {
    service: MusicTabService;
    elapsed: number;
    width: number;
    height: number;
  } = $props();

  const { t } = getLocalization();

  /** The distance of the menu and the popup from the toolbar and the browser's right edge. */
  const SURFACE_INSET = 6;
  const MENU_W = 196;
  const QUESTION_MAX_W = 290;
  /** The widths of the other extensions' names in the menu, as fractions of their room. */
  const NAME_WIDTHS = [0.6, 0.45];

  const canvasW = $derived(width - 2 * BROWSER_BEZEL);
  const frame = $derived(musicTabSceneFrame(elapsed));
  const enabled = $derived({ youtube: 0, spotify: 0, [service]: frame.enabled });
  const hovered = (target: string) => welcomeCursorOn(MUSIC_TAB_CURSOR, elapsed, target);
</script>

<WelcomeBrowserWindow {width} {height}>
  {#snippet tabs()}
    <span class="flex h-6 w-32 min-w-0 items-center gap-1.5 rounded-t-md bg-background px-2 text-[10px]">
      <Globe size={11} strokeWidth={1.8} class="shrink-0" />
      <span class="flex min-w-0 flex-1"><span class="h-1.5 w-3/4 rounded-full bg-foreground/20"></span></span>
      <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
    </span>
  {/snippet}
  {#snippet toolbar()}
    <span
      class={[
        "grid size-6 shrink-0 place-items-center rounded-full text-foreground",
        (frame.menu > 0 || hovered(MUSIC_TAB_CURSOR_TARGETS.menu)) && "bg-foreground/10",
      ]}
      data-cursor={MUSIC_TAB_CURSOR_TARGETS.menu}
    >
      <Puzzle size={13} strokeWidth={1.8} />
    </span>
  {/snippet}

  <WelcomeBrowserPage data-cursor={MUSIC_TAB_CURSOR_TARGETS.page} />

  <!-- The menu, the popup, and the question stay in the layout while hidden, so the pointer can find their controls. -->
  <div
    class="absolute flex flex-col rounded-xl border border-border bg-background py-1.5 text-[11px] shadow-lg"
    style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H + SURFACE_INSET}px`}
    style:right={`${SURFACE_INSET}px`}
    style:width={`${MENU_W}px`}
    style:opacity={frame.menu}
  >
    <span class="px-3 pt-0.5 pb-1.5 font-semibold">{t("vaultSetup.extension.scene.title")}</span>
    <span
      class={["flex h-8 items-center gap-2.5 px-3", hovered(MUSIC_TAB_CURSOR_TARGETS.extension) && "bg-foreground/8"]}
      data-cursor={MUSIC_TAB_CURSOR_TARGETS.extension}
    >
      <img src={appIconUrl} alt="" class="size-4 shrink-0 rounded-[22%]" draggable="false" />
      <span class="truncate">{BROWSER_EXTENSION_NAME}</span>
    </span>
    {#each NAME_WIDTHS as nameWidth, index (index)}
      <span class="flex h-8 items-center gap-2.5 px-3">
        <span class="size-4 shrink-0 rounded-sm bg-foreground/12"></span>
        <span class="flex flex-1"><span class="h-1.5 rounded-full bg-foreground/15" style:width={`${nameWidth * 100}%`}></span></span>
      </span>
    {/each}
  </div>

  <div
    class="absolute"
    style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H + SURFACE_INSET}px`}
    style:right={`${SURFACE_INSET}px`}
    style:opacity={frame.popup}
  >
    <WelcomeExtensionPopup {enabled} cursorService={service} cursorTarget={MUSIC_TAB_CURSOR_TARGETS.switch} />
  </div>

  <div
    class="absolute left-1/2 flex -translate-x-1/2 flex-col gap-3 rounded-xl border border-border bg-background p-4 text-[11px] shadow-lg"
    style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H / 2}px`}
    style:width={`${Math.min(QUESTION_MAX_W, canvasW - 2 * SURFACE_INSET)}px`}
    style:opacity={frame.question}
  >
    <span class="flex items-center gap-2.5">
      <img src={appIconUrl} alt="" class="size-6 shrink-0 rounded-[22%]" draggable="false" />
      <span class="text-[12px] leading-4 font-semibold">{t("musicTabScene.question", BROWSER_EXTENSION_NAME)}</span>
    </span>
    <span class="leading-4 text-muted-foreground">{t(`musicTabScene.${service}.permission`)}</span>
    <span class="flex justify-end gap-2 font-medium">
      <span class="flex h-6.5 items-center rounded-full border border-foreground/25 px-3.5">{t("musicTabScene.deny")}</span>
      <span
        class={["flex h-6.5 items-center rounded-full bg-primary px-3.5 text-primary-foreground", hovered(MUSIC_TAB_CURSOR_TARGETS.allow) && "opacity-90"]}
        data-cursor={MUSIC_TAB_CURSOR_TARGETS.allow}
      >{t("musicTabScene.allow")}</span>
    </span>
  </div>

  <WelcomeCursor script={MUSIC_TAB_CURSOR} {elapsed} width={canvasW} size={WELCOME_CURSOR_BROWSER_SIZE_PX} />
</WelcomeBrowserWindow>
