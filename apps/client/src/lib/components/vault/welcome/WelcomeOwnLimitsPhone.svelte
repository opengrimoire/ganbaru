<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Plus from "@lucide/svelte/icons/plus";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import type { DistractionsUsageLimit } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { ONBOARDING_SECONDARY_BUTTON_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeLimitTimePicker from "./WelcomeLimitTimePicker.svelte";
  import type { WelcomeOwnLimitsListProps } from "./welcome-own-limits";

  /**
   * The limits as a phone shows them: rows with a switch, and beside the switch of a limit that is on, a button with its
   * daily and weekly time that opens both in a sheet. Tapping the name of a category flips its switch.
   */
  let {
    rows,
    groups,
    limitsEnabled,
    timeLabel,
    sourcesLabel,
    onCategoryEnabled,
    onGroupEnabled,
    onTimeChange,
    onOpenGroup,
    root = "body",
  }: WelcomeOwnLimitsListProps & {
    /** Where the sheet is drawn, for a host that covers the page with a layer of its own. */
    root?: HTMLElement | "body";
  } = $props();

  const { t } = getLocalization();

  const SHEET_HEADING_CLASS = "shrink-0 text-sm font-medium text-muted-foreground";

  /** The limit whose times the sheet edits, with the times picked so far, or `null` while it is closed. */
  let editing = $state.raw<{
    limit: DistractionsUsageLimit;
    name: string;
    /** Whether the limit is the one of a category, which always has a daily time. */
    dayRequired: boolean;
    day: number | null;
    week: number | null;
  } | null>(null);

  /** The times of a limit, each with its period, for the lines of its button. */
  function timeLines(limit: DistractionsUsageLimit): string[] {
    const week = limit.minutesPerWeek ?? null;
    return [
      limit.minutesPerDay === null ? null : timeLabel("day", limit.minutesPerDay),
      week === null ? null : timeLabel("week", week),
    ].filter((line) => line !== null);
  }

  /** Closes the sheet and applies the picked times, however the sheet was closed. */
  function closeSheet(): void {
    const closed = editing;
    editing = null;
    if (!closed || (closed.day === null && closed.week === null)) return;
    // The time that stays is saved first, so the limit never loses its only time on the way.
    const changes = [
      { period: "day" as const, minutes: closed.day, before: closed.limit.minutesPerDay },
      { period: "week" as const, minutes: closed.week, before: closed.limit.minutesPerWeek ?? null },
    ].filter((change) => change.minutes !== change.before)
      .sort((left, right) => Number(left.minutes === null) - Number(right.minutes === null));
    for (const change of changes) onTimeChange(closed.limit.id, change.period, change.minutes);
  }
</script>

{#snippet row(
  name: string,
  detail: string,
  limit: DistractionsUsageLimit | null,
  enabled: boolean,
  dayRequired: boolean,
  opensDialog: boolean,
  onPress: () => void,
  onEnabledChange: (enabled: boolean) => void,
)}
  <div class="flex min-w-0 items-center gap-2.5 pr-4">
    <button
      type="button"
      class="flex min-h-14 min-w-0 flex-1 flex-col justify-center py-2 pl-4 text-left active:bg-accent"
      aria-haspopup={opensDialog ? "dialog" : undefined}
      onclick={onPress}
    >
      <span class="line-clamp-2 max-w-full text-base leading-tight wrap-break-word text-foreground">{name}</span>
      {#if detail}<span class="max-w-full truncate text-sm text-muted-foreground">{detail}</span>{/if}
    </button>
    {#if limit && enabled}
      {@const lines = timeLines(limit)}
      <button
        type="button"
        class="inline-flex min-h-10 shrink-0 items-center gap-1 rounded-md border border-border bg-background py-1 pr-1.5 pl-2.5 text-left text-xs leading-tight font-medium text-foreground tabular-nums active:bg-accent"
        aria-haspopup="dialog"
        aria-label={`${t("vaultSetup.ownLimits.limitFor", name)}: ${lines.join(", ")}`}
        onclick={() => {
          editing = { limit, name, dayRequired, day: limit.minutesPerDay, week: limit.minutesPerWeek ?? null };
        }}
      >
        <span class="flex flex-col">
          {#each lines as line (line)}<span class="whitespace-nowrap">{line}</span>{/each}
        </span>
        <ChevronDown size={16} strokeWidth={2} class="shrink-0 text-muted-foreground" />
      </button>
    {/if}
    <Switch checked={enabled} ariaLabel={name} onChange={onEnabledChange} />
  </div>
{/snippet}

<div class="flex min-w-0 flex-col divide-y divide-border overflow-hidden rounded-xl border border-border">
  {#each rows as { category, limit } (category.id)}
    {@const enabled = limitsEnabled && limit?.enabled === true}
    {@render row(
      category.name,
      "",
      limit,
      enabled,
      true,
      false,
      () => onCategoryEnabled(category.id, !enabled),
      (next) => onCategoryEnabled(category.id, next),
    )}
  {/each}
  {#each groups as limit (limit.id)}
    {@render row(
      limit.name,
      sourcesLabel(limit),
      limit,
      limitsEnabled && limit.enabled,
      false,
      true,
      () => onOpenGroup(limit),
      (next) => onGroupEnabled(limit.id, next),
    )}
  {/each}
</div>

<button
  type="button"
  class={[ONBOARDING_SECONDARY_BUTTON_CLASS, "w-full"]}
  aria-haspopup="dialog"
  onclick={() => onOpenGroup(null)}
>
  <Plus size={16} strokeWidth={2} />
  {t("vaultSetup.ownLimits.newLimit")}
</button>

{#if editing}
  {@const edited = editing}
  <BottomSheet label={t("vaultSetup.ownLimits.limitFor", edited.name)} {root} onClose={closeSheet}>
    <div class="flex min-h-0 flex-col gap-3 overflow-y-auto px-5 pt-1 pb-5">
      <h2 class="shrink-0 truncate text-[1rem] font-semibold text-foreground">{edited.name}</h2>
      <h3 class={SHEET_HEADING_CLASS}>{t("vaultSetup.ownLimits.dailyTime")}</h3>
      <WelcomeLimitTimePicker
        minutes={edited.day}
        label={t("vaultSetup.ownLimits.timeFor", edited.name)}
        optional={!edited.dayRequired && edited.week !== null}
        onChange={(day) => { editing = { ...edited, day }; }}
      />
      <h3 class={[SHEET_HEADING_CLASS, "border-t border-border pt-3"]}>{t("vaultSetup.ownLimits.weeklyTime")}</h3>
      <WelcomeLimitTimePicker
        minutes={edited.week}
        label={t("vaultSetup.ownLimits.weeklyTimeFor", edited.name)}
        period="week"
        optional={edited.day !== null}
        onChange={(week) => { editing = { ...edited, week }; }}
      />
      <button type="button" class={[SETTINGS_PRIMARY_BUTTON_CLASS, "h-11 w-full shrink-0"]} onclick={closeSheet}>
        {t("settings.distractions.apps.done")}
      </button>
    </div>
  </BottomSheet>
{/if}
