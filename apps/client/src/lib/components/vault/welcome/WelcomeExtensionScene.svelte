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
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Bookmark from "@lucide/svelte/icons/bookmark";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Download from "@lucide/svelte/icons/download";
  import Globe from "@lucide/svelte/icons/globe";
  import HistoryIcon from "@lucide/svelte/icons/history";
  import Menu from "@lucide/svelte/icons/menu";
  import Plus from "@lucide/svelte/icons/plus";
  import Printer from "@lucide/svelte/icons/printer";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import ShoppingBag from "@lucide/svelte/icons/shopping-bag";
  import X from "@lucide/svelte/icons/x";
  import appIconUrl from "../../../../../src-tauri/icons/64x64.png";
  import DefaultThemePalette from "$lib/components/ui/DefaultThemePalette.svelte";
  import { BROWSER_EXTENSION_NAME, BROWSER_EXTENSIONS_PAGE } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM } from "$lib/platform";
  import { WELCOME_CURSOR_BROWSER_SIZE_PX, welcomeCursorOn } from "$lib/vault/welcome-cursor";
  import { EXTENSION_BEATS, EXTENSION_CURSOR, EXTENSION_CURSOR_TARGETS, extensionSceneFrame } from "$lib/vault/welcome-extension-scene";
  import { filmCaretOn, filmPressTransform } from "$lib/vault/welcome-film";
  import WelcomeCursor from "./WelcomeCursor.svelte";

  /**
   * One frame of the welcome scene about the browser extension: a browser drawn as in the blocker's scenes, in the
   * default light or dark theme, where the pointer goes from a new tab to the extensions page and adds Ganbaru to the
   * extensions already there, drawn as placeholders. Every style is a function of `elapsed`, with no CSS transitions.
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
  /** The widths of the text lines of the site the browser starts on, and of the folder dialog's places. */
  const SITE_LINES = [1, 0.92, 0.97, 0.6, 0.4];
  const PLACE_WIDTHS = [0.6, 0.5, 0.75, 0.65, 0.45];
  /** How many shortcuts the new tab page shows. */
  const NEW_TAB_SHORTCUTS = 4;
  /** The widths of the browser's menu and its submenu, which fit side by side on the narrowest canvas. */
  const MENU_W = { narrow: 140, wide: 190 };
  const SUBMENU_W = { narrow: 176, wide: 190 };
  /** The folder dialog's widest size, in pixels. */
  const DIALOG_MAX_W = 420;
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
  const pageTitle = $derived(frame.page === "extensions" ? t("vaultSetup.extension.scene.title") : t("vaultSetup.extension.scene.newTab"));
  const menuW = $derived(canvasW >= TWO_COLUMNS_MIN_W ? MENU_W.wide : MENU_W.narrow);
  const submenuW = $derived(canvasW >= TWO_COLUMNS_MIN_W ? SUBMENU_W.wide : SUBMENU_W.narrow);
  const dialogW = $derived(Math.min(DIALOG_MAX_W, canvasW - 24));
  const newTabCaret = $derived(frame.menu === 0 && filmCaretOn(elapsed, EXTENSION_BEATS.newTabTap));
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
{#snippet cardFoot(on: number, target?: string)}
  <span class="flex items-center gap-1.5">
    <span class="h-3.5 w-10 rounded-full border border-border"></span>
    <span class="h-3.5 w-10 rounded-full border border-border"></span>
    <span class="flex-1"></span>
    <span class="flex" data-cursor={target}>{@render toggle(on)}</span>
  </span>
{/snippet}

{#snippet menuRow(Icon: typeof Plus, label: string, highlighted = false, opens = false)}
  <span class={["flex h-6 items-center gap-2 px-2.5", highlighted && "bg-foreground/8"]}>
    <Icon size={12} strokeWidth={1.8} class="shrink-0 text-muted-foreground" />
    <span class="min-w-0 flex-1 truncate">{label}</span>
    {#if opens}<ChevronRight size={11} strokeWidth={1.8} class="shrink-0 text-muted-foreground" />{/if}
  </span>
{/snippet}

<!-- A folder drawn as in the scene about the data folder. -->
{#snippet folder(size: number)}
  <svg width={size} height={size} viewBox="0 0 64 64" class="shrink-0" aria-hidden="true">
    <path
      d="M6 15a4 4 0 0 1 4-4h14.3a4 4 0 0 1 2.9 1.2L32 17h22a4 4 0 0 1 4 4v29a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z"
      class="fill-primary"
      fill-opacity="0.6"
    />
    <path d="M6 25a4 4 0 0 1 4-4h44a4 4 0 0 1 4 4v25a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z" class="fill-primary" />
  </svg>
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
        <!-- The site the browser was on, whose tab stays behind the new one. -->
        <span
          class={[
            "flex h-6 w-32 min-w-0 items-center gap-1.5 rounded-t-md px-2",
            frame.page === "site" ? "bg-background" : "text-muted-foreground",
          ]}
        >
          <Globe size={11} strokeWidth={1.8} class="shrink-0" />
          <span class="flex min-w-0 flex-1"><span class="h-1.5 w-4/5 rounded-full bg-foreground/20"></span></span>
          <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
        </span>
        {#if frame.page !== "site"}
          {@const TabIcon = frame.page === "extensions" ? Puzzle : Globe}
          <span class="flex h-6 w-32 min-w-0 items-center gap-1.5 rounded-t-md bg-background px-2 text-[10px]">
            <TabIcon size={11} strokeWidth={1.8} class="shrink-0" />
            <span class="min-w-0 flex-1 truncate">{pageTitle}</span>
            <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
          </span>
        {/if}
        <span
          class={[
            "mb-0.5 grid size-5 shrink-0 place-items-center rounded-full text-muted-foreground",
            frame.page === "site" && hovered(EXTENSION_CURSOR_TARGETS.newTab) && "bg-foreground/10",
          ]}
          data-cursor={EXTENSION_CURSOR_TARGETS.newTab}
        >
          <Plus size={12} strokeWidth={1.8} />
        </span>
        <span class="flex-1"></span>
        {#if !CONTROLS_LEADING}{@render controls()}{/if}
      </div>

      <div
        class="flex shrink-0 items-center gap-2 border-b border-border px-2.5 text-muted-foreground"
        style:height={`${ADDRESS_H}px`}
      >
        <ArrowLeft size={12} strokeWidth={1.8} class={["shrink-0", frame.page === "newTab" && "opacity-50"]} />
        <ArrowRight size={12} strokeWidth={1.8} class="shrink-0 opacity-50" />
        <RotateCw size={11} strokeWidth={1.8} class="shrink-0" />
        <!-- A new tab opens with the address bar focused, which a browser outlines. -->
        <span
          class={[
            "flex h-5 min-w-0 flex-1 items-center rounded-full px-2.5 text-[10px] text-foreground",
            frame.page === "newTab" ? "bg-background ring-1 ring-primary" : "bg-foreground/6",
          ]}
        >
          {#if frame.page === "extensions"}
            <span class="truncate">{BROWSER_EXTENSIONS_PAGE}</span>
          {:else if frame.page === "newTab"}
            <span class="h-3 w-px bg-foreground" style:opacity={newTabCaret ? 1 : 0}></span>
          {:else}
            <span class="h-1.5 w-24 rounded-full bg-foreground/20"></span>
          {/if}
        </span>
        <Puzzle size={12} strokeWidth={1.8} class="shrink-0" />
        <span
          class={[
            "-mx-1 grid size-5 shrink-0 place-items-center rounded-md",
            (frame.menu > 0 || (frame.page === "newTab" && hovered(EXTENSION_CURSOR_TARGETS.menu))) && "bg-foreground/10 text-foreground",
          ]}
          data-cursor={EXTENSION_CURSOR_TARGETS.menu}
        >
          <Menu size={12} strokeWidth={1.8} />
        </span>
      </div>

      <!-- The extensions page stays in the layout under the pages before it, so the pointer can find its controls. -->
      <div class="relative flex min-h-0 flex-1 flex-col" data-cursor={EXTENSION_CURSOR_TARGETS.page}>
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

        <div class="min-h-0 flex-1 overflow-hidden">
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
                {@render cardFoot(1)}
              </div>
            {/each}
            <div
              class="flex min-h-0 flex-col justify-between rounded-lg border border-foreground/30 bg-foreground/4 p-2.5"
              style:opacity={frame.card}
              style:transform={`translateY(${(1 - frame.card) * CARD_RISE}px)`}
            >
              <!-- A browser fades an extension that is turned off. -->
              <span class="flex gap-2.5" style:opacity={0.5 + 0.5 * frame.enabled}>
                <img src={appIconUrl} alt="" class="size-8 shrink-0 rounded-[22%]" draggable="false" />
                <span class="flex min-w-0 flex-1 flex-col gap-1.5">
                  <span class="truncate text-[12px] leading-4 font-semibold">{BROWSER_EXTENSION_NAME}</span>
                  <span class="h-1.5 w-full rounded-full bg-foreground/10"></span>
                </span>
              </span>
              {@render cardFoot(frame.enabled, EXTENSION_CURSOR_TARGETS.enable)}
            </div>
          </div>
        </div>

        {#if frame.page === "site"}
          <div class="absolute inset-0 flex justify-center overflow-hidden bg-background p-6">
            <div class="flex w-full max-w-96 flex-col gap-3">
              <span class="h-4 w-3/5 shrink-0 rounded-full bg-foreground/20"></span>
              <span class="h-24 shrink-0 rounded-lg bg-foreground/8"></span>
              {#each SITE_LINES as lineWidth, index (index)}
                <span class="h-2 shrink-0 rounded-full bg-foreground/10" style:width={`${lineWidth * 100}%`}></span>
              {/each}
            </div>
          </div>
        {:else if frame.page === "newTab"}
          <div class="absolute inset-0 flex flex-col items-center gap-6 bg-background px-6 pt-16">
            <span class="flex h-8 w-full max-w-72 items-center gap-2 rounded-full bg-foreground/6 px-3 text-muted-foreground">
              <Search size={12} strokeWidth={1.8} class="shrink-0" />
              <span class="h-1.5 w-24 rounded-full bg-foreground/12"></span>
            </span>
            <span class="flex gap-5">
              {#each { length: NEW_TAB_SHORTCUTS }, index (index)}
                <span class="flex flex-col items-center gap-2">
                  <span class="size-9 rounded-full bg-foreground/8"></span>
                  <span class="h-1.5 w-8 rounded-full bg-foreground/12"></span>
                </span>
              {/each}
            </span>
          </div>
        {/if}
      </div>

      <!-- The browser's menu, kept in the layout while hidden like the folder dialog, so the pointer can find its rows. -->
      <div
        class="absolute right-1.5 rounded-lg border border-border bg-background py-1 text-[11px] shadow-lg"
        style:top={`${TABS_H + ADDRESS_H - 4}px`}
        style:width={`${menuW}px`}
        style:opacity={frame.menu}
      >
        {@render menuRow(Plus, t("vaultSetup.extension.scene.newTab"))}
        {@render menuRow(AppWindow, t("vaultSetup.extension.scene.newWindow"))}
        <span class="my-1 block h-px bg-border"></span>
        {@render menuRow(HistoryIcon, t("vaultSetup.extension.scene.history"))}
        {@render menuRow(Bookmark, t("vaultSetup.extension.scene.bookmarks"))}
        {@render menuRow(Download, t("vaultSetup.extension.scene.downloads"))}
        <div class="relative" data-cursor={EXTENSION_CURSOR_TARGETS.submenu}>
          {@render menuRow(
            Puzzle,
            t("vaultSetup.extension.scene.title"),
            frame.submenu > 0 || hovered(EXTENSION_CURSOR_TARGETS.submenu),
            true,
          )}
          <div
            class="absolute -top-1 right-full rounded-lg border border-border bg-background py-1 shadow-lg"
            style:width={`${submenuW}px`}
            style:opacity={frame.submenu}
          >
            <div data-cursor={EXTENSION_CURSOR_TARGETS.manage}>
              {@render menuRow(
                Puzzle,
                t("vaultSetup.extension.scene.manageExtensions"),
                hovered(EXTENSION_CURSOR_TARGETS.manage),
              )}
            </div>
            {@render menuRow(ShoppingBag, t("vaultSetup.extension.scene.webStore"))}
          </div>
        </div>
        <span class="my-1 block h-px bg-border"></span>
        {@render menuRow(Printer, t("vaultSetup.extension.scene.print"))}
        {@render menuRow(Settings, t("vaultSetup.extension.scene.settings"))}
      </div>

      <!-- The system's folder dialog, with its buttons in the title bar and a list of places beside the folders. -->
      <div class="absolute inset-0 flex items-center justify-center bg-black/30" style:opacity={frame.dialog}>
        <div
          class="flex flex-col overflow-hidden rounded-xl border border-border bg-background text-[11px] shadow-lg"
          style:width={`${dialogW}px`}
        >
          <span class="flex h-10 items-center gap-3 border-b border-border bg-foreground/4 px-2">
            <span class="flex h-6.5 items-center rounded-md bg-foreground/8 px-3">{t("common.cancel")}</span>
            <span class="min-w-0 flex-1 truncate text-center font-semibold">{t("vaultSetup.extension.scene.selectFolder")}</span>
            <span
              class={[
                "flex h-6.5 items-center rounded-md px-3 font-medium text-primary-foreground",
                hovered(EXTENSION_CURSOR_TARGETS.select) ? "bg-primary/90" : "bg-primary",
              ]}
              style:opacity={frame.picked ? 1 : 0.5}
              style:transform={filmPressTransform(frame.selectPress)}
              data-cursor={EXTENSION_CURSOR_TARGETS.select}
            >
              {t("vaultSetup.extension.scene.select")}
            </span>
          </span>
          <span class="flex h-40">
            <span class="flex w-24 shrink-0 flex-col gap-3.5 border-r border-border bg-foreground/3 px-3 py-3.5">
              {#each PLACE_WIDTHS as placeWidth, index (index)}
                <span class="flex items-center gap-2">
                  <span class="size-2.5 shrink-0 rounded-sm bg-foreground/15"></span>
                  <span class="h-1.5 rounded-full bg-foreground/15" style:width={`${placeWidth * 100}%`}></span>
                </span>
              {/each}
            </span>
            <span class="flex flex-1 items-start gap-2 p-3">
              {#each [EXTENSION_FOLDER, HOST_FOLDER] as name (name)}
                {@const target = name === EXTENSION_FOLDER}
                <span
                  class={[
                    "flex w-20 flex-col items-center gap-1 rounded-lg py-2",
                    target && (frame.picked ? "bg-foreground/12 font-medium" : hovered(EXTENSION_CURSOR_TARGETS.folder) && "bg-foreground/6"),
                  ]}
                  data-cursor={target ? EXTENSION_CURSOR_TARGETS.folder : undefined}
                >
                  {@render folder(44)}
                  {name}
                </span>
              {/each}
            </span>
          </span>
        </div>
      </div>
      <WelcomeCursor script={EXTENSION_CURSOR} {elapsed} width={canvasW} size={WELCOME_CURSOR_BROWSER_SIZE_PX} />
    </div>
  </DefaultThemePalette>
</div>
