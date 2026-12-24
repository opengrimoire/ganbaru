<!--
  @component
  The phone dialog that names a new Quick notes tag and picks its color and background. A centered dialog keeps the
  name field above the keyboard, which an inline field in a sheet or the tag row cannot. It takes the Quick notes panel
  color, like the tag picker sheet it opens over.
-->
<script lang="ts">
  import { tick } from "svelte";
  import type { EventColor } from "$lib/calendar/types";
  import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
  import { swatchGridFillMaxWidthRem, swatchGridMaxColumns } from "$lib/color/swatch-grid";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import PickerDialog from "$lib/components/ui/PickerDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { QUICK_NOTE_TAG_NAME_MAX_CHARS, type QuickNoteBackground, type QuickNoteTag } from "$lib/quick-notes/types";
  import type { Theme } from "$lib/themes";
  import QuickNoteBackgroundGrid from "./QuickNoteBackgroundGrid.svelte";

  let {
    initialColor,
    theme,
    onCreate,
    onCreated,
    onClose,
  }: {
    /** Color the new tag starts with, picked to differ from existing tags. */
    initialColor: EventColor;
    theme: Theme;
    /** Creates the tag, or rejects with an error whose message is shown. */
    onCreate: (name: string, color: EventColor, background: QuickNoteBackground | null) => Promise<QuickNoteTag>;
    /** Receives the created tag; the dialog closes through `onClose` afterward. */
    onCreated?: (tag: QuickNoteTag) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let name = $state("");
  // The dialog opens fresh for each new tag, so the starting color is read once.
  // svelte-ignore state_referenced_locally
  let color = $state<EventColor>(initialColor);
  let background = $state<QuickNoteBackground | null>(null);
  let busy = $state(false);
  let error = $state("");
  let input = $state<HTMLInputElement | null>(null);
  /** Whether the dialog is still open, so a save that outlives it applies nothing. */
  let mounted = true;
  const colors = $derived(getQuickNoteColor(color, theme));
  const swatchWidthRem = swatchGridFillMaxWidthRem(swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length));

  $effect(() => () => { mounted = false; });

  function focusOnMount(node: HTMLInputElement): void {
    node.focus();
  }

  async function submit(): Promise<void> {
    const value = name.trim();
    if (!value || busy) return;
    busy = true;
    error = "";
    let created: QuickNoteTag | null = null;
    try {
      created = await onCreate(value, color, background);
    } catch (cause: unknown) {
      error = userErrorMessage(cause, t("quickNotes.tag.saveFailed"));
    } finally {
      busy = false;
    }
    if (!mounted) return;
    if (created) {
      onCreated?.(created);
      onClose();
      return;
    }
    // The input is disabled while saving, so it takes focus back only once busy clears.
    await tick();
    input?.focus();
  }

  function close(): void {
    if (!busy) onClose();
  }
</script>

<PickerDialog label={t("quickNotes.tag.new")} surface="var(--cal-bg)" onClose={close}>
  <form class="flex flex-col gap-3" onsubmit={(event) => { event.preventDefault(); void submit(); }}>
    <h2 class="text-base font-semibold">{t("quickNotes.tag.new")}</h2>
    <label class="field flex min-h-12 min-w-0 items-center gap-2 text-base" data-invalid={error ? "" : undefined}>
      <span class="size-3 shrink-0 rounded-full border border-border" style="background-color: {colors.bg};" aria-hidden="true"></span>
      <input
        bind:this={input}
        bind:value={name}
        use:focusOnMount
        type="text"
        maxlength={QUICK_NOTE_TAG_NAME_MAX_CHARS}
        class="field-bare"
        placeholder={t("quickNotes.tag.namePlaceholder")}
        aria-label={t("quickNotes.tag.namePlaceholder")}
        aria-invalid={error ? "true" : undefined}
        enterkeyhint="done"
        disabled={busy}
        oninput={() => { error = ""; }}
      />
    </label>
    {#if error}<p class="text-panel-detail text-destructive" role="alert">{error}</p>{/if}
    <div class="flex flex-col items-center gap-2">
      <ColorSwatchGrid
        selected={color}
        {theme}
        resolveColor={getQuickNoteColor}
        label={t("quickNotes.tag.color")}
        swatchLabel={(_entry, index) => `${t("quickNotes.tag.color")} ${index + 1}`}
        touch
        fill
        onSelect={(next) => { color = next; }}
      />
      <p class="menu-label self-stretch px-0.5 pt-1">{t("quickNotes.tag.background")}</p>
      <QuickNoteBackgroundGrid selected={background} {colors} widthRem={swatchWidthRem} fill onSelect={(next) => { background = next; }} />
    </div>
    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        class="min-h-12 rounded-md border border-border px-3.5 py-2 text-sm font-medium text-foreground transition-colors active:bg-accent"
        disabled={busy}
        onclick={close}
      >{t("common.cancel")}</button>
      <button
        type="submit"
        class="min-h-12 rounded-md border border-border bg-primary px-3.5 py-2 text-sm font-medium text-primary-foreground transition-colors active:bg-primary/90 disabled:opacity-50"
        disabled={busy || name.trim() === ""}
      >{t("quickNotes.tag.create")}</button>
    </div>
  </form>
</PickerDialog>
