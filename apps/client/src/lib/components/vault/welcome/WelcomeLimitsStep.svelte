<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LIMITS_BEATS } from "$lib/vault/welcome-limits-scene";
  import {
    BLOCKER_HEADER_H,
    BLOCKER_SCENE_MAX_HEIGHT,
    BLOCKER_SCENE_MAX_WIDTH,
    BLOCKER_SCENE_MIN_HEIGHT,
    BLOCKER_SCENE_MIN_WIDTH,
  } from "./WelcomeBlockerStage.svelte";
  import WelcomeLimitsScene, { LIMITS_HEADER_H } from "./WelcomeLimitsScene.svelte";
  import WelcomeScene from "./WelcomeScene.svelte";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";

  /** The welcome screen on limits: a social media limit filled by Y on a laptop and Egogram on a phone until its day runs out, on a loop. */
  const { t } = getLocalization();

  /** What the limit's card takes beyond the header that the blocker scenes' bounds count on. */
  const EXTRA_HEADER_H = LIMITS_HEADER_H - BLOCKER_HEADER_H;
</script>

<WelcomeSceneStep headline={t("vaultSetup.limits.headline")}>
  <WelcomeScene
    class="flex-1"
    minWidth={BLOCKER_SCENE_MIN_WIDTH}
    maxWidth={BLOCKER_SCENE_MAX_WIDTH}
    minHeight={BLOCKER_SCENE_MIN_HEIGHT + EXTRA_HEADER_H}
    maxHeight={BLOCKER_SCENE_MAX_HEIGHT + EXTRA_HEADER_H}
    duration={LIMITS_BEATS.end}
    description={t("vaultSetup.limits.sceneDescription")}
  >
    {#snippet frame(elapsed, width, height)}<WelcomeLimitsScene {elapsed} {width} {height} />{/snippet}
  </WelcomeScene>
</WelcomeSceneStep>
