<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import { onMount } from "svelte";
  import BrowserExtensionSteps from "$lib/components/settings/distractions/BrowserExtensionSteps.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import TooltipHost from "$lib/components/ui/TooltipHost.svelte";
  import { extensionSetupView } from "$lib/distractions/extension-install";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";
  import { WELCOME_LINK_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";

  /**
   * The desktop welcome screen after the blocking and limits scenes: whether the browser extension that blocks websites
   * is connected, and the steps that add it otherwise. An extension that connected before only needs its browser open,
   * so its steps wait behind an action. Nothing here holds the tour back.
   */
  const { t } = getLocalization();
  const connection = getDistractionsExtensionConnection();

  let stepsRequested = $state(false);
  const view = $derived(extensionSetupView(connection.status, connection.error !== null));
  const showSteps = $derived(view === "install" || (view === "returning" && stepsRequested));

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

<WelcomeSceneStep headline={t("vaultSetup.extension.headline")} body={t("vaultSetup.extension.body")}>
  <div class="flex max-w-160 flex-col gap-5">
    {#if view === "checking"}
      <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
    {:else if view === "connected"}
      <Notice
        icon={CircleCheck}
        role="status"
        copy={false}
        message={t("settings.distractions.extension.connected")}
      />
    {:else if view === "returning"}
      <div class="flex flex-col items-start gap-1">
        <Notice role="status" copy={false} message={t("vaultSetup.extension.openBrowser")} />
        {#if !stepsRequested}
          <button type="button" class={WELCOME_LINK_CLASS} onclick={() => (stepsRequested = true)}>
            {t("vaultSetup.extension.showSteps")}
          </button>
        {/if}
      </div>
    {/if}
    {#if showSteps}
      <BrowserExtensionSteps />
      {#if connection.error}
        <Notice
          message={t("settings.distractions.extension.unavailable")}
          copy={`${t("settings.distractions.extension.unavailable")}: ${connection.error}`}
          onRetry={retryStatus}
        />
      {:else}
        <Loading layout="inline" showLabel label={t("settings.distractions.extension.waiting")} />
      {/if}
    {/if}
  </div>
</WelcomeSceneStep>
