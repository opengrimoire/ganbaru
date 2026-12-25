<script lang="ts" module>
  import { youtubeAccessView } from "$lib/distractions/extension-install";
  import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

  /** Whether a YouTube screen starts with this guide, judged from the last known status so it opens at once. */
  export function startsWithYouTubeAccess(): boolean {
    return youtubeAccessView(getDistractionsExtensionConnection().status, false) !== "granted";
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import BrowserExtensionSteps from "$lib/components/settings/distractions/BrowserExtensionSteps.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import WelcomeYouTubeSceneFrame from "$lib/components/vault/welcome/WelcomeYouTubeSceneFrame.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createYouTubeAccessWatch } from "$lib/stores/youtube-access.svelte";

  /**
   * What is left to do before YouTube plays in the browser: installing the extension, then the switch in its popup. It
   * follows the browser on its own and calls `onGranted` once, when the extension may play YouTube.
   */
  let { onGranted }: { onGranted: () => void } = $props();

  const { t } = getLocalization();
  const access = createYouTubeAccessWatch();
  let finished = false;

  onMount(() => access.start());

  $effect(() => {
    // Only an own read may finish the guide, because the last known answer can be older than the switch.
    if (!access.checked || access.view !== "granted" || finished) return;
    finished = true;
    onGranted();
  });
</script>

<div class="flex min-w-0 flex-col gap-4 text-sm leading-relaxed text-foreground" data-youtube-access={access.view}>
  {#if access.view === "checking" || access.view === "granted"}
    <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
  {:else if access.view === "install"}
    <p>{t("music.youtubeAccess.install")}</p>
    <BrowserExtensionSteps />
  {:else}
    <p role="status">{t(access.view === "reload" ? "music.youtubeAccess.reload" : "music.youtubeAccess.turnOn")}</p>
    {#if access.view === "turn-on"}<WelcomeYouTubeSceneFrame class="h-80 w-full" />{/if}
  {/if}
</div>
