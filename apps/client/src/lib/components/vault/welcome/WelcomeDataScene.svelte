<script lang="ts" module>
  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  const MIN_CANVAS_W = 300;
  const MAX_CANVAS_W = 820;
  const MIN_CANVAS_H = 300;
  const MAX_CANVAS_H = 420;

  export const DATA_SCENE_MIN_WIDTH = MIN_CANVAS_W;
  export const DATA_SCENE_MAX_WIDTH = MAX_CANVAS_W;
  export const DATA_SCENE_MIN_HEIGHT = MIN_CANVAS_H;
  export const DATA_SCENE_MAX_HEIGHT = MAX_CANVAS_H;
</script>

<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Download from "@lucide/svelte/icons/download";
  import FileText from "@lucide/svelte/icons/file-text";
  import House from "@lucide/svelte/icons/house";
  import Image from "@lucide/svelte/icons/image";
  import Monitor from "@lucide/svelte/icons/monitor";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM, BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import type { VaultDefaultPlaces } from "$lib/vault/state";
  import { DATA_ENTRIES, vaultPathTrail, type DataEntry } from "$lib/vault/welcome-data-folder";

  /**
   * The still illustration on the welcome screen about where data lives: the vault's folder, named by its real path, open
   * in a plain sketch of a file manager in the theme's colors. The desktop shell shows the entries as a grid of icons,
   * adds the window's controls and history arrows, and, on a wide canvas, a sidebar of places with the folder's parent
   * selected; a phone lists the entries.
   */
  let {
    width,
    height,
    path,
    places = null,
  }: {
    width: number;
    height: number;
    path: string;
    /** The system's names for the sidebar's other places; a place without one is left out. */
    places?: VaultDefaultPlaces | null;
  } = $props();

  const { t } = getLocalization();
  /** The window's frame, matching the other welcome scenes. */
  const BEZEL = 6;
  /** From this canvas width, the window has room for its sidebar of places. */
  const SIDEBAR_MIN_W = 540;
  /** The JSON marker's braces on a 24 unit grid. */
  const BRACES_PATH =
    "M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5a2 2 0 0 0 2 2h1M16 21h1a2 2 0 0 0 2-2v-5a2 2 0 0 1 2-2 2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1";
  const desktopShell = BUILD_PLATFORM_PROFILE.shell === "desktop";
  /** Apple's windows keep their controls on the left; other systems keep them on the right. */
  const CONTROLS_LEADING = BUILD_PLATFORM === "macos" || BUILD_PLATFORM === "ios";
  /** App storage on a phone has no browsable parents, so the phone shows only the folder itself. */
  const TRAIL_DEPTH = desktopShell ? 2 : 1;

  /** Every Lucide icon shares one component type. */
  type PlaceIcon = typeof House;

  /** A sidebar place named by the system's own folder name for it. */
  type Place = { icon: PlaceIcon; place: keyof VaultDefaultPlaces };

  /**
   * The sidebar's places: Home under its common label rather than the account's name, then the folder's parent, named by
   * its real path, among the places named as the system names them.
   */
  const PLACES: readonly (Place | { icon: PlaceIcon; parent: true } | { icon: PlaceIcon; home: true })[] = [
    { icon: House, home: true },
    { icon: Monitor, place: "desktop" },
    { icon: FileText, parent: true },
    { icon: Download, place: "downloads" },
    { icon: Image, place: "pictures" },
  ];

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);
  const wide = $derived(canvasW >= SIDEBAR_MIN_W);
  const trail = $derived(vaultPathTrail(path, TRAIL_DEPTH));
  const parent = $derived(trail.length > 1 ? trail[0] : null);
</script>

<!--
  An entry drawn the way file managers draw it rather than as a line icon, all in the theme's accent: a folder as a
  two-tone filled folder, the database as a stack of disks, and the JSON marker as a page with a folded corner and a pair
  of braces.
