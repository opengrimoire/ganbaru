<script lang="ts">
  import type { MusicTabReadProgress, MusicTabService } from "$lib/api/music";
  import MusicPlaylistReadProgress from "$lib/components/music/builder/MusicPlaylistReadProgress.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import WelcomeMusicPlaybackScene from "$lib/components/vault/welcome/WelcomeMusicPlaybackScene.svelte";
  import WelcomePlaylistReadScene, {
    PLAYLIST_READ_SCENE_HEIGHT,
    PLAYLIST_READ_SCENE_MAX_WIDTH,
    PLAYLIST_READ_SCENE_MIN_WIDTH,
  } from "$lib/components/vault/welcome/WelcomePlaylistReadScene.svelte";
  import WelcomeScene from "$lib/components/vault/welcome/WelcomeScene.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { MUSIC_PLAYBACK_BEATS } from "$lib/vault/welcome-music-playback-scene";
  import { PLAYLIST_READ_BEATS } from "$lib/vault/welcome-playlist-read-scene";

  /**
   * What happens with a link in the browser: how its music plays, or how a Spotify playlist is read first. The text, the
   * progress of a read, and an error take the same room, and both scenes draw the same browser window, so nothing moves
   * when one replaces another.
   */
  let { topic, service, reading, progress, error }: {
    topic: "playback" | "playlist-read";
    service: MusicTabService;
    /** Whether a playlist is being read now. */
    reading: boolean;
    progress: MusicTabReadProgress | null;
    error: string | null;
  } = $props();

  /** Both scenes end on an ordinary page, which needs no time to be looked at. */
  const SCENE_HOLD_MS = 900;

  const { t } = getLocalization();
</script>

<div class="flex flex-1 flex-col gap-3 text-sm leading-relaxed text-foreground" data-link-guide={topic}>
  <div class="flex min-h-12 shrink-0 flex-col">
    {#if error}
      <Notice message={error} />
    {:else if reading}
      <MusicPlaylistReadProgress {progress} />
    {:else}
      <p>{topic === "playback" ? t("musicPlayback.explanation") : t("musicPlaylistRead.explanation")}</p>
    {/if}
  </div>
  {#if topic === "playback"}
    <WelcomeScene
      class="w-full flex-1"
      minWidth={PLAYLIST_READ_SCENE_MIN_WIDTH}
      maxWidth={PLAYLIST_READ_SCENE_MAX_WIDTH}
      minHeight={PLAYLIST_READ_SCENE_HEIGHT}
      duration={MUSIC_PLAYBACK_BEATS.end}
      hold={SCENE_HOLD_MS}
      still={MUSIC_PLAYBACK_BEATS.fastStart}
      ownZoom
      description={t("musicPlayback.sceneDescription")}
    >
      {#snippet frame(elapsed, width, height)}<WelcomeMusicPlaybackScene {service} {elapsed} {width} {height} />{/snippet}
    </WelcomeScene>
  {:else}
    <WelcomeScene
      class="w-full flex-1"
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
