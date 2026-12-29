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

  /** The daily limits as a computer shows them: compact rows in two columns, with the time typed in the row. */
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
  }: WelcomeOwnLimitsListProps = $props();

  const { t } = getLocalization();
  const theme = getTheme();

  const ROW_CLASS = "flex min-h-12 min-w-0 items-center gap-3 border-b border-border py-1.5";
</script>

{#snippet timeField(limit: DistractionsUsageLimit, name: string)}
  <WelcomeLimitTimeField
    minutes={limit.minutesPerDay}
    label={t("vaultSetup.ownLimits.timeFor", name)}
    onChange={(minutes) => { if (minutes !== null) onMinutesChange(limit.id, minutes); }}
  />
{/snippet}

<div class="grid min-w-0 gap-x-12 @min-[760px]:grid-cols-2">
  {#each rows as { category, limit } (category.id)}
    {@const enabled = limitsEnabled && limit?.enabled === true}
    <div class={ROW_CLASS}>
      <span
        class="size-2 shrink-0 rounded-full"
        style:background-color={getEventColor(category.color, theme.current).bg}
        aria-hidden="true"
      ></span>
      <span class="min-w-0 flex-1 truncate text-sm text-foreground">{category.name}</span>
      {#if limit && enabled}{@render timeField(limit, category.name)}{/if}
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
      {#if enabled}
        {#if limit.minutesPerDay !== null}
          {@render timeField(limit, limit.name)}
        {:else}
          <span class="shrink-0 text-[0.8rem] text-muted-foreground">{timeLabel(limit)}</span>
        {/if}
      {/if}
      <Switch checked={enabled} ariaLabel={limit.name} onChange={(next) => onGroupEnabled(limit.id, next)} />
    </div>
  {/each}
</div>

<button type="button" class={[SETTINGS_SECONDARY_BUTTON_CLASS, "self-start"]} aria-haspopup="dialog" onclick={() => onOpenGroup(null)}>
  <Plus size={13} strokeWidth={2.25} />
  {t("vaultSetup.ownLimits.newLimit")}
</button>
