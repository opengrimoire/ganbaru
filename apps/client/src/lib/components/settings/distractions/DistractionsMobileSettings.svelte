<script lang="ts">
  import { onMount } from "svelte";
  import { cn } from "$lib/utils";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { createPhoneApps } from "$lib/stores/phone-apps.svelte";
  import DistractionsMobileAccess from "$lib/components/settings/distractions/DistractionsMobileAccess.svelte";
  import DistractionsAppExceptions from "./DistractionsAppExceptions.svelte";
  import DistractionsBlockedCategories from "./DistractionsBlockedCategories.svelte";
  import DistractionsConfigurationSection from "./DistractionsConfigurationSection.svelte";
  import DistractionsMobileAppSelector, {
    type DistractionsMobileAppSelection,
  } from "./DistractionsMobileAppSelector.svelte";
  import DistractionsRuleList from "./DistractionsRuleList.svelte";

  type ConfigurationToggle = "enabled" | "focus" | "shortBreaks" | "longBreaks" | "pause";
  type PendingAction =
    | { target: "configuration"; toggle: ConfigurationToggle }
    | { target: "app"; type: "disable" | "delete"; packageName: string; name: string };

  const distractions = getDistractions();
  const { t } = getLocalization();
  const phoneApps = createPhoneApps();
  let pickerOpen = $state(false);
  let pendingAction = $state<PendingAction | null>(null);

  const appItems = $derived(distractions.blockedMobileApps.map((rule) => ({
    id: rule.packageName,
    label: rule.name,
    enabled: rule.enabled,
  })));

  function setConfiguration(toggle: ConfigurationToggle, checked: boolean): void {
    if (toggle === "enabled") distractions.setMobileEnabled(checked);
    else if (toggle === "focus") distractions.setMobileBlockDuringFocus(checked);
    else if (toggle === "shortBreaks") distractions.setMobileBlockDuringShortBreaks(checked);
    else if (toggle === "longBreaks") distractions.setMobileBlockDuringLongBreaks(checked);
    else distractions.setMobilePauseDuringFocusPause(checked);
  }

  function requestConfigurationChange(toggle: ConfigurationToggle, checked: boolean): void {
    if (checked) setConfiguration(toggle, true);
    else pendingAction = { target: "configuration", toggle };
  }

  function requestAppChange(packageName: string, enabled: boolean): void {
    const app = distractions.blockedMobileApps.find((rule) => rule.packageName === packageName);
    if (!app) return;
    if (enabled) distractions.setBlockedMobileAppEnabled(packageName, true);
    else pendingAction = { target: "app", type: "disable", packageName, name: app.name };
  }

  function requestAppDelete(packageName: string): void {
    const app = distractions.blockedMobileApps.find((rule) => rule.packageName === packageName);
    if (!app) return;
    pendingAction = { target: "app", type: "delete", packageName, name: app.name };
  }

  function confirmPendingAction(): void {
    if (!pendingAction) return;
    if (pendingAction.target === "configuration") {
      setConfiguration(pendingAction.toggle, false);
    } else if (pendingAction.type === "disable") {
      distractions.setBlockedMobileAppEnabled(pendingAction.packageName, false);
    } else {
      distractions.removeBlockedMobileApp(pendingAction.packageName);
    }
    pendingAction = null;
  }

  function pendingTitle(action: PendingAction): string {
    if (action.target === "app") {
      return action.type === "disable"
        ? t("settings.distractions.mobile.allowAppTitle", action.name)
        : t("settings.distractions.mobile.removeAppTitle", action.name);
    }
    if (action.toggle === "enabled") return t("settings.distractions.mobile.turnOffTitle");
    if (action.toggle === "focus") return t("settings.distractions.mobile.allowAppsFocusTitle");
    if (action.toggle === "shortBreaks") return t("settings.distractions.mobile.allowAppsShortBreaksTitle");
    if (action.toggle === "longBreaks") return t("settings.distractions.mobile.allowAppsLongBreaksTitle");
    return t("settings.distractions.mobile.keepBlockingPausedTitle");
  }

  function pendingMessage(action: PendingAction): string {
    if (action.target === "app") {
      return action.type === "disable"
        ? t("settings.distractions.mobile.appDisableMessage")
        : t("settings.distractions.mobile.removeMessage");
    }
    if (action.toggle === "enabled") return t("settings.distractions.mobile.appOffMessage");
    if (action.toggle === "focus") return t("settings.distractions.mobile.focusOffMessage");
    if (action.toggle === "shortBreaks") return t("settings.distractions.mobile.shortBreaksOffMessage");
    if (action.toggle === "longBreaks") return t("settings.distractions.mobile.longBreaksOffMessage");
    return t("settings.distractions.mobile.pauseActiveMessage");
  }

  onMount(() => phoneApps.follow());
