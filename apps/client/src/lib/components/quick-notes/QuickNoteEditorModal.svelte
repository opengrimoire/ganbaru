<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Baseline from "@lucide/svelte/icons/baseline";
  import Bold from "@lucide/svelte/icons/bold";
  import CaseSensitive from "@lucide/svelte/icons/case-sensitive";
  import Heading1 from "@lucide/svelte/icons/heading-1";
  import Heading2 from "@lucide/svelte/icons/heading-2";
  import Brush from "@lucide/svelte/icons/brush";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import Italic from "@lucide/svelte/icons/italic";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pin from "@lucide/svelte/icons/pin";
  import Redo2 from "@lucide/svelte/icons/redo-2";
  import RemoveFormatting from "@lucide/svelte/icons/remove-formatting";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import X from "@lucide/svelte/icons/x";
  import {
    addQuickNoteReminder,
    createQuickNote,
    importDroppedQuickNoteImages,
    getQuickNote,
    importQuickNoteImage,
    pasteQuickNoteClipboardImage,
    pickQuickNoteImages,
    removeQuickNoteReminder,
    saveQuickNoteChecklist,
    updateQuickNote,
    QuickNoteWriteError,
  } from "$lib/api/quick-notes";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import {
    QUICK_NOTE_IMAGE_FILE_ACCEPT,
    appendQuickNoteImages,
    importQuickNoteImageFiles,
    quickNoteImageSlots,
    restoreQuickNoteImage,
  } from "$lib/quick-notes/image-import";
  import {
    clipboardImageFiles,
    clipboardMayHoldNativeImage,
    clipboardPrefersImages,
  } from "$lib/utils/clipboard-images";
  import type { EventColor } from "$lib/calendar/types";
  import {
    notesPlainTextFromEditableRoot,
    notesTextSelectionFromEditableRoot,
    restoreNotesEditableSelection,
  } from "$lib/notes/editor/selection";
  import Notice from "$lib/components/ui/Notice.svelte";
  import UnderlineIcon from "$lib/components/ui/UnderlineIcon.svelte";
  import { setSheetSurface, sheetSurfaceStyle } from "$lib/components/ui/sheet-surface";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    checklistFromText,
    checklistToText,
    mergeChecklist,
    sameChecklist,
  } from "$lib/quick-notes/checklist";
  import {
    mergeQuickNoteReminders,
    normalizeQuickNoteReminders,
    quickNoteReminderChanges,
    sameQuickNoteReminders,
  } from "$lib/quick-notes/reminders";
  import { QUICK_NOTE_SHORTCUTS, quickNoteKeyAction, type QuickNoteKeyAction } from "$lib/quick-notes/shortcuts";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { quickNotesBodyText } from "$lib/quick-notes/body-text";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { withQuickNoteTagLook } from "$lib/quick-notes/tags";
  import type { Drawing, DrawingEditorResult } from "$lib/quick-notes/drawing";
  import { createQuickNoteDrawingProbe } from "$lib/quick-notes/drawing-probe";
  import { quickNoteImageCache } from "$lib/quick-notes/image-cache";
  import { registerQuickNotesFlusher } from "$lib/quick-notes/persistence";
  import {
    createQuickNoteHistory,
    quickNoteHistoryShortcutAction,
    recordQuickNoteHistory,
    stepQuickNoteHistory,
    type QuickNoteHistoryKind,
    type QuickNoteHistorySnapshot,
  } from "$lib/quick-notes/history";
  import {
    applyQuickNoteBeforeInput,
    clearQuickNoteFormatting,
    normalizeQuickNoteRuns,
    quickNoteBodyWithinLimit,
    quickNoteFormattingForSelection,
    quickNoteHeadingForSelection,
    quickNotePlainText,
    quickNoteRunsFromHtml,
    withoutFillerCharacters,
    reconcileQuickNotePlainText,
    pasteQuickNoteRuns,
    setQuickNoteHeading,
    toggleQuickNoteFormatting,
    type QuickNoteSelection,
  } from "$lib/quick-notes/rich-text";
  import {
    EMPTY_QUICK_NOTE_FORMATTING,
    QUICK_NOTE_BODY_MAX_CHARS,
    QUICK_NOTE_CHECKLIST_LIMIT,
    QUICK_NOTE_IMAGE_LIMIT,
    QUICK_NOTE_IMAGE_MAX_BYTES,
    QUICK_NOTE_RECORDING_LIMIT,
    QUICK_NOTE_TITLE_MAX_CHARS,
    type QuickNote,
    type QuickNoteChecklistItem,
    type QuickNoteConflictResolved,
    type QuickNoteTag,
    type QuickNoteTagLook,
    type QuickNoteFormatting,
    type QuickNoteFormattingName,
    type QuickNoteHeading,
    type QuickNoteImage,
    type QuickNoteImageErrorCode,
    type QuickNoteImagePick,
    type QuickNoteRecording,
    type QuickNoteTextRun,
  } from "$lib/quick-notes/types";
  import {
    quickNoteEditableFields,
    quickNoteFieldsEqual,
    quickNoteImagesEqual,
    quickNoteRecordingsEqual,
    rebaseQuickNoteEdits,
    type QuickNoteEditableFields,
  } from "$lib/quick-notes/rebase";
  import { listenForQuickNotesChanges, publishQuickNotesChanged } from "$lib/quick-notes/window-sync";
  import type { NativeFileDrag } from "$lib/windows/native-file-drops";
  import DictationControl from "$lib/components/dictation/DictationControl.svelte";
  import DictationPill from "$lib/components/dictation/DictationPill.svelte";
  import { dictationTargetOf } from "$lib/dictation/page";
  import { appendTranscript, withTranscriptItems } from "$lib/quick-notes/transcript";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import type { Theme } from "$lib/themes";
  import QuickNoteAddSheet from "./QuickNoteAddSheet.svelte";
  import QuickNoteBackgroundArt from "./QuickNoteBackgroundArt.svelte";
  import QuickNoteChecklist from "./QuickNoteChecklist.svelte";
  import QuickNoteColorPicker from "./QuickNoteColorPicker.svelte";
  import QuickNoteConflictBanner from "./QuickNoteConflictBanner.svelte";
  import QuickNoteEditorMenu from "./QuickNoteEditorMenu.svelte";
  import QuickNoteFormattingPanel from "./QuickNoteFormattingPanel.svelte";
  import QuickNoteImageMosaic from "./QuickNoteImageMosaic.svelte";
  import QuickNoteRecordingPlayer from "./QuickNoteRecordingPlayer.svelte";
  import QuickNoteRichText from "./QuickNoteRichText.svelte";
  import QuickNoteReminderPicker from "./QuickNoteReminderPicker.svelte";
  import QuickNoteTagPicker from "./QuickNoteTagPicker.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { undoShortcut } from "$lib/undo-shortcut";
  import { writeTextToClipboard } from "$lib/utils/clipboard";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { KEYBOARD_REVEAL_MARGIN_PX, OPENING_MAY_FOCUS_TEXT, revealFocusedTextEntry } from "$lib/mobile/keyboard";

  let {
    note,
    tags,
    defaultTagId,
    defaultColor,
    defaultBackground = null,
    untaggedColor,
    onCreateTag,
    theme,
    onClose,
    onSaved,
    onArchive,
    onUnarchive,
    onTrash,
    onRestore,
    onDelete,
    mobileLayout = false,
    obscured = false,
  }: {
    note: QuickNote | null;
    tags: readonly QuickNoteTag[];
    defaultTagId: string | null;
    /** Color a new note starts with. */
    defaultColor: EventColor;
    /** Background a new note starts with, or null for none. */
    defaultBackground?: QuickNote["background"];
    /** Color of untagged notes, which a new tag avoids. */
    untaggedColor: EventColor;
    onCreateTag: (name: string, color: EventColor, background: QuickNote["background"]) => Promise<QuickNoteTag>;
    theme: Theme;
    onClose: () => void;
    onSaved: (note: QuickNote) => void;
    onArchive: (note: QuickNote) => void;
    onUnarchive: (note: QuickNote) => void;
    onTrash: (note: QuickNote) => void;
    onRestore: (note: QuickNote) => void;
    onDelete: (note: QuickNote) => void;
    mobileLayout?: boolean;
    obscured?: boolean;
  } = $props();

  const { t } = getLocalization();
  const viewport = getViewport();
  const mobileBackStack = getMobileBackStack();
  const initialNote = untrack(() => note);
  const initialTagId = untrack(() => defaultTagId);
  const initialColor = untrack(() => defaultColor);
  const initialBackground = untrack(() => defaultBackground);
  const initialId = initialNote?.id ?? crypto.randomUUID();
  let id = $state(initialId);
  let title = $state(initialNote?.title ?? "");
  let runs = $state<QuickNoteTextRun[]>(initialNote?.runs.map((run) => ({ ...run })) ?? []);
  let images = $state<QuickNoteImage[]>(initialNote?.images.map((image) => ({ ...image })) ?? []);
  let recordings = $state<QuickNoteRecording[]>(initialNote?.recordings.map((recording) => ({ ...recording })) ?? []);
  let color = $state<QuickNote["color"]>(initialNote?.color ?? initialColor);
  let background = $state<QuickNote["background"]>(initialNote ? initialNote.background : initialBackground);
  let tagId = $state(initialNote?.tagId ?? initialTagId);
  let pinned = $state(initialNote?.pinned ?? false);
  let checklist = $state<QuickNoteChecklistItem[]>(initialNote?.checklist.map((item) => ({ ...item })) ?? []);
  /** The checklist as last read or saved, which a checklist save merges the edits since against. */
  let checklistBase: QuickNoteChecklistItem[] = initialNote?.checklist.map((item) => ({ ...item })) ?? [];
  let reminders = $state<number[]>([...(initialNote?.reminders ?? [])]);
  /** The reminder times as last read or saved, which a save sends the changes since against. */
  let remindersBase: number[] = [...(initialNote?.reminders ?? [])];
  let checklistView = $state<ReturnType<typeof QuickNoteChecklist> | null>(null);
  let checklistLimit = $state(false);
  let persisted = $state<QuickNote | null>(initialNote);
  let revision = $state(initialNote?.revision ?? 0);
  let selection = $state<QuickNoteSelection>({ start: 0, end: 0 });
  let typingFormatting = $state<QuickNoteFormatting>({ ...EMPTY_QUICK_NOTE_FORMATTING });
  let status = $state<"idle" | "saving" | "saved" | "failed" | "conflict">(initialNote ? "saved" : "idle");
  /**
   * The Reload action of a revision conflict. Each variant names the shown note it reads for, so a reload stops
   * counting as busy or failed once a copy or another reload replaces that note.
   */
  type ConflictReload =
    | { readonly phase: "idle" }
    | { readonly phase: "reloading"; readonly shown: QuickNote; readonly token: symbol }
    | { readonly phase: "failed"; readonly shown: QuickNote };
  let conflictReload = $state.raw<ConflictReload>({ phase: "idle" });
  const reloadingConflict = $derived(conflictReload.phase === "reloading" && conflictReload.shown === persisted);
  const conflictReloadFailed = $derived(conflictReload.phase === "failed" && conflictReload.shown === persisted);
  let limitError = $state("");
  let dirtyVersion = 0;
  let savedVersion = 0;
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let saveChain: Promise<void> = Promise.resolve();
  let transitionPending = $state(false);
  let dialog = $state<HTMLDivElement | null>(null);
  let colorPicker = $state<ReturnType<typeof QuickNoteColorPicker> | null>(null);
  let tagPicker = $state<ReturnType<typeof QuickNoteTagPicker> | null>(null);
  let reminderPicker = $state<ReturnType<typeof QuickNoteReminderPicker> | null>(null);
  /** The tooltip of a control that has a shortcut. Phones have no keys to name. */
  const hint = (label: string, shortcut: keyof typeof QUICK_NOTE_SHORTCUTS): string =>
    mobileLayout ? label : t("common.withShortcut", label, formatShortcut(QUICK_NOTE_SHORTCUTS[shortcut]));
  let editor = $state<HTMLDivElement | null>(null);
  let scroller = $state<HTMLDivElement | null>(null);
  /** The empty space that ends the scrolled note. */
  let endSpace = $state<HTMLDivElement | null>(null);
  /** The positioned frame of the scroll area, where the desktop formatting row sits. */
  let scrollArea = $state<HTMLDivElement | null>(null);
  let titleInput = $state<HTMLInputElement | null>(null);
  let history = $state(createQuickNoteHistory());
  let composing = false;
  let compositionSnapshot: QuickNoteHistorySnapshot | null = null;
  let nativeInputSnapshot: QuickNoteHistorySnapshot | null = null;
  /** Image imports run one after another, so each one sees the images the previous one added. */
  let imageImports: Promise<void> = Promise.resolve();
  let pendingImports = $state(0);
  let imageNotice = $state<
    | { kind: "rejected"; title?: string; message: string }
    | { kind: "limit" }
    | { kind: "removed"; image: QuickNoteImage; index: number }
    | null
  >(null);
  let viewerIndex = $state<number | null>(null);
  /** What the drawing editor edits while it shows: a new drawing, or a drawing image of this note. */
  let drawingTarget = $state<
    | { kind: "new" }
    | { kind: "edit"; image: QuickNoteImage; drawing: Drawing }
    | null
  >(null);
  const drawingProbe = createQuickNoteDrawingProbe((image) => quickNoteImageCache().blob(image));
  /** Counts image opens, so a drawing check that answers after a later open is ignored. */
  let imageOpenToken = 0;
  /** Whether the voice recorder shows above the editor. */
  let recorderOpen = $state(false);
  let recordingNotice = $state<
    | { kind: "limit" }
    | { kind: "removed"; recording: QuickNoteRecording; index: number }
    | null
  >(null);
  let dropDepth = 0;
  let dropActive = $state(false);
  let imageInput = $state<HTMLInputElement | null>(null);
  let cameraInput = $state<HTMLInputElement | null>(null);
  const nativeImagePicker = platformHasCapability(BUILD_PLATFORM_PROFILE, "storage.native-file-picker");
  /** Desktop webviews may leave a copied image out of the paste, so the editor asks the system clipboard. */
  const nativeClipboardImages = BUILD_PLATFORM_PROFILE.shell === "desktop";
  const readOnly = $derived(persisted?.trashedAt !== null && persisted !== null);
  /** The image viewer, the drawing editor, the recorder, or another dialog sits above the editor. */
  const covered = $derived(obscured || viewerIndex !== null || drawingTarget !== null || recorderOpen);
  /** Look of a tag being created from this note, shown until the tag is set or its creation is canceled. It is never saved. */
  let newTagLook = $state.raw<QuickNoteTagLook | null>(null);
  const look = $derived(withQuickNoteTagLook({ color, background }, newTagLook));
  const colors = $derived(getQuickNoteColor(look.color, theme));
  // Sheets opened from the note, such as the add, color, tag, and more sheets, paint with the note color.
  setSheetSurface(() => ({ background: colors.bg, foreground: colors.text }));
  // The scrollbar thumb takes the note text color, translucent so it reads on the note color and on background art alike.
  const modalStyle = $derived(`--quick-editor-bg: ${colors.bg}; --quick-editor-fg: ${colors.text}; --app-scrollbar-thumb: color-mix(in srgb, ${colors.text} 30%, transparent); --app-scrollbar-thumb-hover: color-mix(in srgb, ${colors.text} 55%, transparent);`);
  const selectedFormatting = $derived(selection.start === selection.end
    ? typingFormatting
    : quickNoteFormattingForSelection(runs, selection));
  /**
   * A heading chosen on a last line without characters, which has nothing to carry it yet: the first character typed
   * at that offset takes it, and moving the caret away drops it.
   */
  let pendingHeading = $state<{ offset: number; level: QuickNoteHeading } | null>(null);
  const selectedHeading = $derived(pendingHeading !== null && selection.start === pendingHeading.offset && selection.end === pendingHeading.offset
    ? pendingHeading.level
    : quickNoteHeadingForSelection(runs, selection));
  // The desktop formatting panel paints with the note color, like the sheets the editor opens on phones.
  const formattingSurfaceStyle = $derived(sheetSurfaceStyle({ background: colors.bg, foreground: colors.text }));
  /** Whether the desktop formatting panel shows. */
  let formattingOpen = $state(false);
  /** The desktop dictation pill, whose presses leave the formatting row open. */
  let dictationPill = $state<HTMLDivElement | null>(null);
  /** Desktop footer buttons. */
  const toolbarButton = "flex size-8 shrink-0 items-center justify-center rounded-md transition-colors hover:bg-current/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-35 aria-expanded:bg-current/10";
  /** Phone buttons: tonal squares in the top bar and tonal circles in the bottom toolbar, dimming only the icon when disabled. */
  const mobileTonalButton = "flex size-11 shrink-0 items-center justify-center bg-current/10 transition-colors active:bg-current/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:*:opacity-35 aria-expanded:bg-current/20 *:size-5";
  const mobileTopButton = `${mobileTonalButton} rounded-2xl`;
  const mobileToolbarButton = `${mobileTonalButton} rounded-full`;
  /** Phone buttons without a fill: the back arrow and the text formatting strip. */
  const mobilePlainButton = "flex size-11 shrink-0 items-center justify-center rounded-full transition-colors active:bg-current/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current *:size-5";
  /** The phone's bottom toolbar: its actions, or the text formatting strip that replaces them while the body has focus. */
  let toolbar = $state<"actions" | "formatting">("actions");
  let bodyFocused = $state(false);
  let menuOpen = $state(false);
  /** Whether the phone's add sheet shows. */
  let addOpen = $state(false);
  /** What the last copy action did, shown until the note changes or the notice is dismissed. */
  let copyNotice = $state<"duplicated" | "text-copied" | "text-failed" | null>(null);
  const overlayStyle = $derived(mobileLayout
    ? "left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height);"
    : "");
  // On phones the note color runs under the status and navigation bars, so the dialog takes the safe area as padding. The
  // skirt continues the color under the keyboard, so a hiding keyboard shows the note and not what is behind it.
  const dialogStyle = $derived(mobileLayout
    ? `${modalStyle} width: 100%; height: 100%; padding: var(--safe-area-top) var(--safe-area-right) var(--safe-area-bottom) var(--safe-area-left); --keyboard-skirt-color: var(--quick-editor-bg);`
    : `${modalStyle} height: min(560px, calc(100dvh - 1rem));`);
  const editedAt = $derived(persisted?.updatedAt ?? null);
  const dictation = getDictation();
  /** Whether a dictation writes in this note. */
  const dictating = $derived(dialog !== null && dictation.runsAt(dialog));

  function meaningful(): boolean {
    return title.trim().length > 0
      || quickNotePlainText(runs).trim().length > 0
      || images.length > 0
      || recordings.length > 0
      || checklist.some((item) => item.text.trim().length > 0);
  }

  /** The body stays out of the way of a checklist until it holds text. */
  const bodyHidden = $derived(checklist.length > 0 && quickNotePlainText(runs).length === 0);

  /** A note as saved together with the checklist it holds. */
  function withChecklist(saved: QuickNote, items: readonly QuickNoteChecklistItem[]): QuickNote {
    return {
      ...saved,
      checklist: items.map((item) => ({ ...item })),
      checklistSize: items.length,
      checklistChecked: items.filter((item) => item.checked).length,
    };
  }

  /** Shows a stored checklist as the one the editor holds, with nothing unsaved. */
  function showChecklist(items: readonly QuickNoteChecklistItem[]): void {
    checklistBase = items.map((item) => ({ ...item }));
    if (!sameChecklist(checklist, items)) checklist = items.map((item) => ({ ...item }));
  }

  /** Shows stored reminder times as the ones the editor holds, with nothing unsaved. */
  function showReminders(times: readonly number[]): void {
    remindersBase = [...times];
    if (!sameQuickNoteReminders(reminders, times)) reminders = normalizeQuickNoteReminders(times);
  }

  /**
   * Sends the reminder times added and removed since the last save.
   *
   * @returns The times the note holds afterwards.
   */
  async function saveReminders(noteId: string, sent: readonly number[]): Promise<number[]> {
    const { added, removed } = quickNoteReminderChanges(remindersBase, sent);
    let stored = remindersBase;
    for (const time of removed) stored = await removeQuickNoteReminder(noteId, time);
    for (const time of added) stored = await addQuickNoteReminder(noteId, time);
    return stored;
  }

  function markDirty(): void {
    dirtyVersion += 1;
    status = "idle";
    copyNotice = null;
    scheduleSave();
  }

  function scheduleSave(): void {
    if (readOnly) return;
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      saveTimer = null;
      void flush();
    }, 250);
  }

  function applyCanonical(saved: QuickNote): void {
    persisted = saved;
    revision = saved.revision;
    id = saved.id;
    onSaved(saved);
    publishQuickNotesChanged();
  }

  function currentFields(): QuickNoteEditableFields {
    return quickNoteEditableFields({ title, runs, images, recordings, color, background, tagId, pinned });
  }

  /** Shows canonical or rebased values, keeping the caret inside the new body. */
  function applyFields(fields: QuickNoteEditableFields): void {
    title = fields.title;
    if (!quickNoteImagesEqual(images, fields.images)) images = fields.images;
    if (!quickNoteRecordingsEqual(recordings, fields.recordings)) recordings = fields.recordings;
    color = fields.color;
    background = fields.background;
    tagId = fields.tagId;
    pinned = fields.pinned;
    if (runsEqual(runs, fields.runs)) return;
    runs = fields.runs;
    const length = quickNotePlainText(runs).length;
    const nextSelection = { start: Math.min(selection.start, length), end: Math.min(selection.end, length) };
    selection = nextSelection;
    if (editor?.contains(document.activeElement)) void restoreEditorSelection(nextSelection);
  }

  /**
   * Replays unsaved edits on the newer canonical note after a revision conflict.
   *
   * @returns Whether the edits were rebased and can be saved again.
   */
  async function rebaseOnCanonical(): Promise<boolean> {
    const base = persisted;
    if (!base) return false;
    let fresh: QuickNote;
    try {
      fresh = await getQuickNote(base.id);
    } catch (error: unknown) {
      console.warn("quick note could not be reloaded for rebase", error);
      return false;
    }
    if (fresh.trashedAt !== null || persisted !== base) return false;
    const result = rebaseQuickNoteEdits(base, currentFields(), fresh);
    if (result.kind === "conflict") return false;
    applyFields(result.fields);
    persisted = fresh;
    revision = fresh.revision;
    onSaved(fresh);
    return true;
  }

  /** Shows changes from another window or device while the editor has nothing unsaved. */
  async function refreshFromCanonical(): Promise<void> {
    const shown = persisted;
    if (!shown || saveTimer || savedVersion !== dirtyVersion || status === "saving" || composing) return;
    const expectedVersion = dirtyVersion;
    let fresh: QuickNote;
    try {
      fresh = await getQuickNote(shown.id);
    } catch (error: unknown) {
      console.warn("quick note could not be refreshed", error);
      return;
    }
    if (persisted !== shown || dirtyVersion !== expectedVersion || savedVersion !== dirtyVersion || saveTimer) return;
    const listsChanged = !sameChecklist(fresh.checklist, checklistBase) || !sameQuickNoteReminders(fresh.reminders, remindersBase);
    if (fresh.revision === shown.revision && fresh.hasConflict === shown.hasConflict && !listsChanged) return;
    applyFields(quickNoteEditableFields(fresh));
    showChecklist(fresh.checklist);
    showReminders(fresh.reminders);
    persisted = fresh;
    revision = fresh.revision;
    if (status === "conflict") status = "saved";
  }

  function conflictResolved(result: QuickNoteConflictResolved): void {
    const base = persisted;
    const rebased = base
      ? rebaseQuickNoteEdits(base, currentFields(), result.note)
      : { kind: "rebased" as const, fields: quickNoteEditableFields(result.note) };
    // A field edited here while resolving keeps the newer local value for the next save.
    if (rebased.kind === "rebased") applyFields(rebased.fields);
    applyCanonical(result.note);
    if (result.copy) onSaved(result.copy);
  }

  async function persistCurrent(targetVersion: number, allowRebase = true): Promise<void> {
    if (!meaningful() && persisted === null) {
      savedVersion = targetVersion;
      status = "idle";
      return;
    }
    if (title.length > QUICK_NOTE_TITLE_MAX_CHARS || !quickNoteBodyWithinLimit(runs)) return;
    status = "saving";
    try {
      const fields = { ...currentFields(), runs: normalizeQuickNoteRuns(runs) };
      let saved = persisted;
      // Checklist edits alone leave the note's revision as it is.
      if (saved === null) {
        saved = await createQuickNote({ id, ...fields });
      } else if (!quickNoteFieldsEqual(quickNoteEditableFields(saved), fields)) {
        saved = await updateQuickNote({ id, expectedRevision: revision, ...fields });
      }
      if (!sameChecklist(checklist, checklistBase)) {
        const sent = checklist.map((item) => ({ ...item }));
        const stored = await saveQuickNoteChecklist(saved.id, checklistBase, sent);
        checklistBase = stored.map((item) => ({ ...item }));
        // Edits made while the save ran stay on top of the items it stored.
        const rebased = mergeChecklist(sent, checklist, stored);
        if (!sameChecklist(checklist, rebased)) checklist = rebased;
        saved = withChecklist(saved, stored);
      }
      if (!sameQuickNoteReminders(reminders, remindersBase)) {
        const sent = [...reminders];
        const stored = await saveReminders(saved.id, sent);
        remindersBase = [...stored];
        // Times set or removed while the save ran stay on top of the ones it stored.
        const merged = mergeQuickNoteReminders(sent, reminders, stored);
        if (!sameQuickNoteReminders(reminders, merged)) reminders = merged;
        saved = { ...saved, reminders: [...stored] };
      }
      if (saved !== persisted) applyCanonical(saved);
      savedVersion = targetVersion;
      status = dirtyVersion === targetVersion ? "saved" : "idle";
      if (dirtyVersion !== targetVersion) scheduleSave();
    } catch (error: unknown) {
      const revisionConflict = error instanceof QuickNoteWriteError && error.code === "revision_conflict";
      if (revisionConflict && allowRebase && await rebaseOnCanonical()) {
        await persistCurrent(targetVersion, false);
        return;
      }
      status = revisionConflict ? "conflict" : "failed";
      throw error;
    }
  }

  async function flush(): Promise<void> {
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    if (savedVersion === dirtyVersion) {
      await saveChain;
      return;
    }
    const targetVersion = dirtyVersion;
    saveChain = saveChain.catch(() => undefined).then(() => persistCurrent(targetVersion));
    await saveChain;
  }

  function snapshot(
    snapshotRuns: readonly QuickNoteTextRun[] = runs,
    snapshotSelection: QuickNoteSelection = selection,
    snapshotFormatting: QuickNoteFormatting = typingFormatting,
  ): QuickNoteHistorySnapshot {
    return {
      runs: snapshotRuns.map((run) => ({ ...run })),
      selection: { ...snapshotSelection },
      typingFormatting: { ...snapshotFormatting },
    };
  }

  function runsEqual(left: readonly QuickNoteTextRun[], right: readonly QuickNoteTextRun[]): boolean {
    return left.length === right.length && left.every((run, index) => {
      const other = right[index];
      return other !== undefined
        && run.content === other.content
        && run.bold === other.bold
        && run.italic === other.italic
        && run.underline === other.underline
        && (run.heading ?? 0) === (other.heading ?? 0);
    });
  }

  async function restoreEditorSelection(nextSelection: QuickNoteSelection): Promise<void> {
    await tick();
    if (editor) restoreNotesEditableSelection(editor, nextSelection);
    if (nextSelection.start === nextSelection.end) followCaret();
  }

  /**
   * Scrolls the note with the caret while the person writes, keeping the empty space that ends the note below it. It
   * waits for the frame, when the written text and a moved focus are in place.
   */
  function followCaret(): void {
    requestAnimationFrame(() => {
      if (!scroller?.contains(document.activeElement)) return;
      revealFocusedTextEntry(document, viewport.visibleBottom, {
        top: KEYBOARD_REVEAL_MARGIN_PX,
        bottom: KEYBOARD_REVEAL_MARGIN_PX + (endSpace?.offsetHeight ?? 0),
      });
    });
  }

  async function applyRuns(
    nextRuns: QuickNoteTextRun[],
    nextSelection: QuickNoteSelection,
    options: {
      before?: QuickNoteHistorySnapshot;
      historyKind?: QuickNoteHistoryKind;
      typingFormatting?: QuickNoteFormatting;
      /** Leaves the caret where the person has it, also in another field. */
      background?: boolean;
    } = {},
  ): Promise<void> {
    if (!quickNoteBodyWithinLimit(nextRuns)) {
      limitError = t("quickNotes.editor.bodyLimit", QUICK_NOTE_BODY_MAX_CHARS);
      return;
    }
    const normalized = normalizeQuickNoteRuns(nextRuns);
    const nextFormatting = options.typingFormatting
      ?? quickNoteFormattingForSelection(normalized, nextSelection);
    if (runsEqual(runs, normalized)) {
      runs = normalized;
      selection = nextSelection;
      typingFormatting = nextFormatting;
      await restoreEditorSelection(nextSelection);
      return;
    }
    limitError = "";
    if (options.before && options.historyKind) {
      history = recordQuickNoteHistory(
        history,
        options.before,
        snapshot(normalized, nextSelection, nextFormatting),
        options.historyKind,
      );
    }
    runs = normalized;
    selection = nextSelection;
    typingFormatting = nextFormatting;
    pendingHeading = null;
    markDirty();
    if (options.background && document.activeElement !== editor) return;
    await restoreEditorSelection(nextSelection);
  }

  /** A press in the empty space below the note puts the cursor at the end of its text, when the text ends the note. */
  function continueBodyAtEnd(event: PointerEvent): void {
    if (readOnly || bodyHidden || checklist.length > 0 || !editor) return;
    event.preventDefault();
    const end = quickNotePlainText(runs).length;
    editor.focus();
    restoreNotesEditableSelection(editor, { start: end, end });
    syncSelection();
  }

  function syncSelection(): void {
    if (!editor) return;
    const next = notesTextSelectionFromEditableRoot(editor);
    if (!next) return;
    const moved = next.start !== selection.start || next.end !== selection.end;
    if (pendingHeading && (next.start !== pendingHeading.offset || next.end !== pendingHeading.offset)) pendingHeading = null;
    selection = next;
    if (moved || next.start !== next.end) {
      typingFormatting = quickNoteFormattingForSelection(runs, next);
    }
  }

  function historyKindForInput(inputType: string): QuickNoteHistoryKind {
    if (inputType === "insertParagraph" || inputType === "insertLineBreak") return "break";
    if (inputType.startsWith("delete")) return "delete";
    if (inputType.startsWith("insert")) return "insert";
    return "replace";
  }

  function handleBeforeInput(event: InputEvent): void {
    if (readOnly || composing || event.isComposing) return;
    if (!editor) return;
    if (event.inputType === "historyUndo" || event.inputType === "historyRedo") {
      event.preventDefault();
      if (event.inputType === "historyUndo") undo(); else redo();
      return;
    }
    const currentSelection = notesTextSelectionFromEditableRoot(editor) ?? selection;
    const before = snapshot(runs, currentSelection);
    const plan = applyQuickNoteBeforeInput(
      runs,
      currentSelection,
      event.inputType,
      event.data,
      currentSelection.start === currentSelection.end
        ? typingFormatting
        : quickNoteFormattingForSelection(runs, currentSelection),
      pendingHeading?.offset === currentSelection.start ? pendingHeading.level : undefined,
    );
    if (!plan) {
      nativeInputSnapshot = before;
      return;
    }
    event.preventDefault();
    nativeInputSnapshot = null;
    void applyRuns(plan.runs, plan.selection, {
      before,
      historyKind: historyKindForInput(event.inputType),
    });
  }

  function formattingShortcut(event: KeyboardEvent): QuickNoteFormattingName | null {
    if (!(event.ctrlKey || event.metaKey) || event.altKey) return null;
    const key = event.key.toLowerCase();
    if (key === "b") return "bold";
    if (key === "i") return "italic";
    if (key === "u") return "underline";
    return null;
  }

  function toggleFormatting(name: QuickNoteFormattingName): void {
    if (readOnly) return;
    syncSelection();
    if (selection.start === selection.end) {
      typingFormatting = { ...typingFormatting, [name]: !typingFormatting[name] };
      return;
    }
    const before = snapshot();
    const next = toggleQuickNoteFormatting(runs, selection, name);
    void applyRuns(next, selection, { before, historyKind: "format" });
  }

  /** Turns the lines the selection touches into a heading or normal text. */
  function setHeading(level: QuickNoteHeading): void {
    if (readOnly) return;
    syncSelection();
    const text = quickNotePlainText(runs);
    const caret = selection.start === selection.end ? selection.start : null;
    if (caret === text.length && (text === "" || text.endsWith("\n"))) {
      pendingHeading = level === 0 ? null : { offset: caret, level };
      void restoreEditorSelection(selection);
      return;
    }
    const before = snapshot();
    void applyRuns(setQuickNoteHeading(runs, selection, level), selection, {
      before,
      historyKind: "format",
      typingFormatting,
    });
  }

  /** Removes bold, italic, underline, and headings from the selection, or from the caret's line and next typing. */
  function clearFormatting(): void {
    if (readOnly) return;
    syncSelection();
    pendingHeading = null;
    const before = snapshot();
    void applyRuns(clearQuickNoteFormatting(runs, selection), selection, {
      before,
      historyKind: "format",
      typingFormatting: { ...EMPTY_QUICK_NOTE_FORMATTING },
    });
  }

  function undo(): void {
    const result = stepQuickNoteHistory(history, "undo");
    if (!result) return;
    history = result.state;
    void applyRuns(
      result.snapshot.runs,
      result.snapshot.selection,
      { typingFormatting: result.snapshot.typingFormatting },
    );
  }

  function redo(): void {
    const result = stepQuickNoteHistory(history, "redo");
    if (!result) return;
    history = result.state;
    void applyRuns(
      result.snapshot.runs,
      result.snapshot.selection,
      { typingFormatting: result.snapshot.typingFormatting },
    );
  }

  function handleEditorKeydown(event: KeyboardEvent): void {
    const formatting = formattingShortcut(event);
    if (formatting) {
      event.preventDefault();
      toggleFormatting(formatting);
      return;
    }
    const historyAction = quickNoteHistoryShortcutAction(event);
    if (historyAction) {
      event.preventDefault();
      if (historyAction === "undo") undo(); else redo();
    }
  }

  function handlePaste(event: ClipboardEvent): void {
    if (readOnly || !editor) return;
    event.preventDefault();
    syncSelection();
    const html = event.clipboardData?.getData("text/html") ?? "";
    const plainText = withoutFillerCharacters(event.clipboardData?.getData("text/plain") ?? "");
    const replacement = html.trim()
      ? quickNoteRunsFromHtml(html)
      : plainText ? [{ content: plainText.replace(/\r\n?/gu, "\n"), ...typingFormatting }] : [];
    const next = pasteQuickNoteRuns(runs, selection, replacement);
    const cursor = Math.min(selection.start, selection.end) + quickNotePlainText(replacement).length;
    const before = snapshot();
    void applyRuns(next, { start: cursor, end: cursor }, { before, historyKind: "paste" });
  }

  function handleCompositionStart(): void {
    syncSelection();
    compositionSnapshot = snapshot();
    composing = true;
    if (!editor) return;
    const documentSelection = editor.ownerDocument.getSelection();
    const anchorNode = documentSelection?.anchorNode;
    const anchorElement = anchorNode instanceof Element ? anchorNode : anchorNode?.parentElement;
    const sentinel = anchorElement?.closest<HTMLElement>("[data-notes-editor-sentinel]");
    if (!sentinel || !editor.contains(sentinel) || !sentinel.parentNode) return;
    const parent = sentinel.parentNode;
    const index = Array.from(parent.childNodes).indexOf(sentinel);
    sentinel.remove();
    const range = editor.ownerDocument.createRange();
    range.setStart(parent, Math.max(0, index));
    range.collapse(true);
    documentSelection?.removeAllRanges();
    documentSelection?.addRange(range);
  }

  function handleCompositionEnd(): void {
    composing = false;
    if (!editor) return;
    const next = reconcileQuickNotePlainText(runs, notesPlainTextFromEditableRoot(editor));
    const nextSelection = notesTextSelectionFromEditableRoot(editor) ?? selection;
    const before = compositionSnapshot ?? snapshot();
    compositionSnapshot = null;
    void applyRuns(next, nextSelection, { before, historyKind: "insert" });
  }

  function handleInput(event: Event): void {
    const eventIsComposing = event instanceof InputEvent && event.isComposing;
    if (composing || eventIsComposing || !editor) {
      followCaret();
      return;
    }
    const nextSelection = notesTextSelectionFromEditableRoot(editor) ?? selection;
    const next = reconcileQuickNotePlainText(runs, notesPlainTextFromEditableRoot(editor));
    const before = nativeInputSnapshot ?? snapshot();
    nativeInputSnapshot = null;
    void applyRuns(next, nextSelection, { before, historyKind: "replace" });
  }

  function updateTitle(next: string): void {
    title = next;
    limitError = "";
    markDirty();
  }

  function updateColor(next: QuickNote["color"]): void {
    color = next;
    markDirty();
  }

  function updateBackground(next: QuickNote["background"]): void {
    if (background === next) return;
    background = next;
    markDirty();
  }

  /** Tags the note, which also takes the tag's color; clearing the tag keeps the note's color. */
  function updateTag(next: string | null): void {
    tagId = next;
    const tag = tags.find((current) => current.id === next);
    ({ color, background } = withQuickNoteTagLook({ color, background }, tag));
    markDirty();
  }

  function addReminder(time: number): void {
    reminders = normalizeQuickNoteReminders([...reminders, time]);
    markDirty();
  }

  function removeReminder(time: number): void {
    reminders = reminders.filter((current) => current !== time);
    markDirty();
  }

  function updateChecklist(next: QuickNoteChecklistItem[]): void {
    checklist = next;
    checklistLimit = false;
    markDirty();
    followCaret();
  }

  /**
   * Shows checkboxes by turning each line of the body into an item, or hides them by turning each item back into a
   * line of the body. Undo steps cover the body text, so they start over from the converted note.
   */
  function toggleChecklist(): void {
    if (readOnly) return;
    // The last dictated words belong to the text they were spoken into.
    if (dictating) void dictation.finish().then(convertChecklist);
    else convertChecklist();
  }

  function convertChecklist(): void {
    if (readOnly) return;
    if (checklist.length === 0) {
      const items = checklistFromText(quickNotePlainText(runs), () => crypto.randomUUID())
        .slice(0, QUICK_NOTE_CHECKLIST_LIMIT);
      if (items.length === 0) items.push({ id: crypto.randomUUID(), text: "", checked: false });
      runs = [];
      selection = { start: 0, end: 0 };
      history = createQuickNoteHistory();
      updateChecklist(items);
      void tick().then(() => checklistView?.focusFirst());
      return;
    }
    const body = quickNotePlainText(runs);
    const lines = checklistToText(checklist);
    const text = [body.trimEnd(), lines].filter((part) => part.length > 0).join("\n");
    const nextRuns = normalizeQuickNoteRuns(text ? [{ content: text, ...EMPTY_QUICK_NOTE_FORMATTING }] : []);
    if (!quickNoteBodyWithinLimit(nextRuns)) {
      limitError = t("quickNotes.editor.bodyLimit", QUICK_NOTE_BODY_MAX_CHARS);
      return;
    }
    runs = nextRuns;
    selection = { start: text.length, end: text.length };
    history = createQuickNoteHistory();
    updateChecklist([]);
    void tick().then(() => editor?.focus());
  }

  function updatePinned(next: boolean): void {
    pinned = next;
    markDirty();
  }

  function updateImages(next: QuickNoteImage[]): void {
    if (quickNoteImagesEqual(images, next)) return;
    images = next;
    markDirty();
  }

  function imageReason(code: QuickNoteImageErrorCode): string {
    if (code === "unsupported") return t("quickNotes.images.reason.unsupported");
    if (code === "too_large") return t("quickNotes.images.reason.tooLarge", QUICK_NOTE_IMAGE_MAX_BYTES / (1024 * 1024));
    if (code === "unavailable") return t("quickNotes.images.reason.unavailable");
    return t("quickNotes.images.reason.failed");
  }

  function showImagePick(pick: QuickNoteImagePick): void {
    if (pick.images.length > 0) updateImages(appendQuickNoteImages(images, pick.images));
    const [first] = pick.rejected;
    if (first) {
      imageNotice = {
        kind: "rejected",
        title: pick.rejected.length === 1
          ? t("quickNotes.images.rejectedOne", first.fileName)
          : t("quickNotes.images.rejectedMany", pick.rejected.length),
        message: imageReason(first.code),
      };
    } else if (pick.skipped > 0) {
      imageNotice = { kind: "limit" };
    } else if (pick.images.length > 0 && imageNotice?.kind !== "removed") {
      imageNotice = null;
    }
  }

  /** Queues an import behind any running one; `run` receives the free image slots when it starts. */
  function queueImageImport(run: (slots: number) => Promise<QuickNoteImagePick>): void {
    if (readOnly) return;
    pendingImports += 1;
    imageImports = imageImports
      .then(() => run(quickNoteImageSlots(images.length, 0)))
      .then(showImagePick, (error: unknown) => {
        console.warn("quick note images could not be added", error);
        imageNotice = { kind: "rejected", message: imageReason("failed") };
      })
      .finally(() => {
        pendingImports -= 1;
      });
  }

  function importImageFiles(files: readonly File[]): void {
    if (files.length === 0) return;
    queueImageImport((slots) => importQuickNoteImageFiles(files, slots, importQuickNoteImage));
  }

  function addImages(): void {
    if (readOnly) return;
    if (quickNoteImageSlots(images.length, 0) === 0 && pendingImports === 0) {
      imageNotice = { kind: "limit" };
      return;
    }
    if (nativeImagePicker) {
      queueImageImport((slots) => slots > 0
        ? pickQuickNoteImages(slots)
        : Promise.resolve({ images: [], rejected: [], skipped: 1 }));
    } else {
      imageInput?.click();
    }
  }

  /** Opens the phone camera, adding the photo it takes like a picked image. */
  function takePhoto(): void {
    if (readOnly) return;
    if (quickNoteImageSlots(images.length, 0) === 0 && pendingImports === 0) {
      imageNotice = { kind: "limit" };
      return;
    }
    cameraInput?.click();
  }

  function handleImageInput(event: Event & { currentTarget: HTMLInputElement }): void {
    const files = [...(event.currentTarget.files ?? [])];
    event.currentTarget.value = "";
    importImageFiles(files);
  }

  function removeImage(index: number): void {
    const image = images[index];
    if (!image || readOnly) return;
    updateImages(images.filter((_, current) => current !== index));
    imageNotice = { kind: "removed", image, index };
  }

  function undoImageRemoval(): void {
    if (imageNotice?.kind !== "removed") return;
    updateImages(restoreQuickNoteImage(images, imageNotice.image, imageNotice.index));
    imageNotice = null;
  }

  function addDrawing(): void {
    if (readOnly) return;
    if (quickNoteImageSlots(images.length, 0) === 0) {
      imageNotice = { kind: "limit" };
      return;
    }
    drawingTarget = { kind: "new" };
  }

  function updateRecordings(next: QuickNoteRecording[]): void {
    if (quickNoteRecordingsEqual(recordings, next)) return;
    recordings = next;
    markDirty();
  }

  function addRecording(): void {
    if (readOnly) return;
    if (recordings.length >= QUICK_NOTE_RECORDING_LIMIT) {
      recordingNotice = { kind: "limit" };
      return;
    }
    recordingNotice = null;
    recorderOpen = true;
  }

  /** Adds a saved recording at the end of the note; a recording the note already holds is not added twice. */
  function finishRecording(recording: QuickNoteRecording | null): void {
    recorderOpen = false;
    if (!recording || readOnly) return;
    if (recordings.some((current) => current.sha256 === recording.sha256)) return;
    if (recordings.length >= QUICK_NOTE_RECORDING_LIMIT) {
      recordingNotice = { kind: "limit" };
      return;
    }
    updateRecordings([...recordings, recording]);
  }

  /**
   * Adds the text of a recording at the end of the note: as items when the note shows only a checklist, unless they
   * do not fit, and as text otherwise.
   */
  async function addTranscript(transcript: string): Promise<void> {
    if (composing && editor) {
      const composed = editor;
      await new Promise<void>((resolve) => { composed.addEventListener("compositionend", () => resolve(), { once: true }); });
    }
    if (readOnly) return;
    if (bodyHidden) {
      const items = withTranscriptItems(checklist, transcript, () => crypto.randomUUID());
      if (items.length <= QUICK_NOTE_CHECKLIST_LIMIT) {
        updateChecklist(items);
        return;
      }
    }
    await applyRuns(appendTranscript(runs, transcript), selection, { before: snapshot(), historyKind: "paste", background: true });
  }

  /** The text a dictation starts in: the one with the focus, or a new item in a checklist. */
  async function dictationText(): Promise<HTMLElement | null> {
    const focused = dictationTargetOf(document.activeElement);
    if (checklist.length === 0 || (focused !== null && dialog?.contains(focused))) return null;
    return await checklistView?.emptyItemText() ?? null;
  }

  function removeRecording(index: number): void {
    const recording = recordings[index];
    if (!recording) return;
    updateRecordings(recordings.filter((_, current) => current !== index));
    recordingNotice = { kind: "removed", recording, index };
  }

  function undoRecordingRemoval(): void {
    if (recordingNotice?.kind !== "removed") return;
    const { recording, index } = recordingNotice;
    recordingNotice = null;
    if (recordings.some((current) => current.sha256 === recording.sha256)) return;
    const next = [...recordings];
    next.splice(Math.min(index, next.length), 0, recording);
    updateRecordings(next.slice(0, QUICK_NOTE_RECORDING_LIMIT));
  }

  /** Opens an image tile: a drawing opens in the drawing editor unless the note is read-only, other images in the viewer. */
  function openImage(index: number): void {
    const image = images[index];
    if (!image) return;
    imageOpenToken += 1;
    const token = imageOpenToken;
    if (readOnly || image.contentType !== "image/png") {
      viewerIndex = index;
      return;
    }
    void drawingProbe.read(image).then((drawing) => {
      if (token !== imageOpenToken || viewerIndex !== null || drawingTarget !== null) return;
      const current = images.findIndex((candidate) => candidate.sha256 === image.sha256);
      if (current < 0) return;
      if (drawing && !readOnly) drawingTarget = { kind: "edit", image, drawing };
      else viewerIndex = current;
    });
  }

  /** Applies a closed drawing editor's result: a saved drawing replaces the one it edited or joins the images. */
  function finishDrawing(result: DrawingEditorResult): void {
    const target = drawingTarget;
    drawingTarget = null;
    if (!target || readOnly) return;
    const editedIndex = target.kind === "edit"
      ? images.findIndex((image) => image.sha256 === target.image.sha256)
      : -1;
    if (result.kind === "saved") {
      if (editedIndex >= 0) {
        const replaced = images.map((image, index) => index === editedIndex ? result.image : image);
        updateImages(replaced.filter((image, index) => replaced.findIndex((other) => other.sha256 === image.sha256) === index));
        return;
      }
      const next = appendQuickNoteImages(images, [result.image]);
      if (next.length === images.length && !images.some((image) => image.sha256 === result.image.sha256)) {
        imageNotice = { kind: "limit" };
      } else {
        updateImages(next);
      }
    } else if ((result.kind === "empty" || result.kind === "deleted") && editedIndex >= 0) {
      removeImage(editedIndex);
    }
  }

  /** Screen rectangle of an image's tile, or null when the tile is scrolled out of the note. */
  function imageTileRect(index: number): DOMRect | null {
    const tile = scroller?.querySelector<HTMLElement>(`[data-quick-note-image-index="${index}"]`);
    if (!scroller || !tile) return null;
    const rect = tile.getBoundingClientRect();
    const bounds = scroller.getBoundingClientRect();
    const centerY = rect.top + rect.height / 2;
    return centerY >= bounds.top && centerY <= bounds.bottom ? rect : null;
  }

  /** Pasting a copied image adds it to the note from any field; copied text keeps pasting as text. */
  function handleImagePaste(event: ClipboardEvent): void {
    const clipboard = event.clipboardData;
    if (readOnly || covered || !clipboard) return;
    const files = clipboardImageFiles(clipboard);
    if (files.length === 0) {
      if (nativeClipboardImages && clipboardMayHoldNativeImage(clipboard)) {
        event.preventDefault();
        event.stopPropagation();
        queueImageImport((slots) => slots > 0
          ? pasteQuickNoteClipboardImage()
          : Promise.resolve({ images: [], rejected: [], skipped: 1 }));
      }
      return;
    }
    if (!clipboardPrefersImages(clipboard, files.length)) return;
    event.preventDefault();
    event.stopPropagation();
    importImageFiles(files);
  }

  function carriesFiles(event: DragEvent): boolean {
    return !readOnly && !covered && (event.dataTransfer?.types.includes("Files") ?? false);
  }

  function handleDragEnter(event: DragEvent): void {
    if (!carriesFiles(event)) return;
    event.preventDefault();
    dropDepth += 1;
    dropActive = true;
  }

  function handleDragOver(event: DragEvent): void {
    if (!carriesFiles(event)) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  }

  function handleDragLeave(event: DragEvent): void {
    if (!carriesFiles(event)) return;
    dropDepth = Math.max(0, dropDepth - 1);
    if (dropDepth === 0) dropActive = false;
  }

  function handleDrop(event: DragEvent): void {
    dropDepth = 0;
    dropActive = false;
    if (!carriesFiles(event)) return;
    event.preventDefault();
    importImageFiles([...(event.dataTransfer?.files ?? [])]);
  }

  /** Files dragged anywhere over the window while the editor is open are added to the note, like the Add images button. */
  function handleNativeFileDrag(drag: NativeFileDrag): void {
    const accepting = !readOnly && !covered;
    if (drag.kind === "hover") {
      dropActive = accepting;
      return;
    }
    dropActive = false;
    if (drag.kind !== "drop" || !accepting) return;
    queueImageImport((slots) => slots > 0
      ? importDroppedQuickNoteImages(slots)
      : Promise.resolve({ images: [], rejected: [], skipped: drag.count }));
  }

  /** Waits for the last dictated words and image imports before saving, so closing keeps what was still being added. */
  async function flushAll(): Promise<void> {
    if (dictating) await dictation.finish();
    await imageImports;
    await flush();
  }

  async function requestClose(): Promise<void> {
    if (transitionPending) return;
    transitionPending = true;
    try {
      await flushAll();
      onClose();
    } catch {
      // The visible save error keeps the editor open.
    } finally {
      transitionPending = false;
    }
  }

  /** Whether this is a new note that holds nothing yet. */
  export function isBlank(): boolean {
    return persisted === null && !meaningful();
  }

  /** Saves every edit, returning whether the editor can close now: not under a dialog, while closing, or after a failed save. */
  export async function settle(): Promise<boolean> {
    if (covered || transitionPending) return false;
    transitionPending = true;
    try {
      await flushAll();
      return true;
    } catch {
      // The visible save error keeps the editor open.
      return false;
    } finally {
      transitionPending = false;
    }
  }

  async function requestLifecycle(action: (saved: QuickNote) => void): Promise<void> {
    if (transitionPending) return;
    transitionPending = true;
    try {
      await flushAll();
      if (persisted) action(persisted);
      else onClose();
    } catch {
      // The visible save error keeps the editor open.
    } finally {
      transitionPending = false;
    }
  }

  /** Reads the canonical note to replace unsaved edits after a revision conflict, reporting a failed read. */
  async function reloadConflict(): Promise<void> {
    const shown = persisted;
    if (!shown || reloadingConflict) return;
    const expectedVersion = dirtyVersion;
    const token = Symbol("conflict reload");
    conflictReload = { phase: "reloading", shown, token };
    let fresh: QuickNote;
    try {
      fresh = await getQuickNote(shown.id);
    } catch (error: unknown) {
      console.warn("quick note could not be reloaded", error);
      if (conflictReload.phase === "reloading" && conflictReload.token === token) conflictReload = { phase: "failed", shown };
      return;
    }
    if (conflictReload.phase === "reloading" && conflictReload.token === token) conflictReload = { phase: "idle" };
    // Saving a copy or editing while the read ran keeps those newer changes instead of the reloaded note.
    if (persisted !== shown || dirtyVersion !== expectedVersion) return;
    persisted = fresh;
    revision = fresh.revision;
    title = fresh.title;
    runs = fresh.runs.map((run) => ({ ...run }));
    images = fresh.images.map((image) => ({ ...image }));
    recordings = fresh.recordings.map((recording) => ({ ...recording }));
    color = fresh.color;
    background = fresh.background;
    tagId = fresh.tagId;
    pinned = fresh.pinned;
    showChecklist(fresh.checklist);
    showReminders(fresh.reminders);
    dirtyVersion += 1;
    savedVersion = dirtyVersion;
    status = "saved";
    onSaved(fresh);
  }

  async function saveAsCopy(): Promise<void> {
    id = crypto.randomUUID();
    persisted = null;
    revision = 0;
    pinned = false;
    // The copy starts without items, so its items are new ones.
    checklist = checklist.map((item) => ({ ...item, id: crypto.randomUUID() }));
    checklistBase = [];
    // Reminders stay with the original note.
    reminders = [];
    remindersBase = [];
    dirtyVersion += 1;
    status = "idle";
    await flush();
  }

  /** Saves the note, then keeps editing a new copy of it, leaving the original as it was saved. */
  async function makeCopy(): Promise<void> {
    if (transitionPending || readOnly) return;
    transitionPending = true;
    try {
      await flushAll();
      await saveAsCopy();
      copyNotice = "duplicated";
    } catch {
      // The visible save error keeps the editor on the note.
    } finally {
      transitionPending = false;
    }
  }

  const copyNoticeText = $derived({
    duplicated: t("quickNotes.editor.copied"),
    "text-copied": t("quickNotes.editor.textCopied"),
    "text-failed": t("quickNotes.editor.copyTextFailed"),
  });

  /** The note's text as edited, without its title. */
  function bodyText(): string {
    return quickNotesBodyText([{ runs, checklist }]);
  }

  async function copyText(): Promise<void> {
    try {
      await writeTextToClipboard(bodyText());
      copyNotice = "text-copied";
    } catch (error: unknown) {
      console.warn("Copying quick note text failed:", error);
      copyNotice = "text-failed";
    }
  }

  function handleBodyFocus(): void {
    bodyFocused = true;
  }

  /** Leaving the body closes the formatting strip, unless focus moved onto the strip itself. */
  function handleBodyBlur(event: FocusEvent): void {
    bodyFocused = false;
    const next = event.relatedTarget instanceof Element ? event.relatedTarget : null;
    if (next?.closest("[data-quick-note-toolbar]")) return;
    toolbar = "actions";
  }

  /** Whether a key belongs to a menu, sheet, or dialog above the note. */
  function keyBelongsAbove(event: KeyboardEvent): boolean {
    // The more actions menu and the add sheet handle their own keys; on desktop the menu sits outside the dialog.
    if (covered || menuOpen || addOpen) return true;
    const target = event.target instanceof Element ? event.target : null;
    const targetDialog = target?.closest("[role='dialog']") ?? null;
    return targetDialog !== null && targetDialog !== dialog;
  }

  /** Stops a dictation, or else closes the note, on an Escape that nothing above it keeps. Returns whether it took the key. */
  export function handleEscape(event: KeyboardEvent): boolean {
    if (keyBelongsAbove(event)) return false;
    // The formatting panel closes on Escape before the note does.
    if (formattingOpen && !dictating) return false;
    event.preventDefault();
    event.stopPropagation();
    if (dictating) void dictation.finish();
    else void requestClose();
    return true;
  }

  /**
   * Runs a shortcut on the open note. Returns whether the note takes the key, which leaves opening, selecting, copying,
   * and a plain Delete to the text. A held key acts once.
   */
  function runEditorShortcut(action: QuickNoteKeyAction, repeated: boolean): boolean {
    const run = editorShortcut(action);
    if (!run) return false;
    if (!repeated) run();
    return true;
  }

  function editorShortcut(action: QuickNoteKeyAction): (() => void) | null {
    if (readOnly) {
      const shown = persisted;
      if (!shown) return null;
      if (action === "archive") return () => onRestore(shown);
      return action === "trashOpenNote" ? () => onDelete(shown) : null;
    }
    const openPicker = (picker: { openFromShortcut: () => void } | null) => (): void => {
      syncSelection();
      picker?.openFromShortcut();
    };
    switch (action) {
      case "pin": return () => updatePinned(!pinned);
      case "color": return openPicker(colorPicker);
      case "tag": return openPicker(tagPicker);
      case "reminder": return openPicker(reminderPicker);
      case "checklist": return toggleChecklist;
      case "archive": return () => void requestLifecycle(persisted?.archived ? onUnarchive : onArchive);
      case "trashOpenNote": return () => void requestLifecycle(onTrash);
      default: return null;
    }
  }

  function handleDialogKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      handleEscape(event);
      return;
    }
    if (keyBelongsAbove(event)) return;
    const action = mobileLayout ? null : quickNoteKeyAction(event);
    if (action && runEditorShortcut(action, event.repeat)) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (event.key === "Tab" && dialog) {
      const focusable = [...dialog.querySelectorAll<HTMLElement>(
        "button:not([disabled]), input:not([disabled]), [contenteditable='true'], [tabindex]:not([tabindex='-1'])",
      )].filter((element) => element.offsetParent !== null);
      const first = focusable[0];
      const last = focusable.at(-1);
      const active = document.activeElement;
      if (first && last && (active === dialog || !dialog.contains(active))) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
      } else if (first && last && event.shiftKey && active === first) {
        event.preventDefault();
        last.focus();
      } else if (first && last && !event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
    }
  }

  onMount(() => {
    const returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const restoreTriggerFocus = returnFocus?.matches(":focus-visible") ?? false;
    const returnContainer = returnFocus?.closest<HTMLElement>("[role='dialog']") ?? null;
    const unregister = registerQuickNotesFlusher(flushAll);
    const deactivateMobileBack = mobileLayout
      ? mobileBackStack.activate({ handle: () => { void requestClose(); } })
      : () => undefined;
    window.addEventListener("keydown", handleDialogKeydown, true);
    // A new note starts typing in the body, since the title is optional; opening an existing one on a phone focuses the
    // dialog so the keyboard stays closed.
    const focusText = note === null || OPENING_MAY_FOCUS_TEXT;
    void tick().then(() => (focusText ? editor ?? titleInput ?? dialog : dialog)?.focus());
    let mounted = true;
    let stopChanges: (() => void) | null = null;
    void listenForQuickNotesChanges(() => { void refreshFromCanonical(); })
      .then((stop) => {
        if (mounted) stopChanges = stop;
        else stop();
      })
      .catch((error: unknown) => console.warn("quick note changes could not be observed", error));
    let stopFileDrags: (() => void) | null = null;
    // Desktop windows receive file drops natively. The build constant lets the Android build, which has none, leave the
    // window event API out.
    if (typeof __GANBARU_BUILD_PLATFORM__ === "undefined" || __GANBARU_BUILD_PLATFORM__ !== "android") {
      void import("$lib/windows/native-file-drops")
        .then(({ listenForNativeFileDrags }) => listenForNativeFileDrags(handleNativeFileDrag))
        .then((stop) => {
          if (mounted) stopFileDrags = stop;
          else stop();
        })
        .catch((error: unknown) => console.warn("file drops could not be observed", error));
    }
    return () => {
      mounted = false;
      stopChanges?.();
      stopFileDrags?.();
      unregister();
      deactivateMobileBack();
      // An editor closed from outside, such as by its shortcut, still saves the last edits.
      void flushAll().catch((error: unknown) => console.warn("Quick note edits could not be saved on close:", error));
      window.removeEventListener("keydown", handleDialogKeydown, true);
      queueMicrotask(() => {
        if (restoreTriggerFocus) returnFocus?.focus();
        else returnContainer?.focus({ preventScroll: true });
      });
    };
  });
