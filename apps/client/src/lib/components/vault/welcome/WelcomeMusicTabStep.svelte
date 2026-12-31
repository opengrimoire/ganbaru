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
   * The desktop welcome screen after the browser extension: one row that says which music services the extension may
   * play, and a scene that turns on the next one. Without the extension it says what to do once it is installed. Nothing
   * here holds the tour back, and a person who uses one service can leave the other off.
   */
  const SERVICES: readonly MusicTabService[] = ["youtube", "spotify"];
  const { t } = getLocalization();
  const access = createMusicTabAccessWatch();

  const granted = $derived(SERVICES.filter((service) => access.view(service) === "granted"));
  const missing = $derived(SERVICES.find((service) => access.view(service) !== "granted") ?? null);
  const message = $derived.by(() => {
    if (!missing) return t("vaultSetup.musicTabs.on");
    const view = access.view(missing);
    if (view === "reload") return t("music.tabAccess.reload");
    const [on] = granted;
    if (on) return t(`vaultSetup.musicTabs.onlyOn.${on}`);
    return view === "turn-on" ? t("vaultSetup.musicTabs.turnOn") : t("vaultSetup.musicTabs.installFirst");
  });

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
        <!-- With both services on there is nothing to retry, and the screen keeps looking by itself. -->
        <Notice
          icon={granted.length > 0 ? CircleCheck : CircleDashed}
          role="status"
          copy={false}
          {message}
          onRetry={missing ? checkAgain : undefined}
          retryLabel={t("vaultSetup.extension.checkAgain")}
        />
      {/if}
    </div>
  {/snippet}

  <WelcomeMusicTabSceneFrame service={missing ?? "youtube"} class="flex-1" />
</WelcomeSceneStep>
