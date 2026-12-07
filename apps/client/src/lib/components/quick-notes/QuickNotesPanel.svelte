<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { fly } from "svelte/transition";
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Search from "@lucide/svelte/icons/search";
  import Trash2 from "@lucide/svelte/icons/trash";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import {
    archiveQuickNote,
    createQuickNoteTag,
    deleteQuickNoteTag,
    deleteQuickNotePermanently,
    emptyQuickNotesTrash,
    getQuickNote,
    listQuickNotes,
    listQuickNoteTags,
    QuickNoteTagError,
    restoreQuickNote,
    reorderQuickNote,
    reorderQuickNoteTag,
    setQuickNotePinned,
    trashQuickNote,
    unarchiveQuickNote,
    updateQuickNote,
    updateQuickNoteTag,
  } from "$lib/api/quick-notes";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LocalizedError, userErrorMessage } from "$lib/i18n/user-errors";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { compareQuickNoteTags, quickNoteRelativeViewTagId, quickNoteTagMoveRequest, quickNoteViewIndexForKey } from "$lib/quick-notes/tags";
  import { applyQuickNoteGroupOrder } from "$lib/quick-notes/masonry";
  import {
    cacheQuickNotesAllWindow,
    cacheQuickNotesViewWindow,
    cacheQuickNoteTags,
    preloadQuickNotesInitialSnapshot,
    readQuickNotesInitialSnapshot,
    readQuickNotesViewWindow,
  } from "$lib/quick-notes/initial-snapshot";
  import type { QuickNote, QuickNotesCollection, QuickNoteTag, QuickNoteUpdate } from "$lib/quick-notes/types";
  import { listenForQuickNotesChanges, publishQuickNotesChanged } from "$lib/quick-notes/window-sync";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import QuickNoteColorPicker from "./QuickNoteColorPicker.svelte";
  import QuickNoteEditorModal from "./QuickNoteEditorModal.svelte";
  import QuickNoteTagBar from "./QuickNoteTagBar.svelte";
  import QuickNoteTagPicker from "./QuickNoteTagPicker.svelte";
  import QuickNotesMasonry from "./QuickNotesMasonry.svelte";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { prefersReducedMotion } from "$lib/utils/smooth-swap";
  import { TOUCH_LONG_PRESS_MS } from "$lib/utils/touch-hold";
  import { movedToIndex } from "$lib/utils/sidebar-order";
  import { activateIsolatingKeyboardLayer, captureFocusReturn } from "$lib/modal-focus";
  import { appNavigationShortcut } from "$lib/keyboard-shortcuts";
  import { cn } from "$lib/utils";

  let {
    onClose,
    mobileLayout = false,
    mobilePanelStyle = "",
  }: {
    onClose: () => void;
    mobileLayout?: boolean;
    mobilePanelStyle?: string;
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
  /** The note being read for the editor; a newer open, or an editor opened meanwhile, drops its result. */
  let openingNote: symbol | null = null;
  let deleteTarget = $state<QuickNote | null>(null);
  let deleteTagTarget = $state<QuickNoteTag | null>(null);
  let movingTag = $state(false);
  let confirmEmptyTrash = $state(false);
  let undoMessage = $state("");
  let reorderAnnouncement = $state("");
  let undoAction = $state<(() => Promise<void>) | null>(null);
  /** The note a touch hold selected on a phone, whose card actions show in a bar at the bottom of the panel. */
  let selectedNoteId = $state<string | null>(null);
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
  const selectedNote = $derived(selectedNoteId === null ? null : notes.find((note) => note.id === selectedNoteId) ?? null);
  const selectionShown = $derived(selectedNote !== null);
  const selectionBarButton = "flex size-12 shrink-0 items-center justify-center rounded-xl text-foreground transition-colors active:bg-accent aria-expanded:bg-accent";
  const selectionBarMotion = { y: 12, duration: prefersReducedMotion() ? 0 : 160 };
  const childOverlayOpen = $derived(editorNote !== undefined || deleteTarget !== null || deleteTagTarget !== null || confirmEmptyTrash);
  const panelClass = $derived(mobileLayout
    ? "surface-dialog fixed z-50 flex flex-col overflow-hidden text-foreground outline-none"
    : "surface-dialog fixed right-2 z-50 flex w-[min(760px,calc(100vw-1rem))] flex-col overflow-hidden text-foreground outline-none");
  const panelStyle = $derived(mobileLayout
    ? `${mobilePanelStyle || "left:calc(var(--visual-viewport-offset-left) + var(--safe-area-left) + 0.5rem);top:calc(var(--visual-viewport-offset-top) + var(--safe-area-top) + var(--mobile-topbar-h) + 0.25rem);width:calc(var(--visual-viewport-width) - var(--safe-area-left) - var(--safe-area-right) - 1rem);height:calc(var(--visual-viewport-height) - var(--safe-area-top) - var(--safe-area-bottom) - var(--mobile-topbar-h) - 0.75rem)"};background-color:var(--cal-bg);`
    : "top: calc(var(--titlebar-h) + 4px); height: min(680px, calc(100dvh - var(--titlebar-h) - 12px)); background-color: var(--cal-bg);");
  const compactHeaderButton = $derived(mobileLayout
    ? "flex min-h-12 min-w-12 shrink-0 items-center justify-center rounded-xl text-foreground transition-colors active:bg-accent"
    : "flex size-7 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent/60");

  async function load(reset = true): Promise<void> {
    if (!reset && notesLoad.phase === "loading") return;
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
      if (generation !== loadGeneration) return;
      notes = reset
        ? noteWindow.notes
        : [...notes, ...noteWindow.notes.filter((note) => !notes.some((current) => current.id === note.id))];
      if (reset) renderedCollection = requestedCollection;
      nextCursor = noteWindow.nextCursor;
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

  function selectCollection(next: QuickNotesCollection): void {
    if (collection === next && selectedTagId === null) return;
    animateLayout = false;
    collection = next;
    selectedTagId = null;
    nextCursor = null;
    if (searchText.trim() === "") restoreCachedView(next, null);
    void load();
  }

  function selectTag(tagId: string | null): void {
    if (collection === "active" && selectedTagId === tagId) return;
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
  async function createTag(name: string, color: EventColor): Promise<QuickNoteTag> {
    try {
      const created = await createQuickNoteTag(crypto.randomUUID(), name, color);
      tags = [...tags, created].sort(compareQuickNoteTags);
      cacheQuickNoteTags(tags);
      publishQuickNotesChanged();
      return created;
    } catch (error: unknown) {
      if (error instanceof QuickNoteTagError && error.code === "limit_reached") void loadTags();
      const message = error instanceof QuickNoteTagError && error.code === "duplicate_name"
        ? t("quickNotes.tag.duplicateName")
        : t("quickNotes.tag.saveFailed");
      throw new LocalizedError(message, { cause: error });
    }
  }

  function tagErrorMessage(error: unknown): string {
    if (error instanceof QuickNoteTagError && error.code === "duplicate_name") return t("quickNotes.tag.duplicateName");
    if (error instanceof QuickNoteTagError && error.code === "not_found") return t("quickNotes.tag.notFound");
    return t("quickNotes.tag.updateFailed");
  }

  /** Saves a tag's name and color; existing notes keep the color they already have. */
  async function updateTag(tag: QuickNoteTag, name: string, color: EventColor): Promise<void> {
    try {
      const updated = await updateQuickNoteTag(tag.id, name, color);
      tags = tags.map((current) => current.id === updated.id ? updated : current).sort(compareQuickNoteTags);
      cacheQuickNoteTags(tags);
      publishQuickNotesChanged();
    } catch (error: unknown) {
      if (error instanceof QuickNoteTagError && error.code === "not_found") void loadTags();
      throw new LocalizedError(tagErrorMessage(error), { cause: error });
    }
  }

  function colorTag(tag: QuickNoteTag, color: EventColor): void {
    loadError = "";
    void updateTag(tag, tag.name, color).catch((error: unknown) => {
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
    if (value.trim() === "") {
      restoreCachedView(collection, collection === "active" ? selectedTagId : null);
    }
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void load(), 200);
  }

  async function openSearch(): Promise<void> {
    searchOpen = true;
    await tick();
    searchInput?.focus();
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

  /** The tail of the queued color, background, and tag rewrites; it never rejects, since `runMutation` reports failures. */
  let rewriteQueue: Promise<void> = Promise.resolve();

  async function runMutation(action: () => Promise<unknown>): Promise<void> {
    animateLayout = true;
    loadError = "";
    try {
      await action();
      publishQuickNotesChanged();
      await load();
    } catch (error: unknown) {
      console.warn("Quick note change failed:", error);
      loadError = userErrorMessage(error, t("quickNotes.actionFailed"));
    }
  }

  function pinNote(note: QuickNote, pinned: boolean): void {
    void runMutation(() => setQuickNotePinned(revisionRequest(note), pinned));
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
      await load();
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
   * Rewrites the color, background, or tag of a note from its latest saved state, keeping every other field. Rewrites
   * run one after another, since the picker stays open and a second pick must read the revision the first one saved.
   */
  function rewriteNote(
    note: QuickNote,
    change: (full: QuickNote) => Pick<QuickNoteUpdate, "color" | "background" | "tagId">,
  ): void {
    rewriteQueue = rewriteQueue.then(() => runMutation(async () => {
      const full = await getQuickNote(note.id);
      await updateQuickNote({
        id: full.id,
        expectedRevision: full.revision,
        title: full.title,
        runs: full.runs,
        images: full.images,
        recordings: full.recordings,
        pinned: full.pinned,
        ...change(full),
      });
    }));
  }

  function colorNote(note: QuickNote, color: QuickNote["color"]): void {
    rewriteNote(note, (full) => ({ color, background: full.background, tagId: full.tagId }));
  }

  function backgroundNote(note: QuickNote, background: QuickNote["background"]): void {
    rewriteNote(note, (full) => ({ color: full.color, background, tagId: full.tagId }));
  }

  /** Tags a note, which also takes the tag's color; clearing the tag keeps the note's color. */
  function tagNote(note: QuickNote, tagId: string | null): void {
    const tag = tags.find((current) => current.id === tagId);
    rewriteNote(note, (full) => ({ color: tag?.color ?? full.color, background: full.background, tagId }));
  }

  function archiveNote(note: QuickNote): void {
    void runMutation(async () => {
      const archived = await archiveQuickNote(revisionRequest(note));
      showUndo(t("quickNotes.movedToArchive"), async () => {
        await unarchiveQuickNote(revisionRequest(archived));
        publishQuickNotesChanged();
        await load();
      });
    });
  }

  function unarchiveNote(note: QuickNote): void {
    void runMutation(() => unarchiveQuickNote(revisionRequest(note)));
  }

  function trashNote(note: QuickNote): void {
    void runMutation(async () => {
      const trashed = await trashQuickNote(revisionRequest(note));
      showUndo(t("quickNotes.movedToTrash"), async () => {
        await restoreQuickNote(revisionRequest(trashed));
        publishQuickNotesChanged();
        await load();
      });
    });
  }

  function restoreNote(note: QuickNote): void {
    void runMutation(async () => {
      const restored = await restoreQuickNote(revisionRequest(note));
      showUndo(t("quickNotes.restored"), async () => {
        await trashQuickNote(revisionRequest(restored));
        publishQuickNotesChanged();
        await load();
      });
    });
  }

  function clearSelection(): void {
    selectedNoteId = null;
  }

  /** Runs a selection bar action on the selected note; actions that move it out of the view also end the selection. */
  function actOnSelection(action: (note: QuickNote) => void, endsSelection: boolean): void {
    const note = selectedNote;
    if (!note) return;
    if (endsSelection) clearSelection();
    action(note);
  }

  /**
   * Ends a touch selection the way a phone's selection mode ends: Android Back, or a tap anywhere in the panel outside
   * the action bar. A tap on a note only ends the selection rather than also opening the note, while scrolling, holds,
   * and the bar's own pickers keep it.
   */
  function activateSelectionDismissal(): () => void {
    let pressedAt = Number.NEGATIVE_INFINITY;
    const recordPress = (event: PointerEvent): void => {
      pressedAt = event.timeStamp;
    };
    const dismissOnTap = (event: MouseEvent): void => {
      const target = event.target instanceof Element ? event.target : null;
      if (!target || !panel?.contains(target) || target.closest("[data-quick-note-selection-bar]")) return;
      // A hold sends its own click on release, and the hold already chose what is selected.
      if (event.timeStamp - pressedAt >= TOUCH_LONG_PRESS_MS) return;
      if (target.closest("[data-quick-note-id]")) {
        event.preventDefault();
        event.stopPropagation();
      }
      clearSelection();
    };
    const releaseBack = mobileBackStack.activate({ handle: clearSelection });
    window.addEventListener("pointerdown", recordPress, { capture: true });
    window.addEventListener("click", dismissOnTap, { capture: true });
    return () => {
      releaseBack();
      window.removeEventListener("pointerdown", recordPress, { capture: true });
      window.removeEventListener("click", dismissOnTap, { capture: true });
    };
  }

  async function openNote(note: QuickNote): Promise<void> {
    const request = Symbol("open quick note");
    openingNote = request;
    loadError = "";
    try {
      const opened = await getQuickNote(note.id);
      if (openingNote !== request || editorNote !== undefined) return;
      editorNote = opened;
    } catch (error: unknown) {
      if (openingNote !== request) return;
      console.warn("Quick note could not be opened:", error);
      loadError = userErrorMessage(error, t("quickNotes.openFailed"));
    }
  }

  function noteSaved(saved: QuickNote): void {
    animateLayout = true;
    if (selectedTagId && saved.tagId !== selectedTagId) {
      notes = notes.filter((note) => note.id !== saved.id);
      return;
    }
    const index = notes.findIndex((note) => note.id === saved.id);
    if (index === -1) notes = [saved, ...notes];
    else notes = notes.map((note) => note.id === saved.id ? saved : note);
  }

  function closeEditorAnd(action: (note: QuickNote) => void, note: QuickNote): void {
    editorNote = undefined;
    action(note);
  }

  async function confirmDelete(): Promise<void> {
    const target = deleteTarget;
    if (!target) return;
    deleteTarget = null;
    editorNote = undefined;
    await runMutation(() => deleteQuickNotePermanently(target.id));
  }

  async function emptyTrash(): Promise<void> {
    confirmEmptyTrash = false;
    await runMutation(() => emptyQuickNotesTrash());
  }

  /**
   * Handles the panel's own keys ahead of the app, which leaves its shortcuts inactive while the panel is open.
   * Returns whether the panel claimed the key, which then reaches nothing else.
   */
  function handlePanelKeydown(event: KeyboardEvent): boolean {
    if (editorNote !== undefined || deleteTarget || deleteTagTarget || confirmEmptyTrash) return false;
    const target = event.target instanceof Element ? event.target : null;
    const targetDialog = target?.closest("[role='dialog']") ?? null;
    // Menus and dialogs above the panel keep their keys.
    const insideOverlay = target?.closest("[role='menu']") !== null || (targetDialog !== null && targetDialog !== panel);
    if (event.key === "Escape") {
      if (document.documentElement.dataset.quickNoteDragging === "true") return false;
      if (target?.closest("[data-quick-note-tag-creator]") !== null || insideOverlay) return false;
      event.preventDefault();
      if (selectionShown) clearSelection();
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
    const shortcutIndex = quickNoteViewIndexForKey(event.key);
    const shortcutBlocked = event.ctrlKey || event.metaKey || event.altKey || event.shiftKey
      || target?.closest("input, textarea, [contenteditable='true']") !== null;
    if (shortcutIndex !== null && !shortcutBlocked) {
      const tagId = shortcutIndex === 0 ? null : tags[shortcutIndex - 1]?.id;
      if (tagId === undefined) return false;
      event.preventDefault();
      selectTag(tagId);
      return true;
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
    // A selection whose note left the view ends, so the note coming back later does not bring the bar back.
    if (untrack(() => selectedNoteId) !== null) clearSelection();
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
      void load();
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

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="fixed inset-0 z-40" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}></div>
<div
  bind:this={panel}
  class={panelClass}
  style={panelStyle}
  role="dialog"
  aria-modal="true"
  aria-label={t("quickNotes.title")}
  aria-hidden={childOverlayOpen ? "true" : undefined}
  inert={childOverlayOpen}
  tabindex="-1"
  data-app-shortcuts="ignore"
>
  <header class={mobileLayout ? "shrink-0 px-2 pb-2 pt-2" : "shrink-0 px-3 pb-1.5 pt-3 sm:px-4"}>
    <div class={mobileLayout ? "flex min-w-0 flex-col gap-1" : "flex min-w-0 items-center gap-1"}>
      <QuickNoteTagBar
        {tags}
        allSelected={collection === "active" && selectedTagId === null}
        selectedTagId={collection === "active" ? selectedTagId : null}
        defaultColor={preferences.quickNotesDefaultColor}
        theme={theme.current}
        moving={movingTag}
        {mobileLayout}
        onSelect={selectTag}
        onCreate={createTag}
        onRename={(tag, name) => updateTag(tag, name, tag.color)}
        onColor={colorTag}
        onMove={moveTag}
        onDelete={(tag) => { deleteTagTarget = tag; }}
        onDefaultColor={preferences.setQuickNotesDefaultColor}
      />
      <div class={mobileLayout ? "flex min-h-12 w-full min-w-0 items-center gap-1" : "ml-auto flex shrink-0 items-center gap-1"} role="group" aria-label={t("quickNotes.title")}>
        {#if mobileLayout && !searchOpen}<h2 class="min-w-0 flex-1 truncate px-2 text-base font-semibold">{t("quickNotes.title")}</h2>{/if}
        {#if searchOpen}
          <div class={mobileLayout ? "relative min-w-0 flex-1" : "relative w-24 sm:w-48"}>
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
        {:else}
          <button
            bind:this={searchButton}
            type="button"
            aria-label={t("quickNotes.search")}
            title={t("quickNotes.search")}
            class={compactHeaderButton}
            onclick={() => void openSearch()}
          ><Search class={mobileLayout ? "size-5" : "size-3.5"} strokeWidth={1.5} /></button>
        {/if}
        <button
          type="button"
          aria-pressed={collection === "archive"}
          aria-label={t("quickNotes.collection.archive")}
          title={t("quickNotes.collection.archive")}
          class={`${compactHeaderButton} ${collection === "archive" ? "bg-accent" : ""}`}
          onclick={() => selectCollection("archive")}
        ><Archive class={mobileLayout ? "size-5" : "size-3.5"} strokeWidth={1.5} /></button>
        <button
          type="button"
          aria-pressed={collection === "trash"}
          aria-label={t("quickNotes.collection.trash")}
          title={t("quickNotes.collection.trash")}
          class={`${compactHeaderButton} ${collection === "trash" ? "bg-accent" : ""}`}
          onclick={() => selectCollection("trash")}
        ><Trash2 class={mobileLayout ? "size-5" : "size-3.5"} strokeWidth={1.5} /></button>
        <button
          type="button"
          class={compactHeaderButton}
          aria-label={t("common.close")}
          title={t("common.close")}
          onclick={onClose}
        ><X class={mobileLayout ? "size-5" : "size-4"} strokeWidth={1.5} /></button>
      </div>
    </div>
  </header>

  <div data-quick-notes-scroll use:scrollEdgeFadeAction class={mobileLayout ? "min-h-0 flex-1 overscroll-contain overflow-y-auto px-3 pb-20 pt-2" : "min-h-0 flex-1 overflow-y-auto px-3 pb-3 pt-1.5 sm:px-4"} aria-busy={loading}>
    {#if renderedCollection === "active"}
      <button
        type="button"
        class={`mx-auto mb-4 flex min-h-12 items-center rounded-xl px-4 text-left text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${mobileLayout ? "w-full" : "w-2/3"}`}
        style="background-color: {creationColors.bg}; color: {creationColors.text};"
        onclick={() => { editorNote = null; }}
      >{t("quickNotes.takeNote")}</button>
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
        <QuickNotesMasonry notes={pinnedNotes} collection={renderedCollection} {animateLayout} {reorderable} theme={theme.current} {tags} untaggedColor={preferences.quickNotesDefaultColor} {mobileLayout} onOpen={(note) => void openNote(note)} onReorder={(ids, id, position) => reorderNoteGroup(ids, id, position, true)} onPin={pinNote} onColor={colorNote} onBackground={backgroundNote} onTag={tagNote} onCreateTag={createTag} onArchive={archiveNote} onUnarchive={unarchiveNote} onTrash={trashNote} onRestore={restoreNote} onDelete={(note) => { deleteTarget = note; }} selectedId={selectedNoteId} onSelect={mobileLayout ? (noteId) => { selectedNoteId = noteId; } : undefined} />
      {/if}
      {#if otherNotes.length > 0}
        {#if pinnedNotes.length > 0}<h3 class="mb-2 mt-5 px-1 text-[0.7rem] font-semibold uppercase tracking-[0.12em] text-muted-foreground">{t("quickNotes.others")}</h3>{/if}
        <QuickNotesMasonry notes={otherNotes} collection={renderedCollection} {animateLayout} {reorderable} theme={theme.current} {tags} untaggedColor={preferences.quickNotesDefaultColor} {mobileLayout} onOpen={(note) => void openNote(note)} onReorder={(ids, id, position) => reorderNoteGroup(ids, id, position, false)} onPin={pinNote} onColor={colorNote} onBackground={backgroundNote} onTag={tagNote} onCreateTag={createTag} onArchive={archiveNote} onUnarchive={unarchiveNote} onTrash={trashNote} onRestore={restoreNote} onDelete={(note) => { deleteTarget = note; }} selectedId={selectedNoteId} onSelect={mobileLayout ? (noteId) => { selectedNoteId = noteId; } : undefined} />
      {/if}
      {#if nextCursor}
        <button use:observeMore type="button" class={cn("mt-4 flex w-full items-center justify-center gap-1.5 text-xs text-muted-foreground", mobileLayout ? "min-h-12 rounded-xl px-3 active:bg-accent" : "rounded-md py-2 hover:bg-accent")} disabled={loadingMore} aria-busy={loadingMore || undefined} onclick={() => { animateLayout = true; void load(false); }}>{#if loadingMore}<LoaderCircle class="size-3.5 animate-spin" aria-hidden="true" />{/if}{t("quickNotes.action.loadMore")}</button>
      {/if}
    {/if}
    {#if loadError && notes.length > 0}<Notice class="mt-3 justify-center text-xs" message={loadError} />{/if}
    <p class="sr-only" aria-live="polite">{reorderAnnouncement}</p>
  </div>

  <!--
    The selection bar and the undo toast share one slot within thumb reach at the bottom: whichever appears takes the
    other's place instead of stacking, and a toast hidden by a selection returns when the selection ends.
  -->
  <div class="pointer-events-none absolute inset-x-3 bottom-3 z-10 grid items-end justify-items-center">
    {#if selectedNote}
      <div
        class="surface-floating pointer-events-auto col-start-1 row-start-1 flex max-w-full items-center gap-0.5 overflow-x-auto p-1"
        role="toolbar"
        aria-label={t("quickNotes.selectionActions")}
        data-quick-note-selection-bar
        transition:fly={selectionBarMotion}
      >
        {#if renderedCollection === "active"}
          <button class={selectionBarButton} type="button" aria-label={selectedNote.pinned ? t("quickNotes.action.unpin") : t("quickNotes.action.pin")} title={selectedNote.pinned ? t("quickNotes.action.unpin") : t("quickNotes.action.pin")} onclick={() => actOnSelection((note) => pinNote(note, !note.pinned), false)}>
            {#if selectedNote.pinned}<PinOff class="size-4" strokeWidth={1.5} />{:else}<Pin class="size-4" strokeWidth={1.5} />{/if}
          </button>
        {/if}
        {#if renderedCollection !== "trash"}
          <QuickNoteColorPicker color={selectedNote.color} background={selectedNote.background} theme={theme.current} onSelect={(color) => actOnSelection((note) => colorNote(note, color), false)} onSelectBackground={(background) => actOnSelection((note) => backgroundNote(note, background), false)} buttonClass={selectionBarButton} {mobileLayout} />
          <QuickNoteTagPicker tagId={selectedNote.tagId} {tags} theme={theme.current} defaultColor={preferences.quickNotesDefaultColor} onSelect={(tagId) => actOnSelection((note) => tagNote(note, tagId), false)} onCreate={createTag} buttonClass={selectionBarButton} {mobileLayout} />
          {#if renderedCollection === "archive"}
            <button class={selectionBarButton} type="button" aria-label={t("quickNotes.action.unarchive")} title={t("quickNotes.action.unarchive")} onclick={() => actOnSelection(unarchiveNote, true)}><ArchiveRestore class="size-4" strokeWidth={1.5} /></button>
          {:else}
            <button class={selectionBarButton} type="button" aria-label={t("quickNotes.action.archive")} title={t("quickNotes.action.archive")} onclick={() => actOnSelection(archiveNote, true)}><Archive class="size-4" strokeWidth={1.5} /></button>
          {/if}
          <button class={selectionBarButton} type="button" aria-label={t("quickNotes.action.trash")} title={t("quickNotes.action.trash")} onclick={() => actOnSelection(trashNote, true)}><Trash2 class="size-4" strokeWidth={1.5} /></button>
        {:else}
          <button class={selectionBarButton} type="button" aria-label={t("quickNotes.action.restore")} title={t("quickNotes.action.restore")} onclick={() => actOnSelection(restoreNote, true)}><RotateCcw class="size-4" strokeWidth={1.5} /></button>
          <button class={selectionBarButton} type="button" aria-label={t("quickNotes.action.deletePermanently")} title={t("quickNotes.action.deletePermanently")} onclick={() => actOnSelection((note) => { deleteTarget = note; }, true)}><Trash2 class="size-4" strokeWidth={1.5} /></button>
        {/if}
      </div>
    {:else if undoAction}
      <div class="pointer-events-auto col-start-1 row-start-1 flex max-w-full justify-center" transition:fly={selectionBarMotion}>
        <ActionToast anchored class="max-w-full" message={undoMessage} actionLabel={t("quickNotes.action.undo")} onAction={runUndo} onDismiss={dismissUndo} />
      </div>
    {/if}
  </div>
</div>

{#if editorNote !== undefined}
  <QuickNoteEditorModal
    note={editorNote}
    {tags}
    defaultTagId={selectedTagId}
    defaultColor={creationColor}
    untaggedColor={preferences.quickNotesDefaultColor}
    onCreateTag={createTag}
    theme={theme.current}
    {mobileLayout}
    obscured={deleteTarget !== null}
    onClose={() => { editorNote = undefined; void load(); }}
    onSaved={noteSaved}
    onArchive={(note) => closeEditorAnd(archiveNote, note)}
    onUnarchive={(note) => closeEditorAnd(unarchiveNote, note)}
    onTrash={(note) => closeEditorAnd(trashNote, note)}
    onRestore={(note) => closeEditorAnd(restoreNote, note)}
    onDelete={(note) => { deleteTarget = note; }}
  />
{/if}

{#if deleteTarget}
  <ConfirmDialog
    title={t("quickNotes.deleteConfirmTitle")}
    message={t("quickNotes.deleteConfirmMessage")}
    confirmLabel={t("quickNotes.deleteConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void confirmDelete()}
    onCancel={() => { deleteTarget = null; }}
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
