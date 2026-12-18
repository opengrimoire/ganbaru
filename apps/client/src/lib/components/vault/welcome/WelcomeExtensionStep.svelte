<script lang="ts">
  import { onMount, type ComponentProps } from "svelte";
  import BrowserExtensionSteps from "$lib/components/settings/distractions/BrowserExtensionSteps.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import TooltipHost from "$lib/components/ui/TooltipHost.svelte";
  import { extensionSetupView } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";
  import { cn } from "$lib/utils";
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
   * The desktop welcome screen before the closing about screen: the steps that add the browser extension beside a scene
   * that plays them on a browser's extensions page. Once the extension connects, the title says so and the scene rests
   * on Ganbaru in the list. Nothing here holds the tour back.
   */
  const { t } = getLocalization();
  const connection = getDistractionsExtensionConnection();

  const view = $derived(extensionSetupView(connection.status, connection.error !== null));
  const connected = $derived(view === "connected");

  let phase = $state<ComponentProps<typeof BrowserExtensionSteps>["phase"]>("preparing");
  /** Whether the steps sit beside the scene; a failed setup has no steps, so its notice goes under the title instead. */
  const beside = $derived(!connected && phase !== "failed");

  async function retryStatus(): Promise<boolean> {
    await connection.refresh();
    return connection.error === null;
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

<p class="sr-only" role="status">{connected ? t("settings.distractions.extension.connected") : ""}</p>

<WelcomeSceneStep headline={connected ? t("vaultSetup.extension.connectedHeadline") : t("vaultSetup.extension.headline")}>
  <div class={cn("flex min-h-0 flex-1 flex-col gap-6", beside && "@min-[760px]:flex-row @min-[760px]:gap-10")}>
    {#if !connected}
      <!-- Auto margins center the steps beside the scene, and give way when the steps are taller than the room. -->
      <div class={cn("flex shrink-0 flex-col gap-5", beside && "@min-[760px]:my-auto @min-[760px]:w-2/5")}>
        {#if view === "checking"}
          <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
        {:else}
          <BrowserExtensionSteps size="large" bind:phase />
          {#if phase === "ready"}
            {#if connection.error}
              <Notice
                message={t("settings.distractions.extension.unavailable")}
                copy={`${t("settings.distractions.extension.unavailable")}: ${connection.error}`}
                onRetry={retryStatus}
              />
            {:else if view === "returning"}
              <p class="text-sm text-muted-foreground">{t("vaultSetup.extension.openBrowser")}</p>
            {:else}
              <Loading layout="inline" showLabel label={t("settings.distractions.extension.waiting")} />
            {/if}
          {/if}
        {/if}
      </div>
    {/if}
    <WelcomeScene
      class="min-w-0 flex-1"
      minWidth={EXTENSION_SCENE_MIN_WIDTH}
      maxWidth={EXTENSION_SCENE_MAX_WIDTH}
      minHeight={EXTENSION_SCENE_MIN_HEIGHT}
      maxHeight={EXTENSION_SCENE_MAX_HEIGHT}
      duration={EXTENSION_BEATS.end}
      loop={!connected}
      ownZoom
      description={t("vaultSetup.extension.sceneDescription")}
    >
      {#snippet frame(elapsed, width, height)}
        <WelcomeExtensionScene elapsed={connected ? EXTENSION_BEATS.end : elapsed} {width} {height} />
      {/snippet}
    </WelcomeScene>
  </div>
</WelcomeSceneStep>
