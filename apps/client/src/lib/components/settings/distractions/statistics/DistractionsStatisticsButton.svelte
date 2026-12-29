<script lang="ts">
  import ChartColumn from "@lucide/svelte/icons/chart-column";
  import { SETTINGS_SECONDARY_BUTTON_CLASS, SETTINGS_SECONDARY_ICON_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import DeferredDialog from "$lib/components/ui/DeferredDialog.svelte";
  import type { DistractionsStatisticsScope } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

  /**
   * Opens the statistics of one part of the blocker. The mobile shell shows only the icon, because the rows it sits in
   * have no room for a second label.
   */
  let { scope }: { scope: DistractionsStatisticsScope } = $props();

  const iconOnly = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const { t } = getLocalization();

  let open = $state(false);

  function close(): void {
    open = false;
  }
</script>

<button
  type="button"
  class={iconOnly ? SETTINGS_SECONDARY_ICON_BUTTON_CLASS : SETTINGS_SECONDARY_BUTTON_CLASS}
  aria-label={iconOnly ? t("settings.distractions.statistics.open") : undefined}
  aria-haspopup="dialog"
  onclick={() => (open = true)}
>
  <ChartColumn size={iconOnly ? 15 : 13} />
  {#if !iconOnly}{t("settings.distractions.statistics.open")}{/if}
</button>

{#if open}
  <DeferredDialog
    load={() => import("./DistractionsStatisticsDialog.svelte")}
    dialogProps={{ scope, onClose: close }}
    label={t("settings.distractions.statistics.open")}
    onClose={close}
  />
{/if}
