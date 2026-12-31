<script lang="ts">
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import Power from "@lucide/svelte/icons/power";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { getEventColor } from "$lib/calendar/utils";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    DISTRACTIONS_SOURCE_COLOR_ORDER,
    distractionsLimitCategories,
    distractionsLimitCategoryOptions,
    distractionsLimitName,
    distractionsLimitEntryName,
    distractionsUsageServiceSlots,
    distractionsUsageServices,
    type DistractionsLimitEntry,
    type DistractionsLimitPeriod,
    type DistractionsLimitTotal,
    type DistractionsUsageLimit,
  } from "$lib/distractions";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { DISTRACTIONS_USAGE_REFRESH_INTERVAL_MS, getDistractionsUsage } from "$lib/stores/distractions-usage.svelte";
  import { createLifecycleScheduler } from "$lib/scheduling/lifecycle-scheduler";
  import { createPhoneApps } from "$lib/stores/phone-apps.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import DistractionsBrowserConnectionStatus from "$lib/components/settings/distractions/DistractionsBrowserConnectionStatus.svelte";
  import DistractionsStatisticsButton from "$lib/components/settings/distractions/statistics/DistractionsStatisticsButton.svelte";
  import DistractionsUsageBar, { type UsageBarSegment } from "$lib/components/settings/distractions/DistractionsUsageBar.svelte";
  import SwitchField from "$lib/components/ui/SwitchField.svelte";
  import type { DistractionsLimitEditorTarget } from "$lib/settings/types";

  interface PendingLimitAction {
    type: "disable" | "delete" | "global-disable";
    limitId: string | null;
  }

  let {
    onOpenLimitEditor = () => {},
  }: {
    onOpenLimitEditor?: (target: DistractionsLimitEditorTarget) => void;
  } = $props();

  const distractions = getDistractions();
  const usage = getDistractionsUsage();
  const theme = getTheme();
  const phoneApps = createPhoneApps();
  const { t } = getLocalization();

  onMount(() => {
    if (__GANBARU_BUILD_PLATFORM__ !== "android") {
      void usage.refresh();
      return;
    }
    const reader = createLifecycleScheduler({
      run: async (context) => {
        await usage.refresh(context);
        return context.isCurrent() ? context.now() + DISTRACTIONS_USAGE_REFRESH_INTERVAL_MS : null;
      },
    });
    reader.setEnabled(true);
    return () => reader.dispose();
  });

  onMount(() => phoneApps.follow());

  /** Names of the phone apps by lowercase package, which usage only knows by package. */
  const phoneAppNames = $derived(new Map(phoneApps.apps.map((app) => [app.packageName.toLowerCase(), app.name])));

  /** A phone lists its own apps only on request, so the first opened details ask for the names. */
  function loadPhoneAppNames(): void {
    if (__GANBARU_BUILD_PLATFORM__ === "android" && phoneApps.pending && !phoneApps.loading) void phoneApps.load();
  }

  let pendingAction = $state<PendingLimitAction | null>(null);

  /** Native observation only runs for enabled limits that link a desktop app or a category, so other states have nothing to report. */
  const tracksDesktopApps = $derived(
    distractions.limitsEnabled
      && distractions.usageLimits.some((limit) => limit.enabled
        && (limit.categories.length > 0 || limit.entries.some((entry) => entry.desktopAppName))),
  );
  /** Wayland sessions without foreground tracking fall back to open-app matching, so they are not reported. */
  const desktopTrackingUnavailable = $derived(
    __GANBARU_BUILD_PLATFORM__ !== "android"
      && tracksDesktopApps
      && !usage.foregroundStatus.available
      && !usage.foregroundStatus.reason?.toLowerCase().includes("wayland"),
  );
  const desktopUnavailableMessage = $derived(t("settings.distractions.limits.desktopUnavailable"));

  function formatMinutes(totalSeconds: number): string {
    const minutes = Math.floor(totalSeconds / 60);
    if (minutes < 60) return `${minutes}m`;
    const hours = Math.floor(minutes / 60);
    const remainder = minutes % 60;
    return remainder > 0 ? `${hours}h ${remainder}m` : `${hours}h`;
  }

  /** A service, a category, or a linked source of a limit, as the list shows it. */
  interface LimitSource {
    key: string;
    label: string;
    color: string;
  }

  interface LimitBudgetView {
    total: DistractionsLimitTotal;
    period: DistractionsLimitPeriod;
    segments: UsageBarSegment[];
  }

  /** The bars of one limit and the names under them. */
  interface LimitView {
    budgets: LimitBudgetView[];
    sources: LimitSource[];
  }

  const categoryOptions = $derived(distractionsLimitCategoryOptions(distractions.customCategories, (key) => t(key)));

  /** The name that a limit shows: the limit of a category takes the name of its category. */
  function limitName(limit: DistractionsUsageLimit): string {
    return distractionsLimitName(limit, categoryOptions);
  }

  function totalPeriod(total: DistractionsLimitTotal): DistractionsLimitPeriod {
    return total.period ?? "day";
  }

  function periodUsageLabel(period: DistractionsLimitPeriod): string {
    return period === "week"
      ? t("settings.distractions.limits.thisWeek")
      : t("settings.distractions.limits.today");
  }

  function formatLimitSeconds(seconds: number): string {
    return formatMinutes(seconds);
  }

  /**
   * Builds the bars of a limit. A category shows as the services that used it, each with one color in every bar of the
   * limit, and then as itself for what the listed services leave out. An entry shows as itself.
   */
  function limitView(limit: DistractionsUsageLimit): LimitView {
    const categories = distractionsLimitCategories(categoryOptions, limit.categories);
    const periods = usage.totalsFor(limit.id)
      .filter((total) => totalPeriod(total) === "day"
        ? limit.minutesPerDay !== null
        : limit.minutesPerWeek !== null && limit.minutesPerWeek !== undefined)
      .map((total) => {
        const period = totalPeriod(total);
        const categoryTotals = usage.categoryTotalsFor(limit.id, period);
        return {
          total,
          period,
          categoryTotals,
          entryTotals: usage.entryTotalsFor(limit.id, period),
          services: distractionsUsageServices(categoryTotals.flatMap((used) => used.sources), phoneAppNames),
        };
      })
      .sort((a, b) => {
        const order = { day: 0, week: 1 } satisfies Record<DistractionsLimitPeriod, number>;
        return order[a.period] - order[b.period];
      });

    const palette = DISTRACTIONS_SOURCE_COLOR_ORDER;
    const taken = new Set([
      ...categories.map((category) => palette.indexOf(category.color)),
      ...limit.entries.map((entry) => entry.color === null || entry.color === undefined ? -1 : palette.indexOf(entry.color)),
    ]);
    const slots = distractionsUsageServiceSlots(
      periods.flatMap((period) => period.services.map((service) => service.key)),
      palette.length,
      taken,
    );
    const serviceColor = (key: string): string => getEventColor(palette[slots.get(key) ?? 0], theme.current).bg;
    const categorySources = categories.map((category) => ({
      id: category.id,
      key: `category:${category.id}`,
      label: category.name,
      color: getEventColor(category.color, theme.current).bg,
    }));
    const entrySources = limit.entries.map((entry) => ({
      id: entry.id,
      key: `entry:${entry.id}`,
      label: entryLabel(entry),
      color: getEventColor(entry.color ?? undefined, theme.current).bg,
    }));

    /** Categories that still show by name: unused ones, and ones with usage beyond the listed services. */
    const namedCategories = new Set<string>();
    const serviceLabels = new Map<string, { label: string; usedSeconds: number }>();
    const budgets = periods.map(({ total, period, categoryTotals, entryTotals, services }): LimitBudgetView => {
      const parts: Omit<UsageBarSegment, "widthPercent">[] = services.map((service) => ({
        key: `service:${service.key}`,
        label: service.label,
        color: serviceColor(service.key),
        usedSeconds: service.usedSeconds,
        sources: service.sources,
      }));
      for (const service of services) {
        const known = serviceLabels.get(service.key);
        if (!known || service.usedSeconds > known.usedSeconds) serviceLabels.set(service.key, service);
      }
      for (const category of categorySources) {
        const used = categoryTotals.find((item) => item.categoryId === category.id);
        const rest = (used?.usedSeconds ?? 0) - (used?.sources ?? []).reduce((sum, item) => sum + item.usedSeconds, 0);
        if (rest > 0 || !used || used.sources.length === 0) namedCategories.add(category.id);
        if (rest > 0) parts.push({ ...category, usedSeconds: rest, sources: [] });
      }
      for (const entry of entrySources) {
        const used = entryTotals.find((item) => item.entryId === entry.id);
        if (!used || used.usedSeconds <= 0) continue;
        parts.push({
          ...entry,
          usedSeconds: used.usedSeconds,
          sources: distractionsUsageServices(used.sources, phoneAppNames).flatMap((service) => service.sources),
        });
      }
      const widthBaseSeconds = Math.max(total.limitSeconds, parts.reduce((sum, part) => sum + part.usedSeconds, 0), 1);
      return {
        total,
        period,
        segments: parts.map((part) => ({
          ...part,
          widthPercent: Math.min(100, Math.max(0, (part.usedSeconds / widthBaseSeconds) * 100)),
        })),
      };
    });

    return {
      budgets,
      sources: [
        ...[...serviceLabels]
          .sort(([leftKey, left], [rightKey, right]) => right.usedSeconds - left.usedSeconds || leftKey.localeCompare(rightKey))
          .map(([key, service]) => ({ key: `service:${key}`, label: service.label, color: serviceColor(key) })),
        ...categorySources.filter((category) => namedCategories.has(category.id)),
        ...entrySources,
      ],
    };
  }

  function entryLabel(entry: DistractionsLimitEntry): string {
    return distractionsLimitEntryName(entry) ?? t("settings.distractions.limits.linkedSource");
  }

  function requestLimitEnabledChange(limit: DistractionsUsageLimit, enabled: boolean): void {
    if (enabled) {
      distractions.setUsageLimitEnabled(limit.id, true);
      void usage.refresh();
      return;
    }
    pendingAction = { type: "disable", limitId: limit.id };
  }

  function requestLimitDelete(limit: DistractionsUsageLimit): void {
    pendingAction = { type: "delete", limitId: limit.id };
  }

  function requestGlobalEnabledChange(enabled: boolean): void {
    if (enabled) {
      distractions.setLimitsEnabled(true);
      void usage.refresh();
      return;
    }
    pendingAction = { type: "global-disable", limitId: null };
  }

  function confirmPendingAction(): void {
    if (!pendingAction) return;
    if (pendingAction.type === "global-disable") {
      distractions.setLimitsEnabled(false);
    } else if (pendingAction.limitId) {
      if (pendingAction.type === "disable") {
        distractions.setUsageLimitEnabled(pendingAction.limitId, false);
      } else {
        distractions.removeUsageLimit(pendingAction.limitId);
      }
    }
    pendingAction = null;
    void usage.refresh();
  }

  function cancelPendingAction(): void {
    pendingAction = null;
  }

  function pendingTitle(action: PendingLimitAction): string {
    if (action.type === "global-disable") return t("settings.distractions.limits.turnOffTitle");
    const limit = distractions.usageLimits.find((item) => item.id === action.limitId);
    const name = limit ? limitName(limit) : t("settings.distractions.limits.thisLimit");
    return action.type === "disable"
      ? t("settings.distractions.limits.disableTitle", name)
      : t("settings.distractions.limits.deleteTitle", name);
  }

  function pendingMessage(action: PendingLimitAction): string {
    if (action.type === "global-disable") {
      return t("settings.distractions.limits.turnOffMessage");
    }
    return action.type === "disable"
      ? t("settings.distractions.limits.disableMessage")
      : t("settings.distractions.limits.deleteMessage");
  }

  function pendingConfirmLabel(action: PendingLimitAction): string {
    if (action.type === "global-disable") return t("settings.distractions.shared.turnOffAction");
    return action.type === "disable"
      ? t("settings.distractions.shared.disableAction")
      : t("settings.distractions.shared.deleteAction");
  }
