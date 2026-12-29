<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import { getEventColor } from "$lib/calendar/utils";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Switch from "$lib/components/ui/Switch.svelte";
  import type { DistractionsUsageLimit } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import WelcomeLimitTimeField from "./WelcomeLimitTimeField.svelte";
  import type { WelcomeOwnLimitsListProps } from "./welcome-own-limits";

  /**
   * The limits as a computer shows them: compact rows, in two columns where they fit, with the daily and the weekly
   * time typed in the row.
   */
  let {
    rows,
    groups,
    limitsEnabled,
    sourcesLabel,
    onCategoryEnabled,
    onGroupEnabled,
    onTimeChange,
    onOpenGroup,
  }: WelcomeOwnLimitsListProps = $props();

  const { t } = getLocalization();
  const theme = getTheme();

  const ROW_CLASS = "flex min-h-12 min-w-0 items-center gap-3 border-b border-border py-1.5";
  /** One width for a time and its heading, so that the headings stand over the times. */
  const TIME_CELL_CLASS = "flex w-30 shrink-0 justify-end";
</script>

{#snippet timeFields(limit: DistractionsUsageLimit, name: string, dayRequired: boolean)}
  {@const week = limit.minutesPerWeek ?? null}
  <div class={TIME_CELL_CLASS}>
    <WelcomeLimitTimeField
      minutes={limit.minutesPerDay}
      label={t("vaultSetup.ownLimits.timeFor", name)}
      optional={!dayRequired && week !== null}
      onChange={(minutes) => onTimeChange(limit.id, "day", minutes)}
    />
  </div>
  <div class={TIME_CELL_CLASS}>
    <WelcomeLimitTimeField
      minutes={week}
      label={t("vaultSetup.ownLimits.weeklyTimeFor", name)}
      period="week"
      optional={limit.minutesPerDay !== null}
      onChange={(minutes) => onTimeChange(limit.id, "week", minutes)}
    />
  </div>
{/snippet}

<!-- The headings stand over the two times of each column of rows. -->
{#snippet timeHeadings(secondColumn: boolean)}
  <div
    class={["min-w-0 items-center gap-3 pb-1 text-[0.8rem] text-muted-foreground", secondColumn ? "hidden @min-[960px]:flex" : "flex"]}
    aria-hidden="true"
  >
    <span class="min-w-0 flex-1"></span>
    <span class={[TIME_CELL_CLASS, "truncate text-right"]}>{t("vaultSetup.ownLimits.dailyTime")}</span>
    <span class={[TIME_CELL_CLASS, "truncate text-right"]}>{t("vaultSetup.ownLimits.weeklyTime")}</span>
    <span class="w-10 shrink-0"></span>
  </div>
{/snippet}

<div class="grid min-w-0 gap-x-10 @min-[960px]:grid-cols-2">
  {@render timeHeadings(false)}
  {@render timeHeadings(true)}
  {#each rows as { category, limit } (category.id)}
    {@const enabled = limitsEnabled && limit?.enabled === true}
    <div class={ROW_CLASS}>
      <span
        class="size-2 shrink-0 rounded-full"
        style:background-color={getEventColor(category.color, theme.current).bg}
        aria-hidden="true"
      ></span>
      <span class="min-w-0 flex-1 truncate text-sm text-foreground">{category.name}</span>
      {#if limit && enabled}{@render timeFields(limit, category.name, true)}{/if}
      <Switch checked={enabled} ariaLabel={category.name} onChange={(next) => onCategoryEnabled(category.id, next)} />
    </div>
  {/each}
  {#each groups as limit (limit.id)}
    {@const enabled = limitsEnabled && limit.enabled}
    <div class={ROW_CLASS}>
      <button
        type="button"
        class="flex min-w-0 flex-1 flex-col rounded-md text-left hover:underline"
        aria-haspopup="dialog"
        aria-label={t("settings.distractions.shared.edit", limit.name)}
        onclick={() => onOpenGroup(limit)}
      >
        <span class="max-w-full truncate text-sm text-foreground">{limit.name}</span>
        <span class="max-w-full truncate text-[0.8rem] text-muted-foreground">{sourcesLabel(limit)}</span>
      </button>
      {#if enabled}{@render timeFields(limit, limit.name, false)}{/if}
      <Switch checked={enabled} ariaLabel={limit.name} onChange={(next) => onGroupEnabled(limit.id, next)} />
    </div>
  {/each}
</div>

<button type="button" class={[SETTINGS_SECONDARY_BUTTON_CLASS, "self-start"]} aria-haspopup="dialog" onclick={() => onOpenGroup(null)}>
  <Plus size={13} strokeWidth={2.25} />
  {t("vaultSetup.ownLimits.newLimit")}
</button>
