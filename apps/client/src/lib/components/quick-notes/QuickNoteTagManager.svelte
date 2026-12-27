<script lang="ts">
  import { tick } from "svelte";
  import Palette from "@lucide/svelte/icons/palette";
  import Plus from "@lucide/svelte/icons/plus";
  import TagPlus from "@lucide/svelte/icons/tag-plus";
  import type { EventColor } from "$lib/calendar/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { pickQuickNoteTagColor } from "$lib/quick-notes/tags";
  import { QUICK_NOTE_TAG_LIMIT, type QuickNoteBackground, type QuickNoteTag } from "$lib/quick-notes/types";
  import type { Theme } from "$lib/themes";
  import QuickNoteColorPicker from "./QuickNoteColorPicker.svelte";
  import QuickNoteTagNameInput from "./QuickNoteTagNameInput.svelte";
  import QuickNoteTagCreateDialog from "$lib/components/quick-notes/QuickNoteTagCreateDialog.svelte";

  /**
   * Adds a tag. A button gives way to a name field in the tag's color, as a chip at the end of the tag row or as a row
   * under a list of tags. On phones the button opens a dialog.
   */
  let {
    tagCount,
    usedColors,
    defaultColor,
    theme,
    onCreate,
    mobileLayout = false,
    presentation = "chip",
    buttonClass = "",
    creating = $bindable(false),
  }: {
    tagCount: number;
    /** Colors existing tags use, which a new tag avoids while others are free. */
    usedColors: readonly EventColor[];
    /** Color of untagged notes, which a new tag avoids. */
    defaultColor: EventColor;
    theme: Theme;
    /** Creates the tag, or rejects with an error whose message is shown. */
    onCreate: (name: string, color: EventColor, background: QuickNoteBackground | null) => Promise<QuickNoteTag>;
    mobileLayout?: boolean;
    /** Whether the control is a chip in the tag row or a full row of a menu. */
    presentation?: "chip" | "row";
    /** Class of the icon button that starts a new tag, so it matches the toolbar it sits in; a row has its own. */
    buttonClass?: string;
    /** Whether the desktop name field for a new tag is showing in place of the button. */
    creating?: boolean;
  } = $props();

  const { t } = getLocalization();
  /** Whether the phone dialog that names a new tag is open. */
  let createDialogOpen = $state(false);
  let input = $state<HTMLInputElement | null>(null);
  let createButton = $state<HTMLButtonElement | null>(null);
  let name = $state("");
  let color = $state<EventColor>(0);
  let background = $state<QuickNoteBackground | null>(null);
  let paletteOpen = $state(false);
  let busy = $state(false);
  let error = $state("");
  const colors = $derived(getQuickNoteColor(color, theme));

  async function begin(): Promise<void> {
    if (tagCount >= QUICK_NOTE_TAG_LIMIT) return;
    if (mobileLayout) {
      createDialogOpen = true;
      return;
    }
    creating = true;
    name = "";
    color = pickQuickNoteTagColor(usedColors, defaultColor);
    background = null;
    error = "";
    await tick();
    input?.focus();
  }

  async function create(): Promise<void> {
    const value = name.trim();
    if (!value || busy || tagCount >= QUICK_NOTE_TAG_LIMIT) return;
    busy = true;
    error = "";
    try {
      await onCreate(value, color, background);
      name = "";
      creating = false;
    } catch (cause: unknown) {
      error = userErrorMessage(cause, t("quickNotes.tag.saveFailed"));
    } finally {
      busy = false;
    }
    // The input is disabled while saving, so it can take focus back only once busy clears.
    if (!error) return;
    await tick();
    input?.focus();
  }

  function cancel(restoreFocus = false): void {
    if (busy) return;
    creating = false;
    name = "";
    error = "";
    if (restoreFocus) void tick().then(() => createButton?.focus());
  }

</script>

<div class="flex shrink-0">
  {#if creating}
    <QuickNoteTagNameInput
      bind:value={name}
      bind:input
      label={t("quickNotes.tag.namePlaceholder")}
      placeholder={t("quickNotes.tag.namePlaceholder")}
      {error}
      {busy}
      {colors}
      fill={presentation === "row"}
      onInput={() => { error = ""; }}
      onSubmit={() => void create()}
      onCancel={() => cancel(true)}
      onBlur={() => { if (!busy && !paletteOpen) cancel(); }}
    >
      {#snippet leading()}
        <!-- The palette opens from inside the name input, so the user can pick the tag color and background before saving it. -->
        <QuickNoteColorPicker
          bind:open={paletteOpen}
          {color}
          {background}
          {theme}
          label={t("quickNotes.tag.appearance")}
          buttonClass="-ml-1 flex size-5 shrink-0 items-center justify-center rounded-sm hover:bg-current/15"
          onSelect={(next) => { color = next; }}
          onSelectBackground={(next) => { background = next; }}
          onClosed={() => input?.focus()}
        >
          {#snippet trigger()}<Palette class="size-3.5" strokeWidth={1.5} aria-hidden="true" />{/snippet}
        </QuickNoteColorPicker>
      {/snippet}
    </QuickNoteTagNameInput>
  {:else if tagCount < QUICK_NOTE_TAG_LIMIT && presentation === "row"}
    <button bind:this={createButton} type="button" class="menu-item justify-center" onclick={() => void begin()}>
      <Plus class="size-3.5 shrink-0" strokeWidth={1.5} aria-hidden="true" />
      <span class="truncate">{t("quickNotes.tag.new")}</span>
    </button>
  {:else if tagCount < QUICK_NOTE_TAG_LIMIT}
    <button
      bind:this={createButton}
      type="button"
      class={buttonClass}
      aria-label={t("quickNotes.tag.add")}
      title={t("quickNotes.tag.add")}
      onclick={() => void begin()}
    >
      {#if mobileLayout}
        <TagPlus class="size-5" strokeWidth={1.5} aria-hidden="true" />
      {:else}
        <Plus class="size-3.5" strokeWidth={1.5} aria-hidden="true" />
      {/if}
    </button>
  {/if}
</div>

{#if createDialogOpen}
  <QuickNoteTagCreateDialog
    initialColor={pickQuickNoteTagColor(usedColors, defaultColor)}
    {theme}
    {onCreate}
    onClose={() => { createDialogOpen = false; void tick().then(() => createButton?.focus()); }}
  />
{/if}
