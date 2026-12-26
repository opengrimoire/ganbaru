<script lang="ts" module>
  /** Canvas geometry in logical pixels: a fixed height, and a width the room chooses between these bounds. */
  export const PLAYLIST_READ_SCENE_MIN_WIDTH = 380;
  export const PLAYLIST_READ_SCENE_MAX_WIDTH = 780;
  export const PLAYLIST_READ_SCENE_HEIGHT = 470;
</script>

<script lang="ts">
  import Bell from "@lucide/svelte/icons/bell";
  import Check from "@lucide/svelte/icons/check";
  import CircleArrowDown from "@lucide/svelte/icons/circle-arrow-down";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Globe from "@lucide/svelte/icons/globe";
  import House from "@lucide/svelte/icons/house";
  import Library from "@lucide/svelte/icons/library";
  import List from "@lucide/svelte/icons/list";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Search from "@lucide/svelte/icons/search";
  import Shuffle from "@lucide/svelte/icons/shuffle";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import Users from "@lucide/svelte/icons/users";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import X from "@lucide/svelte/icons/x";
  import { PLAYLIST_PANEL, playlistPanelScroll, playlistReadSceneFrame } from "$lib/vault/welcome-playlist-read-scene";
  import WelcomeBrowserPage from "./WelcomeBrowserPage.svelte";
  import WelcomeBrowserWindow, { BROWSER_ADDRESS_H, BROWSER_BEZEL, BROWSER_TABS_H } from "./WelcomeBrowserWindow.svelte";

  /**
   * One frame of the scene that reads a Spotify playlist: its page opens in front, only the playlist in its middle
   * scrolls, and it closes. The page is a wordless sketch that keeps the dark colors of the website in every theme. Every
   * style is a function of `elapsed`, with no CSS transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const TAB_W = 128;
  /** The page's bars and the space around its three panels. */
  const TOP_H = 36;
  const PLAYER_H = 40;
  const GAP = 6;
  const LIBRARY_W = 158;
  /** The library's panel while it only has room for covers. */
  const LIBRARY_RAIL_W = 42;
  const PLAYING_W = 150;
  /** The narrowest pages that fit the library with its names, and the song that plays. */
  const LIBRARY_MIN_PAGE_W = 540;
  const PLAYING_MIN_PAGE_W = 660;
  /** The narrowest playlist that names the album and the date of each song. */
  const WIDE_PLAYLIST_W = 380;

  const GREEN = "#1ed760";
  const COVERS = ["#c2553d", "#3f6fb5", "#d0a13a", "#6b4fa0", "#3d8f7a", "#b04a78", "#7d8794", "#8a5a3a", "#4a9cc4"];
  /** The widths of what the songs say, as fractions of their room, taken in turn. */
  const TITLE_WIDTHS = [0.62, 0.44, 0.76, 0.52, 0.36, 0.68, 0.5];
  const ARTIST_WIDTHS = [0.34, 0.26, 0.42, 0.22, 0.3];
  const ALBUM_WIDTHS = [0.7, 0.5, 0.82, 0.4, 0.6, 0.74];
  const LIBRARY_ROWS = 9;
  const LIBRARY_SELECTED = 2;
  const LYRIC_WIDTHS = [0.8, 0.6, 0.72, 0.5];

  const frame = $derived(playlistReadSceneFrame(elapsed));
  const pageW = $derived(width - 2 * BROWSER_BEZEL);
  const panelH = $derived(height - 2 * BROWSER_BEZEL - BROWSER_TABS_H - BROWSER_ADDRESS_H - TOP_H - PLAYER_H);
  const libraryW = $derived(pageW >= LIBRARY_MIN_PAGE_W ? LIBRARY_W : LIBRARY_RAIL_W);
  const showsPlaying = $derived(pageW >= PLAYING_MIN_PAGE_W);
  const playlistW = $derived(pageW - 3 * GAP - libraryW - (showsPlaying ? PLAYING_W + GAP : 0));
  const columns = $derived(
    playlistW >= WIDE_PLAYLIST_W
      ? "14px minmax(0, 5fr) minmax(0, 3fr) minmax(0, 2fr) 22px"
      : "14px minmax(0, 1fr) 22px",
  );
  const scroll = $derived(playlistPanelScroll(frame.read, panelH));
  const songs = Array.from({ length: PLAYLIST_PANEL.songs }, (_, index) => index);
  const libraryRows = Array.from({ length: LIBRARY_ROWS }, (_, index) => index);

  /** The entry of a repeating list at `index`. */
  function at<Value>(values: readonly Value[], index: number): Value {
    return values[index % values.length];
  }
