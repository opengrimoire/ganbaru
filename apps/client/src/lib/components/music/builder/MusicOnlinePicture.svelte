<script lang="ts">
  import type { Snippet } from "svelte";
  import type { MusicTabService } from "$lib/api/music";
  import { musicSpotifyCoverDataUrl, musicYouTubeThumbnailDataUrl } from "$lib/music/library/artwork-cache";

  /** The picture of an online song, video, or playlist, at the size that the rows of the builder use. */
  let { service, pictureIds, fallback }: {
    service: MusicTabService;
    /** Pictures by preference: Spotify image ids or YouTube video ids. The first one that loads is shown. */
    pictureIds: readonly string[];
    /** Shown while there is no picture. */
    fallback: Snippet;
  } = $props();

  let url = $state<string | null>(null);
  /** Ids hold no spaces, and one text keeps an equal list from loading again. */
  const wanted = $derived(pictureIds.join(" "));

  $effect(() => {
    const ids = wanted.split(" ").filter(Boolean);
    const load = service === "youtube"
      ? (id: string) => musicYouTubeThumbnailDataUrl(id, "small")
      : musicSpotifyCoverDataUrl;
    let current = true;
    url = null;
    void (async () => {
      for (const id of ids) {
        const loaded = await load(id);
        if (!current) return;
        if (loaded) {
          url = loaded;
          return;
        }
      }
    })();
    return () => { current = false; };
  });
</script>

<span class={["online-picture", service === "youtube" && "online-picture-wide"]} data-online-picture aria-hidden="true">
  {#if url}<img src={url} alt="" class={["h-full w-full", service === "youtube" ? "object-contain" : "object-cover"]} />{:else}{@render fallback()}{/if}
</span>

<style>
  .online-picture { display: grid; height: 2.75rem; width: 2.75rem; flex: none; place-items: center; overflow: hidden; border-radius: 0.65rem; background: color-mix(in srgb, var(--secondary) 78%, transparent); color: var(--muted-foreground); }
  .online-picture-wide { width: calc(2.75rem * 16 / 9); }
</style>
