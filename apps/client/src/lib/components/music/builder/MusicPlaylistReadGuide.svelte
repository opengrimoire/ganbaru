<script lang="ts">
  import type { MusicTabReadProgress } from "$lib/api/music";
  import ProgressBar from "$lib/components/ui/ProgressBar.svelte";
  import WelcomePlaylistReadScene, {
    PLAYLIST_READ_SCENE_HEIGHT,
    PLAYLIST_READ_SCENE_MAX_WIDTH,
    PLAYLIST_READ_SCENE_MIN_WIDTH,
  } from "$lib/components/vault/welcome/WelcomePlaylistReadScene.svelte";
  import WelcomeScene from "$lib/components/vault/welcome/WelcomeScene.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { PLAYLIST_READ_BEATS } from "$lib/vault/welcome-playlist-read-scene";

  /**
   * How the browser reads the songs of a playlist: what is about to happen, then how far it is. Only a page that opens in
   * front of the person needs the scene, which `opensPage` tells.
   */
  let { opensPage, reading, progress, class: className = "mt-4 text-sm" }: {
    opensPage: boolean;
    /** Whether the playlist is being read now. */
    reading: boolean;
    progress: MusicTabReadProgress | null;
    class?: string;
  } = $props();

  /** The scene ends on an ordinary page, which needs no time to be looked at. */
  const SCENE_HOLD_MS = 900;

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

{#if reading || opensPage}
  <div class={["flex min-w-0 flex-col gap-3 leading-relaxed text-foreground", className]} data-playlist-read={reading ? "reading" : "explained"}>
    <!-- Beside the scene, the explanation and the progress take the same room, so the scene stays in place as a read starts. -->
    <div class={["flex flex-col gap-2", opensPage && "min-h-12"]}>
      {#if reading}
        <p role="status" class="tabular-nums">{status}</p>
        <ProgressBar value={share} label={t("musicPlaylistRead.opening")} />
      {:else}
        <p>{t("musicPlaylistRead.explanation")}</p>
      {/if}
    </div>
    {#if opensPage}
      <WelcomeScene
        class="h-96 w-full"
        minWidth={PLAYLIST_READ_SCENE_MIN_WIDTH}
        maxWidth={PLAYLIST_READ_SCENE_MAX_WIDTH}
        minHeight={PLAYLIST_READ_SCENE_HEIGHT}
        duration={PLAYLIST_READ_BEATS.end}
        hold={SCENE_HOLD_MS}
        still={PLAYLIST_READ_BEATS.readStart}
        ownZoom
        description={t("musicPlaylistRead.sceneDescription")}
      >
        {#snippet frame(elapsed, width, height)}<WelcomePlaylistReadScene {elapsed} {width} {height} />{/snippet}
      </WelcomeScene>
    {/if}
  </div>
{/if}
