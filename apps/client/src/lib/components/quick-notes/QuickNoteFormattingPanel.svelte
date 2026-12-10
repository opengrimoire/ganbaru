<!--
  @component
  The desktop Quick notes editor's text formatting: a footer button that opens a row of formatting controls in the
  empty space the editor keeps above its footer, painted in the note color. Pressing the controls keeps the editor's
  focus and selection, and the row stays open while the pointer selects text in the elements named by `inside`.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { tick } from "svelte";
  import Baseline from "@lucide/svelte/icons/baseline";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { portal } from "$lib/utils/portal";

  let {
    buttonClass,
    surfaceStyle,
    host,
    inside = [],
    open = $bindable(false),
    children,
  }: {
    buttonClass: string;
    /** Inline style that paints the row, such as the note color from `sheetSurfaceStyle`. */
    surfaceStyle: string;
    /** The positioned element whose bottom edge the row sits on, the scroll area of the note. */
    host: HTMLElement | null;
    /** Elements where a pointer press leaves the row open, such as the note body. */
    inside?: readonly (HTMLElement | null)[];
    /** Whether the row shows, bindable so the editor leaves Escape to the row while it does. */
    open?: boolean;
    /** The formatting controls. */
    children: Snippet;
  } = $props();

  const { t } = getLocalization();
  let button = $state<HTMLButtonElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  const label = $derived(t("quickNotes.editor.formatting"));

  /** Closes the row; `refocus` returns focus to the button, as a keyboard dismissal expects. */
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
    // A keyboard press moves focus into the row; a pointer press leaves it in the note.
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
    const outside = (event: PointerEvent): void => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (![panel, button, ...inside].some((owner) => owner?.contains(target))) close();
    };
    window.addEventListener("keydown", escape, true);
    window.addEventListener("pointerdown", outside, true);
    return () => {
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("pointerdown", outside, true);
    };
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

{#if open && host}
  <!-- The row paints in the note color, an exception to the theme popover colors recorded in the UI foundations. -->
  <div
    bind:this={panel}
    use:portal={host}
    class="surface-floating absolute right-2.5 bottom-1 left-2.5 z-10 flex w-fit items-center gap-0.5 overflow-x-auto p-1 sm:right-4 sm:left-4"
    style={surfaceStyle}
    role="toolbar"
    aria-label={label}
  >
    {@render children()}
  </div>
{/if}
