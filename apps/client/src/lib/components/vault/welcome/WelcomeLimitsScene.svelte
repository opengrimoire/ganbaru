<script lang="ts" module>
  /** The height of the limit's card, in logical pixels: its name, its two times with their bars, and its sources. */
  export const LIMITS_HEADER_H = 124;
</script>

<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Pencil from "@lucide/svelte/icons/pencil";
  import { getEventColor } from "$lib/calendar/utils";
  import {
    DISTRACTIONS_SOURCE_COLOR_ORDER,
    distractionsLimitCategoryOptions,
    distractionsUsageServiceSlots,
    type DistractionsCategoryId,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import {
    LIMITS_BUDGET_MINUTES,
    LIMITS_CURSOR,
    LIMITS_TOUCH,
    LIMITS_WEEK_MINUTES,
    limitsBrowser,
    limitsNotice,
    limitsPan,
    limitsPhoneApp,
    limitsServices,
  } from "$lib/vault/welcome-limits-scene";
  import WelcomeBlockerBrowser from "./WelcomeBlockerBrowser.svelte";
  import WelcomeBlockerPhone from "./WelcomeBlockerPhone.svelte";
  import WelcomeBlockerStage from "./WelcomeBlockerStage.svelte";

  /**
   * One frame of the welcome scene on limits: the social media limit, drawn as Settings lists it with a daily and a
   * weekly time, above a laptop's browser and a phone. Time on Y's website and on Egogram's app fills both bars. Below
   * them, the limit names its category until something in it is used, then each source from its first use, in the color
   * Settings gives it. Once the day runs out, every site and app of the limit is blocked, however often they are opened
   * again. Every style is a function of `elapsed`.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const { t } = getLocalization();
  const theme = getTheme();

  const CATEGORY_ID: DistractionsCategoryId = "social-media";

  const category = $derived(distractionsLimitCategoryOptions([], (key) => t(key)).find((option) => option.id === CATEGORY_ID));
  const categoryColor = $derived(category?.color ?? DISTRACTIONS_SOURCE_COLOR_ORDER[0]);
  const services = $derived(limitsServices(elapsed));
  const slots = $derived(
    distractionsUsageServiceSlots(
      services.map((service) => service.key),
      DISTRACTIONS_SOURCE_COLOR_ORDER.length,
      new Set([DISTRACTIONS_SOURCE_COLOR_ORDER.indexOf(categoryColor)]),
    ),
  );
  const segments = $derived(
    services.map((service) => ({
      key: service.key,
      label: service.label,
      minutes: service.usedSeconds / 60,
      color: getEventColor(DISTRACTIONS_SOURCE_COLOR_ORDER[slots.get(service.key) ?? 0], theme.current).bg,
    })),
  );
  const usedMinutes = $derived(segments.reduce((total, segment) => total + segment.minutes, 0));
  const sources = $derived(
    segments.length > 0
      ? segments
      : [{ key: CATEGORY_ID, label: category?.name ?? "", color: getEventColor(categoryColor, theme.current).bg }],
  );
  const budgets = $derived([
    { minutes: LIMITS_BUDGET_MINUTES, period: t("settings.distractions.limits.today") },
    { minutes: LIMITS_WEEK_MINUTES, period: t("settings.distractions.limits.thisWeek") },
  ]);

  /** Minutes of use as Settings shows them, in hours and minutes. */
  function usageLabel(minutes: number): string {
    if (minutes < 60) return `${minutes}m`;
    const hours = Math.floor(minutes / 60);
    const rest = minutes % 60;
    return rest > 0 ? `${hours}h ${rest}m` : `${hours}h`;
  }
</script>

<WelcomeBlockerStage {width} {height} headerHeight={LIMITS_HEADER_H} pan={limitsPan(elapsed)}>
  {#snippet header()}
    <div
      class="flex w-full max-w-80 flex-col justify-between rounded-xl border border-border bg-background px-3 py-2"
      style:height={`${LIMITS_HEADER_H}px`}
    >
      <div class="flex h-5 min-w-0 items-center gap-1.5">
        <span class="min-w-0 flex-1 truncate text-[12px]">{category?.name}</span>
        <span class="flex h-5 shrink-0 items-center gap-1 rounded-md border border-border bg-card px-2 text-[10px] dark:bg-transparent">
          <Check size={10} strokeWidth={2.25} class="shrink-0" aria-hidden="true" />
          {t("settings.distractions.shared.enabled")}
        </span>
        <span class="grid size-5 shrink-0 place-items-center rounded-md border border-border bg-card dark:bg-transparent">
          <Pencil size={10} strokeWidth={2} aria-hidden="true" />
        </span>
      </div>
      {#each budgets as budget (budget.period)}
        <div class="flex flex-col gap-1">
          <span class="truncate text-[10.5px] leading-3.5 text-muted-foreground tabular-nums">
            {t(
              "settings.distractions.limits.usedOfLimit",
              usageLabel(Math.floor(usedMinutes)),
              usageLabel(budget.minutes),
              budget.period,
            )}
          </span>
          <div class="flex h-1.5 overflow-hidden rounded-full bg-muted">
            {#each segments as segment (segment.key)}
              <span
                class="h-full first:rounded-l-full last:rounded-r-full"
                style:width={`${(segment.minutes / budget.minutes) * 100}%`}
                style:background-color={segment.color}
              ></span>
            {/each}
          </div>
        </div>
      {/each}
      <div class="flex h-5 gap-1.5 text-[10px]">
        {#each sources as source (source.key)}
          <span class="inline-flex items-center gap-1.5 rounded-full border border-border px-2">
            <span class="size-1.5 rounded-full" style:background-color={source.color}></span>
            {source.label}
          </span>
        {/each}
      </div>
    </div>
  {/snippet}
  {#snippet browser(browserWidth)}
    <WelcomeBlockerBrowser frame={limitsBrowser(elapsed)} width={browserWidth} cursor={LIMITS_CURSOR} {elapsed} />
  {/snippet}
  {#snippet phone(phoneWidth, phoneHeight)}
    <WelcomeBlockerPhone
      width={phoneWidth}
      height={phoneHeight}
      app={limitsPhoneApp(elapsed)}
      notice={limitsNotice(elapsed)}
      touch={LIMITS_TOUCH}
      {elapsed}
    />
  {/snippet}
</WelcomeBlockerStage>
