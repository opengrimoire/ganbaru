<script lang="ts">
  import type { MusicTabReadProgress } from "$lib/api/music";
  import ProgressBar from "$lib/components/ui/ProgressBar.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** How far the browser has read the songs of a playlist. */
  let { progress, class: className }: { progress: MusicTabReadProgress | null; class?: string } = $props();

  const { t } = getLocalization();
  /** The share of the songs that is read, or null while the page has not stated how many it holds. */
  const share = $derived(progress?.phase === "reading" && progress.total ? progress.read / progress.total : null);
  const status = $derived.by(() => {
    if (progress?.phase === "connecting") return t("musicPlaylistRead.connecting");
    if (progress?.phase !== "reading") return t("musicPlaylistRead.opening");
    if (progress.hidden) return t("musicPlaylistRead.hidden");
    if (progress.read === 0) return t("musicPlaylistRead.opening");
    return t("musicPlaylistRead.reading", progress.read, progress.total);
  });
</script>

<div class={["flex min-w-0 flex-col gap-2 leading-relaxed text-foreground", className]} data-playlist-read-progress>
  <p role="status" class="tabular-nums">{status}</p>
  <ProgressBar value={share} label={t("musicPlaylistRead.opening")} />
</div>
