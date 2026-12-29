<script lang="ts">
  import { cn } from "$lib/utils";
  import type { DistractionsMode } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import DistractionsBrowserConnectionStatus from "$lib/components/settings/distractions/DistractionsBrowserConnectionStatus.svelte";
  import DistractionsBlockedCategories from "./DistractionsBlockedCategories.svelte";
  import DistractionsConfigurationSection from "./DistractionsConfigurationSection.svelte";
  import DistractionsWebsiteList from "./DistractionsWebsiteList.svelte";

  const distractions = getDistractions();
  const { t } = getLocalization();
  let {
    showConnectionStatus = true,
    showStatistics = true,
  }: {
    showConnectionStatus?: boolean;
    /** Whether the tab offers its statistics itself. A read-only copy cannot, because its controls are disabled. */
    showStatistics?: boolean;
  } = $props();

  type BrowserConfigurationToggle = "enabled" | "focus" | "shortBreaks" | "longBreaks" | "pause";

  interface PendingBrowserConfigurationAction {
    toggle: BrowserConfigurationToggle;
  }

  interface PendingModeAction {
    mode: DistractionsMode;
  }

  type PendingAction =
    | { target: "browserConfiguration"; action: PendingBrowserConfigurationAction }
    | { target: "mode"; action: PendingModeAction };

  let pendingAction = $state<PendingAction | null>(null);

  function setBrowserConfigurationToggle(
    toggle: BrowserConfigurationToggle,
    checked: boolean,
  ): void {
    if (toggle === "enabled") {
      distractions.setEnabled(checked);
    } else if (toggle === "focus") {
      distractions.setBlockDuringFocus(checked);
    } else if (toggle === "shortBreaks") {
      distractions.setBlockDuringShortBreaks(checked);
    } else if (toggle === "longBreaks") {
      distractions.setBlockDuringLongBreaks(checked);
    } else {
      distractions.setPauseDuringFocusPause(checked);
    }
  }

  function requestBrowserConfigurationToggleChange(
    toggle: BrowserConfigurationToggle,
    checked: boolean,
  ): void {
    if (checked) {
      setBrowserConfigurationToggle(toggle, true);
      return;
    }
    pendingAction = { target: "browserConfiguration", action: { toggle } };
  }

  function requestModeChange(mode: DistractionsMode): void {
    if (mode === distractions.mode) return;
    if (mode === "whitelist") {
      pendingAction = { target: "mode", action: { mode } };
      return;
    }
    distractions.setMode(mode);
  }

  function confirmPendingAction(): void {
    if (!pendingAction) return;
    if (pendingAction.target === "browserConfiguration") {
      setBrowserConfigurationToggle(pendingAction.action.toggle, false);
    } else {
      distractions.setMode(pendingAction.action.mode);
    }
    pendingAction = null;
  }

  function cancelPendingAction(): void {
    pendingAction = null;
  }

  function pendingActionTitle(action: PendingAction): string {
    if (action.target === "browserConfiguration") {
      if (action.action.toggle === "enabled") return t("settings.distractions.browser.turnOffBrowserTitle");
      if (action.action.toggle === "focus") return t("settings.distractions.browser.allowWebsitesFocusTitle");
      if (action.action.toggle === "shortBreaks") return t("settings.distractions.browser.allowWebsitesShortBreaksTitle");
      if (action.action.toggle === "longBreaks") return t("settings.distractions.browser.allowWebsitesLongBreaksTitle");
      return t("settings.distractions.browser.keepBrowserBlockingPausedTitle");
    }
    return t("settings.distractions.browser.switchWhitelistTitle");
  }

  function pendingActionMessage(action: PendingAction): string {
    if (action.target === "browserConfiguration") {
      if (action.action.toggle === "enabled") {
        return t("settings.distractions.browser.browserOffMessage");
      }
      if (action.action.toggle === "focus") {
        return t("settings.distractions.browser.focusOffMessage");
      }
      if (action.action.toggle === "shortBreaks") {
        return t("settings.distractions.browser.shortBreaksOffMessage");
      }
      if (action.action.toggle === "longBreaks") {
        return t("settings.distractions.browser.longBreaksOffMessage");
      }
      return t("settings.distractions.browser.pauseActiveMessage");
    }
    return t("settings.distractions.browser.whitelistWarning");
  }

  function pendingActionConfirmLabel(action: PendingAction): string {
    if (action.target === "browserConfiguration") {
      return action.action.toggle === "enabled"
        ? t("settings.distractions.shared.turnOffAction")
        : t("settings.distractions.shared.allowAction");
    }
    return t("settings.distractions.shared.switchAction");
  }
</script>

<div class="flex flex-col gap-6">
  {#if showConnectionStatus}<DistractionsBrowserConnectionStatus />{/if}

  <DistractionsConfigurationSection
    statisticsScope={showStatistics ? "websites" : undefined}
    title={t("settings.distractions.browser.browserConfiguration")}
    enabled={distractions.enabled}
    blockDuringFocus={distractions.blockDuringFocus}
    blockDuringShortBreaks={distractions.blockDuringShortBreaks}
    blockDuringLongBreaks={distractions.blockDuringLongBreaks}
    pauseDuringFocusPause={distractions.pauseDuringFocusPause}
    mode={distractions.mode}
    enabledLabel={t("settings.distractions.browser.enableBrowserBlocking")}
    enabledDescription={t("settings.distractions.browser.enableBrowserBlockingDescription")}
    focusDescription={t("settings.distractions.browser.focusDescription")}
    shortBreakDescription={t("settings.distractions.browser.shortBreakDescription")}
    longBreakDescription={t("settings.distractions.browser.longBreakDescription")}
    modeHeading={t("settings.distractions.shared.websiteMode")}
    modeDescription={t("settings.distractions.browser.modeDescription")}
    blacklistDescription={t("settings.distractions.shared.blacklistDescription")}
    whitelistDescription={t("settings.distractions.shared.whitelistDescription")}
    onScheduleChange={requestBrowserConfigurationToggleChange}
    onModeChange={requestModeChange}
  />

  <fieldset
    disabled={!distractions.enabled}
    aria-disabled={!distractions.enabled}
    class={cn(
      "m-0 flex min-w-0 flex-col gap-6 border-0 p-0 transition-opacity",
      !distractions.enabled && "opacity-50",
    )}
  >
    <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>

    <section class="flex flex-col gap-4">
      {#if distractions.mode === "blacklist"}
        <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.distractions.browser.blacklistMode")}</h2>
        <DistractionsBlockedCategories kind="websites" {showStatistics} />
        <DistractionsWebsiteList list="blocked" />
        <DistractionsWebsiteList list="exception" />
      {:else}
        <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.distractions.browser.whitelistMode")}</h2>
        <DistractionsWebsiteList list="allowed" />
      {/if}
    </section>
  </fieldset>
</div>

{#if pendingAction}
  <ConfirmDialog
    title={pendingActionTitle(pendingAction)}
    message={pendingActionMessage(pendingAction)}
    confirmLabel={pendingActionConfirmLabel(pendingAction)}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmPendingAction}
    onCancel={cancelPendingAction}
  />
{/if}
