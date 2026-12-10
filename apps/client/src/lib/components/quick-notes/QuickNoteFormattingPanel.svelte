<!--
  @component
  The desktop Quick notes editor's text formatting: a footer button that opens a row of formatting controls floating
  above it, painted in the note color. Pressing the controls keeps the editor's focus and selection, and the panel
  stays open while the pointer selects text in the elements named by `inside`.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { tick } from "svelte";
  import Baseline from "@lucide/svelte/icons/baseline";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";

  let {
    buttonClass,
    surfaceStyle,
    inside = [],
    open = $bindable(false),
    children,
  }: {
    buttonClass: string;
    /** Inline style that paints the panel, such as the note color from `sheetSurfaceStyle`. */
    surfaceStyle: string;
    /** Elements where a pointer press leaves the panel open, such as the note body. */
    inside?: readonly (HTMLElement | null)[];
    /** Whether the panel shows, bindable so the editor leaves Escape to the panel while it does. */
    open?: boolean;
    /** The formatting controls. */
    children: Snippet;
  } = $props();

  const { t } = getLocalization();
  let button = $state<HTMLButtonElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  const label = $derived(t("quickNotes.editor.formatting"));

  /** Closes the panel; `refocus` returns focus to the button, as a keyboard dismissal expects. */
  function close(refocus = false): void {
    open = false;
    if (refocus) void tick().then(() => button?.focus());
  }

  async function toggle(event: MouseEvent): Promise<void> {
    if (open) {
      close();
      return;
    }
    open = true;
    // A keyboard press moves focus into the panel; a pointer press leaves it in the note.
    if (event.detail !== 0) return;
    await tick();
    panel?.querySelector<HTMLButtonElement>("button:not([disabled])")?.focus();
  }

  $effect(() => {
    if (!open) return;
    const escape = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      close(panel?.contains(document.activeElement) ?? false);
    };
    window.addEventListener("keydown", escape, true);
    return () => window.removeEventListener("keydown", escape, true);
  });
</script>

<button
  bind:this={button}
  type="button"
  class={buttonClass}
  aria-label={label}
  title={label}
  aria-expanded={open}
  onpointerdown={(event) => event.preventDefault()}
  onclick={(event) => void toggle(event)}
><Baseline class="size-4" strokeWidth={1.5} aria-hidden="true" /></button>

{#if open}
  <!-- The panel paints in the note color, an exception to the theme popover colors recorded in the UI foundations. -->
  <div
    bind:this={panel}
    use:portal
    use:anchoredPopover={{ anchor: button ?? undefined, inside: inside.map((element) => element ?? undefined), onOutside: () => close() }}
    class="surface-floating fixed z-90 flex items-center gap-0.5 overflow-x-auto p-1"
    style={surfaceStyle}
    role="toolbar"
    aria-label={label}
    data-app-floating-surface
  >
    {@render children()}
  </div>
{/if}
