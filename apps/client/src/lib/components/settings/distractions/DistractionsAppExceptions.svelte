<script lang="ts">
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import type { DistractionsAppPlatform, DistractionsListedApp } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import DistractionsAppsPicker from "./DistractionsAppsPicker.svelte";
  import DistractionsRuleList from "./DistractionsRuleList.svelte";

  /** The apps of one platform that stay available even when a blocked category covers them. */
  let {
    platform,
    selectorUnavailable = null,
  }: {
    platform: DistractionsAppPlatform;
    /** Why no app can be chosen yet, or `null` when one can. */
    selectorUnavailable?: string | null;
  } = $props();

  const distractions = getDistractions();
  const { t } = getLocalization();
  let choosing = $state(false);
  let pendingRemoval = $state.raw<DistractionsListedApp | null>(null);

  const apps = $derived(distractions.exceptionApps.filter((app) => app.platform === platform));
  const items = $derived(apps.map((app) => ({ id: app.identity, label: app.name, enabled: true })));

  function changeApp(app: DistractionsListedApp, listed: boolean): void {
    if (listed) distractions.addExceptionApps([app]);
    else distractions.removeExceptionApp(app.platform, app.identity);
  }

  function confirmRemoval(): void {
    if (pendingRemoval) changeApp(pendingRemoval, false);
    pendingRemoval = null;
  }
</script>

<DistractionsRuleList
  id="distractions-{platform}-exception-apps"
  heading={t("settings.distractions.browser.exceptions")}
  description={t("settings.distractions.apps.exceptionsDescription")}
  placeholder=""
  emptyText={t("settings.distractions.browser.noExceptions")}
  {items}
  onOpenSelector={() => { choosing = true; }}
  {selectorUnavailable}
  selectorLabel={t("settings.distractions.apps.chooseApps")}
  onDelete={(identity) => { pendingRemoval = apps.find((app) => app.identity === identity) ?? null; }}
/>

{#if choosing}
  <DistractionsAppsPicker
    title={t("settings.distractions.apps.chooseExceptions")}
    chosen={apps}
    {platform}
    onChange={changeApp}
    onClose={() => { choosing = false; }}
  />
{/if}

{#if pendingRemoval}
  <ConfirmDialog
    title={t("settings.distractions.apps.removeExceptionTitle", pendingRemoval.name)}
    message={t("settings.distractions.apps.removeExceptionMessage")}
    confirmLabel={t("settings.distractions.shared.removeAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmRemoval}
    onCancel={() => { pendingRemoval = null; }}
  />
{/if}
