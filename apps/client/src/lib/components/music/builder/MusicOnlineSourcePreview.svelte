<script lang="ts">
  import Music2 from "@lucide/svelte/icons/eighth-note";
  import SquarePlay from "@lucide/svelte/icons/square-play";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { musicSpotifyCoverDataUrl, musicYouTubeThumbnailDataUrl } from "$lib/music/library/artwork-cache";
  import { isYouTubeSourcePreview, type MusicOnlineSourcePreview } from "$lib/music/sources/online-resolution-state";

  /** What a link would add: its picture, its name, and the items of a playlist. */
  interface PreviewContent {
    service: "youtube" | "spotify";
    creator: string;
    isPlaylist: boolean;
    pictureId: string | null;
    itemCount: number;
    items: readonly { id: string; title: string; creator: string }[];
  }

  let { preview, onReadAgain }: {
    preview: MusicOnlineSourcePreview;
    /** Reads a playlist again after its read stopped early. */
    onReadAgain: () => void;
  } = $props();

  const { t } = getLocalization();
  const content = $derived.by((): PreviewContent => {
    if (isYouTubeSourcePreview(preview)) {
      return {
        service: "youtube",
        creator: preview.channel,
        isPlaylist: preview.kind === "youtube-playlist",
        pictureId: preview.videoId ?? preview.videoIds[0] ?? null,
        itemCount: preview.videoIds.length,
        items: preview.videos.map((video) => ({ id: video.videoId, title: video.title, creator: video.channel })),
      };
    }
    return {
      service: "spotify",
      creator: preview.artist,
      isPlaylist: preview.kind === "spotify-playlist",
      pictureId: preview.tracks.find((track) => track.imageId)?.imageId ?? null,
      itemCount: preview.tracks.length,
      items: preview.tracks.map((track) => ({ id: track.trackId, title: track.title, creator: track.artist })),
    };
  });
  /** Why the read of a playlist stopped before its last song, when reading it again can help. */
  const stoppedEarly = $derived.by((): string | null => {
    if (isYouTubeSourcePreview(preview) || preview.total === null) return null;
    const { readEnd, total } = preview;
    if (readEnd !== "hidden" && readEnd !== "closed" && readEnd !== "stalled") return null;
    return t(`music.builder.playlistReadStopped.${readEnd}`, content.itemCount, total);
  });
  let pictureUrl = $state<string | null>(null);

  $effect(() => {
    const { service, pictureId } = content;
    let current = true;
    pictureUrl = null;
    if (pictureId) {
      const picture = service === "youtube" ? musicYouTubeThumbnailDataUrl(pictureId, "small") : musicSpotifyCoverDataUrl(pictureId);
      void picture.then((url) => { if (current) pictureUrl = url; });
    }
    return () => { current = false; };
  });
</script>

<section class="online-preview" aria-label={preview.title}>
  <div class="online-summary">
    <span class={["online-picture", content.service === "youtube" ? "aspect-video w-24" : "size-14"]}>
      {#if pictureUrl}<img src={pictureUrl} alt="" class="h-full w-full object-contain" />{:else if content.service === "youtube"}<SquarePlay size={20} strokeWidth={1.5} />{:else}<Music2 size={20} strokeWidth={1.5} />{/if}
    </span>
    <div class="min-w-0 flex-1">
      <strong class="block truncate text-sm">{preview.title}</strong>
      {#if content.creator}<span class="mt-0.5 block truncate text-xs text-muted-foreground">{content.creator}</span>{/if}
    </div>
    {#if content.isPlaylist}
      <span class="shrink-0 text-xs tabular-nums text-muted-foreground">{content.itemCount}</span>
    {/if}
  </div>

  {#if content.isPlaylist}
    <ol data-mobile-scroll-fade class="online-track-list" data-music-scrollable="true">
      {#each content.items as item, index (item.id)}
        <li class="online-track">
          <span class="track-index">{index + 1}</span>
          <span class="min-w-0 text-left">
            <span class="block truncate text-sm font-medium text-foreground">{item.title}</span>
            {#if item.creator}<span class="mt-0.5 block truncate text-xs text-muted-foreground">{item.creator}</span>{/if}
          </span>
        </li>
      {/each}
    </ol>
  {/if}
</section>
{#if stoppedEarly}
  <Notice class="mt-2 text-sm" role="status" message={stoppedEarly} copy={false} onRetry={onReadAgain} />
{:else if preview.partial}<p class="mt-2 text-xs text-muted-foreground">{t("music.builder.playlistReadPartly", content.itemCount)}</p>{/if}

<style>
  .online-preview { overflow: hidden; border: 1px solid var(--border); border-radius: 0.5rem; }
  .online-summary { display: flex; align-items: center; gap: 0.8rem; padding: 0.7rem 0.9rem; }
  .online-picture { display: grid; flex-shrink: 0; place-items: center; overflow: hidden; border-radius: 0.375rem; background: var(--secondary); color: var(--muted-foreground); }
  .online-track-list { max-height: 16rem; overflow-y: auto; border-top: 1px solid var(--border); scrollbar-width: thin; }
  .online-track { display: grid; width: 100%; grid-template-columns: 1.75rem minmax(0, 1fr); align-items: center; gap: 0.35rem; border-bottom: 1px solid color-mix(in srgb, var(--border) 72%, transparent); padding: 0.62rem 0.9rem; color: var(--muted-foreground); }
  .online-track:last-child { border-bottom: 0; }
  .track-index { display: grid; min-width: 0; place-items: center; font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
</style>
