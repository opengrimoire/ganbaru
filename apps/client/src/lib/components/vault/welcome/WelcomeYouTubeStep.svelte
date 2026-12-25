<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import { onMount } from "svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createYouTubeAccessWatch } from "$lib/stores/youtube-access.svelte";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";
  import WelcomeYouTubeSceneFrame from "./WelcomeYouTubeSceneFrame.svelte";

  /**
   * The desktop welcome screen after the browser extension: whether the extension may play YouTube, and a scene that
   * turns it on. Without the extension it says what to do once it is installed. Nothing here holds the tour back.
   */
  const { t } = getLocalization();
  const access = createYouTubeAccessWatch();

  const message = $derived(
    access.view === "granted"
      ? t("music.youtubeAccess.on")
      : access.view === "turn-on"
        ? t("music.youtubeAccess.turnOn")
        : access.view === "reload"
          ? t("music.youtubeAccess.reload")
          : t("vaultSetup.youtube.installFirst"),
  );

  async function checkAgain(): Promise<boolean> {
    return await access.refresh() === "granted";
  }

  onMount(() => access.start());
</script>

<WelcomeSceneStep headline={t("vaultSetup.youtube.headline")}>
  {#snippet details()}
    <div class="flex text-sm @min-[560px]:text-base">
      {#if access.view === "checking"}
        <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
      {:else}
        <!-- Success offers nothing to retry, and the screen keeps looking by itself. -->
        <Notice
          icon={access.view === "granted" ? CircleCheck : CircleDashed}
          role="status"
          copy={false}
          {message}
          onRetry={access.view === "granted" ? undefined : checkAgain}
          retryLabel={t("vaultSetup.extension.checkAgain")}
        />
      {/if}
    </div>
  {/snippet}

  <WelcomeYouTubeSceneFrame class="flex-1" />
</WelcomeSceneStep>
