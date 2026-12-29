<script lang="ts">
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import { cn } from "$lib/utils";
  import {
    DISTRACTIONS_CATEGORY_DEFINITIONS,
    distractionsCategoryLabelKey,
    type DistractionsCategoryId,
    type DistractionsCustomCategory,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import DeferredDialog from "$lib/components/ui/DeferredDialog.svelte";
  import DistractionsStatisticsButton from "./statistics/DistractionsStatisticsButton.svelte";

  /**
   * The preset and custom categories that blocking covers, with a dialog that adds or edits a custom one. The presets
   * have one switch for websites and another for apps, and a custom category has one for all it holds.
   */
  let {
    kind,
    showStatistics = false,
  }: {
    kind: "websites" | "apps";
    /** Whether the heading offers the statistics of every category. Onboarding has no history to show. */
    showStatistics?: boolean;
  } = $props();

  const distractions = getDistractions();
  const { t } = getLocalization();

  interface PendingCategoryAction {
    type: "disable";
    categoryId: DistractionsCategoryId;
  }

  interface PendingCustomCategoryAction {
    type: "disable" | "delete";
    customCategoryId: string;
  }

  type PendingAction =
    | { target: "category"; action: PendingCategoryAction }
    | { target: "customCategory"; action: PendingCustomCategoryAction };

  let pendingAction = $state<PendingAction | null>(null);
  /** The category the dialog edits, with `null` for a new one, or `null` while it is closed. */
  let dialogTarget = $state<{ category: DistractionsCustomCategory | null } | null>(null);

  const presetRules = $derived(kind === "apps" ? distractions.blockedAppCategories : distractions.blockedCategories);

  function categoryEnabled(categoryId: DistractionsCategoryId): boolean {
    return presetRules.find((rule) => rule.id === categoryId)?.enabled ?? false;
  }

  function setCategoryEnabled(categoryId: DistractionsCategoryId, enabled: boolean): void {
    if (kind === "apps") distractions.setBlockedAppCategoryEnabled(categoryId, enabled);
    else distractions.setBlockedCategoryEnabled(categoryId, enabled);
  }

  function requestCategoryEnabledChange(categoryId: DistractionsCategoryId, enabled: boolean): void {
    if (enabled) {
      setCategoryEnabled(categoryId, true);
      return;
    }
    pendingAction = {
      target: "category",
      action: {
        type: "disable",
        categoryId,
      },
    };
  }

  function requestCustomCategoryEnabledChange(customCategory: DistractionsCustomCategory, enabled: boolean): void {
    if (enabled) {
      distractions.setCustomCategoryEnabled(customCategory.id, true);
      return;
    }
    pendingAction = {
      target: "customCategory",
      action: {
        type: "disable",
        customCategoryId: customCategory.id,
      },
    };
  }

  function requestCustomCategoryDelete(customCategory: DistractionsCustomCategory): void {
    pendingAction = {
      target: "customCategory",
      action: {
        type: "delete",
        customCategoryId: customCategory.id,
      },
    };
  }

  function findCustomCategory(customCategoryId: string): DistractionsCustomCategory | null {
    return distractions.customCategories.find((customCategory) => customCategory.id === customCategoryId) ?? null;
  }

  function categoryLabel(categoryId: DistractionsCategoryId): string {
    return t(distractionsCategoryLabelKey(categoryId));
  }

  function confirmPendingAction(): void {
    if (!pendingAction) return;
    if (pendingAction.target === "category") {
      setCategoryEnabled(pendingAction.action.categoryId, false);
    } else {
      const { type, customCategoryId } = pendingAction.action;
      if (type === "disable") {
        distractions.setCustomCategoryEnabled(customCategoryId, false);
      } else {
        distractions.removeCustomCategory(customCategoryId);
        dialogTarget = null;
      }
    }
    pendingAction = null;
  }

  function cancelPendingAction(): void {
    pendingAction = null;
  }

  /** Whether the pending action only turns a category off, instead of deleting something. */
  function disables(action: PendingAction): boolean {
    return action.target === "category" || (action.target === "customCategory" && action.action.type === "disable");
  }

  function pendingActionTitle(action: PendingAction): string {
    if (action.target === "category") {
      return t("settings.distractions.browser.allowCategoryTitle", categoryLabel(action.action.categoryId));
    }
    const customCategory = findCustomCategory(action.action.customCategoryId);
    const name = customCategory?.name ?? t("settings.distractions.browser.customCategoryFallback");
    return action.action.type === "disable"
      ? t("settings.distractions.browser.allowCategoryTitle", name)
      : t("settings.distractions.browser.deleteCategoryTitle", name);
  }

  function pendingActionMessage(action: PendingAction): string {
    if (!disables(action)) return t("settings.distractions.shared.cannotBeUndone");
    if (action.target === "category") {
      return kind === "apps"
        ? t("settings.distractions.apps.categoryDisableMessage")
        : t("settings.distractions.browser.categoryDisableMessage");
    }
    const customCategory = findCustomCategory(action.action.customCategoryId);
    if (!customCategory?.apps.length) return t("settings.distractions.browser.categoryDisableMessage");
    return customCategory.hosts.length > 0
      ? t("settings.distractions.apps.mixedCategoryDisableMessage")
      : t("settings.distractions.apps.categoryDisableMessage");
  }
</script>

<div class="flex flex-col gap-2 px-1 py-1">
  <div class="flex items-center justify-between gap-4">
    <div class="min-w-0">
      <h3 class="text-[0.866667rem] text-foreground">{t("settings.distractions.browser.blockedCategories")}</h3>
      <div class="mt-0.5 text-[0.8rem] text-muted-foreground">
        {kind === "apps"
          ? t("settings.distractions.apps.blockedCategoriesDescription")
          : t("settings.distractions.browser.blockedCategoriesDescription")}
      </div>
    </div>
    {#if showStatistics}<DistractionsStatisticsButton scope="categories" />{/if}
  </div>

  <div class="flex flex-wrap gap-2 py-1.5">
    {#each DISTRACTIONS_CATEGORY_DEFINITIONS as category (category.id)}
      {@const enabled = categoryEnabled(category.id)}
      <button
        type="button"
        onclick={() => requestCategoryEnabledChange(category.id, !enabled)}
        aria-label={enabled
          ? t("settings.distractions.browser.categoryEnabled", categoryLabel(category.id))
          : t("settings.distractions.browser.categoryDisabled", categoryLabel(category.id))}
        aria-pressed={enabled}
        class={cn(
          "inline-flex min-h-8 max-w-full items-center justify-center rounded-full border px-3 py-1.5 text-[0.8rem] font-medium leading-5",
          enabled
            ? "border-foreground/25 bg-foreground/5 text-foreground"
            : "border-border bg-transparent text-muted-foreground",
        )}
      >
        <span class="truncate">{categoryLabel(category.id)}</span>
      </button>
    {/each}

    {#each distractions.customCategories as customCategory (customCategory.id)}
      <span
        class={cn(
          "inline-flex max-w-full overflow-hidden rounded-full border",
          customCategory.enabled
            ? "border-foreground/25 bg-foreground/5 text-foreground"
            : "border-border bg-transparent text-muted-foreground",
        )}
        role="group"
        aria-label={t(
          "settings.distractions.browser.customCategoryState",
          customCategory.name,
          customCategory.enabled
            ? t("settings.distractions.shared.enabled")
            : t("settings.distractions.shared.disabled"),
        )}
      >
        <button
          type="button"
          onclick={() => requestCustomCategoryEnabledChange(customCategory, !customCategory.enabled)}
          aria-pressed={customCategory.enabled}
          class="inline-flex min-h-8 min-w-0 max-w-full items-center justify-center py-1.5 pl-3 pr-1 text-[0.8rem] font-medium leading-5"
        >
          <span class="truncate">{customCategory.name}</span>
        </button>
        <button
          type="button"
          onclick={() => (dialogTarget = { category: customCategory })}
          aria-label={t("settings.distractions.shared.edit", customCategory.name)}
          data-app-tooltip-disabled="true"
          class="flex min-h-8 w-7 shrink-0 items-center justify-center pr-2 text-muted-foreground"
        >
          <Pencil size={12} strokeWidth={2} />
        </button>
      </span>
    {/each}

    <button
      type="button"
      onclick={() => (dialogTarget = { category: null })}
      aria-haspopup="dialog"
      class="inline-flex min-h-8 max-w-full items-center justify-center rounded-full border border-dashed border-border bg-transparent px-3 py-1.5 text-[0.8rem] font-medium leading-5 text-muted-foreground"
    >
      <Plus size={13} strokeWidth={2.25} class="shrink-0" />
      <span class="ml-1.5 truncate">{t("settings.distractions.browser.newCategory")}</span>
    </button>
  </div>
</div>

{#if pendingAction}
  <ConfirmDialog
    title={pendingActionTitle(pendingAction)}
    message={pendingActionMessage(pendingAction)}
    confirmLabel={t(disables(pendingAction) ? "settings.distractions.shared.disableAction" : "settings.distractions.shared.deleteAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmPendingAction}
    onCancel={cancelPendingAction}
  />
{/if}

{#if dialogTarget}
  {@const closeDialog = () => { dialogTarget = null; }}
  <DeferredDialog
    load={() => import("./DistractionsCategoryDialog.svelte")}
    dialogProps={{ category: dialogTarget.category, onDelete: requestCustomCategoryDelete, onClose: closeDialog }}
    label={t("settings.distractions.browser.newCategory")}
    onClose={closeDialog}
  />
{/if}
