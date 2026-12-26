<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import { onMount } from "svelte";
  import type { MusicTabService } from "$lib/api/music";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createMusicTabAccessWatch } from "$lib/stores/music-tab-access.svelte";
  import WelcomeSceneStep from "./WelcomeSceneStep.svelte";
  import WelcomeMusicTabSceneFrame from "./WelcomeMusicTabSceneFrame.svelte";

  /**
   * The desktop welcome screen after the browser extension: which music services the extension may play, and a scene that
   * turns on the next one. Without the extension it says what to do once it is installed. Nothing here holds the tour
   * back, and a person who uses one service can leave the other off.
   */
  const SERVICES: readonly MusicTabService[] = ["youtube", "spotify"];
  const { t } = getLocalization();
  const access = createMusicTabAccessWatch();

  const granted = $derived(SERVICES.filter((service) => access.view(service) === "granted"));
  const missing = $derived(SERVICES.find((service) => access.view(service) !== "granted") ?? null);

  function missingMessage(service: MusicTabService): string {
    const view = access.view(service);
    if (view === "reload") return t("music.tabAccess.reload");
    if (view !== "turn-on") return t("vaultSetup.musicTabs.installFirst");
    return granted.length === 0 ? t("vaultSetup.musicTabs.turnOn") : t(`music.tabAccess.${service}.turnOn`);
  }

  async function checkAgain(): Promise<boolean> {
    const before = granted.length;
    await access.refresh();
    return granted.length > before;
  }

  onMount(() => access.start());
</script>

<WelcomeSceneStep headline={t("vaultSetup.musicTabs.headline")}>
  {#snippet details()}
    <div class="flex flex-col items-start gap-2 text-sm @min-[560px]:text-base">
      {#if missing && access.view(missing) === "checking"}
        <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
      {:else}
        <!-- Success offers nothing to retry, and the screen keeps looking by itself. -->
        {#each granted as service (service)}
          <Notice icon={CircleCheck} role="status" copy={false} message={t(`music.tabAccess.${service}.on`)} />
        {/each}
        {#if missing}
          <Notice
            icon={CircleDashed}
            role="status"
            copy={false}
            message={missingMessage(missing)}
            onRetry={checkAgain}
            retryLabel={t("vaultSetup.extension.checkAgain")}
          />
        {/if}
      {/if}
    </div>
  {/snippet}

  <WelcomeMusicTabSceneFrame service={missing ?? "youtube"} class="flex-1" />
</WelcomeSceneStep>
