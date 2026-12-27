<script lang="ts">
  import Globe from "@lucide/svelte/icons/globe";
  import Play from "@lucide/svelte/icons/play";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import X from "@lucide/svelte/icons/x";
  import type { MusicTabService } from "$lib/api/music";
  import { formatSceneCountdown, MUSIC_PLAYBACK_SESSION_MS, musicPlaybackSceneFrame } from "$lib/vault/welcome-music-playback-scene";
  import WelcomeBrowserPage from "./WelcomeBrowserPage.svelte";
  import WelcomeBrowserWindow, { BROWSER_ADDRESS_H, BROWSER_TABS_H } from "./WelcomeBrowserWindow.svelte";
  import WelcomeExtensionPopup from "./WelcomeExtensionPopup.svelte";

  /**
   * One frame of the scene that plays online music: a browser with the extension's popup open, where a session starts and
   * its music opens in a pinned tab, which closes once the session is over. Every style is a function of `elapsed`, with no
   * CSS transitions.
   */
  let { service, elapsed, width, height }: {
    /** The service whose mark the pinned tab carries. */
    service: MusicTabService;
    elapsed: number;
    width: number;
    height: number;
  } = $props();

  /** A pinned tab is only as wide as its icon, and stands before the other tabs. */
  const PINNED_TAB_W = 30;
  const TAB_GAP = 4;
  const SURFACE_INSET = 6;
  /** The popup is the subject of this scene, so it is drawn larger than where the pointer only passes through it. */
  const POPUP_ZOOM = 1.25;
  const MARK_COLORS: Readonly<Record<MusicTabService, string>> = { youtube: "#ff0033", spotify: "#1ed760" };

  const frame = $derived(musicPlaybackSceneFrame(elapsed));
</script>

<WelcomeBrowserWindow {width} {height}>
  {#snippet tabs()}
    {#if frame.tab > 0}
      <span
        class="flex h-6 shrink-0 overflow-hidden rounded-t-md bg-foreground/6"
        style:width={`${PINNED_TAB_W * frame.tab}px`}
        style:margin-right={`${TAB_GAP * (frame.tab - 1)}px`}
        style:opacity={frame.tab}
      >
        <!-- As in the browser, the sign of sound takes the place of the mark while the tab plays. -->
        <span class="grid shrink-0 place-items-center *:col-start-1 *:row-start-1" style:width={`${PINNED_TAB_W}px`}>
          {#if service === "youtube"}
            <span class="grid h-2.5 w-3.5 place-items-center rounded-[3px] text-white" style:background={MARK_COLORS.youtube} style:opacity={1 - frame.sound}><Play size={6} fill="currentColor" strokeWidth={0} /></span>
          {:else}
            <span class="size-2.5 rounded-full" style:background={MARK_COLORS.spotify} style:opacity={1 - frame.sound}></span>
          {/if}
          <Volume2 size={12} strokeWidth={2} style={`opacity: ${0.8 * frame.sound}`} />
        </span>
      </span>
    {/if}
    <span class="flex h-6 w-32 min-w-0 items-center gap-1.5 rounded-t-md bg-background px-2 text-[10px]">
      <Globe size={11} strokeWidth={1.8} class="shrink-0" />
      <span class="flex min-w-0 flex-1"><span class="h-1.5 w-3/4 rounded-full bg-foreground/20"></span></span>
      <X size={10} strokeWidth={1.8} class="shrink-0 opacity-60" />
    </span>
  {/snippet}
  {#snippet toolbar()}
    <span class="grid size-6 shrink-0 place-items-center rounded-full bg-foreground/10 text-foreground"><Puzzle size={13} strokeWidth={1.8} /></span>
  {/snippet}

  <WelcomeBrowserPage />

  <div class="absolute" style:top={`${BROWSER_TABS_H + BROWSER_ADDRESS_H + SURFACE_INSET}px`} style:right={`${SURFACE_INSET}px`}>
    <div style:zoom={POPUP_ZOOM}>
      <WelcomeExtensionPopup
        enabled={{ youtube: 1, spotify: 1 }}
        session={{
          shown: frame.session,
          left: frame.remainingMs / MUSIC_PLAYBACK_SESSION_MS,
          time: formatSceneCountdown(frame.remainingMs),
          fast: frame.fast,
        }}
      />
    </div>
  </div>
</WelcomeBrowserWindow>
