<script lang="ts">
  import { flushSync, onMount, tick, untrack } from "svelte";
  import { fly } from "svelte/transition";
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Search from "@lucide/svelte/icons/search";
  import Trash2 from "@lucide/svelte/icons/trash";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import {
    addQuickNoteReminder,
    archiveQuickNote,
    deleteQuickNoteTag,
    deleteQuickNotePermanently,
    emptyQuickNotesTrash,
    getQuickNote,
    listQuickNotes,
    QUICK_NOTES_PAGE_SIZE,
    QUICK_NOTES_PAGE_SIZE_MAX,
    listQuickNoteTags,
    QuickNoteTagError,
    restoreQuickNote,
    reorderQuickNote,
    reorderQuickNoteTag,
    removeQuickNoteReminder,
    setQuickNotePinned,
    trashQuickNote,
    unarchiveQuickNote,
    updateQuickNote,
    updateQuickNoteTag,
  } from "$lib/api/quick-notes";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LocalizedError, userErrorMessage } from "$lib/i18n/user-errors";
  import { quickNoteBodyLoaded, quickNoteHasBodyText, quickNotesBodyText } from "$lib/quick-notes/body-text";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { compareQuickNoteTags, quickNoteRelativeViewTagId, quickNoteTagMoveRequest, quickNoteViewIndexForKey, withQuickNoteTagLook } from "$lib/quick-notes/tags";
  import { applyQuickNoteGroupOrder } from "$lib/quick-notes/masonry";
  import {
    cacheQuickNotesAllWindow,
    cacheQuickNotesViewWindow,
    cacheQuickNoteTags,
    preloadQuickNotesInitialSnapshot,
    readQuickNotesInitialSnapshot,
    readQuickNotesViewWindow,
  } from "$lib/quick-notes/initial-snapshot";
  import {
    cursorOnCard,
    scrollTopForCard,
    stepCardSelection,
    type CardDirection,
    type CardKeyboardPlace,
    type CardRect,
  } from "$lib/quick-notes/card-navigation";
  import { createTagAmong } from "$lib/quick-notes/create-tag";
  import { normalizeQuickNoteReminders } from "$lib/quick-notes/reminders";
  import { QUICK_NOTE_SHORTCUTS, quickNoteArrowStep, quickNoteKeyAction, type QuickNoteKeyAction } from "$lib/quick-notes/shortcuts";
  import type { QuickNote, QuickNoteBackground, QuickNotesCollection, QuickNoteTag, QuickNoteUpdate } from "$lib/quick-notes/types";
  import { listenForQuickNotesChanges, publishQuickNotesChanged } from "$lib/quick-notes/window-sync";
  import { appearancePatch, remindersPatch, savedChangeKeepsPlace } from "$lib/quick-notes/note-patches";
  import type { QuickNotesResidentPatch } from "$lib/quick-notes/initial-snapshot";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getQuickNotesLauncher } from "$lib/stores/quick-notes-launcher.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import QuickNoteBackgroundArt from "./QuickNoteBackgroundArt.svelte";
  import QuickNoteColorPicker from "./QuickNoteColorPicker.svelte";
  import QuickNoteEditorModal from "./QuickNoteEditorModal.svelte";
  import QuickNoteTagBar from "./QuickNoteTagBar.svelte";
  import QuickNoteTagManager from "./QuickNoteTagManager.svelte";
  import QuickNoteTagPicker from "./QuickNoteTagPicker.svelte";
  import QuickNoteCopyTextButton from "./QuickNoteCopyTextButton.svelte";
  import QuickNotesMasonry from "./QuickNotesMasonry.svelte";
  import { writePendingTextToClipboard, writeTextToClipboard } from "$lib/utils/clipboard";
  import { prefersReducedMotion } from "$lib/utils/smooth-swap";
  import { TOUCH_LONG_PRESS_MS, touchMovedBeyondSlop } from "$lib/utils/touch-hold";
  import { movedToIndex } from "$lib/utils/sidebar-order";
  import { activateIsolatingKeyboardLayer, captureFocusReturn } from "$lib/modal-focus";
  import {
    appNavigationShortcut,
    FIND_SHORTCUT,
    formatShortcut,
    isFindShortcut,
    isNewQuickNoteShortcut,
    NEW_QUICK_NOTE_SHORTCUT,
    typedSearchText,
  } from "$lib/keyboard-shortcuts";
  import { cn } from "$lib/utils";

  let {
    onClose,
    mobileLayout = false,
  }: {
    onClose: () => void;
    mobileLayout?: boolean;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
  const preferences = getPreferences();
  const mobileBackStack = getMobileBackStack();
  const initialSnapshot = readQuickNotesInitialSnapshot();
  let panel = $state<HTMLDivElement | null>(null);
  let searchInput = $state<HTMLInputElement | null>(null);
  let searchButton = $state<HTMLButtonElement | null>(null);
  let collection = $state<QuickNotesCollection>("active");
  let renderedCollection = $state<QuickNotesCollection>("active");
  let selectedTagId = $state<string | null>(null);
  let tags = $state<QuickNoteTag[]>(initialSnapshot?.tags ?? []);
  let searchText = $state("");
  let searchOpen = $state(false);
  let animateLayout = $state(false);
  let notes = $state<QuickNote[]>(initialSnapshot?.window.notes ?? []);
  let nextCursor = $state<string | null>(initialSnapshot?.window.nextCursor ?? null);
  /** The note window read; a reset replaces the window and supersedes a page append, and an append waits for any read. */
  type NotesLoad = { phase: "idle" } | { phase: "loading"; mode: "reset" | "more"; generation: number };
  let notesLoad = $state.raw<NotesLoad>({ phase: "idle" });
  const loading = $derived(notesLoad.phase === "loading" && notesLoad.mode === "reset");
  const loadingMore = $derived(notesLoad.phase === "loading" && notesLoad.mode === "more");
  let initializing = $state(initialSnapshot === null);
  let loadError = $state("");
  let editorNote = $state<QuickNote | null | undefined>(undefined);
  let editor = $state<ReturnType<typeof QuickNoteEditorModal> | null>(null);
  /** The note being read for the editor; a newer open, or an editor opened meanwhile, drops its result. */
  let openingNote: symbol | null = null;
  /** Whether a note picked to open is still being read, during which its card already gives way to the editor. */
  let readingNote = $state(false);
  /** The notes waiting for confirmation of their permanent deletion. */
  let deleteTargets = $state<QuickNote[]>([]);
  let deleteTagTarget = $state<QuickNoteTag | null>(null);
  let movingTag = $state(false);
  let confirmEmptyTrash = $state(false);
  let undoMessage = $state("");
  let reorderAnnouncement = $state("");
  let undoAction = $state<(() => Promise<void>) | null>(null);
  /**
   * The notes selected by a touch hold, a tap during a selection, a card's selection circle, a right click, or the
   * keyboard, whose actions show in a bar at the bottom of the panel.
   */
  let selectedNoteIds = $state<string[]>([]);
  /** The note the arrow keys continue from, which outlives its selection so they resume there after an action. */
  let keyboardPlace: CardKeyboardPlace | null = null;
  let scroller = $state<HTMLDivElement | null>(null);
  let pinnedMasonry = $state<ReturnType<typeof QuickNotesMasonry> | null>(null);
  let otherMasonry = $state<ReturnType<typeof QuickNotesMasonry> | null>(null);
  let selectionColorPicker = $state<ReturnType<typeof QuickNoteColorPicker> | null>(null);
  let selectionTagPicker = $state<ReturnType<typeof QuickNoteTagPicker> | null>(null);
  let selectionCopyButton = $state<ReturnType<typeof QuickNoteCopyTextButton> | null>(null);
  let undoTimer: ReturnType<typeof setTimeout> | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let loadGeneration = 0;
  let reorderWorkerRunning = false;
  const pendingReorders = new Map<string, {
    id: string;
    previousId: string | null;
    nextId: string | null;
    tagId: string | null;
  }>();

  const pinnedNotes = $derived(renderedCollection === "active" ? notes.filter((note) => note.pinned) : []);
  const otherNotes = $derived(renderedCollection === "active" ? notes.filter((note) => !note.pinned) : notes);
  const selectedTag = $derived(tags.find((tag) => tag.id === selectedTagId) ?? null);
  /** Color a new note starts with: the tag of the current view, or the default for untagged notes. */
  const creationColor = $derived(selectedTag?.color ?? preferences.quickNotesDefaultColor);
  const creationBackground = $derived(selectedTag ? selectedTag.background : preferences.quickNotesDefaultBackground);
  const creationColors = $derived(getQuickNoteColor(creationColor, theme.current));
  const reorderable = $derived(
    collection === "active"
      && renderedCollection === "active"
      && searchText.trim() === ""
      && !loading,
  );
  const emptyMessage = $derived(searchText.trim()
    ? t("quickNotes.empty.search")
    : collection === "archive"
      ? t("quickNotes.empty.archive")
      : collection === "trash"
        ? t("quickNotes.empty.trash")
        : null);
  const selectedIdSet = $derived(new Set(selectedNoteIds));
  /** The selected notes still in the view, in view order. */
  const selectedNotes = $derived(notes.filter((note) => selectedIdSet.has(note.id)));
  /** The note whose color, background, and tag the selection bar's pickers show checked. */
  const selectionAnchor = $derived(selectedNotes[0] ?? null);
  const selectionShown = $derived(selectedNotes.length > 0);
  /** The phone + button, shown in the notes view while no selection bar takes the bottom. The undo toast covers it. */
  const createButtonShown = $derived(mobileLayout && renderedCollection === "active" && !selectionShown);
  const selectionPinned = $derived(selectedNotes.every((note) => note.pinned));
  const everythingSelected = $derived(nextCursor === null && notes.length > 0 && selectedNotes.length === notes.length);
  const selectionBarButton = $derived(mobileLayout
    ? "flex h-12 w-12 min-w-9 shrink items-center justify-center rounded-xl text-foreground transition-colors active:bg-accent aria-expanded:bg-accent aria-pressed:bg-accent"
    : "flex size-8 shrink-0 items-center justify-center rounded-lg text-foreground transition-colors hover:bg-accent aria-expanded:bg-accent aria-pressed:bg-accent");
  /** The tooltip of a selection action with its shortcut. Phones have no keys to name. */
  const hint = (label: string, shortcut: keyof typeof QUICK_NOTE_SHORTCUTS): string =>
    mobileLayout ? label : t("common.withShortcut", label, formatShortcut(QUICK_NOTE_SHORTCUTS[shortcut]));
  /** The room kept around a note the arrow keys reach, which leaves it clear of the selection bar below. */
  const SELECTED_NOTE_ROOM_ABOVE_PX = 12;
  const SELECTED_NOTE_ROOM_BELOW_PX = 68;
  const selectionBarMotion = { y: 12, duration: prefersReducedMotion() ? 0 : 160 };
  const childOverlayOpen = $derived(editorNote !== undefined || deleteTargets.length > 0 || deleteTagTarget !== null || confirmEmptyTrash);
  /** On phones the panel is a page that fills the area its host gives it, above the bottom bar. */
  const panelClass = $derived(mobileLayout
    ? "relative flex h-full w-full flex-col overflow-hidden text-foreground outline-none"
    : "surface-dialog fixed inset-0 z-50 m-auto flex w-[min(1000px,calc(100vw-1rem))] flex-col overflow-hidden text-foreground outline-none");
  const panelStyle = $derived(mobileLayout
    ? "background-color:var(--cal-bg);"
    : "height: min(680px, calc(100dvh - var(--titlebar-h) - 12px)); background-color: var(--cal-bg);");
  /** Whether the desktop new tag name field is open, which hides search, Archive, and Trash so it gets their room. */
  let namingTag = $state(false);
  /** Whether the search field shows, which hides the other header buttons so it gets their room. */
  const searching = $derived(searchOpen && !namingTag);
  const compactHeaderButton = $derived(mobileLayout
    ? "flex min-h-12 min-w-12 shrink-0 items-center justify-center rounded-xl text-foreground transition-colors active:bg-accent"
    : "flex size-7 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent/60");

  /** The read in flight, which a request for more notes waits on instead of starting another. */
  let pendingLoad: Promise<void> | null = null;

  /**
   * Reads the current view. A reset replaces the loaded notes, reading at least `minimum` notes first so a reload keeps
   * the notes past the first page in view; otherwise the next page is appended.
   */
  function load(reset = true, minimum = 0): Promise<void> {
    if (!reset && notesLoad.phase === "loading") return pendingLoad ?? Promise.resolve();
    const run = readNotes(reset, minimum);
    pendingLoad = run;
    void run.finally(() => {
      if (pendingLoad === run) pendingLoad = null;
    });
    return run;
  }

  async function readNotes(reset: boolean, minimum: number): Promise<void> {
    const generation = ++loadGeneration;
    const requestedCollection = collection;
    const requestedTagId = requestedCollection === "active" ? selectedTagId : null;
    const requestedSearchText = searchText.trim();
    const requestedCursor = reset ? null : nextCursor;
    notesLoad = { phase: "loading", mode: reset ? "reset" : "more", generation };
    if (reset) loadError = "";
    try {
      const noteWindow = await listQuickNotes(
        requestedCollection,
        requestedSearchText,
        requestedTagId,
        requestedCursor,
      );
      const read = [...noteWindow.notes];
      const readIds = new Set(read.map((note) => note.id));
      let readCursor = noteWindow.nextCursor;
      // The first page stays its own read, since it is the window cached for the next open.
      while (reset && readCursor !== null && read.length < minimum && generation === loadGeneration) {
        const pageSize = Math.min(QUICK_NOTES_PAGE_SIZE_MAX, Math.max(QUICK_NOTES_PAGE_SIZE, minimum - read.length));
        const page = await listQuickNotes(requestedCollection, requestedSearchText, requestedTagId, readCursor, pageSize);
        for (const note of page.notes) {
          if (readIds.has(note.id)) continue;
          readIds.add(note.id);
          read.push(note);
        }
        readCursor = page.nextCursor;
      }
      if (generation !== loadGeneration) return;
      const loadedIds = new Set(notes.map((note) => note.id));
      notes = reset
        ? read
        : [...notes, ...read.filter((note) => !loadedIds.has(note.id))];
      if (reset) renderedCollection = requestedCollection;
      nextCursor = readCursor;
      if (reset && requestedCollection === "active" && requestedTagId === null && requestedSearchText === "") {
        cacheQuickNotesAllWindow(noteWindow);
      } else if (reset && requestedSearchText === "") {
        cacheQuickNotesViewWindow(requestedCollection, requestedTagId, noteWindow);
      }
    } catch (error: unknown) {
      if (generation !== loadGeneration) return;
      console.warn("Quick notes could not be loaded:", error);
      loadError = userErrorMessage(error, t("quickNotes.loadFailed"));
    } finally {
      if (notesLoad.phase === "loading" && notesLoad.generation === generation) notesLoad = { phase: "idle" };
    }
  }

  function restoreCachedView(nextCollection: QuickNotesCollection, nextTagId: string | null): void {
    const cached = readQuickNotesViewWindow(nextCollection, nextTagId);
    if (!cached) return;
    notes = cached.notes;
    nextCursor = cached.nextCursor;
    renderedCollection = nextCollection;
  }

  /** The tag view Archive or Trash was opened from, which pressing the same button again returns to. */
  let tagBeforeCollection = $state<string | null>(null);

  /** Opens Archive or Trash, or returns to the view it was opened from when it is already showing. */
  function toggleCollection(next: Exclude<QuickNotesCollection, "active">): void {
    if (collection === next) {
      const previous = tagBeforeCollection;
      selectTag(previous !== null && tags.some((tag) => tag.id === previous) ? previous : null);
      return;
    }
    if (collection === "active") tagBeforeCollection = selectedTagId;
    selectCollection(next);
  }

  function selectCollection(next: QuickNotesCollection): void {
    if (collection === next && selectedTagId === null) return;
    dismissSelection();
    animateLayout = false;
    collection = next;
    selectedTagId = null;
    nextCursor = null;
    if (searchText.trim() === "") restoreCachedView(next, null);
    void load();
  }

  function selectTag(tagId: string | null): void {
    if (collection === "active" && selectedTagId === tagId) return;
    dismissSelection();
    animateLayout = false;
    collection = "active";
    selectedTagId = tagId;
    nextCursor = null;
    if (searchText.trim() === "") restoreCachedView("active", tagId);
    void load();
  }

  async function loadTags(): Promise<void> {
    tags = await listQuickNoteTags();
    cacheQuickNoteTags(tags);
    if (selectedTagId && !tags.some((tag) => tag.id === selectedTagId)) {
      selectedTagId = null;
    }
  }

  /** Creates a tag, rejecting with an error whose message can be shown as is. */
  async function createTag(name: string, color: EventColor, background: QuickNoteBackground | null = null): Promise<QuickNoteTag> {
    try {
      const result = await createTagAmong(tags, { name, color, background }, t);
      tags = result.tags;
      return result.created;
    } catch (error: unknown) {
      const cause = error instanceof Error ? error.cause : null;
      if (cause instanceof QuickNoteTagError && cause.code === "limit_reached") void loadTags();
      throw error;
    }
  }

  function tagErrorMessage(error: unknown): string {
    if (error instanceof QuickNoteTagError && error.code === "duplicate_name") return t("quickNotes.tag.duplicateName");
    if (error instanceof QuickNoteTagError && error.code === "not_found") return t("quickNotes.tag.notFound");
    return t("quickNotes.tag.updateFailed");
  }

  /** Saves a tag's name, color, and background; existing notes keep the ones they already have. */
  async function updateTag(
    tag: QuickNoteTag,
    name: string,
    color: EventColor,
    background: QuickNoteBackground | null = tag.background,
  ): Promise<void> {
    try {
      const updated = await updateQuickNoteTag(tag.id, name, color, background);
      tags = tags.map((current) => current.id === updated.id ? updated : current).sort(compareQuickNoteTags);
      cacheQuickNoteTags(tags);
      publishQuickNotesChanged();
    } catch (error: unknown) {
      if (error instanceof QuickNoteTagError && error.code === "not_found") void loadTags();
      throw new LocalizedError(tagErrorMessage(error), { cause: error });
    }
  }

  function colorTag(tag: QuickNoteTag, color: EventColor): void {
    saveTagAppearance(tag, color, tag.background);
  }

  function backgroundTag(tag: QuickNoteTag, background: QuickNoteBackground | null): void {
    saveTagAppearance(tag, tag.color, background);
  }

  function saveTagAppearance(tag: QuickNoteTag, color: EventColor, background: QuickNoteBackground | null): void {
    loadError = "";
    void updateTag(tag, tag.name, color, background).catch((error: unknown) => {
      console.warn("Quick note tag could not be updated:", error);
      loadError = userErrorMessage(error, t("quickNotes.tag.updateFailed"));
    });
  }

  /** Moves a tag to `targetIndex` in the tag order, showing the new order while the move saves. */
  async function moveTag(id: string, targetIndex: number): Promise<void> {
    if (movingTag) return;
    const ids = tags.map((tag) => tag.id);
    const request = quickNoteTagMoveRequest(ids, id, targetIndex);
    if (!request) return;
    const byId = new Map(tags.map((tag) => [tag.id, tag]));
    tags = movedToIndex(ids, id, targetIndex).flatMap((tagId) => byId.get(tagId) ?? []);
    movingTag = true;
    loadError = "";
    try {
      await reorderQuickNoteTag(request);
      publishQuickNotesChanged();
    } catch (error: unknown) {
      loadError = error instanceof QuickNoteTagError && error.code === "not_found"
        ? t("quickNotes.tag.notFound")
        : t("quickNotes.tag.moveFailed");
    } finally {
      movingTag = false;
    }
    try {
      await loadTags();
    } catch (error: unknown) {
      console.warn("Quick notes could not be loaded:", error);
      loadError = userErrorMessage(error, t("quickNotes.loadFailed"));
    }
  }

  async function confirmDeleteTag(): Promise<void> {
    const target = deleteTagTarget;
    if (!target) return;
    deleteTagTarget = null;
    if (selectedTagId === target.id) selectTag(null);
    await runMutation(async () => {
      await deleteQuickNoteTag(target.id);
      await loadTags();
    });
  }

  function updateSearch(value: string): void {
    animateLayout = false;
    searchText = value;
    keyboardPlace = null;
    if (value.trim() === "") {
      restoreCachedView(collection, collection === "active" ? selectedTagId : null);
    }
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void load(), 200);
  }

  /** Shows the search field at once, so a key typed right after the one that opened it already lands there. */
  function openSearch(): void {
    flushSync(() => { searchOpen = true; });
    searchInput?.focus();
  }

  /** Opens the search with a key typed anywhere in the panel, after any text the field already holds. */
  function typeIntoSearch(text: string): void {
    openSearch();
    if (text === "") return;
    flushSync(() => updateSearch(searchText + text));
    searchInput?.setSelectionRange(searchText.length, searchText.length);
  }

  function closeSearch(): void {
    searchOpen = false;
    if (searchText) updateSearch("");
    void tick().then(() => searchButton?.focus());
  }

  function revisionRequest(note: QuickNote): { id: string; expectedRevision: number } {
    return { id: note.id, expectedRevision: note.revision };
  }

  function showUndo(message: string, action: () => Promise<void>): void {
    if (undoTimer) clearTimeout(undoTimer);
    undoMessage = message;
    undoAction = action;
    undoTimer = setTimeout(dismissUndo, 5_000);
  }

  function dismissUndo(): void {
    if (undoTimer) clearTimeout(undoTimer);
    undoTimer = null;
    undoMessage = "";
    undoAction = null;
  }

  function runUndo(): void {
    const action = undoAction;
    dismissUndo();
    if (action) void action();
  }

  /** The tail of the queued note changes; it never rejects, since `applyMutation` reports failures. */
  let mutationQueue: Promise<void> = Promise.resolve();

  /**
   * Queues a change behind the earlier ones, since pickers stay open and a later change must read the revisions an
   * earlier one saved.
   */
  function runMutation<T>(
    action: () => Promise<T>,
    patchFor?: (result: T) => QuickNotesResidentPatch | null,
  ): Promise<void> {
    const run = mutationQueue.then(() => applyMutation(action, patchFor));
    mutationQueue = run;
    return run;
  }

  /**
   * Runs a change, then shows it. A change that keeps every note in its place is applied to the loaded notes as
   * saved; any other change reloads the view. A change over several notes can fail partway, so a failure also reloads,
   * which shows what was saved, before it is reported.
   *
   * @param patchFor - Gives the saved change as a patch when it keeps the view's notes in place, or null to reload.
   */
  async function applyMutation<T>(
    action: () => Promise<T>,
    patchFor?: (result: T) => QuickNotesResidentPatch | null,
  ): Promise<void> {
    animateLayout = true;
    loadError = "";
    let failure: { error: unknown } | null = null;
    let patch: QuickNotesResidentPatch | null = null;
    try {
      const result = await action();
      patch = patchFor?.(result) ?? null;
    } catch (error: unknown) {
      failure = { error };
    }
    publishQuickNotesChanged(patch ?? undefined);
    // A read in flight may have started before the change, so it is read again instead.
    if (patch && notesLoad.phase !== "loading") {
      const patched = patch.apply(notes);
      notes = selectedTagId ? patched.filter((note) => note.tagId === selectedTagId) : patched;
      return;
    }
    // The reload reads as far as the view was loaded, so the notes past the first page, and their selection, stay.
    await load(true, notes.length);
    if (failure) {
      console.warn("Quick note change failed:", failure.error);
      loadError = userErrorMessage(failure.error, t("quickNotes.actionFailed"));
    }
  }

  /** Applies a change to each note in turn, stopping at the first failure. */
  async function eachNote<T>(targets: readonly QuickNote[], change: (note: QuickNote) => Promise<T>): Promise<T[]> {
    const results: T[] = [];
    for (const note of targets) results.push(await change(note));
    return results;
  }

  /** The loaded state of notes picked before a queued change ran, which carries the revisions earlier changes saved. */
  function latest(targets: readonly QuickNote[]): QuickNote[] {
    return targets.map((note) => notes.find((current) => current.id === note.id) ?? note);
  }

  /** Shows a note's reminder times at once, while the queued change saves them. */
  function showNoteReminders(noteId: string, change: (times: readonly number[]) => number[]): void {
    notes = notes.map((note) => note.id === noteId ? { ...note, reminders: change(note.reminders) } : note);
  }

  function addNoteReminder(target: QuickNote, time: number): void {
    showNoteReminders(target.id, (times) => normalizeQuickNoteReminders([...times, time]));
    void runMutation(() => addQuickNoteReminder(target.id, time), (times) => remindersPatch(target.id, times));
  }

  function removeNoteReminder(target: QuickNote, time: number): void {
    showNoteReminders(target.id, (times) => times.filter((current) => current !== time));
    void runMutation(() => removeQuickNoteReminder(target.id, time), (times) => remindersPatch(target.id, times));
  }

  function pinNotes(targets: readonly QuickNote[], pinned: boolean): void {
    void runMutation(() => eachNote(
      latest(targets).filter((note) => note.pinned !== pinned),
      (note) => setQuickNotePinned(revisionRequest(note), pinned),
    ));
  }

  async function flushPendingReorders(): Promise<void> {
    if (reorderWorkerRunning) return;
    reorderWorkerRunning = true;
    try {
      while (pendingReorders.size > 0) {
        const requests = [...pendingReorders.values()];
        pendingReorders.clear();
        for (const request of requests) await reorderQuickNote(request);
        publishQuickNotesChanged();
      }
    } catch (error: unknown) {
      pendingReorders.clear();
      reorderAnnouncement = t("quickNotes.reorderFailed");
      console.warn("Quick note order could not be saved:", error);
      loadError = userErrorMessage(error, t("quickNotes.reorderFailed"));
      await load(true, notes.length);
    } finally {
      reorderWorkerRunning = false;
      if (pendingReorders.size > 0) void flushPendingReorders();
    }
  }

  function reorderNoteGroup(
    orderedIds: readonly string[],
    movedId: string,
    position: number,
    pinned: boolean,
  ): void {
    if (!reorderable) return;
    notes = applyQuickNoteGroupOrder(notes, orderedIds);
    animateLayout = true;
    reorderAnnouncement = t("quickNotes.reordered", position + 1, orderedIds.length);
    pendingReorders.set(pinned ? "pinned" : "other", {
      id: movedId,
      previousId: orderedIds[position - 1] ?? null,
      nextId: orderedIds[position + 1] ?? null,
      tagId: selectedTagId,
    });
    void flushPendingReorders();
  }

  /**
   * Rewrites the color, background, or tag of notes from their latest saved state, keeping every other field.
   *
   * @param setsTag - Whether the change sets a tag, which can move notes between tag views.
   */
  function rewriteNotes(
    targets: readonly QuickNote[],
    change: (full: QuickNote) => Pick<QuickNoteUpdate, "color" | "background" | "tagId">,
    setsTag = false,
  ): void {
    void runMutation(() => eachNote(targets, async (note) => {
      const full = await getQuickNote(note.id);
      return updateQuickNote({
        id: full.id,
        expectedRevision: full.revision,
        title: full.title,
        runs: full.runs,
        images: full.images,
        recordings: full.recordings,
        pinned: full.pinned,
        ...change(full),
      });
    }), (saved) => savedChangeKeepsPlace(collection, searchText) ? appearancePatch(saved, setsTag) : null);
  }

  /** Copies the text of the notes without their titles. Listed notes can be previews, so shortened ones are read in full. */
  async function copyNotesText(targets: readonly QuickNote[]): Promise<boolean> {
    try {
      if (targets.every(quickNoteBodyLoaded)) await writeTextToClipboard(quickNotesBodyText(targets));
      else await writePendingTextToClipboard(Promise.all(targets.map((note) => getQuickNote(note.id))).then(quickNotesBodyText));
      return true;
    } catch (error: unknown) {
      console.warn("Copying quick note text failed:", error);
      loadError = t("quickNotes.editor.copyTextFailed");
      return false;
    }
  }

  function colorNotes(targets: readonly QuickNote[], color: QuickNote["color"]): void {
    rewriteNotes(targets, (full) => ({ color, background: full.background, tagId: full.tagId }));
  }

  function backgroundNotes(targets: readonly QuickNote[], background: QuickNote["background"]): void {
    rewriteNotes(targets, (full) => ({ color: full.color, background, tagId: full.tagId }));
  }

  /**
   * Tags notes, which also take the tag's look; clearing the tag keeps each note's own. The loaded notes show it at once,
   * while the queued change saves it, so a note that previewed a new tag never flashes back to its former look.
   */
  function tagNotes(targets: readonly QuickNote[], tagId: string | null): void {
    const tag = tags.find((current) => current.id === tagId);
    const tagged = new Set(targets.map((note) => note.id));
    const withTag = (note: QuickNote): QuickNote => ({ ...note, ...withQuickNoteTagLook(note, tag), tagId });
    notes = notes.map((note) => tagged.has(note.id) ? withTag(note) : note);
    rewriteNotes(targets, (full) => ({ ...withQuickNoteTagLook(full, tag), tagId }), true);
  }

  /**
   * Moves notes between collections, offering to undo the move for every note that moved, including those moved
   * before a failure stopped the rest.
   */
  function moveNotes(
    targets: readonly QuickNote[],
    move: (request: { id: string; expectedRevision: number }) => Promise<QuickNote>,
    moveBack: (request: { id: string; expectedRevision: number }) => Promise<QuickNote>,
    message: (count: number) => string,
  ): void {
    void runMutation(async () => {
      const moved: QuickNote[] = [];
      try {
        for (const note of latest(targets)) moved.push(await move(revisionRequest(note)));
      } finally {
        if (moved.length > 0) {
          showUndo(message(moved.length), () => runMutation(() => eachNote(moved, (note) => moveBack(revisionRequest(note)))));
        }
      }
    });
  }

  function archiveNotes(targets: readonly QuickNote[]): void {
    moveNotes(targets, archiveQuickNote, unarchiveQuickNote, (count) => t("quickNotes.movedToArchive", count));
  }

  function unarchiveNotes(targets: readonly QuickNote[]): void {
    void runMutation(() => eachNote(latest(targets), (note) => unarchiveQuickNote(revisionRequest(note))));
  }

  function trashNotes(targets: readonly QuickNote[]): void {
    moveNotes(targets, trashQuickNote, restoreQuickNote, (count) => t("quickNotes.movedToTrash", count));
  }

  function restoreNotes(targets: readonly QuickNote[]): void {
    moveNotes(targets, restoreQuickNote, trashQuickNote, (count) => t("quickNotes.restored", count));
  }

  function clearSelection(): void {
    selectedNoteIds = [];
    if (keyboardPlace) keyboardPlace = { cursor: keyboardPlace.cursor, extension: null };
  }

  /** Clears the selection on purpose, after which the arrow keys start over from the first note. */
  function dismissSelection(): void {
    selectedNoteIds = [];
    keyboardPlace = null;
  }

  /** The places of every note in the scrolled content, across the pinned notes and the others. */
  function noteRects(): CardRect[] {
    if (!scroller) return [];
    const bounds = scroller.getBoundingClientRect();
    const origin = { left: bounds.left - scroller.scrollLeft, top: bounds.top - scroller.scrollTop };
    return [...(pinnedMasonry?.cardRects(origin) ?? []), ...(otherMasonry?.cardRects(origin) ?? [])];
  }

  /** Lets the arrow keys continue from a note the pointer chose. */
  function moveKeyboardTo(noteId: string): void {
    if (mobileLayout) return;
    const rect = noteRects().find((candidate) => candidate.id === noteId);
    if (rect) keyboardPlace = { cursor: cursorOnCard(rect), extension: null };
  }

  function selectNote(noteId: string): void {
    addToSelection(noteId);
    moveKeyboardTo(noteId);
  }

  function toggleNote(noteId: string): void {
    toggleSelection(noteId);
    moveKeyboardTo(noteId);
  }

  /** Moves the selection to the next note in a direction, or widens it up to that note, and keeps the note in view. */
  function stepSelection(step: { direction: CardDirection; extend: boolean }, repeated: boolean): void {
    const rects = noteRects();
    const stepped = stepCardSelection(rects, keyboardPlace, selectedNotes.map((note) => note.id), step);
    if (!stepped || !scroller) return;
    const { noteId } = stepped.place.cursor;
    // The last note stays selected while the next page is read, and the following press goes on into it.
    if (step.direction === "down" && keyboardPlace?.cursor.noteId === noteId && nextCursor && notesLoad.phase === "idle") {
      animateLayout = true;
      void load(false);
    }
    keyboardPlace = stepped.place;
    selectedNoteIds = stepped.selectedIds;
    const rect = rects.find((candidate) => candidate.id === noteId);
    if (!rect) return;
    [...scroller.querySelectorAll<HTMLElement>("[data-quick-note-id]")]
      .find((element) => element.dataset.quickNoteId === noteId)
      ?.focus({ preventScroll: true });
    const top = scrollTopForCard(rects, rect, {
      scrollTop: scroller.scrollTop,
      height: scroller.clientHeight,
      roomAbove: SELECTED_NOTE_ROOM_ABOVE_PX,
      roomBelow: SELECTED_NOTE_ROOM_BELOW_PX,
    });
    if (Math.abs(top - scroller.scrollTop) < 1) return;
    // A held key scrolls at once, since each new smooth scroll would hold back the one before it.
    scroller.scrollTo({ top, behavior: repeated || prefersReducedMotion() ? "instant" : "smooth" });
  }

  /** Runs a shortcut on the selected notes. Returns whether the shortcut means something for them. */
  function runSelectionShortcut(action: QuickNoteKeyAction, target: Element | null): boolean {
    if (action === "selectAll") {
      void selectEverything();
      return true;
    }
    // No action of the collection uses this key. Keeping it stops a webview that reloads the page with Ctrl+R.
    if (action === "reminder") return true;
    if (!selectionShown) return false;
    const inTrash = renderedCollection === "trash";
    switch (action) {
      case "open": {
        // Enter keeps pressing a focused button that belongs to no note.
        const control = target?.closest("button, a") ?? null;
        if (selectedNotes.length !== 1 || (control && !control.closest("[data-quick-note-id]"))) return false;
        void openNote(selectedNotes[0]);
        return true;
      }
      case "archive":
        actOnSelection(inTrash ? restoreNotes : renderedCollection === "archive" ? unarchiveNotes : archiveNotes, true);
        return true;
      case "trash":
        if (inTrash) actOnSelection((targets) => { deleteTargets = targets; }, true);
        else actOnSelection(trashNotes, true);
        return true;
      case "copyText":
        // Text selected on the page, such as in a message, is what the person means to copy.
        if (inTrash || document.getSelection()?.isCollapsed === false) return false;
        void selectionCopyButton?.copy();
        return true;
      case "pin":
        if (renderedCollection !== "active") return false;
        actOnSelection((targets) => pinNotes(targets, !selectionPinned), false);
        return true;
      case "color":
        if (inTrash) return false;
        selectionColorPicker?.openFromShortcut();
        return true;
      case "tag":
        if (inTrash) return false;
        selectionTagPicker?.openFromShortcut();
        return true;
      default:
        return false;
    }
  }

  function addToSelection(noteId: string): void {
    if (!selectedNoteIds.includes(noteId)) selectedNoteIds = [...selectedNoteIds, noteId];
  }

  function removeFromSelection(noteId: string): void {
    selectedNoteIds = selectedNoteIds.filter((id) => id !== noteId);
  }

  function toggleSelection(noteId: string): void {
    if (selectedNoteIds.includes(noteId)) removeFromSelection(noteId);
    else addToSelection(noteId);
  }

  function toggleSelectEverything(): void {
    if (everythingSelected) dismissSelection();
    else void selectEverything();
  }

  /**
   * Selects every note of the current view, reading the pages not loaded yet first. Switching views meanwhile, or a page
   * that fails, selects nothing.
   */
  async function selectEverything(): Promise<void> {
    if (keyboardPlace) keyboardPlace = { cursor: keyboardPlace.cursor, extension: null };
    const viewKey = (): string => `${collection}:${selectedTagId ?? ""}:${searchText}`;
    const view = viewKey();
    while (nextCursor !== null || notesLoad.phase === "loading") {
      const cursor = nextCursor;
      const waited = notesLoad.phase === "loading";
      // A read in flight is waited on rather than repeated.
      await load(false);
      if (view !== viewKey()) return;
      // A page that failed leaves the cursor where it was; selecting only part of the view would not be all of it.
      if (!waited && nextCursor === cursor) return;
    }
    selectedNoteIds = notes.map((note) => note.id);
  }

  /** Runs a selection bar action on the selected notes; actions that move them out of the view also end the selection. */
  function actOnSelection(action: (targets: QuickNote[]) => void, endsSelection: boolean): void {
    const targets = selectedNotes;
    if (targets.length === 0) return;
    if (endsSelection) clearSelection();
    action(targets);
  }

  /**
   * Ends a selection the way a phone's selection mode ends: Android Back, Escape, or a press anywhere in the panel
   * outside the notes and the action bar. A press on a note adds it to the selection or takes it out rather than
   * opening it, while scrolling, holds, and the bar's own pickers keep the selection.
   */
  function activateSelectionDismissal(): () => void {
    let press: { touch: boolean; at: number; x: number; y: number } | null = null;
    const recordPress = (event: PointerEvent): void => {
      press = { touch: event.pointerType === "touch", at: event.timeStamp, x: event.clientX, y: event.clientY };
    };
    const dismissOnTap = (event: MouseEvent): void => {
      const target = event.target instanceof Element ? event.target : null;
      if (!target || !panel?.contains(target) || target.closest("[data-quick-note-selection-bar]")) return;
      // A hold or a drag sends its own click on release, and the gesture already chose what is selected.
      if (target.closest("[data-quick-note-dragged]")) return;
      if (press?.touch && event.timeStamp - press.at >= TOUCH_LONG_PRESS_MS) return;
      if (press && touchMovedBeyondSlop(event.clientX - press.x, event.clientY - press.y)) return;
      const noteId = target.closest<HTMLElement>("[data-quick-note-id]")?.dataset.quickNoteId;
      if (noteId !== undefined) {
        event.preventDefault();
        event.stopPropagation();
        toggleNote(noteId);
        return;
      }
      dismissSelection();
    };
    const releaseBack = mobileBackStack.activate({ handle: dismissSelection });
    window.addEventListener("pointerdown", recordPress, { capture: true });
    window.addEventListener("click", dismissOnTap, { capture: true });
    return () => {
      releaseBack();
      window.removeEventListener("pointerdown", recordPress, { capture: true });
      window.removeEventListener("click", dismissOnTap, { capture: true });
    };
  }

  const quickNotesLauncher = getQuickNotesLauncher();

  // A note requested from outside the panel, such as by a reminder notification, opens unless another is being edited.
  $effect(() => {
    const request = quickNotesLauncher.request;
    if (!request) return;
    untrack(() => {
      quickNotesLauncher.consume(request);
      if (editorNote === undefined) void openNote({ id: request.noteId });
    });
  });

  async function openNote(note: Pick<QuickNote, "id">): Promise<void> {
    const request = Symbol("open quick note");
    openingNote = request;
    readingNote = true;
    loadError = "";
    try {
      const opened = await getQuickNote(note.id);
      if (openingNote !== request || editorNote !== undefined) return;
      editorNote = opened;
    } catch (error: unknown) {
      if (openingNote !== request) return;
      console.warn("Quick note could not be opened:", error);
      loadError = userErrorMessage(error, t("quickNotes.openFailed"));
    } finally {
      if (openingNote === request) readingNote = false;
    }
  }

  /** Whether the open editor saved a change that can move a note, so closing it reads the view again. */
  let editorMovedNotes = false;

  function noteSaved(saved: QuickNote): void {
    animateLayout = true;
    const index = notes.findIndex((note) => note.id === saved.id);
    if (index === -1 || notes[index].pinned !== saved.pinned || !savedChangeKeepsPlace(collection, searchText)) {
      editorMovedNotes = true;
    }
    if (selectedTagId && saved.tagId !== selectedTagId) {
      notes = notes.filter((note) => note.id !== saved.id);
      return;
    }
    if (index === -1) notes = [saved, ...notes];
    else notes = notes.map((note) => note.id === saved.id ? saved : note);
  }

  /** Closes the editor, reading the view again only when a saved change can have moved a note. */
  function editorClosed(): void {
    editorNote = undefined;
    if (!editorMovedNotes) return;
    editorMovedNotes = false;
    void load(true, notes.length);
  }

  function closeEditorAnd(action: (targets: QuickNote[]) => void, note: QuickNote): void {
    editorNote = undefined;
    editorMovedNotes = false;
    action([note]);
  }

  async function confirmDelete(): Promise<void> {
    const targets = deleteTargets;
    if (targets.length === 0) return;
    deleteTargets = [];
    editorNote = undefined;
    await runMutation(() => eachNote(targets, (note) => deleteQuickNotePermanently(note.id)));
  }

  async function emptyTrash(): Promise<void> {
    confirmEmptyTrash = false;
    await runMutation(() => emptyQuickNotesTrash());
  }

  /** Opens a new note, saving and closing an open one first. An empty new note is already that. */
  async function openNewNote(): Promise<void> {
    if (editorNote !== undefined) {
      if (!editor || editor.isBlank() || !(await editor.settle())) return;
      editorClosed();
      await tick();
    }
    editorNote = null;
  }

  /**
   * Handles the panel's own keys ahead of the app, which leaves its shortcuts inactive while the panel is open.
   * Returns whether the panel claimed the key, which then reaches nothing else.
   */
  function handlePanelKeydown(event: KeyboardEvent): boolean {
    // The new note shortcut works over an open note too, but not over a confirmation.
    if (isNewQuickNoteShortcut(event)) {
      event.preventDefault();
      if (!event.repeat && (editorNote !== undefined || !childOverlayOpen)) void openNewNote();
      return true;
    }
    if (childOverlayOpen) return false;
    const target = event.target instanceof Element ? event.target : null;
    const targetDialog = target?.closest("[role='dialog']") ?? null;
    // Menus and dialogs above the panel keep their keys.
    const insideOverlay = target?.closest("[role='menu']") !== null || (targetDialog !== null && targetDialog !== panel);
    if (event.key === "Escape") {
      if (document.documentElement.dataset.quickNoteDragging === "true") return false;
      if (target?.closest("[data-quick-note-tag-creator]") !== null || insideOverlay) return false;
      event.preventDefault();
      if (selectionShown) dismissSelection();
      else if (searchOpen) closeSearch();
      else onClose();
      return true;
    }
    if (insideOverlay) return false;
    // Like workspace tabs, the shortcuts that step between tabs step between views here.
    const navigation = appNavigationShortcut(event);
    if (navigation?.type === "relative-tab") {
      event.preventDefault();
      selectTag(quickNoteRelativeViewTagId(tags.map((tag) => tag.id), collection === "active" ? selectedTagId : undefined, navigation.direction));
      return true;
    }
    // A digit picks a view while nothing is being typed, and Alt with a digit, which picks a workspace tab, picks one
    // anywhere in the panel.
    const shortcutIndex = event.isComposing ? null : quickNoteViewIndexForKey(event.key);
    const altShortcut = event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
    const shortcutBlocked = !altShortcut && (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey
      || target?.closest("input, textarea, [contenteditable='true']") !== null);
    if (shortcutIndex !== null && !shortcutBlocked) {
      const tagId = shortcutIndex === 0 ? null : tags[shortcutIndex - 1]?.id;
      // Alt with a digit past the last tag still stays in the panel, so it switches no workspace tab behind it.
      if (tagId === undefined) {
        if (altShortcut) event.preventDefault();
        return altShortcut;
      }
      event.preventDefault();
      selectTag(tagId);
      return true;
    }
    if (!mobileLayout && !namingTag) {
      if (isFindShortcut(event)) {
        event.preventDefault();
        openSearch();
        searchInput?.select();
        return true;
      }
      const inTextField = target?.closest("input, textarea, [contenteditable='true']") !== null;
      const step = quickNoteArrowStep(event);
      // Down leaves the search for its results; the other arrows move the caret there.
      if (step && (!inTextField || (target === searchInput && step.direction === "down" && !step.extend))) {
        event.preventDefault();
        stepSelection(step, event.repeat);
        return true;
      }
      const action = inTextField ? null : quickNoteKeyAction(event);
      if (action && (event.repeat ? selectionShown : runSelectionShortcut(action, target))) {
        event.preventDefault();
        return true;
      }
      const typed = inTextField ? null : typedSearchText(event);
      if (typed !== null) {
        event.preventDefault();
        typeIntoSearch(typed);
        return true;
      }
    }
    if (event.key !== "Tab" || !panel) return false;
    const focusable = [...panel.querySelectorAll<HTMLElement>(
      "button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex='-1'])",
    )].filter((element) => element.offsetParent !== null);
    const first = focusable[0];
    const last = focusable.at(-1);
    if (!first || !last) return false;
    const active = document.activeElement;
    const next = active === panel || !panel.contains(active)
      ? (event.shiftKey ? last : first)
      : event.shiftKey && active === first ? last
      : !event.shiftKey && active === last ? first
      : null;
    if (!next) return false;
    event.preventDefault();
    next.focus();
    return true;
  }

  function observeMore(node: HTMLElement): { destroy: () => void } {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting) && nextCursor && !loadingMore) {
        animateLayout = true;
        void load(false);
      }
    }, { root: panel, rootMargin: "160px" });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }

  $effect(() => {
    if (!mobileLayout || !searchOpen) return;
    return mobileBackStack.activate({ handle: closeSearch });
  });

  $effect(() => {
    if (selectionShown) return activateSelectionDismissal();
    // A selection whose notes all left the view ends, so the notes coming back later do not bring the bar back.
    if (untrack(() => selectedNoteIds.length) > 0) clearSelection();
  });

  $effect(() => {
    // Notes that left the view leave the selection, so their actions do not reach them unseen.
    const visibleIds = selectedNotes.map((note) => note.id);
    if (visibleIds.length > 0 && visibleIds.length < untrack(() => selectedNoteIds.length)) selectedNoteIds = visibleIds;
  });

  onMount(() => {
    const returnFocus = captureFocusReturn();
    const releaseKeyboard = activateIsolatingKeyboardLayer(handlePanelKeydown);
    if (initialSnapshot === null) {
      void preloadQuickNotesInitialSnapshot().then((snapshot) => {
        if (loadGeneration !== 0) return;
        tags = snapshot.tags;
        notes = snapshot.window.notes;
        nextCursor = snapshot.window.nextCursor;
      }).catch((error: unknown) => {
        console.warn("Quick notes could not be loaded:", error);
        loadError = userErrorMessage(error, t("quickNotes.loadFailed"));
      }).finally(() => {
        initializing = false;
      });
    }
    void tick().then(() => {
      const firstControl = panel?.querySelector<HTMLElement>(
        "button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex='-1'])",
      );
      (firstControl ?? panel)?.focus();
    });
    let stopSync: (() => void) | null = null;
    let disposed = false;
    void listenForQuickNotesChanges(() => {
      if (disposed) return;
      animateLayout = true;
      void loadTags();
      void load(true, notes.length);
    }).then((unlisten) => {
      if (disposed) {
        unlisten();
        return;
      }
      stopSync = unlisten;
    });
    return () => {
      disposed = true;
      releaseKeyboard();
      stopSync?.();
      if (searchTimer) clearTimeout(searchTimer);
      if (undoTimer) clearTimeout(undoTimer);
      returnFocus(panel);
    };
  });
