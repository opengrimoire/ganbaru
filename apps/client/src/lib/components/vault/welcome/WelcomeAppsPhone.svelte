<script lang="ts">
  import { onMount } from "svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Plus from "@lucide/svelte/icons/plus";
  import DistractionsAppsPicker from "$lib/components/settings/distractions/DistractionsAppsPicker.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import DeferredDialog from "$lib/components/ui/DeferredDialog.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import {
    DISTRACTIONS_CATEGORY_IDS,
    distractionsAppNamesByCategory,
    distractionsCategoryLabelKey,
    phoneAppChoices,
    type DistractionsCategoryId,
    type DistractionsCustomCategory,
    type DistractionsListedApp,
  } from "$lib/distractions";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { createPhoneApps } from "$lib/stores/phone-apps.svelte";
  import { ONBOARDING_SECONDARY_BUTTON_CLASS } from "$lib/vault/welcome-layout";

  /**
   * The apps to block as a phone shows them: one row per category with a switch and the installed apps it covers, and
   * one row for each list of single apps, which opens the app picker.
   */
  let {
    blocked,
    onBlockedChange,
    exceptions,
    onExceptionChange,
  }: {
    blocked: readonly DistractionsListedApp[];
    onBlockedChange: (app: DistractionsListedApp, listed: boolean) => void;
    exceptions: readonly DistractionsListedApp[];
    onExceptionChange: (app: DistractionsListedApp, listed: boolean) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const distractions = getDistractions();
  const phoneApps = createPhoneApps();

  let root = $state<HTMLElement | null>(null);
  let choosing = $state<"blocked" | "exceptions" | null>(null);
  /** The category the dialog edits, with `null` for a new one, or `null` while it is closed. */
  let dialogTarget = $state.raw<{ category: DistractionsCustomCategory | null } | null>(null);
  let pendingDelete = $state.raw<DistractionsCustomCategory | null>(null);

  const installedNames = $derived(distractionsAppNamesByCategory(phoneAppChoices(phoneApps.apps)));
  const phoneBlocked = $derived(blocked.filter((app) => app.platform === "mobile"));
  const phoneExceptions = $derived(exceptions.filter((app) => app.platform === "mobile"));

  onMount(() => void phoneApps.load());

  function categoryEnabled(id: DistractionsCategoryId): boolean {
    return distractions.blockedAppCategories.find((rule) => rule.id === id)?.enabled ?? false;
  }

  function nameList(names: readonly string[]): string {
    return names.length > 0 ? formatList(localization.locale, [...names]) : "";
  }

  function phoneAppNames(apps: readonly DistractionsListedApp[]): string {
    return nameList(apps.filter((app) => app.platform === "mobile").map((app) => app.name));
  }

  function confirmDelete(): void {
    if (pendingDelete) distractions.removeCustomCategory(pendingDelete.id);
    pendingDelete = null;
    dialogTarget = null;
  }

  const LIST_CLASS = "flex min-w-0 flex-col divide-y divide-border overflow-hidden rounded-xl border border-border";
  const ROW_CLASS = "flex min-h-14 min-w-0 items-center gap-3 px-4 py-2";
</script>

{#snippet rowText(name: string, detail: string)}
  <span class="flex min-w-0 flex-1 flex-col text-left">
    <span class="truncate text-base text-foreground">{name}</span>
    {#if detail}<span class="truncate text-sm text-muted-foreground">{detail}</span>{/if}
  </span>
{/snippet}

<section bind:this={root} class={LIST_CLASS} aria-label={t("settings.distractions.browser.blockedCategories")}>
  {#each DISTRACTIONS_CATEGORY_IDS as id (id)}
    {@const name = t(distractionsCategoryLabelKey(id))}
    <!-- The label makes the whole row flip its switch. -->
    <label class={[ROW_CLASS, "active:bg-accent"]}>
      {@render rowText(name, nameList(installedNames.get(id) ?? []))}
      <Switch
        checked={categoryEnabled(id)}
        ariaLabel={name}
        onChange={(enabled) => distractions.setBlockedAppCategoryEnabled(id, enabled)}
      />
    </label>
  {/each}
  {#each distractions.customCategories as category (category.id)}
    <div class="flex min-w-0 items-center pr-4">
      <button
        type="button"
        class={[ROW_CLASS, "flex-1 active:bg-accent"]}
        aria-haspopup="dialog"
        aria-label={t("settings.distractions.shared.edit", category.name)}
        onclick={() => { dialogTarget = { category }; }}
      >
        {@render rowText(category.name, phoneAppNames(category.apps))}
      </button>
      <Switch
        checked={category.enabled}
        ariaLabel={category.name}
        onChange={(enabled) => distractions.setCustomCategoryEnabled(category.id, enabled)}
      />
    </div>
  {/each}
</section>

<button
  type="button"
  class={[ONBOARDING_SECONDARY_BUTTON_CLASS, "w-full"]}
  aria-haspopup="dialog"
  onclick={() => { dialogTarget = { category: null }; }}
>
  <Plus size={16} strokeWidth={2} />
  {t("settings.distractions.browser.newCategory")}
</button>

<section class={LIST_CLASS}>
  <button
    type="button"
    class={[ROW_CLASS, "active:bg-accent"]}
    aria-haspopup="dialog"
    onclick={() => { choosing = "blocked"; }}
  >
    {@render rowText(t("vaultSetup.apps.blockedApps"), phoneAppNames(blocked) || t("vaultSetup.apps.blockedAppsDescription"))}
    <ChevronRight size={18} strokeWidth={2} class="shrink-0 text-muted-foreground" />
  </button>
  <button
    type="button"
    class={[ROW_CLASS, "active:bg-accent"]}
    aria-haspopup="dialog"
    onclick={() => { choosing = "exceptions"; }}
  >
    {@render rowText(
      t("settings.distractions.browser.exceptions"),
      phoneAppNames(exceptions) || t("vaultSetup.apps.exceptionsDescription"),
    )}
    <ChevronRight size={18} strokeWidth={2} class="shrink-0 text-muted-foreground" />
  </button>
</section>

{#if choosing}
  {@const blocking = choosing === "blocked"}
  <DistractionsAppsPicker
    title={t(blocking ? "settings.distractions.mobile.chooseAppToBlock" : "settings.distractions.apps.chooseExceptions")}
    chosen={blocking ? phoneBlocked : phoneExceptions}
    platform="mobile"
    root={root?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    onChange={blocking ? onBlockedChange : onExceptionChange}
    onClose={() => { choosing = null; }}
  />
{/if}

{#if dialogTarget}
  {@const closeDialog = () => { dialogTarget = null; }}
  <DeferredDialog
    load={() => import("$lib/components/settings/distractions/DistractionsCategoryDialog.svelte")}
    dialogProps={{
      category: dialogTarget.category,
      onDelete: (category: DistractionsCustomCategory) => { pendingDelete = category; },
      onClose: closeDialog,
    }}
    label={t("settings.distractions.browser.newCategory")}
    onClose={closeDialog}
  />
{/if}

{#if pendingDelete}
  <ConfirmDialog
    title={t("settings.distractions.browser.deleteCategoryTitle", pendingDelete.name)}
    message={t("settings.distractions.shared.cannotBeUndone")}
    confirmLabel={t("settings.distractions.shared.deleteAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmDelete}
    onCancel={() => { pendingDelete = null; }}
  />
{/if}
