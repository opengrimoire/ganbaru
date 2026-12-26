<script lang="ts" module>
  import type { MusicTabService } from "$lib/api/music";
  import { musicTabAccessView } from "$lib/distractions/extension-install";
  import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

  /** Reads whether the browser may play the music services, so a dialog that opens next has its final content and size at once. */
  export function readMusicTabAccess(): Promise<void> {
    return getDistractionsExtensionConnection().refresh();
  }

  /** Whether a screen of a music service starts with this guide, judged from the last known status so it opens at once. */
  export function startsWithMusicTabAccess(service: MusicTabService): boolean {
    return musicTabAccessView(service, getDistractionsExtensionConnection().status, false) !== "granted";
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import BrowserExtensionSteps from "$lib/components/settings/distractions/BrowserExtensionSteps.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import WelcomeMusicTabSceneFrame from "$lib/components/vault/welcome/WelcomeMusicTabSceneFrame.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createMusicTabAccessWatch } from "$lib/stores/music-tab-access.svelte";

  /**
   * What is left to do before a music service plays in the browser: installing the extension, then the switch in its popup. It
   * follows the browser on its own and calls `onGranted` once, when the extension may play the service. With `fill`, its scene
   * takes the height that its parent leaves instead of its own.
   */
  let { service, fill = false, onGranted }: { service: MusicTabService; fill?: boolean; onGranted?: () => void } = $props();

  const { t } = getLocalization();
  const access = createMusicTabAccessWatch();
  const view = $derived(access.view(service));
  let finished = false;

  onMount(() => access.start());

  $effect(() => {
    // Only an own read may finish the guide, because the last known answer can be older than the switch.
    if (!access.checked || view !== "granted" || finished) return;
    finished = true;
    onGranted?.();
  });
</script>

<div class={["flex min-w-0 flex-col gap-4 text-sm leading-relaxed text-foreground", fill && "flex-1"]} data-music-tab-access={view}>
  {#if view === "checking" || view === "granted"}
    <Loading layout="inline" showLabel label={t("settings.distractions.extension.checking")} />
  {:else if view === "install"}
    <p>{t(`music.tabAccess.${service}.install`)}</p>
    <BrowserExtensionSteps />
  {:else}
    <p role="status">{view === "reload" ? t("music.tabAccess.reload") : t(`music.tabAccess.${service}.turnOn`)}</p>
    {#if view === "turn-on"}<WelcomeMusicTabSceneFrame {service} class={fill ? "w-full flex-1" : "h-80 w-full"} />{/if}
  {/if}
</div>
