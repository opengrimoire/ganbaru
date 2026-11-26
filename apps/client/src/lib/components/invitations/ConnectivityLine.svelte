<script lang="ts">
  import { onMount } from "svelte";
  import Wifi from "@lucide/svelte/icons/wifi";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { hasAlwaysOnDevice } from "./connectivity";

  /**
   * Tells the person that shared changes reach others only while one of their own devices is on, and links to the
   * Settings section that sets up an always-on one. It stays hidden while the sync state is loading and when an
   * always-on device exists. `onBeforeOpen` lets a floating surface close itself before Settings opens over it.
   */
  let { onBeforeOpen }: { onBeforeOpen?: () => void } = $props();

  const { t } = getLocalization();
  const sync = getSync();
  const syncAuthority = getSyncAuthorityState();
  const launcher = getSettingsLauncher();

  const alwaysOn = $derived(hasAlwaysOnDevice(sync.loaded ? sync.status : null, syncAuthority.authority));

  onMount(() => {
    const stopStatus = sync.subscribe();
    const stopAuthority = syncAuthority.subscribe();
    return () => {
      stopStatus();
      stopAuthority();
    };
  });

  function openSettings(): void {
    onBeforeOpen?.();
    launcher.open("data");
  }
</script>

{#if alwaysOn === false}
  <div class="flex items-start gap-2 text-panel-detail text-muted-foreground">
    <Wifi size={14} class="mt-0.5 shrink-0" aria-hidden="true" />
    <p class="min-w-0 flex-1">
      <span>{t("collaboration.connectivity.line")}</span>
      <button type="button" class="font-medium text-foreground underline-offset-2 hover:underline" onclick={openSettings}>{t("collaboration.connectivity.action")}</button>
    </p>
  </div>
{/if}
