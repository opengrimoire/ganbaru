<script lang="ts">
  import CirclePause from "@lucide/svelte/icons/circle-pause";
  import type { MusicTabReadProgress } from "$lib/api/music";
  import ProgressBar from "$lib/components/ui/ProgressBar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** How far the browser has read the songs of a playlist. */
  let { progress, class: className }: { progress: MusicTabReadProgress | null; class?: string } = $props();

  const { t } = getLocalization();
  /** The share of the songs that is read, or null while the page has not stated how many it holds. */
  const share = $derived(progress?.phase === "reading" && progress.total ? progress.read / progress.total : null);
  /** The page draws no more songs until the person looks at it, so the bar stands still. */
  const paused = $derived(progress?.phase === "reading" && progress.hidden);
  const status = $derived.by(() => {
    if (progress?.phase === "connecting") return t("musicPlaylistRead.connecting");
    if (progress?.phase !== "reading") return t("musicPlaylistRead.opening");
    if (progress.hidden) return t("musicPlaylistRead.hidden");
    if (progress.read === 0) return t("musicPlaylistRead.opening");
    return t("musicPlaylistRead.reading", progress.read, progress.total);
  });
</script>

<div class={["flex min-w-0 flex-col gap-2 leading-relaxed text-foreground", className]} data-playlist-read-progress>
  <p role="status" class={["tabular-nums", paused && "flex items-start gap-2"]} data-paused={paused || undefined}>
    {#if paused}<CirclePause class="mt-1 size-4 shrink-0 text-warning" strokeWidth={1.8} aria-hidden="true" />{/if}
    <span>{status}</span>
  </p>
  <ProgressBar value={share ?? (paused ? 0 : null)} label={t("musicPlaylistRead.opening")} />
</div>
