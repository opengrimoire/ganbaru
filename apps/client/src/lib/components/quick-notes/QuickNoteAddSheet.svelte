<!--
  @component
  The phone editor's add button: a bottom sheet that takes a photo or adds images, a drawing, or a voice recording to the note, or shows and
  hides its checkboxes, which keeps the bottom toolbar within a phone's width.
-->
<script lang="ts">
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import Brush from "@lucide/svelte/icons/brush";
  import Camera from "@lucide/svelte/icons/camera";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Plus from "@lucide/svelte/icons/plus";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  let {
    buttonClass,
    checklistShown,
    disabled = false,
    open = $bindable(false),
    onTakePhoto,
    onAddImages,
    onAddDrawing,
    onAddRecording,
    onToggleChecklist,
  }: {
    buttonClass: string;
    /** Whether the note shows checkboxes, which names the row that hides them. */
    checklistShown: boolean;
    disabled?: boolean;
    /** Whether the sheet shows, bindable so the editor leaves Escape and Back to it while it does. */
    open?: boolean;
    /** Opens the camera to add a photo, shown first when given. */
    onTakePhoto?: () => void;
    onAddImages: () => void;
    /** Opens the drawing editor for a new drawing. */
    onAddDrawing: () => void;
    /** Opens the voice recorder. */
    onAddRecording: () => void;
    onToggleChecklist: () => void;
  } = $props();

  const { t } = getLocalization();
  const label = $derived(t("quickNotes.editor.add"));

  function choose(action: () => void): void {
    open = false;
    action();
  }
</script>

<button
  type="button"
  class={buttonClass}
  {disabled}
  aria-label={label}
  title={label}
  aria-haspopup="dialog"
  aria-expanded={open}
  onclick={() => { open = !open; }}
><Plus strokeWidth={1.5} aria-hidden="true" /></button>

{#if open}
  <BottomSheet {label} onClose={() => { open = false; }}>
    <div class="surface-floating-body flex flex-col" role="menu" aria-label={label}>
      {#if onTakePhoto}
        <button type="button" role="menuitem" class="menu-item" onclick={() => choose(onTakePhoto)}>
          <Camera strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.images.takePhoto")}</span>
        </button>
      {/if}
      <button type="button" role="menuitem" class="menu-item" onclick={() => choose(onAddImages)}>
        <ImagePlus strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.images.add")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => choose(onAddDrawing)}>
        <Brush strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.drawing.add")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => choose(onAddRecording)}>
        <AudioLines strokeWidth={1.5} aria-hidden="true" /><span class="min-w-0 flex-1 truncate">{t("quickNotes.recordings.add")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => choose(onToggleChecklist)}>
        <ListChecks strokeWidth={1.5} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{checklistShown ? t("quickNotes.checklist.hide") : t("quickNotes.checklist.show")}</span>
      </button>
    </div>
  </BottomSheet>
{/if}
