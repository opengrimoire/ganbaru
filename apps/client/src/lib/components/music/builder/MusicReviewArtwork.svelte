<!--
  @component
  Shows the picture of the track that Review plays. A video shows one of its frames, and plays here in its own shape.
-->
<script lang="ts">
  import Disc3 from "@lucide/svelte/icons/disc-3";
  import { untrack } from "svelte";
  import type { MusicItemListEntry } from "$lib/music/library/contracts";
  import { isOnlineMusicSourceKind } from "$lib/music/online-eligibility";
  import { DEFAULT_VIDEO_RATIO, loadMusicVideoStill, videoAreaRatio, type MusicVideoStill } from "$lib/music/review/video-still";
  import type { getMusicPlayer } from "$lib/stores/music-player.svelte";

  let {
    item,
    player,
    ready,
    artworkUrl,
    videoPath,
    surfaceOwner,
    surfacePriority,
    active = true,
    dialog = false,
  }: {
    item: MusicItemListEntry;
    player: ReturnType<typeof getMusicPlayer>;
    /** Whether the player holds this track. */
    ready: boolean;
    /** Artwork that was loaded before the player holds the track. */
    artworkUrl: string | null;
    /** The file of a local video, or null for any other track. */
    videoPath: string | null;
    /** Name of this place among the ones that can show the video. */
    surfaceOwner: string;
    /** The place with the highest priority shows the video. */
    surfacePriority: number;
    active?: boolean;
    /** Whether a dialog shows it, where the window decides its size instead of a container. */
    dialog?: boolean;
  } = $props();

  let surface = $state<HTMLElement | null>(null);
  let loadedStill = $state.raw<(MusicVideoStill & { path: string }) | null>(null);

  const still = $derived(loadedStill?.path === videoPath ? loadedStill : null);
  const showsVideo = $derived(ready && player.localVideoReady);
  const wantedStillPath = $derived(active && !artworkUrl && !showsVideo ? videoPath : null);
  const isVideo = $derived(item.sourceKind === "youtube-video" || (item.sourceKind === "local-file" && item.mediaKind === "video"));
  const ratio = $derived.by(() => {
    if (!isVideo) return 1;
    const element = player.localMediaElement;
    if (showsVideo && element instanceof HTMLVideoElement) return videoAreaRatio(element.videoWidth, element.videoHeight);
    return still?.ratio ?? DEFAULT_VIDEO_RATIO;
  });

  $effect(() => {
    if (!active || !surface) return;
    // Until the player holds this track, the claim keeps the video of another one out of this place.
    return player.claimSurface(surfaceOwner, ready ? surface : null, surfacePriority);
  });

  $effect(() => {
    const path = wantedStillPath;
    if (path === null || untrack(() => loadedStill?.path) === path) return;
    const request = new AbortController();
    loadMusicVideoStill(path, () => player.holdLocalFile(path), request.signal).then((loaded) => {
      if (loaded && !request.signal.aborted) loadedStill = { ...loaded, path };
    }, (error: unknown) => {
      console.warn("Unable to read a frame of a Music video.", error);
    });
    return () => request.abort();
  });

  /** Shows a picture that was made elsewhere. */
  function showPicture(container: HTMLElement, picture: MusicVideoStill["picture"]): { update: (next: MusicVideoStill["picture"]) => void } {
    const show = (next: MusicVideoStill["picture"]) => {
      next.className = "h-full w-full object-contain";
      container.replaceChildren(next);
    };
    show(picture);
    return { update: show };
  }
</script>

<div bind:this={surface} data-music-review-picture class:review-media-dialog={dialog} class="review-media relative grid shrink-0 place-items-center overflow-hidden rounded-xl" style:--media-ratio={ratio}>
  {#if artworkUrl}
    <img src={artworkUrl} alt="" class="absolute inset-0 h-full w-full object-contain" draggable="false" onload={() => { if (!isOnlineMusicSourceKind(item.sourceKind)) player.handleArtworkLoaded(); }} />
  {:else if still}
    <div use:showPicture={still.picture} class="absolute inset-0" aria-hidden="true"></div>
  {:else if ready && item.sourceKind === "local-file" && !player.localHasVideo && player.currentArtworkUrl}
    <img src={player.currentArtworkUrl} alt="" class="absolute inset-0 h-full w-full object-contain" draggable="false" onload={() => player.handleArtworkLoaded()} onerror={() => player.handleArtworkError()} />
  {:else}
    <div class="grid h-full w-full place-items-center rounded-xl bg-primary/10 text-primary">
      <Disc3 size={38} strokeWidth={1.3} />
    </div>
  {/if}
</div>

<style>
  /* The picture keeps its shape inside the largest width and height: a wide one takes the full width, a square one the full height. */
  .review-media {
    --media-max-width: calc(7rem * 16 / 9);
    --media-max-height: 7rem;
    aspect-ratio: var(--media-ratio);
    width: min(var(--media-max-width), calc(var(--media-max-height) * var(--media-ratio)));
  }
  @media (width < 480px) {
    .review-media.review-media-dialog { --media-max-width: 6.6667rem; --media-max-height: 5rem; }
  }
  @container (width < 620px) {
    .review-media { --media-max-width: 9.3333rem; }
  }
  @container (width < 380px) {
    .review-media { --media-max-width: 6.6667rem; --media-max-height: 5rem; }
  }
</style>
