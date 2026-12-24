<script lang="ts" module>
  /** Volume change per slider step in the Focus menu. */
  export const POMODORO_MENU_VOLUME_STEP = 0.05;
</script>

<script lang="ts">
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * The Focus menu's volume row: a label and a compact slider whose fill shows the volume. Without `onchange` the row
   * only depicts a volume and stays out of the tab order.
   */
  let {
    value,
    max,
    onchange,
  }: {
    value: number;
    max: number;
    onchange?: (value: number) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const percent = (volume: number): string =>
    formatNumber(localization.locale, max > 0 ? volume / max : 0, { style: "percent", maximumFractionDigits: 0 });
  /** The widest label the slider can show, kept invisible so the slider does not move as the digit count changes. */
  const widestLabel = $derived(t("titleBar.music.volumeWithPercent", percent(max)));
  const progress = $derived(max > 0 ? `${Math.min(100, Math.max(0, (value / max) * 100))}%` : "0%");
</script>

<div class="flex min-h-(--panel-row-height) items-center gap-3 px-2 text-foreground">
  <span class="grid shrink-0 tabular-nums">
    <span class="col-start-1 row-start-1">{t("titleBar.music.volumeWithPercent", percent(value))}</span>
    <span class="invisible col-start-1 row-start-1" aria-hidden="true">{widestLabel}</span>
  </span>
  <input
    type="range"
    min="0"
    {max}
    step={POMODORO_MENU_VOLUME_STEP}
    {value}
    class="pomodoro-menu-volume-slider sound-slider min-w-0 flex-1"
    style={`--sound-slider-end: ${progress};`}
    aria-label={t("titleBar.music.volumeLabel")}
    tabindex={onchange ? undefined : -1}
    oninput={(event) => { onchange?.(Number(event.currentTarget.value)); }}
  />
</div>

<style>
  .pomodoro-menu-volume-slider {
    --sound-slider-track-height: 0.125rem;
    --sound-slider-fill-color: color-mix(in srgb, var(--foreground) 58%, transparent);
    --sound-slider-track-color: color-mix(in srgb, var(--foreground) 18%, transparent);
  }
</style>