-->
{#snippet entryGlyph(entry: DataEntry, size: number)}
  {#if entry.kind === "folder"}
    <svg width={size} height={size} viewBox="0 0 64 64" class="shrink-0" aria-hidden="true">
      <path
        d="M6 15a4 4 0 0 1 4-4h14.3a4 4 0 0 1 2.9 1.2L32 17h22a4 4 0 0 1 4 4v29a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z"
        class="fill-primary"
        fill-opacity="0.6"
      />
      <path d="M6 25a4 4 0 0 1 4-4h44a4 4 0 0 1 4 4v25a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z" class="fill-primary" />
    </svg>
  {:else if entry.kind === "database"}
    <svg width={size} height={size} viewBox="0 0 64 64" class="shrink-0" aria-hidden="true">
      <path d="M12 13v38a20 7 0 0 0 40 0V13z" class="fill-primary" />
      <!-- The seams between disks as filled bands that end exactly at the cylinder's sides. -->
      <path d="M12 25v3a20 7 0 0 0 40 0v-3a20 7 0 0 1-40 0zM12 38v3a20 7 0 0 0 40 0v-3a20 7 0 0 1-40 0z" class="fill-background" />
      <path
        d="M12 25v3a20 7 0 0 0 40 0v-3a20 7 0 0 1-40 0zM12 38v3a20 7 0 0 0 40 0v-3a20 7 0 0 1-40 0z"
        class="fill-primary"
        fill-opacity="0.6"
      />
      <ellipse cx="32" cy="13" rx="20" ry="7" class="fill-background" />
      <ellipse cx="32" cy="13" rx="20" ry="7" class="fill-primary" fill-opacity="0.6" />
    </svg>
  {:else}
    <svg width={size} height={size} viewBox="0 0 64 64" class="shrink-0" aria-hidden="true">
      <path d="M16 5h23l13 13v38a3 3 0 0 1-3 3H16a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3z" class="fill-primary" />
      <path d="M39 5v10a3 3 0 0 0 3 3h10z" class="fill-background" />
      <path d="M39 5v10a3 3 0 0 0 3 3h10z" class="fill-primary" fill-opacity="0.6" />
      <!-- A pair of braces in the fold's lighter accent, scaled from a 24 unit grid. -->
      {#each ["stroke-background", "stroke-primary/60"] as tone (tone)}
        <path
          d={BRACES_PATH}
          transform="translate(17.5 23) scale(1.25)"
          class={tone}
          fill="none"
          stroke-width="1.6"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      {/each}
    </svg>
  {/if}
{/snippet}

{#snippet controls()}
  <span class="flex shrink-0 gap-1" aria-hidden="true">
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
    <span class="size-2 rounded-full bg-foreground/15"></span>
  </span>
{/snippet}

<div class="rounded-3xl bg-foreground/6" style:padding={`${BEZEL}px`} style:width={`${width}px`} style:height={`${height}px`}>
  <div
    class="relative flex flex-col overflow-hidden rounded-2xl bg-background text-foreground"
    style:width={`${canvasW}px`}
    style:height={`${canvasH}px`}
  >
    <!-- The window's bar: its history arrows and controls on the desktop, and the folder's path. -->
    <div class="flex h-12 shrink-0 items-center gap-2 border-b border-border px-3">
      {#if desktopShell && CONTROLS_LEADING}{@render controls()}{/if}
      {#if desktopShell}
        <span class="flex shrink-0 items-center gap-0.5 text-muted-foreground/60">
          <ChevronLeft size={15} strokeWidth={1.8} aria-hidden="true" />
          <ChevronRight size={15} strokeWidth={1.8} aria-hidden="true" />
        </span>
      {/if}
      <span class="flex h-8 min-w-0 flex-1 items-center gap-1.5 rounded-md bg-foreground/6 px-2.5 text-xs">
        {#each trail as segment, index (index)}
          {#if index < trail.length - 1}
            <span class="min-w-0 shrink truncate text-muted-foreground">{segment}</span>
            <ChevronRight size={12} strokeWidth={1.8} class="shrink-0 text-muted-foreground/60" aria-hidden="true" />
          {:else}
            <span class="min-w-0 truncate font-medium">{segment}</span>
          {/if}
        {/each}
      </span>
      {#if desktopShell && !CONTROLS_LEADING}{@render controls()}{/if}
    </div>

    <div class="flex min-h-0 flex-1">
      {#if wide}
        <!-- The places, with the folder's parent selected. -->
        <div class="flex w-40 shrink-0 flex-col gap-0.5 border-r border-border bg-foreground/2 px-2 py-2.5 text-xs">
          {#each PLACES as place, index (index)}
            {@const selected = "parent" in place && parent !== null}
            {@const label =
              "place" in place
                ? (places?.[place.place] ?? null)
                : "home" in place
                  ? desktopShell
                    ? t("vaultSetup.data.home")
                    : null
                  : parent}
            {#if label}
              <span
                class={[
                  "flex h-7 items-center gap-2 rounded-md px-2",
                  selected ? "bg-foreground/8 font-medium text-foreground" : "text-muted-foreground",
                ]}
              >
                <place.icon size={13} strokeWidth={1.8} class="shrink-0" aria-hidden="true" />
                <span class="truncate">{label}</span>
              </span>
            {/if}
          {/each}
        </div>
      {/if}

      {#if desktopShell}
        <!-- The folder's entries as a grid of icons, each named under it. -->
        <div class="grid min-w-0 flex-1 auto-rows-min grid-cols-[repeat(auto-fill,8rem)] content-start gap-2 p-4 text-xs">
          {#each DATA_ENTRIES as entry (entry.name)}
            <div class="flex min-w-0 flex-col items-center gap-1.5 rounded-lg px-1.5 py-2 text-center">
              {@render entryGlyph(entry, 56)}
              <span class="max-w-full truncate py-0.5 leading-normal font-medium">{entry.name}</span>
            </div>
          {/each}
        </div>
      {:else}
        <!-- A phone lists the entries by name. -->
        <div class="flex min-w-0 flex-1 flex-col text-xs">
          {#each DATA_ENTRIES as entry (entry.name)}
            <div class="flex min-h-11 items-center gap-3 border-b border-border/60 px-3.5">
              {@render entryGlyph(entry, 24)}
              <span class="truncate py-0.5 leading-normal font-medium">{entry.name}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>
</div>
