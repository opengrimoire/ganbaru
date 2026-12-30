<script lang="ts" module>
  /** One blocked website or app that a dashboard describes alone. */
  export interface DistractionsStatisticsTarget {
    /** What names the rule in its scope: the host, the package name, or the identity of the app. */
    key: string;
    /** The name that the rule shows in its list. */
    label: string;
  }
</script>

<script lang="ts">
  import ChartColumn from "@lucide/svelte/icons/chart-column";
  import { SETTINGS_SECONDARY_BUTTON_CLASS, SETTINGS_SECONDARY_ICON_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import DeferredDialog from "$lib/components/ui/DeferredDialog.svelte";
  import type { DistractionsStatisticsScope } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

  /**
   * Opens the statistics of one part of the blocker, or of one blocked website or app of that part. The button of one
   * rule shows only the icon, because it sits in a row of other controls. So does every button of the mobile shell,
   * which has no room for a second label.
   */
  let {
    scope,
    target = null,
  }: {
    scope: DistractionsStatisticsScope;
    target?: DistractionsStatisticsTarget | null;
  } = $props();

  const { t } = getLocalization();

  const iconOnly = $derived(target !== null || BUILD_PLATFORM_PROFILE.shell === "mobile");
  const label = $derived(
    target === null ? t("settings.distractions.statistics.open") : t("settings.distractions.statistics.openOne", target.label),
  );

  let open = $state(false);

  function close(): void {
    open = false;
  }
</script>

<button
  type="button"
  class={iconOnly ? SETTINGS_SECONDARY_ICON_BUTTON_CLASS : SETTINGS_SECONDARY_BUTTON_CLASS}
  aria-label={iconOnly ? label : undefined}
  aria-haspopup="dialog"
  onclick={() => (open = true)}
>
  <ChartColumn size={iconOnly ? 15 : 13} />
  {#if !iconOnly}{label}{/if}
</button>

{#if open}
  <DeferredDialog
    load={() => import("./DistractionsStatisticsDialog.svelte")}
    dialogProps={{ scope, target, onClose: close }}
    {label}
    onClose={close}
  />
{/if}
