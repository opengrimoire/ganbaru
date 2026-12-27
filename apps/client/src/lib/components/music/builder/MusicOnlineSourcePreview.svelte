<script lang="ts">
  import Music2 from "@lucide/svelte/icons/eighth-note";
  import SquarePlay from "@lucide/svelte/icons/square-play";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { musicVirtualWindow } from "$lib/music/builder/virtual-window";
  import { isYouTubeSourcePreview, stoppedReadMessage, type MusicOnlineSourcePreview } from "$lib/music/sources/online-resolution-state";
  import MusicOnlinePicture from "./MusicOnlinePicture.svelte";

  /** What a link would add: its picture, its name, and the items of a playlist. */
  interface PreviewContent {
    service: "youtube" | "spotify";
    creator: string;
    isPlaylist: boolean;
    /** Pictures by preference, of which the first one that loads is shown. */
    pictureIds: readonly string[];
    itemCount: number;
    items: readonly { id: string; title: string; creator: string; pictureId: string | null }[];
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
        pictureIds: [preview.videoId ?? preview.videoIds[0]].filter((id) => id !== undefined),
        itemCount: preview.videoIds.length,
        items: preview.videos.map((video) => ({ id: video.videoId, title: video.title, creator: video.channel, pictureId: video.videoId })),
      };
    }
    return {
      service: "spotify",
      creator: preview.artist,
      isPlaylist: preview.kind === "spotify-playlist",
      pictureIds: [preview.imageId, preview.tracks.find((track) => track.imageId)?.imageId].filter((id) => typeof id === "string"),
      itemCount: preview.tracks.length,
      items: preview.tracks.map((track) => ({ id: track.trackId, title: track.title, creator: track.artist, pictureId: track.imageId })),
    };
  });
  const stoppedEarly = $derived(stoppedReadMessage(preview));
  const details = $derived(
    [content.creator, content.isPlaylist ? t("music.tracks", content.itemCount) : ""].filter(Boolean).join(" · "),
  );

  /** Every row has this height, so only the rows in view exist and load their picture. */
  const ROW_HEIGHT = 60;
  let scrollTop = $state(0);
  let viewportHeight = $state(0);
  const windowed = $derived(musicVirtualWindow({ count: content.items.length, scrollTop, viewportHeight, rowHeight: ROW_HEIGHT, overscan: 4 }));
  const visibleItems = $derived(content.items.slice(windowed.startIndex, windowed.endIndex));

  function trackViewport(node: HTMLElement): { destroy: () => void } {
    const update = (): void => {
      scrollTop = node.scrollTop;
      viewportHeight = node.clientHeight;
    };
    const observer = new ResizeObserver(update);
    observer.observe(node);
    node.addEventListener("scroll", update, { passive: true });
    update();
    return { destroy: () => { observer.disconnect(); node.removeEventListener("scroll", update); } };
  }
</script>

{#snippet serviceIcon()}
  {#if content.service === "youtube"}<SquarePlay size={17} strokeWidth={1.5} />{:else}<Music2 size={16} strokeWidth={1.5} />{/if}
{/snippet}

<section class={["online-preview", content.isPlaylist ? "min-h-32" : "shrink-0"]} aria-label={preview.title}>
  <div class="online-summary">
    <MusicOnlinePicture service={content.service} pictureIds={content.pictureIds} fallback={serviceIcon} />
    <div class="min-w-0 flex-1">
      <strong class="block truncate text-sm">{preview.title}</strong>
      {#if details}<span class="mt-0.5 block truncate text-xs text-muted-foreground" data-preview-details>{details}</span>{/if}
    </div>
  </div>

  {#if content.isPlaylist}
    <ol data-mobile-scroll-fade class="online-track-list" data-music-scrollable="true" use:trackViewport>
      <li style:height={`${windowed.topSpacer}px`} aria-hidden="true"></li>
      {#each visibleItems as item, index (item.id)}
        {@const position = windowed.startIndex + index + 1}
        <li class={["online-track", position === content.items.length && "online-track-last"]} style:height={`${ROW_HEIGHT}px`} aria-posinset={position} aria-setsize={content.items.length}>
          <span class="track-index">{position}</span>
          <MusicOnlinePicture service={content.service} pictureIds={item.pictureId ? [item.pictureId] : []} fallback={serviceIcon} />
          <span class="min-w-0 text-left">
            <span class="block truncate text-sm font-medium text-foreground">{item.title}</span>
            {#if item.creator}<span class="mt-0.5 block truncate text-xs text-muted-foreground">{item.creator}</span>{/if}
          </span>
        </li>
      {/each}
      <li style:height={`${windowed.bottomSpacer}px`} aria-hidden="true"></li>
    </ol>
  {/if}
</section>
{#if stoppedEarly}
  <Notice class="text-sm" role="status" message={stoppedEarly} copy={false} onRetry={onReadAgain} />
{:else if preview.partial}<p class="text-xs text-muted-foreground">{t("music.builder.playlistReadPartly", content.itemCount)}</p>{/if}

<style>
  .online-preview { display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--border); border-radius: 0.5rem; }
  .online-summary { display: flex; flex-shrink: 0; align-items: center; gap: 0.8rem; padding: 0.7rem 0.9rem; }
  .online-track-list { min-height: 0; overflow-y: auto; border-top: 1px solid var(--border); scrollbar-width: thin; }
  .online-track { display: grid; width: 100%; grid-template-columns: 1.75rem auto minmax(0, 1fr); align-items: center; gap: 0.65rem; border-bottom: 1px solid color-mix(in srgb, var(--border) 72%, transparent); padding: 0 0.9rem; color: var(--muted-foreground); }
  .online-track-last { border-bottom: 0; }
  .track-index { display: grid; min-width: 0; place-items: center; font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
</style>