</script>

<div class="flex flex-col gap-6">
  <DistractionsMobileAccess />

  <DistractionsConfigurationSection
    statisticsScope="mobile-apps"
    title={t("settings.distractions.mobile.mobileConfiguration")}
    enabled={distractions.mobileEnabled}
    blockDuringFocus={distractions.mobileBlockDuringFocus}
    blockDuringShortBreaks={distractions.mobileBlockDuringShortBreaks}
    blockDuringLongBreaks={distractions.mobileBlockDuringLongBreaks}
    pauseDuringFocusPause={distractions.mobilePauseDuringFocusPause}
    showMode={false}
    enabledLabel={t("settings.distractions.mobile.enableMobileBlocking")}
    enabledDescription={t("settings.distractions.mobile.enableMobileBlockingDescription")}
    focusDescription={t("settings.distractions.mobile.focusDescription")}
    shortBreakDescription={t("settings.distractions.mobile.shortBreakDescription")}
    longBreakDescription={t("settings.distractions.mobile.longBreakDescription")}
    onScheduleChange={requestConfigurationChange}
  />

  <fieldset disabled={!distractions.mobileEnabled} class={cn("m-0 flex min-w-0 flex-col gap-6 border-0 p-0 transition-opacity", !distractions.mobileEnabled && "opacity-50")}>
    <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
    <section class="flex flex-col gap-4">
      <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.distractions.mobile.blocklist")}</h2>
      <DistractionsBlockedCategories kind="apps" />
      <DistractionsRuleList
        id="distractions-mobile-blocked-apps"
        heading={t("settings.distractions.mobile.blockedApps")}
        description={t("settings.distractions.mobile.blockedAppsDescription")}
        placeholder=""
        emptyText={t("settings.distractions.mobile.noBlockedApps")}
        items={appItems}
        onOpenSelector={() => { pickerOpen = true; }}
        selectorUnavailable={phoneApps.unavailable ? t("settings.distractions.mobile.noPhoneApps") : null}
        selectorLabel={t("settings.distractions.mobile.addApp")}
        onEnabledChange={requestAppChange}
        onDelete={requestAppDelete}
        statisticsScope="mobile-apps"
      />
      <DistractionsAppExceptions
        platform="mobile"
        selectorUnavailable={phoneApps.unavailable ? t("settings.distractions.mobile.noPhoneApps") : null}
      />
    </section>
  </fieldset>
</div>

{#if pickerOpen}
  <DistractionsMobileAppSelector
    title={t("settings.distractions.mobile.chooseAppToBlock")}
    existingPackages={distractions.blockedMobileApps.map((rule) => rule.packageName)}
    onAdd={(app: DistractionsMobileAppSelection) => distractions.addBlockedMobileApp(app.name, app.packageName)}
    onRemove={(packageName) => distractions.removeBlockedMobileApp(packageName)}
    onCancel={() => { pickerOpen = false; }}
  />
{/if}

{#if pendingAction}
  <ConfirmDialog
    title={pendingTitle(pendingAction)}
    message={pendingMessage(pendingAction)}
    confirmLabel={pendingAction.target === "app" && pendingAction.type === "delete" ? t("settings.distractions.shared.removeAction") : t("settings.distractions.shared.allowAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmPendingAction}
    onCancel={() => { pendingAction = null; }}
  />
{/if}
