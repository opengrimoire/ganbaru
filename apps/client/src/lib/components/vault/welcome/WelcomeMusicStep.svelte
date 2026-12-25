<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { MUSIC_END_HOLD_MS, musicSceneEnd, musicSceneStill } from "$lib/vault/welcome-music-scene";
  import WelcomeMusicScene, { MUSIC_SCENE_MAX_HEIGHT, MUSIC_SCENE_MAX_WIDTH, MUSIC_SCENE_MIN_HEIGHT, MUSIC_SCENE_MIN_WIDTH } from "./WelcomeMusicScene.svelte";
  import WelcomeScene from "./WelcomeScene.svelte";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";

  /** The welcome screen on Music: local files, and YouTube on a desktop, in playlists that a project's events play for work and for breaks, on a loop. */
  const { t } = getLocalization();
  /** A phone plays a longer scene, since it opens a sheet to pick each playlist. */
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
</script>

<WelcomeSceneStep headline={t("vaultSetup.music.headline")}>
  <WelcomeScene
    class="flex-1"
    minWidth={MUSIC_SCENE_MIN_WIDTH}
    maxWidth={MUSIC_SCENE_MAX_WIDTH}
    minHeight={MUSIC_SCENE_MIN_HEIGHT}
    maxHeight={MUSIC_SCENE_MAX_HEIGHT}
    duration={musicSceneEnd(mobileShell)}
    hold={MUSIC_END_HOLD_MS}
    still={musicSceneStill(mobileShell)}
    description={t(mobileShell ? "vaultSetup.music.phoneSceneDescription" : "vaultSetup.music.sceneDescription")}
  >
    {#snippet frame(elapsed, width, height)}<WelcomeMusicScene {elapsed} {width} {height} />{/snippet}
  </WelcomeScene>
</WelcomeSceneStep>