</script>

{#snippet line(lineWidth: string, thickness = 5, alpha = 0.32)}
  <span class="block shrink-0 rounded-full" style:width={lineWidth} style:height={`${thickness}px`} style:background={`rgba(255, 255, 255, ${alpha})`}></span>
{/snippet}

{#snippet cover(index: number, size: number)}
  <span
    class="block shrink-0 rounded-[3px]"
    style:width={`${size}px`}
    style:height={`${size}px`}
    style:background={`linear-gradient(135deg, ${at(COVERS, index)} 45%, color-mix(in srgb, ${at(COVERS, index)} 55%, black))`}
  ></span>
{/snippet}

{#snippet playButton(size: number)}
  <span class="grid shrink-0 place-items-center rounded-full text-black" style:width={`${size}px`} style:height={`${size}px`} style:background={GREEN}>
    <Play size={size * 0.46} fill="currentColor" strokeWidth={1.5} />
  </span>
{/snippet}

{#snippet liked()}
  <span class="grid size-2.5 shrink-0 place-items-center rounded-full text-black" style:background={GREEN}><Check size={7} strokeWidth={4} /></span>
{/snippet}

{#snippet topBar()}
  <div class="flex shrink-0 items-center gap-2 px-3" style:height={`${TOP_H}px`}>
    <span class="flex flex-1 items-center"><span class="size-4.5 shrink-0 rounded-full bg-white"></span></span>
    <span class="grid size-6 shrink-0 place-items-center rounded-full bg-[#1f1f1f] text-white"><House size={12} strokeWidth={2} /></span>
    <span class="flex h-6 w-2/5 max-w-56 items-center gap-2 rounded-full bg-[#1f1f1f] px-2.5 text-white/60">
      <Search size={11} strokeWidth={2} class="shrink-0" />
      {@render line("52%", 5, 0.25)}
    </span>
    <span class="flex min-w-0 flex-1 items-center justify-end gap-2.5 text-white/60">
      {#if showsPlaying}
        <span class="flex h-4.5 w-16 items-center justify-center rounded-full bg-white"><span class="h-1 w-10 rounded-full bg-black/60"></span></span>
        <Bell size={11} strokeWidth={2} class="shrink-0" />
        <Users size={11} strokeWidth={2} class="shrink-0" />
      {/if}
      <span class="size-5 shrink-0 rounded-full border-2 border-[#1f1f1f]" style:background={COVERS[3]}></span>
    </span>
  </div>
{/snippet}

{#snippet library()}
  <div class="flex shrink-0 flex-col overflow-hidden rounded-lg bg-[#121212]" style:width={`${libraryW}px`}>
    {#if libraryW === LIBRARY_W}
      <div class="flex h-8 shrink-0 items-center gap-2 px-2.5 text-white/60">
        {@render line("58px", 6, 0.85)}
        <span class="flex-1"></span>
        <Plus size={11} strokeWidth={2} class="shrink-0" />
        <Maximize2 size={9} strokeWidth={2} class="shrink-0" />
      </div>
      <div class="flex h-6 shrink-0 items-center gap-1.5 px-2.5">
        {#each [38, 30, 34] as chipWidth, index (index)}
          <span class={["flex h-4 items-center justify-center rounded-full", index === 0 ? "bg-white" : "bg-[#2a2a2a]"]} style:width={`${chipWidth}px`}>
            <span class={["h-1 w-3/5 rounded-full", index === 0 ? "bg-black/60" : "bg-white/50"]}></span>
          </span>
        {/each}
      </div>
      <div class="flex h-6 shrink-0 items-center px-2.5 text-white/60">
        <Search size={10} strokeWidth={2} />
        <span class="flex-1"></span>
        <List size={10} strokeWidth={2} />
      </div>
    {:else}
      <div class="grid h-8 shrink-0 place-items-center text-white/60"><Library size={13} strokeWidth={2} /></div>
    {/if}
    {#each libraryRows as index (index)}
      <div class={["mx-1 flex h-8.5 shrink-0 items-center gap-2 rounded-sm px-1", index === LIBRARY_SELECTED && "bg-[#2a2a2a]"]}>
        {@render cover(index + 2, 26)}
        {#if libraryW === LIBRARY_W}
          <span class="flex min-w-0 flex-1 flex-col gap-1.5">
            {@render line(`${at(TITLE_WIDTHS, index + 1) * 100}%`, 5, 0.75)}
            {@render line(`${at(ARTIST_WIDTHS, index) * 130}%`, 4)}
          </span>
        {/if}
      </div>
    {/each}
  </div>
{/snippet}

{#snippet playlist()}
  <div class="relative min-w-0 flex-1 overflow-hidden rounded-lg bg-[#121212]">
    <div style:transform={`translateY(${-scroll.offset}px)`}>
      <div class="flex items-end gap-3.5 bg-linear-to-b from-[#6a6a6a] to-[#3c3c3c] px-4 pb-3.5" style:height={`${PLAYLIST_PANEL.headingH}px`}>
        <span class="shrink-0 shadow-[0_4px_16px_rgba(0,0,0,0.5)]">{@render cover(LIBRARY_SELECTED + 2, 76)}</span>
        <span class="flex min-w-0 flex-1 flex-col gap-2.5 pb-0.5">
          {@render line("48px", 4, 0.7)}
          {@render line("min(78%, 210px)", 18, 0.95)}
          <span class="flex items-center gap-1.5">
            <span class="size-2.5 shrink-0 rounded-full" style:background={COVERS[3]}></span>
            {@render line("84px", 4, 0.6)}
          </span>
        </span>
      </div>
      <div class="flex items-center gap-3 bg-linear-to-b from-[#272727] to-[#121212] px-4 text-white/60" style:height={`${PLAYLIST_PANEL.actionsH}px`}>
        {@render playButton(26)}
        <Shuffle size={13} strokeWidth={2} class="shrink-0" />
        <CircleArrowDown size={13} strokeWidth={2} class="shrink-0" />
        <Ellipsis size={13} strokeWidth={2} class="shrink-0" />
        <span class="flex-1"></span>
        <List size={12} strokeWidth={2} class="shrink-0" />
      </div>
      <div style:height={`${PLAYLIST_PANEL.columnsH}px`}></div>
      {#each songs as index (index)}
        <div class="grid items-center gap-2.5 px-4" style:grid-template-columns={columns} style:height={`${PLAYLIST_PANEL.rowH}px`}>
          <span class="flex justify-end">{@render line(index < 9 ? "4px" : "8px")}</span>
          <span class="flex min-w-0 items-center gap-2">
            {@render cover(index * 4 + 1, 20)}
            <span class="flex min-w-0 flex-1 flex-col gap-1.5">
              {@render line(`${at(TITLE_WIDTHS, index) * 100}%`, 5, 0.85)}
              {@render line(`${at(ARTIST_WIDTHS, index) * 100}%`, 4)}
            </span>
          </span>
          {#if playlistW >= WIDE_PLAYLIST_W}
            {@render line(`${at(ALBUM_WIDTHS, index) * 100}%`, 4)}
            {@render line("70%", 4)}
          {/if}
          <span class="flex justify-end">{@render line("14px", 4)}</span>
        </div>
      {/each}
    </div>

    <div
      class="absolute inset-x-0 top-0 flex items-center gap-2.5 bg-[#3c3c3c] px-4"
      style:height={`${PLAYLIST_PANEL.pinnedH}px`}
      style:opacity={scroll.pinned}
    >
      {@render playButton(22)}
      {@render line("110px", 8, 0.95)}
    </div>
    <div
      class="absolute inset-x-0 top-0 grid items-center gap-2.5 border-b border-white/10 px-4 text-white/60"
      style:grid-template-columns={columns}
      style:height={`${PLAYLIST_PANEL.columnsH}px`}
      style:transform={`translateY(${scroll.columnsTop}px)`}
      style:background={scroll.columnsTop > PLAYLIST_PANEL.pinnedH ? "transparent" : "#1f1f1f"}
    >
      <span class="flex justify-end">{@render line("4px", 4)}</span>
      {@render line("24px", 4)}
      {#if playlistW >= WIDE_PLAYLIST_W}
        {@render line("28px", 4)}
        {@render line("36px", 4)}
      {/if}
      <span class="flex justify-end"><Clock3 size={9} strokeWidth={2} /></span>
    </div>
    <span
      class="absolute top-0 right-0.5 w-1.5 rounded-full bg-white/45"
      style:height={`${scroll.thumbH}px`}
      style:transform={`translateY(${scroll.thumbTop}px)`}
    ></span>
  </div>
{/snippet}

{#snippet nowPlaying()}
  <div class="flex shrink-0 flex-col gap-2.5 overflow-hidden rounded-lg bg-[#121212] px-2.5 pt-3" style:width={`${PLAYING_W}px`}>
    {@render line("64%", 6, 0.85)}
    {@render cover(5, PLAYING_W - 20)}
    <span class="flex items-center gap-2">
      <span class="flex min-w-0 flex-1 flex-col gap-1.5">
        {@render line("82%", 8, 0.95)}
        {@render line("48%", 5)}
      </span>
      {@render liked()}
    </span>
    <span class="flex shrink-0 flex-col gap-2 rounded-lg bg-[#7a2630] p-2.5">
      {@render line("34%", 5, 0.95)}
      {#each LYRIC_WIDTHS as lyricWidth, index (index)}{@render line(`${lyricWidth * 100}%`, 6, index === 0 ? 0.95 : 0.45)}{/each}
    </span>
    <span class="flex h-24 shrink-0 flex-col gap-2 rounded-lg bg-[#1f1f1f] p-2.5">
      {@render line("44%", 5, 0.85)}
      {@render line("70%", 4)}
    </span>
  </div>
{/snippet}

{#snippet playerBar()}
  <div class="flex shrink-0 items-center gap-3 px-3 text-white/70" style:height={`${PLAYER_H}px`}>
    <span class="flex min-w-0 flex-1 items-center gap-2">
      {@render cover(5, 26)}
      <span class="flex w-16 min-w-0 flex-col gap-1.5">
        {@render line("90%", 5, 0.85)}
        {@render line("56%", 4)}
      </span>
      {@render liked()}
    </span>
    <span class="flex w-2/5 shrink-0 flex-col items-center gap-1.5">
      <span class="flex items-center gap-2.5">
        <Shuffle size={9} strokeWidth={2} />
        <SkipBack size={10} fill="currentColor" strokeWidth={2} />
        <span class="grid size-4.5 place-items-center rounded-full bg-white text-black"><Play size={9} fill="currentColor" strokeWidth={1.5} /></span>
        <SkipForward size={10} fill="currentColor" strokeWidth={2} />
        <Repeat size={9} strokeWidth={2} />
      </span>
      <span class="flex h-0.75 w-full rounded-full bg-white/25"><span class="w-1/3 rounded-full bg-white"></span></span>
    </span>
    <span class="flex min-w-0 flex-1 items-center justify-end gap-2">
      <List size={10} strokeWidth={2} class="shrink-0" />
      <Volume2 size={10} strokeWidth={2} class="shrink-0" />
      <span class="flex h-0.75 w-12 rounded-full bg-white/25"><span class="w-3/5 rounded-full bg-white"></span></span>
    </span>
  </div>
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
          <span class="size-2.5 shrink-0 rounded-full" style:background={GREEN}></span>
          <span class="flex min-w-0 flex-1"><span class="h-1.5 w-1/2 rounded-full bg-foreground/30"></span></span>
          <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
        </span>
      </span>
    {/if}
  {/snippet}

  <WelcomeBrowserPage />

  {#if frame.tab > 0}
    <div
      class="absolute inset-x-0 bottom-0 flex flex-col overflow-hidden bg-black"
      style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H}px`}
      style:opacity={frame.tab}
    >
      {@render topBar()}
      <div class="flex shrink-0" style:height={`${panelH}px`} style:gap={`${GAP}px`} style:padding-inline={`${GAP}px`}>
        {@render library()}
        {@render playlist()}
        {#if showsPlaying}{@render nowPlaying()}{/if}
      </div>
      {@render playerBar()}
    </div>
  {/if}
</WelcomeBrowserWindow>
