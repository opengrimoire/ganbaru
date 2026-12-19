<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import { getEventColor } from "$lib/calendar/utils";
  import type { IconPickerColor } from "$lib/projects/icons/picker";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { Theme } from "$lib/themes";
  import { cn } from "$lib/utils";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";

  let {
    open = $bindable(false), color, label, askEveryTime, theme,
    automaticColor, colorLabel, onSelect, onOpen,
    onAskEveryTimeChange, disabled = false, touch = false,
  }: {
    open?: boolean;
    color: IconPickerColor;
    label: string;
    askEveryTime: boolean;
    theme: Theme;
    /** The color an automatic icon takes, shown on the automatic choice. */
    automaticColor: string;
    colorLabel: (color: IconPickerColor) => string;
    onSelect: (color: IconPickerColor) => void;
    onOpen: () => void;
    onAskEveryTimeChange: (enabled: boolean) => void;
    disabled?: boolean;
    /** Uses swatches sized for touch. */
    touch?: boolean;
  } = $props();
  const { t } = getLocalization();

  function choose(next: IconPickerColor): void {
    onSelect(next);
    open = false;
  }
</script>

<div class="relative shrink-0" data-icon-picker-inline-panel>
  <button
    type="button"
    {disabled}
    class={cn(
      "flex size-8 items-center justify-center rounded-floating-item border border-border hover:bg-accent",
      open && "bg-accent text-foreground",
    )}
    aria-label={label}
    data-app-tooltip-disabled="true"
    onclick={(event) => {
      event.stopPropagation();
      const nextOpen = !open;
      open = nextOpen;
      if (nextOpen) onOpen();
    }}
  >
    <span
      class="h-4 w-4 rounded-full border border-border"
      style={`background: ${color === "default" ? automaticColor : getEventColor(color, theme).bg};`}
    ></span>
  </button>
  {#if open}
    <div
      class="surface-floating absolute right-0 top-9 z-10 w-max max-w-[calc(100vw-1rem)] p-2"
      style="background-color: var(--icon-picker-bg); color: var(--icon-picker-text);"
    >
      <button
        type="button"
        {disabled}
        class="menu-item"
        aria-label={colorLabel("default")}
        aria-pressed={color === "default"}
        data-app-tooltip-disabled="true"
        onclick={(event) => {
          event.stopPropagation();
          choose("default");
        }}
      >
        <span
          class="size-4 shrink-0 rounded-full border border-border"
          style={`background-color: ${automaticColor};`}
          aria-hidden="true"
        ></span>
        <span class="min-w-0 flex-1 truncate">{colorLabel("default")}</span>
        {#if color === "default"}<Check size={12} strokeWidth={2.5} class="shrink-0" aria-hidden="true" />{/if}
      </button>
      <div class="mt-1 px-1">
        <ColorSwatchGrid
          selected={color === "default" ? null : color}
          {theme}
          {label}
          swatchLabel={(slot) => colorLabel(slot)}
          {touch}
          {disabled}
          onSelect={(slot) => choose(slot)}
        />
      </div>
      <div class="menu-separator" aria-hidden="true"></div>
      <div class="flex min-h-(--panel-row-height) items-center justify-between gap-2 px-2 text-foreground">
        <span class="min-w-0">{t("projects.iconPicker.askEveryTime")}</span>
        <Switch
          size="compact"
          checked={askEveryTime}
          onChange={onAskEveryTimeChange}
          ariaLabel={t("projects.iconPicker.askEveryTime")}
          {disabled}
        />
      </div>
    </div>
  {/if}
</div>
