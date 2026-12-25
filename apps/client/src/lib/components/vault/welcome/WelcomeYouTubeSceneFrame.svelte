<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { YOUTUBE_BEATS } from "$lib/vault/welcome-youtube-scene";
  import WelcomeScene from "./WelcomeScene.svelte";
  import WelcomeYouTubeScene, {
    YOUTUBE_SCENE_MAX_HEIGHT,
    YOUTUBE_SCENE_MAX_WIDTH,
    YOUTUBE_SCENE_MIN_HEIGHT,
    YOUTUBE_SCENE_MIN_WIDTH,
  } from "./WelcomeYouTubeScene.svelte";

  /** The playing scene that turns on YouTube music, for the welcome screen and the Music dialogs. */
  let { class: className }: { class?: string } = $props();

  const { t } = getLocalization();
</script>

<WelcomeScene
  class={className}
  minWidth={YOUTUBE_SCENE_MIN_WIDTH}
  maxWidth={YOUTUBE_SCENE_MAX_WIDTH}
  minHeight={YOUTUBE_SCENE_MIN_HEIGHT}
  maxHeight={YOUTUBE_SCENE_MAX_HEIGHT}
  duration={YOUTUBE_BEATS.end}
  ownZoom
  description={t("music.youtubeAccess.sceneDescription")}
>
  {#snippet frame(elapsed, width, height)}<WelcomeYouTubeScene {elapsed} {width} {height} />{/snippet}
</WelcomeScene>
