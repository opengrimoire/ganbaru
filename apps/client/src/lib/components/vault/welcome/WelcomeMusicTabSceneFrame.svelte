<script lang="ts">
  import type { MusicTabService } from "$lib/api/music";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { MUSIC_TAB_BEATS } from "$lib/vault/welcome-music-tab-scene";
  import WelcomeScene from "./WelcomeScene.svelte";
  import WelcomeMusicTabScene, {
    MUSIC_TAB_SCENE_MAX_HEIGHT,
    MUSIC_TAB_SCENE_MAX_WIDTH,
    MUSIC_TAB_SCENE_MIN_HEIGHT,
    MUSIC_TAB_SCENE_MIN_WIDTH,
  } from "./WelcomeMusicTabScene.svelte";

  /** The playing scene that turns on one music service, for the welcome screen and the Music dialogs. */
  let { service, class: className }: { service: MusicTabService; class?: string } = $props();

  const { t } = getLocalization();
</script>

<WelcomeScene
  class={className}
  minWidth={MUSIC_TAB_SCENE_MIN_WIDTH}
  maxWidth={MUSIC_TAB_SCENE_MAX_WIDTH}
  minHeight={MUSIC_TAB_SCENE_MIN_HEIGHT}
  maxHeight={MUSIC_TAB_SCENE_MAX_HEIGHT}
  duration={MUSIC_TAB_BEATS.end}
  ownZoom
  description={t(`music.tabAccess.${service}.sceneDescription`)}
>
  {#snippet frame(elapsed, width, height)}<WelcomeMusicTabScene {service} {elapsed} {width} {height} />{/snippet}
</WelcomeScene>