</script>

{#if !mobileLayout}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="surface-backdrop fixed inset-0 z-40" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}></div>
{/if}
<!-- On phones the page fills its host's area; desktop has no frame. -->
<div class={mobileLayout ? "h-full" : "contents"}>
<div
  bind:this={panel}
  class={panelClass}
  style={panelStyle}
  role={mobileLayout ? "region" : "dialog"}
  aria-modal={mobileLayout ? undefined : "true"}
  aria-label={t("quickNotes.title")}
  aria-hidden={childOverlayOpen ? "true" : undefined}
  inert={childOverlayOpen}
  data-quick-notes-covered={childOverlayOpen || readingNote || undefined}
  tabindex="-1"
  data-app-shortcuts="ignore"
>
  <header class={mobileLayout ? "shrink-0 px-3 pt-2 pb-2" : "shrink-0 px-3 pb-1.5 pt-3 sm:px-4"}>
    {#snippet tagBar()}
      <QuickNoteTagBar
        {tags}
        allSelected={collection === "active" && selectedTagId === null}
        selectedTagId={collection === "active" ? selectedTagId : null}
        defaultColor={preferences.quickNotesDefaultColor}
        defaultBackground={preferences.quickNotesDefaultBackground}
        theme={theme.current}
        moving={movingTag}
        {mobileLayout}
        onSelect={selectTag}
        onRename={(tag, name) => updateTag(tag, name, tag.color)}
        onColor={colorTag}
        onBackground={backgroundTag}
        onMove={moveTag}
        onDelete={(tag) => { deleteTagTarget = tag; }}
        onDefaultColor={preferences.setQuickNotesDefaultColor}
        onDefaultBackground={preferences.setQuickNotesDefaultBackground}
        onCreate={createTag}
        bind:creating={namingTag}
      />
    {/snippet}
    <div class={mobileLayout ? "flex min-w-0 flex-col gap-1" : "flex min-w-0 items-center gap-1"}>
      {#if !mobileLayout}{@render tagBar()}{/if}
      <div class={mobileLayout ? "-mr-2 flex min-h-12 min-w-0 items-center justify-end gap-1" : "ml-auto flex shrink-0 items-center gap-1"} role="group" aria-label={t("quickNotes.title")}>
        <!-- Phones name the page at the start of the row, like the Music playlist launcher, with its buttons at the end, reaching past the header padding so their icons sit at the same inset as the title. -->
        {#if mobileLayout && !searching}
          <h2 class="min-w-0 flex-1 truncate px-1 font-semibold">{t("quickNotes.title")}</h2>
        {/if}
        {#if searching}
          <div class={mobileLayout ? "relative min-w-0 flex-1" : "relative w-48 sm:w-72"}>
            <Search class={mobileLayout ? "pointer-events-none absolute left-3 top-1/2 size-5 -translate-y-1/2 text-muted-foreground" : "pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"} strokeWidth={1.5} />
            <input
              bind:this={searchInput}
              type="search"
              value={searchText}
              class={`field block w-full [&::-webkit-search-cancel-button]:hidden ${mobileLayout ? "min-h-12 pl-10 pr-12 text-base" : "h-7 min-h-0 py-0 pl-8 pr-7 text-xs"}`}
              placeholder={t("quickNotes.search")}
              aria-label={t("quickNotes.search")}
              oninput={(event) => updateSearch(event.currentTarget.value)}
            />
            <button type="button" class={mobileLayout ? "absolute right-0 top-1/2 flex size-12 -translate-y-1/2 items-center justify-center rounded-xl active:bg-accent" : "absolute right-1 top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded hover:bg-accent"} aria-label={t("quickNotes.clearSearch")} onclick={closeSearch}><X class={mobileLayout ? "size-5" : "size-3"} strokeWidth={1.5} /></button>
          </div>
        {:else if !namingTag}
          <button
            bind:this={searchButton}
            type="button"
            aria-label={t("quickNotes.search")}
            title={mobileLayout ? t("quickNotes.search") : t("shortcutList.quickNotesSearchTooltip", formatShortcut(FIND_SHORTCUT))}
            class={compactHeaderButton}
            onclick={openSearch}
          ><Search class={mobileLayout ? "size-5" : "size-3.5"} strokeWidth={1.5} /></button>
        {/if}
        {#if mobileLayout && !searching}
          <QuickNoteTagManager
            usedColors={tags.map((tag) => tag.color)}
            defaultColor={preferences.quickNotesDefaultColor}
            theme={theme.current}
            onCreate={createTag}
            mobileLayout
            buttonClass={compactHeaderButton}
          />
        {/if}
        {#if !searching && !namingTag}
          <button
            type="button"
            aria-pressed={collection === "archive"}
            aria-label={t("quickNotes.collection.archive")}
            title={t("quickNotes.collection.archive")}
            class={`${compactHeaderButton} ${collection === "archive" ? "bg-accent" : ""}`}
            onclick={() => toggleCollection("archive")}
          ><Archive class={mobileLayout ? "size-5" : "size-3.5"} strokeWidth={1.5} /></button>
          <button
            type="button"
            aria-pressed={collection === "trash"}
            aria-label={t("quickNotes.collection.trash")}
            title={t("quickNotes.collection.trash")}
            class={`${compactHeaderButton} ${collection === "trash" ? "bg-accent" : ""}`}
            onclick={() => toggleCollection("trash")}
          ><Trash2 class={mobileLayout ? "size-5" : "size-3.5"} strokeWidth={1.5} /></button>
        {/if}
        {#if !mobileLayout && !searching}
          <button
            type="button"
            aria-label={t("common.close")}
            title={t("common.withShortcut", t("common.close"), t("common.escapeKey"))}
            class={compactHeaderButton}
            onclick={onClose}
          ><X class="size-3.5" strokeWidth={1.5} /></button>
        {/if}
      </div>
      <!-- On phones the tags sit under the buttons, and only in the notes view, since Archive and Trash do not filter by tag. -->
      {#if mobileLayout && collection === "active"}{@render tagBar()}{/if}
    </div>
  </header>

  <!-- The list shows no edge fade on any platform, so the mobile shell leaves it alone. -->
  <div bind:this={scroller} data-quick-notes-scroll data-mobile-scroll-fade-off class={mobileLayout ? "min-h-0 flex-1 overscroll-contain overflow-y-auto px-3 pb-20 pt-2" : "min-h-0 flex-1 scroll-gutter-px-3 pb-3 pt-1.5 sm:scroll-gutter-px-4"} aria-busy={loading}>
    {#if renderedCollection === "active" && !mobileLayout}
      <button
        type="button"
        class="relative isolate mx-auto mb-4 flex min-h-12 w-2/3 items-center overflow-hidden rounded-xl px-4 text-left text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        style="background-color: {creationColors.bg}; color: {creationColors.text};"
        onclick={() => { editorNote = null; }}
      >
        {#if creationBackground}<QuickNoteBackgroundArt design={creationBackground} colors={creationColors} />{/if}
        {t("quickNotes.takeNoteWithShortcut", formatShortcut(NEW_QUICK_NOTE_SHORTCUT))}
      </button>
    {:else if renderedCollection === "trash"}
      <div class="mb-3 flex items-center gap-2 rounded-lg bg-muted/45 px-3 py-2">
        <p class="min-w-0 flex-1 text-xs text-muted-foreground">{t("quickNotes.trashRetention")}</p>
        {#if notes.length > 0}<button type="button" class={mobileLayout ? "min-h-12 shrink-0 rounded-xl px-3 text-xs text-destructive active:bg-destructive/10" : "shrink-0 rounded-md px-2 py-1 text-xs text-destructive hover:bg-destructive/10"} onclick={() => { confirmEmptyTrash = true; }}>{t("quickNotes.action.emptyTrash")}</button>{/if}
      </div>
    {/if}

    {#if loadError && notes.length === 0}
      <div class="flex min-h-40">
        <Notice layout="fill" class="text-sm" message={t("quickNotes.loadFailed")} retryLabel={t("quickNotes.retry")} onRetry={() => load()} />
      </div>
    {:else if !initializing && notes.length === 0}
      {#if emptyMessage}<div class="flex min-h-40 items-center justify-center text-center text-sm text-muted-foreground">{emptyMessage}</div>{/if}
    {:else}
      {#if pinnedNotes.length > 0}
        <h3 class="mb-2 px-1 text-[0.7rem] font-semibold uppercase tracking-[0.12em] text-muted-foreground">{t("quickNotes.pinned")}</h3>
        <QuickNotesMasonry bind:this={pinnedMasonry} notes={pinnedNotes} collection={renderedCollection} {animateLayout} {reorderable} theme={theme.current} {tags} untaggedColor={preferences.quickNotesDefaultColor} {mobileLayout} onOpen={(note) => void openNote(note)} onReorder={(ids, id, position) => reorderNoteGroup(ids, id, position, true)} onPin={(note, pinned) => pinNotes([note], pinned)} onColor={(note, color) => colorNotes([note], color)} onBackground={(note, background) => backgroundNotes([note], background)} onTag={(note, tagId) => tagNotes([note], tagId)} onCreateTag={createTag} onAddReminder={addNoteReminder} onRemoveReminder={removeNoteReminder} onArchive={(note) => archiveNotes([note])} onUnarchive={(note) => unarchiveNotes([note])} onTrash={(note) => trashNotes([note])} onCopyText={(note) => copyNotesText([note])} onRestore={(note) => restoreNotes([note])} onDelete={(note) => { deleteTargets = [note]; }} selectedIds={selectedIdSet} onSelect={selectNote} onDeselect={removeFromSelection} onToggleSelect={toggleNote} />
      {/if}
      {#if otherNotes.length > 0}
        {#if pinnedNotes.length > 0}<h3 class="mb-2 mt-5 px-1 text-[0.7rem] font-semibold uppercase tracking-[0.12em] text-muted-foreground">{t("quickNotes.others")}</h3>{/if}
        <QuickNotesMasonry bind:this={otherMasonry} notes={otherNotes} collection={renderedCollection} {animateLayout} {reorderable} theme={theme.current} {tags} untaggedColor={preferences.quickNotesDefaultColor} {mobileLayout} onOpen={(note) => void openNote(note)} onReorder={(ids, id, position) => reorderNoteGroup(ids, id, position, false)} onPin={(note, pinned) => pinNotes([note], pinned)} onColor={(note, color) => colorNotes([note], color)} onBackground={(note, background) => backgroundNotes([note], background)} onTag={(note, tagId) => tagNotes([note], tagId)} onCreateTag={createTag} onAddReminder={addNoteReminder} onRemoveReminder={removeNoteReminder} onArchive={(note) => archiveNotes([note])} onUnarchive={(note) => unarchiveNotes([note])} onTrash={(note) => trashNotes([note])} onCopyText={(note) => copyNotesText([note])} onRestore={(note) => restoreNotes([note])} onDelete={(note) => { deleteTargets = [note]; }} selectedIds={selectedIdSet} onSelect={selectNote} onDeselect={removeFromSelection} onToggleSelect={toggleNote} />
      {/if}
      {#if nextCursor}
        <button use:observeMore type="button" class={cn("mt-4 flex w-full items-center justify-center gap-1.5 text-xs text-muted-foreground", mobileLayout ? "min-h-12 rounded-xl px-3 active:bg-accent" : "rounded-md py-2 hover:bg-accent")} disabled={loadingMore} aria-busy={loadingMore || undefined} onclick={() => { animateLayout = true; void load(false); }}>{#if loadingMore}<LoaderCircle class="size-3.5 animate-spin" aria-hidden="true" />{/if}{t("quickNotes.action.loadMore")}</button>
      {/if}
    {/if}
    {#if loadError && notes.length > 0}<Notice class="mt-3 justify-center text-xs" message={loadError} />{/if}
    <p class="sr-only" aria-live="polite">{reorderAnnouncement}</p>
  </div>

  <!-- Phones create notes with a floating + button, as Calendar creates events; a selection takes its place. -->
  {#if createButtonShown}
    <button
      type="button"
      aria-label={t("quickNotes.newNote")}
      onclick={() => { editorNote = null; }}
      class="absolute bottom-4 right-4 z-20 flex min-h-14 min-w-14 items-center justify-center rounded-2xl bg-primary text-primary-foreground shadow-floating active:opacity-85"
    >
      <Plus size={25} strokeWidth={2} aria-hidden="true" />
    </button>
  {/if}
  <!--
    The selection bar and the undo toast share one slot within thumb reach at the bottom: whichever appears takes the
    other's place instead of stacking, and a toast hidden by a selection returns when the selection ends. The slot stays
    put over the + button, so neither jumps when that button comes back.
  -->
  <div class="pointer-events-none absolute inset-x-3 bottom-3 z-30 grid items-end justify-items-center">
    {#if selectionAnchor}
      {@const count = selectedNotes.length}
      <div
        class="surface-floating pointer-events-auto col-start-1 row-start-1 flex max-w-full items-center gap-0.5 overflow-x-auto p-1"
        role="toolbar"
        aria-label={t("quickNotes.selectionActions")}
        data-quick-note-selection-bar
        transition:fly={selectionBarMotion}
      >
        <span class={cn("flex shrink-0 items-center justify-center font-medium tabular-nums", mobileLayout ? "min-w-10 px-2 text-base" : "min-w-8 px-2 text-sm")} role="status" title={t("quickNotes.selection.count", count)}>
          <span aria-hidden="true">{count}</span><span class="sr-only">{t("quickNotes.selection.count", count)}</span>
        </span>
        <button class={selectionBarButton} type="button" aria-pressed={everythingSelected} aria-label={everythingSelected ? t("quickNotes.selection.deselectAll") : t("quickNotes.selection.selectAll")} title={everythingSelected ? t("quickNotes.selection.deselectAll") : hint(t("quickNotes.selection.selectAll"), "selectAll")} onclick={toggleSelectEverything}><ListChecks class="size-4" strokeWidth={1.5} /></button>
        {#if renderedCollection === "active"}
          <button class={selectionBarButton} type="button" aria-label={selectionPinned ? t("quickNotes.selection.unpin", count) : t("quickNotes.selection.pin", count)} title={hint(selectionPinned ? t("quickNotes.selection.unpin", count) : t("quickNotes.selection.pin", count), "pin")} onclick={() => actOnSelection((targets) => pinNotes(targets, !selectionPinned), false)}>
            {#if selectionPinned}<PinOff class="size-4" strokeWidth={1.5} />{:else}<Pin class="size-4" strokeWidth={1.5} />{/if}
          </button>
        {/if}
        {#if renderedCollection !== "trash"}
          <QuickNoteColorPicker bind:this={selectionColorPicker} shortcut={mobileLayout ? undefined : QUICK_NOTE_SHORTCUTS.color} color={selectionAnchor.color} background={selectionAnchor.background} theme={theme.current} onSelect={(color) => actOnSelection((targets) => colorNotes(targets, color), false)} onSelectBackground={(background) => actOnSelection((targets) => backgroundNotes(targets, background), false)} buttonClass={selectionBarButton} {mobileLayout} />
          <QuickNoteTagPicker bind:this={selectionTagPicker} shortcut={mobileLayout ? undefined : QUICK_NOTE_SHORTCUTS.tag} tagId={selectionAnchor.tagId} {tags} theme={theme.current} defaultColor={preferences.quickNotesDefaultColor} onSelect={(tagId) => actOnSelection((targets) => tagNotes(targets, tagId), false)} onCreate={createTag} buttonClass={selectionBarButton} {mobileLayout} />
          {#if renderedCollection === "archive"}
            <button class={selectionBarButton} type="button" aria-label={t("quickNotes.selection.unarchive", count)} title={hint(t("quickNotes.selection.unarchive", count), "archive")} onclick={() => actOnSelection(unarchiveNotes, true)}><ArchiveRestore class="size-4" strokeWidth={1.5} /></button>
          {:else}
            <button class={selectionBarButton} type="button" aria-label={t("quickNotes.selection.archive", count)} title={hint(t("quickNotes.selection.archive", count), "archive")} onclick={() => actOnSelection(archiveNotes, true)}><Archive class="size-4" strokeWidth={1.5} /></button>
          {/if}
          <button class={selectionBarButton} type="button" aria-label={t("quickNotes.selection.trash", count)} title={hint(t("quickNotes.selection.trash", count), "trash")} onclick={() => actOnSelection(trashNotes, true)}><Trash2 class="size-4" strokeWidth={1.5} /></button>
          <QuickNoteCopyTextButton bind:this={selectionCopyButton} shortcut={mobileLayout ? undefined : QUICK_NOTE_SHORTCUTS.copyText} buttonClass={selectionBarButton} iconClass="size-4" disabled={!selectedNotes.some(quickNoteHasBodyText)} onCopy={() => copyNotesText(selectedNotes)} />
        {:else}
          <button class={selectionBarButton} type="button" aria-label={t("quickNotes.selection.restore", count)} title={hint(t("quickNotes.selection.restore", count), "archive")} onclick={() => actOnSelection(restoreNotes, true)}><RotateCcw class="size-4" strokeWidth={1.5} /></button>
          <button class={selectionBarButton} type="button" aria-label={t("quickNotes.selection.deletePermanently", count)} title={hint(t("quickNotes.selection.deletePermanently", count), "trash")} onclick={() => actOnSelection((targets) => { deleteTargets = targets; }, true)}><Trash2 class="size-4" strokeWidth={1.5} /></button>
        {/if}
      </div>
    {:else if undoAction}
      <div class="pointer-events-auto col-start-1 row-start-1 flex max-w-full justify-center" transition:fly={selectionBarMotion}>
        <ActionToast anchored class="max-w-full" message={undoMessage} undoes actionLabel={t("quickNotes.action.undo")} onAction={runUndo} onDismiss={dismissUndo} />
      </div>
    {/if}
  </div>
</div>
</div>

{#if editorNote !== undefined}
  <QuickNoteEditorModal
    bind:this={editor}
    note={editorNote}
    {tags}
    defaultTagId={selectedTagId}
    defaultColor={creationColor}
    defaultBackground={creationBackground}
    untaggedColor={preferences.quickNotesDefaultColor}
    onCreateTag={createTag}
    theme={theme.current}
    {mobileLayout}
    obscured={deleteTargets.length > 0}
    onClose={editorClosed}
    onSaved={noteSaved}
    onArchive={(note) => closeEditorAnd(archiveNotes, note)}
    onUnarchive={(note) => closeEditorAnd(unarchiveNotes, note)}
    onTrash={(note) => closeEditorAnd(trashNotes, note)}
    onRestore={(note) => closeEditorAnd(restoreNotes, note)}
    onDelete={(note) => { deleteTargets = [note]; }}
  />
{/if}

{#if deleteTargets.length > 0}
  <ConfirmDialog
    title={t("quickNotes.deleteConfirmTitle", deleteTargets.length)}
    message={t("quickNotes.deleteConfirmMessage", deleteTargets.length)}
    confirmLabel={t("quickNotes.deleteConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void confirmDelete()}
    onCancel={() => { deleteTargets = []; }}
  />
{/if}

{#if deleteTagTarget}
  <ConfirmDialog
    title={t("quickNotes.tag.deleteConfirmTitle", deleteTagTarget.name)}
    message={t("quickNotes.tag.deleteConfirmMessage")}
    confirmLabel={t("quickNotes.tag.delete")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void confirmDeleteTag()}
    onCancel={() => { deleteTagTarget = null; }}
  />
{/if}

{#if confirmEmptyTrash}
  <ConfirmDialog
    title={t("quickNotes.emptyTrashConfirmTitle")}
    message={t("quickNotes.emptyTrashConfirmMessage")}
    confirmLabel={t("quickNotes.emptyTrashConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void emptyTrash()}
    onCancel={() => { confirmEmptyTrash = false; }}
  />
{/if}
