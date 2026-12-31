<!--
  @component
  Shows the artwork of a track in a list row. A local video without artwork shows one of its frames.
-->
<script lang="ts">
  import Music2 from "@lucide/svelte/icons/eighth-note";
  import SquarePlay from "@lucide/svelte/icons/square-play";
  import type { LocalRootBinding, MusicItemListEntry } from "$lib/music/library/contracts";
  import { musicArtworkAssetDataUrl, musicArtworkDataUrl, musicEmbeddedArtworkDataUrl, musicSpotifyCoverDataUrl, musicYouTubeThumbnailDataUrl } from "$lib/music/library/artwork-cache";
  import { musicVideoThumbnail, type MusicVideoThumbnail } from "$lib/music/library/video-thumbnail-cache";
  import { musicListArtworkSource, musicListVideoPath } from "$lib/music/builder/list-artwork";
  import { youtubeVideoIdFromIdentity } from "$lib/music/sources";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";

  let {
    item,
    bindings,
  }: {
    item: MusicItemListEntry;
    bindings: readonly LocalRootBinding[];
  } = $props();

  let currentUrl = $state<string | null>(null);
  let currentFrame = $state.raw<MusicVideoThumbnail | null>(null);
  let refreshTick = $state(0);
  const visibleThumbnailRefreshMs = 24 * 60 * 60 * 1000;

  $effect(() => {
    const source = musicListArtworkSource(item, bindings);
    const videoPath = musicListVideoPath(item, bindings);
    const youtubeVideoId = item.sourceKind === "youtube-video"
      ? youtubeVideoIdFromIdentity(item.identityKey)
      : null;
    void refreshTick;
    const revision = item.updatedAtMs;
    const request = new AbortController();
    currentUrl = null;
    currentFrame = null;
    const load = source
      ? source.kind === "asset"
        ? musicArtworkAssetDataUrl(source.reference)
        : source.kind === "file"
          ? musicArtworkDataUrl(source.path)
          : musicEmbeddedArtworkDataUrl(source.path, source.identity)
      : youtubeVideoId
        ? musicYouTubeThumbnailDataUrl(youtubeVideoId, "small")
        : item.spotifyImageId
          ? musicSpotifyCoverDataUrl(item.spotifyImageId)
          : Promise.resolve(null);
    void load.then((url) => {
      if (request.signal.aborted) return;
      if (url) showImage(url, request.signal);
      else if (videoPath) void showFrame(videoPath, revision, request.signal);
    });
    const refreshTimer = youtubeVideoId && !source
      ? window.setTimeout(() => { refreshTick += 1; }, visibleThumbnailRefreshMs)
      : undefined;
    return () => {
      request.abort();
      window.clearTimeout(refreshTimer);
    };
  });

  function showImage(url: string, signal: AbortSignal): void {
    const image = new Image();
    image.onload = () => {
      if (!signal.aborted) currentUrl = url;
    };
    image.src = url;
  }

  async function showFrame(path: string, revision: number, signal: AbortSignal): Promise<void> {
    const frame = await musicVideoThumbnail(path, revision, () => getMusicPlayer().holdLocalFile(path), signal);
    if (!signal.aborted) currentFrame = frame;
  }

  /** Copies a frame that other rows can show as well. */
  function drawFrame(canvas: HTMLCanvasElement, frame: MusicVideoThumbnail): { update: (next: MusicVideoThumbnail) => void } {
    const draw = (next: MusicVideoThumbnail) => {
      canvas.width = next instanceof HTMLImageElement ? next.naturalWidth : next.width;
      canvas.height = next instanceof HTMLImageElement ? next.naturalHeight : next.height;
      canvas.getContext("2d")?.drawImage(next, 0, 0);
    };
    draw(frame);
    return { update: draw };
  }
</script>

{#if currentUrl}
  <img src={currentUrl} alt="" aria-hidden="true" class={item.sourceKind === "youtube-video" && !item.artworkOverride ? "h-full w-full object-contain" : "h-full w-full object-cover"} />
{:else if currentFrame}
  <canvas use:drawFrame={currentFrame} class="h-full w-full object-cover" aria-hidden="true"></canvas>
{:else if item.sourceKind === "youtube-video"}
  <SquarePlay size={17} strokeWidth={1.5} />
{:else}
  <Music2 size={16} strokeWidth={1.5} />
{/if}
