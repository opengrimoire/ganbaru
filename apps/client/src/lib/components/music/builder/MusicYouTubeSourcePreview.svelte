<script lang="ts">
  import SquarePlay from "@lucide/svelte/icons/square-play";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { musicYouTubeThumbnailDataUrl } from "$lib/music/library/artwork-cache";
  import type { MusicYouTubeSourcePreview } from "$lib/music/sources/youtube-source-resolver";

  let { preview }: { preview: MusicYouTubeSourcePreview } = $props();

  const { t } = getLocalization();
  const thumbnailVideoId = $derived(preview.videoId ?? preview.videoIds[0] ?? null);
  let thumbnailUrl = $state<string | null>(null);

  $effect(() => {
    const videoId = thumbnailVideoId;
    let current = true;
    thumbnailUrl = null;
    if (videoId) void musicYouTubeThumbnailDataUrl(videoId, "small").then((url) => { if (current) thumbnailUrl = url; });
    return () => { current = false; };
  });
</script>

<section class="youtube-preview" aria-label={preview.title}>
  <div class="youtube-summary">
    <span class="youtube-thumbnail">
      {#if thumbnailUrl}<img src={thumbnailUrl} alt="" class="h-full w-full object-contain" />{:else}<SquarePlay size={20} strokeWidth={1.5} />{/if}
    </span>
    <div class="min-w-0 flex-1">
      <strong class="block truncate text-sm">{preview.title}</strong>
      {#if preview.channel}<span class="mt-0.5 block truncate text-xs text-muted-foreground">{preview.channel}</span>{/if}
    </div>
    {#if preview.kind === "youtube-playlist"}
      <span class="shrink-0 text-xs tabular-nums text-muted-foreground">{preview.videoIds.length}</span>
    {/if}
  </div>

  {#if preview.kind === "youtube-playlist"}
    <ol data-mobile-scroll-fade class="youtube-track-list" data-music-scrollable="true">
      {#each preview.videos as video, index (video.videoId)}
        <li class="youtube-track">
          <span class="track-index">{index + 1}</span>
          <span class="min-w-0 text-left">
            <span class="block truncate text-sm font-medium text-foreground">{video.title}</span>
            {#if video.channel}<span class="mt-0.5 block truncate text-xs text-muted-foreground">{video.channel}</span>{/if}
          </span>
        </li>
      {/each}
    </ol>
  {/if}
</section>
{#if preview.partial}<p class="mt-2 text-xs text-muted-foreground">{t("music.builder.playlistReadPartly", preview.videoIds.length)}</p>{/if}

<style>
  .youtube-preview { overflow: hidden; border: 1px solid var(--border); border-radius: 0.5rem; }
  .youtube-summary { display: flex; align-items: center; gap: 0.8rem; padding: 0.7rem 0.9rem; }
  .youtube-thumbnail { display: grid; width: 6rem; flex-shrink: 0; place-items: center; overflow: hidden; border-radius: 0.375rem; background: var(--secondary); color: var(--muted-foreground); aspect-ratio: 16 / 9; }
  .youtube-track-list { max-height: 16rem; overflow-y: auto; border-top: 1px solid var(--border); scrollbar-width: thin; }
  .youtube-track { display: grid; width: 100%; grid-template-columns: 1.75rem minmax(0, 1fr); align-items: center; gap: 0.35rem; border-bottom: 1px solid color-mix(in srgb, var(--border) 72%, transparent); padding: 0.62rem 0.9rem; color: var(--muted-foreground); }
  .youtube-track:last-child { border-bottom: 0; }
  .track-index { display: grid; min-width: 0; place-items: center; font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
</style>
