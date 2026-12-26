<script lang="ts" module>
  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  export const PLAYLIST_READ_SCENE_MIN_WIDTH = 340;
  export const PLAYLIST_READ_SCENE_MAX_WIDTH = 760;
  export const PLAYLIST_READ_SCENE_MIN_HEIGHT = 320;
  export const PLAYLIST_READ_SCENE_MAX_HEIGHT = 420;
</script>

<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Music2 from "@lucide/svelte/icons/eighth-note";
  import Globe from "@lucide/svelte/icons/globe";
  import X from "@lucide/svelte/icons/x";
  import appIconUrl from "../../../../../src-tauri/icons/64x64.png";
  import { PLAYLIST_READ_SONGS, playlistReadSceneFrame, playlistReadSong } from "$lib/vault/welcome-playlist-read-scene";
  import WelcomeBrowserPage from "./WelcomeBrowserPage.svelte";
  import WelcomeBrowserWindow, { BROWSER_ADDRESS_H, BROWSER_BEZEL, BROWSER_TABS_H } from "./WelcomeBrowserWindow.svelte";

  /**
   * One frame of the scene that reads a Spotify playlist: its page opens in front, scrolls while each song is marked as
   * read, and closes, and then the songs show in a window of Ganbaru. Every style is a function of `elapsed`, with no CSS
   * transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const TAB_W = 128;
  /** The playlist's page: its heading, then one row for each song. */
  const HEADING_H = 72;
  const ROW_H = 34;
  const RESULT_W = 230;
  const RESULT_SONGS = 5;
  /** How far the window of Ganbaru rises as it shows. */
  const RESULT_RISE = 12;
  /** The widths of the names of the songs and their artists, as fractions of their room, taken in turn. */
  const TITLE_WIDTHS = [0.62, 0.44, 0.7, 0.52, 0.36];
  const ARTIST_WIDTHS = [0.3, 0.24, 0.34, 0.2];

  const frame = $derived(playlistReadSceneFrame(elapsed));
  const pageH = $derived(height - 2 * BROWSER_BEZEL - BROWSER_TABS_H - BROWSER_ADDRESS_H);
  /** How far the page scrolls until its last song is in view, which keeps every song in view while it is read. */
  const scrollMax = $derived(Math.max(0, HEADING_H + PLAYLIST_READ_SONGS * ROW_H - pageH));
  const songs = Array.from({ length: PLAYLIST_READ_SONGS }, (_, index) => index);
</script>

{#snippet texts(index: number)}
  <span class="flex min-w-0 flex-1 flex-col gap-1.5">
    <span class="h-1.5 rounded-full bg-foreground/25" style:width={`${TITLE_WIDTHS[index % TITLE_WIDTHS.length] * 100}%`}></span>
    <span class="h-1.5 rounded-full bg-foreground/12" style:width={`${ARTIST_WIDTHS[index % ARTIST_WIDTHS.length] * 100}%`}></span>
  </span>
{/snippet}

{#snippet cover()}
  <span class="grid size-5.5 shrink-0 place-items-center rounded-sm bg-foreground/10 text-muted-foreground"><Music2 size={11} strokeWidth={1.8} /></span>
{/snippet}

<WelcomeBrowserWindow {width} {height}>
  {#snippet tabs()}
    <span class="relative flex h-6 min-w-0 items-center gap-1.5 px-2" style:width={`${TAB_W}px`}>
      <span class="absolute inset-0 rounded-t-md bg-background" style:opacity={1 - frame.tab}></span>
      <Globe size={11} strokeWidth={1.8} class="relative shrink-0" />
      <span class="relative flex min-w-0 flex-1"><span class="h-1.5 w-3/4 rounded-full bg-foreground/20"></span></span>
      <X size={10} strokeWidth={1.8} class="relative shrink-0 opacity-60" />
    </span>
    {#if frame.tab > 0}
      <span class="flex h-6 shrink-0 overflow-hidden rounded-t-md bg-background" style:width={`${TAB_W * frame.tab}px`} style:opacity={frame.tab}>
        <span class="flex shrink-0 items-center gap-1.5 px-2" style:width={`${TAB_W}px`}>
          <Music2 size={11} strokeWidth={1.8} class="shrink-0" />
          <span class="flex min-w-0 flex-1"><span class="h-1.5 w-1/2 rounded-full bg-foreground/30"></span></span>
          <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
        </span>
      </span>
    {/if}
  {/snippet}

  <WelcomeBrowserPage />

  {#if frame.tab > 0}
    <div
      class="absolute inset-x-0 bottom-0 overflow-hidden bg-background"
      style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H}px`}
      style:opacity={frame.tab}
    >
      <div class="flex flex-col px-5" style:transform={`translateY(${-scrollMax * frame.read}px)`}>
        <span class="flex shrink-0 items-center gap-3" style:height={`${HEADING_H}px`}>
          <span class="grid size-11 shrink-0 place-items-center rounded-md bg-foreground/12 text-muted-foreground"><Music2 size={20} strokeWidth={1.8} /></span>
          <span class="flex min-w-0 flex-1 flex-col gap-2">
            <span class="h-3 w-2/5 rounded-full bg-foreground/25"></span>
            <span class="h-1.5 w-1/4 rounded-full bg-foreground/12"></span>
          </span>
        </span>
        {#each songs as index (index)}
          {@const done = playlistReadSong(frame.read, index)}
          <span class="relative flex shrink-0 items-center gap-2.5 px-2" style:height={`${ROW_H}px`}>
            <span class="absolute inset-x-0 inset-y-0.5 rounded-md bg-primary/10" style:opacity={done}></span>
            {@render cover()}
            {@render texts(index)}
            <span class="relative grid size-4 shrink-0 place-items-center rounded-full bg-primary text-primary-foreground" style:opacity={done}>
              <Check size={10} strokeWidth={2.6} />
            </span>
          </span>
        {/each}
      </div>
    </div>
  {/if}

  {#if frame.result > 0}
    <div
      class="absolute left-1/2 flex flex-col gap-1 rounded-xl border border-border bg-background p-3 text-[11px] shadow-lg"
      style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H / 2}px`}
      style:width={`${RESULT_W}px`}
      style:opacity={frame.result}
      style:transform={`translate(-50%, ${(1 - frame.result) * RESULT_RISE}px)`}
    >
      <span class="flex items-center gap-2 pb-1">
        <img src={appIconUrl} alt="" class="size-5 shrink-0 rounded-[22%]" draggable="false" />
        <span class="text-[12px] leading-4 font-semibold">Ganbaru</span>
      </span>
      {#each songs.slice(0, RESULT_SONGS) as index (index)}
        <span class="flex h-8 items-center gap-2.5">{@render cover()}{@render texts(index)}</span>
      {/each}
    </div>
  {/if}
</WelcomeBrowserWindow>
