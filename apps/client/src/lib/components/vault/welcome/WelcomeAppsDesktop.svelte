<script lang="ts">
  import DistractionsAppExceptions from "$lib/components/settings/distractions/DistractionsAppExceptions.svelte";
  import DistractionsAppsPicker from "$lib/components/settings/distractions/DistractionsAppsPicker.svelte";
  import DistractionsBlockedCategories from "$lib/components/settings/distractions/DistractionsBlockedCategories.svelte";
  import DistractionsRuleList from "$lib/components/settings/distractions/DistractionsRuleList.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import {
    DISTRACTIONS_APP_PLATFORM_LABEL_KEYS,
    distractionsListedAppKey,
    type DistractionsListedApp,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** The apps to block as a computer shows them: the categories as chips over two lists with phone and computer apps. */
  let {
    blocked,
    onBlockedChange,
  }: {
    blocked: readonly DistractionsListedApp[];
    onBlockedChange: (app: DistractionsListedApp, listed: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  let choosing = $state(false);
  let pendingRemoval = $state.raw<DistractionsListedApp | null>(null);

  const items = $derived(blocked.map((app) => ({
    id: distractionsListedAppKey(app),
    label: app.name,
    enabled: true,
    detail: t(DISTRACTIONS_APP_PLATFORM_LABEL_KEYS[app.platform]),
  })));

  function confirmRemoval(): void {
    if (pendingRemoval) onBlockedChange(pendingRemoval, false);
    pendingRemoval = null;
  }
</script>

<DistractionsBlockedCategories kind="apps" />
<div class="grid min-w-0 gap-6 @min-[760px]:grid-cols-2 @min-[760px]:gap-12">
  <DistractionsRuleList
    id="welcome-blocked-apps"
    heading={t("vaultSetup.apps.blockedApps")}
    description={t("vaultSetup.apps.blockedAppsDescription")}
    placeholder=""
    emptyText={t("settings.distractions.mobile.noBlockedApps")}
    {items}
    onOpenSelector={() => { choosing = true; }}
    selectorLabel={t("settings.distractions.apps.chooseApps")}
    onDelete={(key) => { pendingRemoval = blocked.find((app) => distractionsListedAppKey(app) === key) ?? null; }}
  />
  <DistractionsAppExceptions />
</div>

{#if choosing}
  <DistractionsAppsPicker
    title={t("settings.distractions.mobile.chooseAppToBlock")}
    chosen={blocked}
    onChange={onBlockedChange}
    onClose={() => { choosing = false; }}
  />
{/if}

{#if pendingRemoval}
  <ConfirmDialog
    title={t("settings.distractions.mobile.removeAppTitle", pendingRemoval.name)}
    message={t(pendingRemoval.platform === "mobile"
      ? "settings.distractions.mobile.removeMessage"
      : "settings.distractions.desktop.removeMessage")}
    confirmLabel={t("settings.distractions.shared.removeAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmRemoval}
    onCancel={() => { pendingRemoval = null; }}
  />
{/if}