</script>

{#snippet formattingButtons(buttonClass: string, pressedClass: string, dividerClass: string | null)}
  {@const headings = [
    { level: 1, label: t("quickNotes.formatting.heading1"), Icon: Heading1 },
    { level: 2, label: t("quickNotes.formatting.heading2"), Icon: Heading2 },
    { level: 0, label: t("quickNotes.formatting.normalText"), Icon: CaseSensitive },
  ] as const}
  {#each headings as heading (heading.level)}
    <button class={[buttonClass, selectedHeading === heading.level && pressedClass]} type="button" aria-label={heading.label} title={heading.label} aria-pressed={selectedHeading === heading.level} onpointerdown={(event) => event.preventDefault()} onclick={() => setHeading(heading.level)}><heading.Icon class="size-4" strokeWidth={1.5} /></button>
  {/each}
  {#if dividerClass}<span class={dividerClass} aria-hidden="true"></span>{/if}
  <button class={[buttonClass, selectedFormatting.bold && pressedClass]} type="button" aria-label={t("quickNotes.formatting.bold")} title={t("quickNotes.formatting.bold")} aria-pressed={selectedFormatting.bold} onpointerdown={(event) => event.preventDefault()} onclick={() => toggleFormatting("bold")}><Bold class="size-4" strokeWidth={1.5} /></button>
  <button class={[buttonClass, selectedFormatting.italic && pressedClass]} type="button" aria-label={t("quickNotes.formatting.italic")} title={t("quickNotes.formatting.italic")} aria-pressed={selectedFormatting.italic} onpointerdown={(event) => event.preventDefault()} onclick={() => toggleFormatting("italic")}><Italic class="size-4" strokeWidth={1.5} /></button>
  <button class={[buttonClass, selectedFormatting.underline && pressedClass]} type="button" aria-label={t("quickNotes.formatting.underline")} title={t("quickNotes.formatting.underline")} aria-pressed={selectedFormatting.underline} onpointerdown={(event) => event.preventDefault()} onclick={() => toggleFormatting("underline")}><UnderlineIcon class="size-4" /></button>
  {#if dividerClass}<span class={dividerClass} aria-hidden="true"></span>{/if}
  <button class={buttonClass} type="button" aria-label={t("quickNotes.formatting.clear")} title={t("quickNotes.formatting.clear")} onpointerdown={(event) => event.preventDefault()} onclick={clearFormatting}><RemoveFormatting class="size-4" strokeWidth={1.5} /></button>
{/snippet}

{#snippet dictationButton(buttonClass: string, pillElsewhere = false)}
  <span class="contents [--primary:var(--quick-editor-fg)]">
    <DictationControl place={dialog} {buttonClass} iconStrokeWidth={1.5} disabled={covered} chooseText={dictationText} {pillElsewhere} />
  </span>
{/snippet}

{#snippet historyButtons(buttonClass: string)}
  <button class={buttonClass} type="button" disabled={history.undo.length === 0} aria-label={t("quickNotes.formatting.undo")} title={t("quickNotes.formatting.undo")} onpointerdown={(event) => event.preventDefault()} onclick={undo}><Undo2 class="size-4" strokeWidth={1.5} /></button>
  <button class={buttonClass} type="button" disabled={history.redo.length === 0} aria-label={t("quickNotes.formatting.redo")} title={t("quickNotes.formatting.redo")} onpointerdown={(event) => event.preventDefault()} onclick={redo}><Redo2 class="size-4" strokeWidth={1.5} /></button>
{/snippet}

{#snippet checklistButton(buttonClass: string)}
  {@const label = checklist.length > 0 ? t("quickNotes.checklist.hide") : t("quickNotes.checklist.show")}
  <button class={buttonClass} type="button" aria-label={label} title={hint(label, "checklist")} aria-pressed={checklist.length > 0} onclick={toggleChecklist}><ListChecks class="size-4" strokeWidth={1.5} aria-hidden="true" /></button>
{/snippet}

{#snippet pinButton(buttonClass: string)}
  <button class={buttonClass} type="button" aria-label={pinned ? t("quickNotes.action.unpin") : t("quickNotes.action.pin")} title={hint(pinned ? t("quickNotes.action.unpin") : t("quickNotes.action.pin"), "pin")} onclick={() => updatePinned(!pinned)}>
    <!-- A pinned note shows the pin filled; the button label still says it unpins. -->
    <Pin class="size-4" strokeWidth={1.5} fill={pinned ? "currentColor" : "none"} />
  </button>
{/snippet}

{#snippet archiveButton(buttonClass: string)}
  {#if persisted?.archived}
    <button class={buttonClass} type="button" disabled={transitionPending} aria-label={t("quickNotes.action.unarchive")} title={hint(t("quickNotes.action.unarchive"), "archive")} onclick={() => void requestLifecycle(onUnarchive)}><ArchiveRestore class="size-4" strokeWidth={1.5} /></button>
  {:else}
    <button class={buttonClass} type="button" disabled={transitionPending} aria-label={t("quickNotes.action.archive")} title={hint(t("quickNotes.action.archive"), "archive")} onclick={() => void requestLifecycle(onArchive)}><Archive class="size-4" strokeWidth={1.5} /></button>
  {/if}
{/snippet}

{#snippet trashedActions(buttonClass: string, shown: QuickNote)}
  <button class={buttonClass} type="button" aria-label={t("quickNotes.action.restore")} title={hint(t("quickNotes.action.restore"), "archive")} onclick={() => onRestore(shown)}><RotateCcw class="size-4" strokeWidth={1.5} /></button>
  <button class={buttonClass} type="button" aria-label={t("quickNotes.action.deletePermanently")} title={hint(t("quickNotes.action.deletePermanently"), "trashOpenNote")} onclick={() => onDelete(shown)}><Trash2 class="size-4" strokeWidth={1.5} /></button>
{/snippet}

{#snippet moreActions(buttonClass: string)}
  <QuickNoteEditorMenu
    updatedAt={editedAt}
    {buttonClass}
    {mobileLayout}
    disabled={transitionPending}
    bind:open={menuOpen}
    onCopyText={menuOpen && bodyText().length > 0 ? () => void copyText() : undefined}
    onDuplicate={persisted ? () => void makeCopy() : undefined}
    onTrash={() => void requestLifecycle(onTrash)}
  />
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class={mobileLayout ? "surface-backdrop fixed z-80 flex items-center justify-center" : "surface-backdrop fixed inset-0 z-80 flex items-center justify-center p-2 sm:p-4"}
  style={overlayStyle}
  onclick={(event) => { if (event.target === event.currentTarget) void requestClose(); }}
>
  <div
    bind:this={dialog}
    class={mobileLayout ? "quick-note-editor keyboard-skirt relative isolate flex min-h-0 flex-col overflow-hidden outline-none" : "quick-note-editor surface-dialog relative isolate flex min-h-0 w-[min(540px,calc(100vw-1rem))] flex-col overflow-hidden outline-none"}
    style={dialogStyle}
    role="dialog"
    aria-modal="true"
    aria-label={note ? t("quickNotes.editor.editTitle") : t("quickNotes.editor.newTitle")}
    aria-hidden={covered ? "true" : undefined}
    inert={covered}
    tabindex="-1"
    data-app-shortcuts="ignore"
    onpastecapture={handleImagePaste}
    ondragenter={handleDragEnter}
    ondragover={handleDragOver}
    ondragleave={handleDragLeave}
    ondrop={handleDrop}
  >
    {#if look.background}<QuickNoteBackgroundArt design={look.background} {colors} />{/if}
    {#if mobileLayout}
      <!-- Phones close the note with the back arrow at the top, beside the note's own actions, as Android Back does. -->
      <header class="mx-auto flex w-full max-w-3xl shrink-0 items-center gap-2 px-3 pt-2 pb-1">
        <button class={mobilePlainButton} type="button" disabled={transitionPending} aria-label={t("quickNotes.editor.close")} title={t("quickNotes.editor.close")} onclick={() => void requestClose()}><ArrowLeft strokeWidth={1.5} aria-hidden="true" /></button>
        <div class="ml-auto flex items-center gap-2">
          {#if !readOnly}
            {@render pinButton(mobileTopButton)}
            <QuickNoteTagPicker {tagId} {tags} {theme} defaultColor={untaggedColor} onSelect={updateTag} onCreate={onCreateTag} buttonClass={mobileTopButton} {mobileLayout} />
            <QuickNoteReminderPicker {reminders} onAdd={addReminder} onRemove={removeReminder} buttonClass={mobileTopButton} {mobileLayout} />
            {@render archiveButton(mobileTopButton)}
          {:else if persisted}
            {@render trashedActions(mobileTopButton, persisted)}
          {/if}
        </div>
      </header>
    {/if}
    <div class="flex min-h-0 flex-1 flex-col overflow-hidden">
      <!-- Images, title, and body scroll together, so the images sit at the top of the note like on its card. -->
      <div bind:this={scrollArea} class="relative flex min-h-0 flex-1 flex-col">
        <div bind:this={scroller} use:scrollEdgeFadeAction class={["flex min-h-0 flex-1 flex-col overflow-x-hidden", mobileLayout ? "overflow-y-auto" : "scroll-gutter-px-4 sm:scroll-gutter-px-5"]}>
          {#if images.length > 0}
            <!-- The images keep the text's inset from the note edges. -->
            <div class={mobileLayout ? "mx-auto w-full max-w-3xl shrink-0 px-5 pt-2" : "shrink-0 pt-4 sm:pt-5"}>
              <QuickNoteImageMosaic
                {images}
                variant="editor"
                onOpen={openImage}
                onRemove={readOnly ? undefined : removeImage}
              />
            </div>
          {/if}
          <div class={mobileLayout ? "mx-auto flex w-full max-w-3xl flex-1 flex-col px-5 pt-2" : "flex flex-1 flex-col pt-4 sm:pt-5"}>
            <div class="flex items-center gap-2">
              <input
                bind:this={titleInput}
                type="text"
                value={title}
                maxlength={QUICK_NOTE_TITLE_MAX_CHARS}
                readonly={readOnly}
                class={["min-w-0 flex-1 bg-transparent font-semibold outline-none placeholder:opacity-55", mobileLayout ? "min-h-12 text-xl" : "text-lg"]}
                placeholder={t("quickNotes.editor.titlePlaceholder")}
                aria-label={t("quickNotes.editor.titlePlaceholder")}
                oninput={(event) => updateTitle(event.currentTarget.value)}
                onkeydown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    if (bodyHidden) checklistView?.focusFirst();
                    else editor?.focus();
                  }
                }}
              />
              <!-- The pin centers on the title line, and the negative margins keep the button from growing the row and put the glyph on the right margin. -->
              {#if !readOnly && !mobileLayout}{@render pinButton(`${toolbarButton} -my-2 -mr-2 -translate-y-0.75`)}{/if}
            </div>
            <div
              bind:this={editor}
              data-selectable-content
              class={["quick-note-content relative my-3 rounded-md py-1 leading-relaxed outline-none", mobileLayout ? "text-base" : "text-[0.92rem]", checklist.length === 0 && "flex-1"]}
              hidden={bodyHidden}
              class:cursor-default={readOnly}
              role="textbox"
              aria-multiline="true"
              aria-label={t("quickNotes.editor.bodyLabel")}
              aria-placeholder={t("quickNotes.editor.bodyPlaceholder")}
              contenteditable={!readOnly}
              spellcheck={!readOnly}
              tabindex="0"
              data-placeholder={t("quickNotes.editor.bodyPlaceholder")}
              data-empty={quickNotePlainText(runs).length === 0 ? "true" : undefined}
              onbeforeinput={handleBeforeInput}
              oninput={handleInput}
              onkeydown={handleEditorKeydown}
              onpaste={handlePaste}
              oncompositionstart={handleCompositionStart}
              oncompositionend={handleCompositionEnd}
              onfocus={handleBodyFocus}
              onblur={handleBodyBlur}
              onkeyup={syncSelection}
              onpointerup={syncSelection}
              onclick={syncSelection}
            ><QuickNoteRichText {runs} /></div>
            {#if checklist.length > 0}
              <div class={["flex-1 pb-3", bodyHidden && "pt-2"]}>
                <QuickNoteChecklist
                  bind:this={checklistView}
                  items={checklist}
                  {readOnly}
                  {mobileLayout}
                  onChange={updateChecklist}
                  onLimit={() => { checklistLimit = true; }}
                />
              </div>
            {/if}
            {#if recordings.length > 0}
              <div class="flex flex-col gap-2 pb-4">
                {#each recordings as recording, index (recording.sha256)}
                  <QuickNoteRecordingPlayer
                    {recording}
                    {mobileLayout}
                    label={t("quickNotes.recordings.recording", index + 1, recordings.length)}
                    onTranscript={readOnly ? undefined : (text) => void addTranscript(text)}
                    onRemove={readOnly ? undefined : () => removeRecording(index)}
                  />
                {/each}
              </div>
            {/if}
          </div>
          <!-- Empty space that, with the spacing below the last block, is as tall as the desktop formatting row, so the end
               of a long note never sits against the bar and the row has room above the footer without covering the text. A
               press here continues the text. -->
          <div bind:this={endSpace} class="h-8 shrink-0" aria-hidden="true" onpointerdown={continueBodyAtEnd}></div>
        </div>
        {#if dictating && !mobileLayout}
          <!-- The pill floats above the footer, so the footer buttons keep their places. It makes room for the formatting row. -->
          <div
            bind:this={dictationPill}
            class={["absolute inset-x-0 z-10 mx-auto w-fit rounded-full border border-border bg-popover text-popover-foreground shadow-floating [--primary:var(--quick-editor-fg)]", formattingOpen ? "bottom-13" : "bottom-1"]}
            style={formattingSurfaceStyle}
          >
            <DictationPill />
          </div>
        {/if}
      </div>
      <div class={mobileLayout ? "mx-auto max-h-1/2 w-full max-w-3xl shrink-0 overflow-y-auto px-5" : "max-h-1/2 shrink-0 overflow-y-auto px-4 sm:px-5"}>
        {#if limitError}<p class="pb-2 text-xs text-destructive" role="alert">{limitError}</p>{/if}
        {#if checklistLimit}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.checklist.limit", QUICK_NOTE_CHECKLIST_LIMIT)} tone="warning" role="status" copy={false} onDismiss={() => { checklistLimit = false; }} />
          </div>
        {/if}
        {#if pendingImports > 0}
          <p class="flex items-center gap-1.5 pb-2 text-xs opacity-75" role="status">
            <LoaderCircle class="size-3.5 animate-spin" strokeWidth={1.75} aria-hidden="true" />{t("quickNotes.images.adding")}
          </p>
        {/if}
        {#if copyNotice}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={copyNoticeText[copyNotice]} role={copyNotice === "text-failed" ? "alert" : "status"} copy={false} onDismiss={() => { copyNotice = null; }} />
          </div>
        {/if}
        {#if recordingNotice?.kind === "removed"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.recordings.removed")} icon={Trash2} role="status" copy={false} onDismiss={() => { recordingNotice = null; }}>
              {#snippet actions()}
                <button use:undoShortcut class="notice-action-text" type="button" onclick={undoRecordingRemoval}>{t("quickNotes.action.undo")}</button>
              {/snippet}
            </Notice>
          </div>
        {:else if recordingNotice?.kind === "limit"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.recordings.limit", QUICK_NOTE_RECORDING_LIMIT)} tone="warning" role="status" copy={false} onDismiss={() => { recordingNotice = null; }} />
          </div>
        {/if}
        {#if imageNotice?.kind === "removed"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.images.removed")} icon={Trash2} role="status" copy={false} onDismiss={() => { imageNotice = null; }}>
              {#snippet actions()}
                <button use:undoShortcut class="notice-action-text" type="button" onclick={undoImageRemoval}>{t("quickNotes.action.undo")}</button>
              {/snippet}
            </Notice>
          </div>
        {:else if imageNotice?.kind === "rejected"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice title={imageNotice.title} message={imageNotice.message} tone="warning" copy={false} onDismiss={() => { imageNotice = null; }} />
          </div>
        {:else if imageNotice?.kind === "limit"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.images.limit", QUICK_NOTE_IMAGE_LIMIT)} tone="warning" role="status" copy={false} onDismiss={() => { imageNotice = null; }} />
          </div>
        {/if}
        {#if persisted?.hasConflict && !readOnly}
          <QuickNoteConflictBanner
            noteId={persisted.id}
            revision={persisted.revision}
            onResolved={conflictResolved}
            onStale={() => void refreshFromCanonical()}
            {mobileLayout}
          />
        {/if}
        {#if status === "conflict"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.editor.conflict")} tone="warning" copy={false}>
              {#snippet actions()}
                <button class="notice-action-text" type="button" disabled={reloadingConflict} onclick={() => void reloadConflict()}>{t("quickNotes.editor.reload")}</button>
                <button class="notice-action-text" type="button" onclick={() => void saveAsCopy()}>{t("quickNotes.editor.saveCopy")}</button>
              {/snippet}
            </Notice>
          </div>
          {#if conflictReloadFailed}
            <div class="mb-2 text-xs" data-quick-note-notice>
              <Notice message={t("quickNotes.editor.reloadFailed")} copy={false} onDismiss={() => { conflictReload = { phase: "idle" }; }} />
            </div>
          {/if}
        {:else if status === "failed"}
          <div class="mb-2 text-xs" data-quick-note-notice>
            <Notice message={t("quickNotes.editor.failed")} retryLabel={t("quickNotes.editor.retry")} copy={false} onRetry={flush} />
          </div>
        {/if}
      </div>
    </div>
    {#if dropActive}
      <div class="quick-note-drop pointer-events-none absolute inset-2 z-10 flex flex-col items-center justify-center gap-2 rounded-[inherit] border-2 border-dashed border-current/45 text-sm font-medium">
        <ImagePlus class="size-6" strokeWidth={1.5} aria-hidden="true" />{t("quickNotes.images.drop")}
      </div>
    {/if}
    {#if !readOnly && !nativeImagePicker}
      <input bind:this={imageInput} type="file" accept={QUICK_NOTE_IMAGE_FILE_ACCEPT} multiple class="hidden" tabindex="-1" aria-hidden="true" onchange={handleImageInput} />
      {#if mobileLayout}
        <!-- The capture hint makes the phone open its camera instead of the gallery. -->
        <input bind:this={cameraInput} type="file" accept="image/*" capture="environment" class="hidden" tabindex="-1" aria-hidden="true" onchange={handleImageInput} />
      {/if}
    {/if}

    {#if mobileLayout}
      {#if !readOnly}
        <!-- The bottom toolbar rides above the keyboard; while the body has focus, the text formatting strip can replace it. -->
        <div class="@container mx-auto w-full max-w-3xl shrink-0">
          <div class="flex w-full items-center gap-1 px-3 pt-1 pb-2 @sm:gap-2" data-quick-note-toolbar>
            {#if toolbar === "formatting"}
              <!-- The strip scrolls sideways when its controls are wider than the screen, keeping the close button in place. -->
              <div class="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto [scrollbar-width:none]">{@render formattingButtons(mobilePlainButton, "bg-current *:text-(--quick-editor-bg)", null)}</div>
              <button class={`${mobilePlainButton} ml-auto`} type="button" aria-label={t("quickNotes.editor.closeFormatting")} title={t("quickNotes.editor.closeFormatting")} onpointerdown={(event) => event.preventDefault()} onclick={() => { toolbar = "actions"; }}><X strokeWidth={1.5} aria-hidden="true" /></button>
            {:else}
              <QuickNoteAddSheet buttonClass={mobileToolbarButton} checklistShown={checklist.length > 0} bind:open={addOpen} onTakePhoto={takePhoto} onAddImages={addImages} onAddDrawing={addDrawing} onAddRecording={addRecording} onToggleChecklist={toggleChecklist} />
              <!-- The dictation pill needs the room of these two. -->
              {#if !dictating}
                <QuickNoteColorPicker {color} {background} {theme} onSelect={updateColor} onSelectBackground={updateBackground} buttonClass={mobileToolbarButton} {mobileLayout} />
                <button class={mobileToolbarButton} type="button" disabled={!bodyFocused} aria-label={t("quickNotes.editor.formatting")} title={t("quickNotes.editor.formatting")} onpointerdown={(event) => event.preventDefault()} onclick={() => { toolbar = "formatting"; }}><Baseline strokeWidth={1.5} aria-hidden="true" /></button>
              {/if}
              {@render dictationButton(mobileToolbarButton)}
              <div class="ml-auto flex items-center gap-1 @sm:gap-2">
                {@render historyButtons(mobileToolbarButton)}
                {@render moreActions(mobileToolbarButton)}
              </div>
            {/if}
          </div>
        </div>
      {/if}
    {:else}
      <footer class="flex min-h-12 shrink-0 flex-wrap items-center gap-0.5 border-t border-current/10 px-2.5 py-2 sm:px-4">
        {#if !readOnly}
          <QuickNoteFormattingPanel buttonClass={toolbarButton} surfaceStyle={formattingSurfaceStyle} host={scrollArea} inside={[editor, dictationPill]} bind:open={formattingOpen}>{@render formattingButtons(toolbarButton, "bg-current/15", "mx-1 h-5 w-px shrink-0 bg-current/15")}</QuickNoteFormattingPanel>
          <QuickNoteColorPicker bind:this={colorPicker} shortcut={QUICK_NOTE_SHORTCUTS.color} {color} {background} {theme} onSelect={updateColor} onSelectBackground={updateBackground} buttonClass={toolbarButton} side="above" />
          <QuickNoteTagPicker bind:this={tagPicker} shortcut={QUICK_NOTE_SHORTCUTS.tag} {tagId} {tags} {theme} defaultColor={untaggedColor} onSelect={updateTag} onCreate={onCreateTag} onPreview={(next) => { newTagLook = next; }} buttonClass={toolbarButton} side="above" />
          <QuickNoteReminderPicker bind:this={reminderPicker} shortcut={QUICK_NOTE_SHORTCUTS.reminder} {reminders} onAdd={addReminder} onRemove={removeReminder} buttonClass={toolbarButton} side="above" />
          <button class={toolbarButton} type="button" aria-label={t("quickNotes.images.add")} title={t("quickNotes.images.add")} onclick={addImages}><ImagePlus class="size-4" strokeWidth={1.5} /></button>
          <button class={toolbarButton} type="button" aria-label={t("quickNotes.drawing.addLabel")} title={t("quickNotes.drawing.addLabel")} onclick={addDrawing}><Brush class="size-4" strokeWidth={1.5} /></button>
          {@render dictationButton(`${toolbarButton} aria-pressed:bg-current/10`, true)}
          <button class={toolbarButton} type="button" aria-label={t("quickNotes.recordings.addLabel")} title={t("quickNotes.recordings.addLabel")} onclick={addRecording}><AudioLines class="size-4" strokeWidth={1.5} /></button>
          {@render checklistButton(toolbarButton)}
          {@render archiveButton(toolbarButton)}
          {@render moreActions(toolbarButton)}
          <div class="ml-auto flex items-center gap-0.5">{@render historyButtons(toolbarButton)}</div>
        {:else if persisted}
          {@render trashedActions(toolbarButton, persisted)}
        {/if}
        <button class={["rounded-md px-3 py-1.5 text-sm font-medium hover:bg-current/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-40", readOnly ? "ml-auto" : "ml-1"]} type="button" title={t("common.withShortcut", t("quickNotes.editor.close"), t("common.escapeKey"))} disabled={transitionPending} onclick={() => void requestClose()}>{t("quickNotes.editor.close")}</button>
      </footer>
    {/if}
  </div>
</div>
{#if viewerIndex !== null}
  {#await import("./QuickNoteImageViewer.svelte") then module}
    {@const QuickNoteImageViewer = module.default}
    <QuickNoteImageViewer
      {images}
      startIndex={viewerIndex}
      {readOnly}
      originRect={imageTileRect}
      onRemove={readOnly ? undefined : removeImage}
      onClose={() => { viewerIndex = null; }}
    />
  {/await}
{/if}
{#if drawingTarget !== null}
  {#await import("./QuickNoteDrawingEditor.svelte") then module}
    {@const QuickNoteDrawingEditor = module.default}
    <QuickNoteDrawingEditor drawing={drawingTarget.kind === "edit" ? drawingTarget.drawing : null} onDone={finishDrawing} />
  {/await}
{/if}
{#if recorderOpen}
  {#await import("./QuickNoteRecorderDialog.svelte") then module}
    {@const QuickNoteRecorderDialog = module.default}
    <QuickNoteRecorderDialog {mobileLayout} onDone={finishRecording} />
  {/await}
{/if}

<style>
  .quick-note-editor {
    background: var(--quick-editor-bg);
    color: var(--quick-editor-fg);
  }

  .quick-note-content {
    caret-color: var(--quick-editor-fg);
  }

  .quick-note-drop {
    background: color-mix(in srgb, var(--quick-editor-bg) 90%, transparent);
  }

  /* Notices sit on the note color, so they follow its contrasting text instead of the app foreground. */
  .quick-note-editor :global([data-quick-note-notice]) {
    --foreground: var(--quick-editor-fg);
    --muted-foreground: color-mix(in srgb, var(--quick-editor-fg) 64%, transparent);
    --accent: color-mix(in srgb, var(--quick-editor-fg) 10%, transparent);
  }

  .quick-note-content[data-empty="true"]::before {
    color: color-mix(in srgb, currentColor 52%, transparent);
    content: attr(data-placeholder);
    left: 0.125rem;
    pointer-events: none;
    position: absolute;
    top: 0.25rem;
  }
</style>
