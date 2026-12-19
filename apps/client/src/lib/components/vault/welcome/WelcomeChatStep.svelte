<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { CHAT_BEATS, CHAT_END_HOLD_MS, CHAT_STILL } from "$lib/vault/welcome-chat-scene";
  import WelcomeChatScene, {
    CHAT_SCENE_MAX_HEIGHT,
    CHAT_SCENE_MAX_WIDTH,
    CHAT_SCENE_MIN_HEIGHT,
    CHAT_SCENE_MIN_WIDTH,
  } from "./WelcomeChatScene.svelte";
  import WelcomeScene from "./WelcomeScene.svelte";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";

  /** The welcome screen on Chat: the sidebar, a channel message that mentions Opus and its answer, and a tab group, on a loop. */
  const { t } = getLocalization();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
</script>

<WelcomeSceneStep headline={t("vaultSetup.chat.headline")}>
  <WelcomeScene
    class="flex-1"
    minWidth={CHAT_SCENE_MIN_WIDTH}
    maxWidth={CHAT_SCENE_MAX_WIDTH}
    minHeight={CHAT_SCENE_MIN_HEIGHT}
    maxHeight={CHAT_SCENE_MAX_HEIGHT}
    duration={CHAT_BEATS.end}
    hold={CHAT_END_HOLD_MS}
    still={CHAT_STILL}
    description={t(mobileShell ? "vaultSetup.chat.sceneDescriptionTouch" : "vaultSetup.chat.sceneDescription")}
  >
    {#snippet frame(elapsed, width, height)}<WelcomeChatScene {elapsed} {width} {height} />{/snippet}
  </WelcomeScene>
</WelcomeSceneStep>
