<script lang="ts">
  import { onMount } from "svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    DEFAULT_CATEGORY_LIMIT_MINUTES,
    distractionsCategoryLimits,
    distractionsEditProblemMessageKey,
    distractionsLimitCategories,
    distractionsLimitCategoryOptions,
    distractionsLimitName,
    distractionsLimitDraft,
    distractionsLimitEntryName,
    splitDistractionsLimitMinutes,
    type DistractionsEditProblem,
    type DistractionsLimitPeriod,
    type DistractionsUsageLimit,
  } from "$lib/distractions";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { getDistractionsUsage } from "$lib/stores/distractions-usage.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeLimitDialog from "./WelcomeLimitDialog.svelte";
  import WelcomeOwnLimitsDesktop from "./WelcomeOwnLimitsDesktop.svelte";
  import WelcomeOwnLimitsPhone from "./WelcomeOwnLimitsPhone.svelte";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen that sets how long each category may take in a day and in a week. Every category starts with a
   * limit that is on, which the vault gets once, and a new limit can group any categories, apps, and websites. Every
   * change saves as it is made.
   */
  const localization = getLocalization();
  const { t } = localization;
  const distractions = getDistractions();
  const usage = getDistractionsUsage();
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";

  let root = $state<HTMLElement | null>(null);
  /** The limit the dialog edits, with `null` for a new one, or `null` while it is closed. */
  let dialogTarget = $state.raw<{ limit: DistractionsUsageLimit | null } | null>(null);
  let pendingDelete = $state.raw<DistractionsUsageLimit | null>(null);
  /** The changes made here run one after another, so two quick presses cannot make two limits of one category. */
  let changes: Promise<void> = Promise.resolve();

  const categories = $derived(distractionsLimitCategoryOptions(distractions.customCategories, (key) => t(key)));
  /** The rows of the categories, and the other limits under the names they show. */
  const listed = $derived.by(() => {
    const { rows, groups } = distractionsCategoryLimits(categories, distractions.usageLimits);
    return { rows, groups: groups.map((limit) => ({ ...limit, name: distractionsLimitName(limit, categories) })) };
  });
  const floatingRoot = $derived(root?.closest<HTMLElement>("[data-floating-root]") ?? "body");

  function change(run: () => Promise<DistractionsEditProblem | null>): void {
    changes = changes.then(run).then((problem) => {
      if (problem) distractions.reportEditProblem(problem);
      return usage.refresh();
    }).catch((error: unknown) => console.warn("The usage limits could not be refreshed", error));
  }

  onMount(() => {
    change(() => distractions.addCategoryLimits(
      (customCategories) => distractionsLimitCategoryOptions(customCategories, (key) => t(key))
        .map((category) => ({ category: category.id, name: category.name })),
      DEFAULT_CATEGORY_LIMIT_MINUTES,
    ));
  });

  function setLimitEnabled(id: string, enabled: boolean): void {
    distractions.setUsageLimitEnabled(id, enabled);
    if (enabled && !distractions.limitsEnabled) distractions.setLimitsEnabled(true);
  }

  function setCategoryEnabled(categoryId: string, enabled: boolean): void {
    change(async () => {
      const row = distractionsCategoryLimits(
        distractionsLimitCategoryOptions(distractions.customCategories, (key) => t(key)),
        distractions.usageLimits,
      ).rows.find(({ category }) => category.id === categoryId);
      if (!row) return null;
      if (row.limit) {
        setLimitEnabled(row.limit.id, enabled);
        return null;
      }
      if (!enabled) return null;
      const problem = await distractions.saveUsageLimit(null, {
        name: row.category.name,
        minutesPerDay: DEFAULT_CATEGORY_LIMIT_MINUTES.day,
        minutesPerWeek: DEFAULT_CATEGORY_LIMIT_MINUTES.week,
        entries: [],
        categories: [categoryId],
      });
      if (!problem && !distractions.limitsEnabled) distractions.setLimitsEnabled(true);
      return problem;
    });
  }

  function setGroupEnabled(id: string, enabled: boolean): void {
    change(async () => {
      setLimitEnabled(id, enabled);
      return null;
    });
  }

  function setTime(id: string, period: DistractionsLimitPeriod, minutes: number | null): void {
    change(async () => {
      const limit = distractions.usageLimits.find((candidate) => candidate.id === id);
      if (!limit) return null;
      const draft = distractionsLimitDraft(limit);
      if (period === "day") draft.minutesPerDay = minutes;
      else draft.minutesPerWeek = minutes;
      return draft.minutesPerDay === null && draft.minutesPerWeek === null ? null : distractions.saveUsageLimit(id, draft);
    });
  }

  function timeLabel(period: DistractionsLimitPeriod, total: number): string {
    const { hours, minutes } = splitDistractionsLimitMinutes(total);
    const time = t("vaultSetup.ownLimits.time", hours, minutes);
    return t(period === "day" ? "vaultSetup.ownLimits.timePerDay" : "vaultSetup.ownLimits.timePerWeek", time);
  }

  function sourcesLabel(limit: DistractionsUsageLimit): string {
    const names = [
      ...distractionsLimitCategories(categories, limit.categories).map((category) => category.name),
      ...limit.entries.map(distractionsLimitEntryName).filter((name) => name !== null),
    ];
    return names.length > 0 ? formatList(localization.locale, names) : "";
  }

  function confirmDelete(): void {
    if (pendingDelete) distractions.removeUsageLimit(pendingDelete.id);
    pendingDelete = null;
    dialogTarget = null;
    void usage.refresh();
  }

  function handleSaved(): void {
    if (!distractions.limitsEnabled) distractions.setLimitsEnabled(true);
    void usage.refresh();
  }

  const listProps = $derived({
    rows: listed.rows,
    groups: listed.groups,
    limitsEnabled: distractions.limitsEnabled,
    timeLabel,
    sourcesLabel,
    onCategoryEnabled: setCategoryEnabled,
    onGroupEnabled: setGroupEnabled,
    onTimeChange: setTime,
    onOpenGroup: (limit: DistractionsUsageLimit | null) => { dialogTarget = { limit }; },
  });
</script>

<section bind:this={root} class="relative flex h-full flex-col">
  <div use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-5 pb-4 @min-[860px]:pb-6")}>
      <WelcomeStepHeader headline={t("vaultSetup.ownLimits.headline")} />

      <div class="flex min-w-0 flex-col gap-5">
        {#if distractions.editProblem}
          <Notice message={t(distractionsEditProblemMessageKey(distractions.editProblem))} />
        {/if}
        {#if touch}
          <WelcomeOwnLimitsPhone {...listProps} root={floatingRoot} />
        {:else}
          <WelcomeOwnLimitsDesktop {...listProps} />
        {/if}
      </div>
    </div>
  </div>
</section>

{#if dialogTarget}
  <WelcomeLimitDialog
    limit={dialogTarget.limit}
    {categories}
    root={floatingRoot}
    onDelete={(limit) => { pendingDelete = limit; }}
    onSaved={handleSaved}
    onClose={() => { dialogTarget = null; }}
  />
{/if}

{#if pendingDelete}
  <ConfirmDialog
    title={t("settings.distractions.limits.deleteTitle", pendingDelete.name)}
    message={t("settings.distractions.limits.deleteMessage")}
    confirmLabel={t("settings.distractions.shared.deleteAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmDelete}
    onCancel={() => { pendingDelete = null; }}
  />
{/if}
