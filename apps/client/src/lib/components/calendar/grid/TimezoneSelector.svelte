<!--
  @component
  The timezone labels over the hour column. They open the panel that adds, removes, and orders timezones, which loads on
  its first open.
-->
<script lang="ts">
  import { getTimezoneInfo } from "$lib/calendar/utils";
  import type { TimezoneAbbrMode } from "$lib/calendar/utils";
  import DeferredDialog from "$lib/components/ui/DeferredDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  let {
    timezones,
    timezoneCount = 1,
    abbrMode = "acronym" as TimezoneAbbrMode,
    onAdd,
    onRemove,
    onReorder,
    onAbbrModeChange,
  }: {
    timezones: string[];
    timezoneCount?: number;
    abbrMode?: TimezoneAbbrMode;
    onAdd: (tz: string) => void;
    onRemove: (index: number) => void;
    onReorder?: (from: number, to: number) => void;
    onAbbrModeChange?: (mode: TimezoneAbbrMode) => void;
  } = $props();

  const { t } = getLocalization();
  let open = $state(false);
  let triggerEl: HTMLButtonElement | undefined = $state();

  function triggerLabel(info: ReturnType<typeof getTimezoneInfo>): string {
    if (abbrMode === "acronym") return info.acronym;
    if (abbrMode === "utc") return info.numericOffset;
    return info.columnAbbr;
  }

  function close(source: "keyboard" | "pointer"): void {
    open = false;
    if (source === "keyboard") requestAnimationFrame(() => triggerEl?.focus());
  }
</script>

<!-- Trigger: subgrid keeps each label aligned under its column's hour ticks. -->
<button
  bind:this={triggerEl}
  type="button"
  class="timezone-trigger relative z-1 grid cursor-pointer self-stretch rounded bg-(--cal-bg) text-[0.866667rem] transition-colors hover:bg-accent"
  style="color: var(--foreground); grid-column: span {timezoneCount}; grid-template-columns: subgrid;"
  onclick={() => { open = !open; }}
  aria-haspopup="dialog"
  aria-expanded={open}
  aria-label={t("calendar.timezone.title")}
>
  {#each timezones as tz}
    {@const info = getTimezoneInfo(tz)}
    <span class="flex items-center justify-center">
      {triggerLabel(info)}
    </span>
  {/each}
</button>

{#if open && triggerEl}
  <DeferredDialog
    load={() => import("./TimezoneSelectorPanel.svelte")}
    dialogProps={{ trigger: triggerEl, timezones, abbrMode, onAdd, onRemove, onReorder, onAbbrModeChange, onClose: close }}
    label={t("calendar.timezone.title")}
    onClose={() => close("pointer")}
  />
{/if}

<style>
  :global(html[data-focus-intent="keyboard"]) .timezone-trigger:focus {
    outline: none;
    box-shadow: inset 0 0 0 2px var(--ring);
  }
</style>
