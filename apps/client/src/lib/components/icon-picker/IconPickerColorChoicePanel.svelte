<script lang="ts">
  import type { Snippet } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import type { IconPickerColor } from "$lib/projects/icons/picker";
  import type { ProjectLucideIconNode } from "$lib/projects/icons/lucide-catalog.generated";
  import { serializeProjectIcon } from "$lib/projects/icons/values";
  import type { Theme } from "$lib/themes";
  import { portal } from "$lib/utils/portal";
  import LucideNodeIcon from "./LucideNodeIcon.svelte";
  import ProjectIcon from "$lib/components/projects/ProjectIcon.svelte";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";

  /** Asks for a color for the icon just chosen: the automatic color with a preview of the icon, then the palette. */
  let {
    rootElement = $bindable<HTMLElement | undefined>(),
    style,
    portalTarget = "body",
    label,
    slug = "",
    iconNode = null,
    preview,
    disabled = false,
    selected = null,
    theme,
    iconColorLabel,
    automaticIconColor,
    automaticLabel,
    touch = false,
    onSelect,
  }: {
    rootElement?: HTMLElement;
    style: string;
    /** Where the panel is portaled; a picker nested in another floating surface keeps its panels inside it. */
    portalTarget?: HTMLElement | string;
    label: string;
    slug?: string;
    iconNode?: readonly ProjectLucideIconNode[] | null;
    /** Draws the automatic choice's preview in place of the icon. */
    preview?: Snippet<[IconPickerColor]>;
    disabled?: boolean;
    /** The color the chooser currently uses, marked with a check. */
    selected?: IconPickerColor | null;
    theme: Theme;
    iconColorLabel: (color: IconPickerColor) => string;
    automaticIconColor: string;
    automaticLabel: string;
    /** Uses swatches sized for touch. */
    touch?: boolean;
    onSelect: (color: IconPickerColor) => void;
  } = $props();
</script>

<div
  bind:this={rootElement}
  use:portal={portalTarget}
  class="surface-floating fixed z-100 overflow-y-auto p-2"
  {style}
  role="dialog"
  data-app-floating-surface
  aria-label={label}
>
  <button
    type="button"
    {disabled}
    class="menu-item"
    aria-label={automaticLabel}
    aria-pressed={selected === "default"}
    data-app-tooltip-disabled="true"
    onclick={(event) => {
      event.stopPropagation();
      onSelect("default");
    }}
  >
    <span
      class="flex size-5.5 shrink-0 items-center justify-center"
      style={`color: ${automaticIconColor};`}
    >
      {#if preview}
        {@render preview("default")}
      {:else if iconNode}
        <LucideNodeIcon {iconNode} size={16} strokeWidth={1.75} />
      {:else}
        <ProjectIcon
          name={serializeProjectIcon({ kind: "lucide", slug, color: "default" })}
          size={16}
          strokeWidth={1.75}
        />
      {/if}
    </span>
    <span class="min-w-0 flex-1 truncate">{automaticLabel}</span>
    {#if selected === "default"}<Check size={12} strokeWidth={2.5} class="shrink-0" aria-hidden="true" />{/if}
  </button>
  <div class="mt-1 px-1 pb-1">
    <ColorSwatchGrid
      selected={selected === "default" ? null : selected}
      {theme}
      {label}
      swatchLabel={(color) => iconColorLabel(color)}
      {touch}
      {disabled}
      onSelect={(color) => onSelect(color)}
    />
  </div>
</div>
