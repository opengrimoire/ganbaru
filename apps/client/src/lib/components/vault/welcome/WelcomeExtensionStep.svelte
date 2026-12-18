<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import { onMount } from "svelte";
  import BrowserExtensionSteps from "$lib/components/settings/distractions/BrowserExtensionSteps.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import TooltipHost from "$lib/components/ui/TooltipHost.svelte";
  import { extensionSetupView } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";
  import { EXTENSION_BEATS } from "$lib/vault/welcome-extension-scene";
  import WelcomeExtensionScene, {
    EXTENSION_SCENE_MAX_HEIGHT,
    EXTENSION_SCENE_MAX_WIDTH,
    EXTENSION_SCENE_MIN_HEIGHT,
    EXTENSION_SCENE_MIN_WIDTH,
  } from "./WelcomeExtensionScene.svelte";
  import WelcomeScene from "./WelcomeScene.svelte";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";

  /**
   * The desktop welcome screen before the closing about screen: whether the browser extension is connected, the steps
   * that add it while it is not, and a scene that plays them on a browser's extensions page. Nothing here holds the
   * tour back.
   */
  const { t } = getLocalization();
  const connection = getDistractionsExtensionConnection();

  const view = $derived(extensionSetupView(connection.status, connection.error !== null));

  /** Reads the status again and reports whether the extension is connected now. */
  async function checkAgain(): Promise<boolean> {
    await connection.refresh();
    return connection.error === null && connection.status?.connected === true;
  }

  onMount(() => {
    const stop = connection.start();
    const resume = () => connection.resume();
    const resumeWhenVisible = () => {
      if (document.visibilityState === "visible") resume();
    };
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resumeWhenVisible);
    return () => {
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resumeWhenVisible);
      stop();
    };
  });
</script>

<TooltipHost />

<WelcomeSceneStep headline={t("vaultSetup.extension.headline")}>
  {#snippet details()}
    <div class="flex text-sm @min-[560px]:text-base">
      {#if view === "checking"}
        <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
      {:else if connection.error}
        <Notice
          message={t("settings.distractions.extension.unavailable")}
          copy={`${t("settings.distractions.extension.unavailable")}: ${connection.error}`}
          onRetry={checkAgain}
        />
      {:else if view === "connected"}
        <Notice
          icon={CircleCheck}
          role="status"
          copy={false}
          message={t("vaultSetup.extension.installed")}
          onRetry={checkAgain}
          retryLabel={t("vaultSetup.extension.checkAgain")}
        />
      {:else}
        <Notice
          icon={CircleDashed}
          role="status"
          copy={false}
          message={view === "returning" ? t("vaultSetup.extension.disconnected") : t("vaultSetup.extension.notDetected")}
          onRetry={checkAgain}
          retryLabel={t("vaultSetup.extension.checkAgain")}
        />
      {/if}
    </div>
  {/snippet}

  {#if view === "install" || view === "returning"}
    <div class="shrink-0 pb-4"><BrowserExtensionSteps layout="row" /></div>
  {/if}
  <WelcomeScene
    class="flex-1"
    minWidth={EXTENSION_SCENE_MIN_WIDTH}
    maxWidth={EXTENSION_SCENE_MAX_WIDTH}
    minHeight={EXTENSION_SCENE_MIN_HEIGHT}
    maxHeight={EXTENSION_SCENE_MAX_HEIGHT}
    duration={EXTENSION_BEATS.end}
    ownZoom
    description={t("vaultSetup.extension.sceneDescription")}
  >
    {#snippet frame(elapsed, width, height)}<WelcomeExtensionScene {elapsed} {width} {height} />{/snippet}
  </WelcomeScene>
</WelcomeSceneStep>
