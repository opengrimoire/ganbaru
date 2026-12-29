<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Plus from "@lucide/svelte/icons/plus";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { splitDistractionsLimitMinutes, type DistractionsUsageLimit } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { ONBOARDING_SECONDARY_BUTTON_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeLimitTimePicker from "./WelcomeLimitTimePicker.svelte";
  import type { WelcomeOwnLimitsListProps } from "./welcome-own-limits";

  /**
   * The daily limits as a phone shows them: rows with a switch, and beside the switch of a limit that is on, a button
   * with its time that opens the time in a sheet. Tapping the name of a category flips its switch.
   */
  let {
    rows,
    groups,
    limitsEnabled,
    timeLabel,
    sourcesLabel,
    onCategoryEnabled,
    onGroupEnabled,
    onMinutesChange,
    onOpenGroup,
    root = "body",
  }: WelcomeOwnLimitsListProps & {
    /** Where the sheet is drawn, for a host that covers the page with a layer of its own. */
    root?: HTMLElement | "body";
  } = $props();

  const { t } = getLocalization();

  /** The category limit whose time the sheet edits, with the time picked so far, or `null` while it is closed. */
  let editing = $state.raw<{ limit: DistractionsUsageLimit; name: string; minutes: number | null } | null>(null);

  /** The time the button of a limit shows: the daily time alone, or the weekly time with its period. */
  function buttonTime(limit: DistractionsUsageLimit): string {
    if (limit.minutesPerDay === null) return timeLabel(limit);
    const { hours, minutes } = splitDistractionsLimitMinutes(limit.minutesPerDay);
    return t("vaultSetup.ownLimits.time", hours, minutes);
  }

  /** Opens the time of a limit: the sheet for a daily time, and the whole limit for a weekly one. */
  function openTime(limit: DistractionsUsageLimit, name: string): void {
    if (limit.minutesPerDay === null) onOpenGroup(limit);
    else editing = { limit, name, minutes: limit.minutesPerDay };
  }

  /** Closes the sheet and applies the picked time, however the sheet was closed. */
  function closeSheet(): void {
    const closed = editing;
    editing = null;
    if (closed && closed.minutes !== null && closed.minutes !== closed.limit.minutesPerDay) {
      onMinutesChange(closed.limit.id, closed.minutes);
    }
  }
</script>

{#snippet row(
  name: string,
  detail: string,
  limit: DistractionsUsageLimit | null,
  enabled: boolean,
  opensDialog: boolean,
  onPress: () => void,
  onEnabledChange: (enabled: boolean) => void,
)}
  <div class="flex min-w-0 items-center gap-3 pr-4">
    <button
      type="button"
      class="flex min-h-14 min-w-0 flex-1 flex-col justify-center py-2 pl-4 text-left active:bg-accent"
      aria-haspopup={opensDialog ? "dialog" : undefined}
      onclick={onPress}
    >
      <span class="max-w-full truncate text-base text-foreground">{name}</span>
      {#if detail}<span class="max-w-full truncate text-sm text-muted-foreground">{detail}</span>{/if}
    </button>
    {#if limit && enabled}
      <button
        type="button"
        class="inline-flex min-h-9 shrink-0 items-center gap-1 rounded-md border border-border bg-background pr-2 pl-3 text-sm font-medium text-foreground tabular-nums active:bg-accent"
        aria-haspopup="dialog"
        aria-label={`${t("vaultSetup.ownLimits.timeFor", name)} ${buttonTime(limit)}`}
        onclick={() => openTime(limit, name)}
      >
        {buttonTime(limit)}
        <ChevronDown size={16} strokeWidth={2} class="text-muted-foreground" />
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
  <BottomSheet label={t("vaultSetup.ownLimits.timeFor", edited.name)} {root} onClose={closeSheet}>
    <div class="flex flex-col gap-4 px-5 pt-1 pb-5">
      <h2 class="truncate text-[1rem] font-semibold text-foreground">{edited.name}</h2>
      <WelcomeLimitTimePicker
        minutes={edited.minutes}
        label={t("vaultSetup.ownLimits.timeFor", edited.name)}
        onChange={(minutes) => { editing = { ...edited, minutes }; }}
      />
      <button type="button" class={[SETTINGS_PRIMARY_BUTTON_CLASS, "h-11 w-full"]} onclick={closeSheet}>
        {t("settings.distractions.apps.done")}
      </button>
    </div>
  </BottomSheet>
{/if}