</script>

{#snippet limitList()}
  <section class="flex flex-col gap-4">
    <div class="flex min-w-0 flex-wrap items-center justify-between gap-2 px-1">
      <div class="min-w-0">
        <h2 class="text-[0.866667rem] font-semibold text-foreground">{t("settings.distractions.limits.usageLimitsHeading")}</h2>
      </div>
      <button
        type="button"
        onclick={() => onOpenLimitEditor({ mode: "create" })}
        class="flex h-(--control-height) shrink-0 items-center justify-center gap-1.5 rounded-md border border-border bg-card px-2.5 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent dark:bg-transparent"
      >
        <Plus size={13} strokeWidth={2.25} />
        <span>{t("settings.distractions.limits.addLimit")}</span>
      </button>
    </div>

    <div class="flex flex-col px-1">
      {#each distractions.usageLimits as limit (limit.id)}
        {@const view = limitView(limit)}
        {@const name = limitName(limit)}
        <article
          class={cn(
            "flex min-w-0 flex-col gap-2 border-b border-border/70 py-4 transition-opacity first:pt-0",
            !limit.enabled && "opacity-50",
          )}
          aria-label={limit.enabled
            ? name
            : t("settings.distractions.limits.disabledLabel", name)}
        >
          <div class="flex min-w-0 flex-wrap items-center justify-between gap-2">
            <h3 class="min-w-0 flex-1 truncate text-[0.866667rem] text-foreground">
              {name}
            </h3>
            <div class="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onclick={() => requestLimitEnabledChange(limit, !limit.enabled)}
                aria-label={limit.enabled
                  ? t("settings.distractions.shared.disable", name)
                  : t("settings.distractions.shared.enable", name)}
                data-app-tooltip-disabled="true"
                class="flex h-(--control-height) w-24 shrink-0 items-center justify-center gap-1.5 rounded-md border border-border bg-card px-2 text-[0.8rem] text-foreground transition-colors hover:bg-accent dark:bg-transparent"
              >
                {#if limit.enabled}
                  <Check size={13} strokeWidth={2.25} class="shrink-0" />
                  <span>{t("settings.distractions.shared.enabled")}</span>
                {:else}
                  <Power size={13} strokeWidth={2} class="shrink-0" />
                  <span>{t("settings.distractions.shared.disabled")}</span>
                {/if}
              </button>
              <button
                type="button"
                onclick={() => onOpenLimitEditor({ mode: "edit", limitId: limit.id })}
                disabled={!limit.enabled}
                aria-label={t("settings.distractions.shared.edit", name)}
                data-app-tooltip-disabled="true"
                class="flex size-(--control-height) shrink-0 items-center justify-center rounded-md border border-border bg-card text-foreground transition-colors hover:bg-accent disabled:cursor-not-allowed disabled:opacity-40 dark:bg-transparent"
              >
                <Pencil size={13} strokeWidth={2} />
              </button>
              {#if !limit.ownerCategory}
                <button
                  type="button"
                  onclick={() => requestLimitDelete(limit)}
                  aria-label={t("settings.distractions.shared.delete", name)}
                  data-app-tooltip-disabled="true"
                  class="flex size-(--control-height) shrink-0 items-center justify-center rounded-md border border-border bg-card text-foreground transition-colors hover:bg-accent dark:bg-transparent"
                >
                  <Trash2 size={13} strokeWidth={2} />
                </button>
              {/if}
            </div>
          </div>

          <!-- The times and their bars take the whole row, under the name and its actions. -->
          {#each view.budgets as budget (`${limit.id}:${budget.period}`)}
            <div class="flex min-w-0 flex-col gap-2">
              <div class="text-[0.8rem] text-muted-foreground">
                {t(
                  "settings.distractions.limits.usedOfLimit",
                  formatMinutes(budget.total.usedSeconds),
                  formatLimitSeconds(budget.total.limitSeconds),
                  periodUsageLabel(budget.period),
                )}
              </div>

              <DistractionsUsageBar
                segments={budget.segments}
                heading={budget.period === "week"
                  ? t("settings.distractions.limits.usageDetailsThisWeek")
                  : t("settings.distractions.limits.usageDetailsToday")}
                formatSeconds={formatMinutes}
                onOpen={loadPhoneAppNames}
              />
            </div>
          {:else}
            <div class="text-[0.8rem] text-muted-foreground">
              {t("settings.distractions.limits.totalsUnavailable")}
            </div>
          {/each}

          <!-- The names are the same for every period, so they show once. -->
          {#if view.budgets.length > 0}
            <div class="flex min-w-0 flex-wrap gap-1.5">
              {#each view.sources as source (source.key)}
                <span class="inline-flex max-w-full items-center gap-1.5 rounded-full border border-border bg-transparent px-2 py-1 text-[0.733333rem] text-foreground">
                  <span
                    class="h-2 w-2 shrink-0 rounded-full"
                    style={`background-color: ${source.color};`}
                    aria-hidden="true"
                  ></span>
                  <span class="truncate">{source.label}</span>
                </span>
              {/each}
            </div>
          {/if}
        </article>
      {:else}
        <div class="flex h-10 items-center border-b border-border/70 text-[0.8rem] text-muted-foreground">
          {t("settings.distractions.limits.noUsageLimits")}
        </div>
      {/each}
    </div>
  </section>
{/snippet}

<div class="flex flex-col gap-6">
  <DistractionsBrowserConnectionStatus />

  <section class="flex flex-col gap-4">
    <div class="flex min-h-(--control-height) items-center justify-between gap-3 px-1">
      <h2 class="min-w-0 text-[0.866667rem] font-semibold text-foreground">{t("settings.distractions.limits.usageLimitConfigurationHeading")}</h2>
      <DistractionsStatisticsButton scope="limits" />
    </div>
    <div class="flex flex-col gap-3">
      <SwitchField
        label={t("settings.distractions.limits.enableUsageLimits")}
        description={t("settings.distractions.limits.enableUsageLimitsDescription")}
        checked={distractions.limitsEnabled}
        onChange={requestGlobalEnabledChange}
      />
    </div>
  </section>

  <fieldset
    disabled={!distractions.limitsEnabled}
    aria-disabled={!distractions.limitsEnabled}
    class={cn(
      "m-0 flex min-w-0 flex-col gap-6 border-0 p-0 transition-opacity",
      !distractions.limitsEnabled && "opacity-50",
    )}
  >
    <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>

    {#if desktopTrackingUnavailable}
      <Notice
        class="px-1 text-[0.8rem] leading-5"
        tone="warning"
        role="status"
        message={desktopUnavailableMessage}
        copy={usage.foregroundStatus.reason ? `${desktopUnavailableMessage} (${usage.foregroundStatus.reason})` : false}
      />

      <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
    {/if}

    {@render limitList()}
  </fieldset>
</div>

{#if pendingAction}
  <ConfirmDialog
    title={pendingTitle(pendingAction)}
    message={pendingMessage(pendingAction)}
    confirmLabel={pendingConfirmLabel(pendingAction)}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmPendingAction}
    onCancel={cancelPendingAction}
  />
{/if}
