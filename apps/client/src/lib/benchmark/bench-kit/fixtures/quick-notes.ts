/**
 * Deterministic Quick notes data for frontend count benches.
 *
 * Rows use the wire shape the native commands return, so the real `lib/api/quick-notes` wrappers and mappers run on
 * them. The list handler pages the way `quick_notes_list` does: the collection filter, pinned notes first in the
 * active collection, the page size the request names, and an opaque cursor that is null on the last page.
 * Nothing here is used by the app; it is imported only by bench files.
 */
import type { IpcArgs, IpcHandler } from "$lib/benchmark/bench-kit/ipc";

/** One Quick note row as `quick_notes_list` and the note write commands return it. */
export interface QuickNoteWireRow {
  id: string;
  title: string;
  bodyPlainText: string;
  runs: { content: string; bold: boolean; italic: boolean; underline: boolean }[];
  previewTruncated: boolean;
  images: never[];
  recordings: never[];
  checklist: { id: string; text: string; checked: boolean }[];
  checklistSize: number;
  checklistChecked: number;
  reminders: number[];
  color: number;
  background: string | null;
  tagId: string | null;
  pinned: boolean;
  archived: boolean;
  trashedAt: string | null;
  revision: number;
  createdAt: string;
  updatedAt: string;
  hasConflict: boolean;
}

/** One Quick notes tag row as `quick_notes_list_tags` returns it. */
export interface QuickNoteTagWireRow {
  id: string;
  name: string;
  color: number;
  background: string | null;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

/** Shape of the generated data set. */
export interface QuickNotesFixtureOptions {
  /** Notes in the active collection. */
  count?: number;
  /** Tags; notes are spread over them round robin, with every `tags + 1`th note untagged. */
  tags?: number;
  /** Every `pinnedEvery`th note is pinned; zero pins none. */
  pinnedEvery?: number;
  /** Color slots notes cycle through, within the Calendar palette. */
  colors?: number;
  /** Instant the first note was created; later notes are one minute apart. */
  baseInstantMs?: number;
}

/** A generated data set with handlers that serve it and apply note writes to it. */
export interface QuickNotesFixture {
  /** Every note, in creation order. Writes through the handlers update these rows in place. */
  readonly notes: readonly QuickNoteWireRow[];
  /** Every tag, in order. */
  readonly tags: readonly QuickNoteTagWireRow[];
  /** Handlers for the Quick notes commands the panel and title bar read, plus the pin write. */
  readonly handlers: Record<string, IpcHandler>;
  /** Pages `quick_notes_list` would return to read every note of the active All view, given its page size. */
  activePageCount(pageSize: number): number;
}

/** Handlers for the database target resolution `ensureDbUrl` performs once per process. */
export const dbUrlHandlers: Record<string, IpcHandler> = {
  read_benchmark_state: () => null,
  select_database_target: () => "sqlite:ganbaru.sqlite",
};

/** Handlers for the shared sync notice subscription the Quick notes change listener opens. */
export const syncNoticeHandlers: Record<string, IpcHandler> = {
  sync_subscribe: () => null,
  sync_unsubscribe: () => null,
};

/**
 * Handlers for vault configuration reads and writes over one in-memory configuration, so a value written is read
 * back. Importing the preferences store with an empty configuration saves a first profile color, so a bench flushes
 * that write with `flushConfig()` before it starts counting.
 *
 * @returns Handlers for `vault_read_config` and `vault_patch_config`.
 */
export function createVaultConfigHandlers(): Record<string, IpcHandler> {
  const config: Record<string, unknown> = {};
  const patch = (args: IpcArgs): unknown => {
    const patches = record(args, "args").patches;
    if (!Array.isArray(patches)) throw new Error("bench vault config: patches must be an array");
    for (const entry of patches) {
      const { path, remove, value } = record(entry, "patch");
      if (!Array.isArray(path) || path.length === 0 || !path.every((part) => typeof part === "string")) {
        throw new Error("bench vault config: patch path must be a non-empty string array");
      }
      let node = config;
      for (const part of path.slice(0, -1)) {
        const next = node[part];
        if (typeof next !== "object" || next === null || Array.isArray(next)) node[part] = {};
        node = node[part] as Record<string, unknown>;
      }
      const leaf = path[path.length - 1];
      if (remove === true) delete node[leaf];
      else node[leaf] = structuredClone(value);
    }
    return null;
  };
  return {
    vault_read_config: () => JSON.stringify(config),
    vault_patch_config: patch,
  };
}

const DEFAULTS: Required<QuickNotesFixtureOptions> = {
  count: 600,
  tags: 6,
  pinnedEvery: 25,
  colors: 12,
  baseInstantMs: Date.UTC(2026, 0, 1),
};

const MINUTE_MS = 60_000;
const CURSOR_PREFIX = "bench-offset:";

function isoAt(baseMs: number, minutes: number): string {
  return new Date(baseMs + minutes * MINUTE_MS).toISOString();
}

function tagRow(index: number, baseMs: number): QuickNoteTagWireRow {
  const at = isoAt(baseMs, index);
  return {
    id: `bench-tag-${index}`,
    name: `Tag ${index + 1}`,
    color: index % 12,
    background: null,
    orderKey: `a${String(index).padStart(4, "0")}`,
    createdAt: at,
    updatedAt: at,
  };
}

function noteRow(index: number, options: Required<QuickNotesFixtureOptions>): QuickNoteWireRow {
  const body = `Body of bench note ${index + 1}, with a line of plain text to map.`;
  const tagSlot = options.tags === 0 ? options.tags : index % (options.tags + 1);
  const at = isoAt(options.baseInstantMs, index);
  return {
    id: `bench-note-${String(index).padStart(5, "0")}`,
    title: `Bench note ${index + 1}`,
    bodyPlainText: body,
    runs: [{ content: body, bold: false, italic: false, underline: false }],
    previewTruncated: false,
    images: [],
    recordings: [],
    checklist: [],
    checklistSize: 0,
    checklistChecked: 0,
    reminders: [],
    color: index % options.colors,
    background: null,
    tagId: tagSlot < options.tags ? `bench-tag-${tagSlot}` : null,
    pinned: options.pinnedEvery > 0 && index % options.pinnedEvery === 0,
    archived: false,
    trashedAt: null,
    revision: 1,
    createdAt: at,
    updatedAt: at,
    hasConflict: false,
  };
}

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`bench quick notes: ${label} must be an object`);
  }
  return value as Record<string, unknown>;
}

function optionalString(value: unknown, label: string): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "string") throw new Error(`bench quick notes: ${label} must be a string`);
  return value;
}

function cursorOffset(cursor: string | null): number {
  if (cursor === null) return 0;
  if (!cursor.startsWith(CURSOR_PREFIX)) throw new Error(`bench quick notes: unknown cursor ${cursor}`);
  const offset = Number(cursor.slice(CURSOR_PREFIX.length));
  if (!Number.isSafeInteger(offset) || offset < 0) throw new Error(`bench quick notes: bad cursor ${cursor}`);
  return offset;
}

function inCollection(note: QuickNoteWireRow, collection: string): boolean {
  if (collection === "active") return !note.archived && note.trashedAt === null;
  if (collection === "archive") return note.archived && note.trashedAt === null;
  if (collection === "trash") return note.trashedAt !== null;
  throw new Error(`bench quick notes: unknown collection ${collection}`);
}

/** Newest first, with pinned notes ahead in the active collection. */
function viewOrder(notes: readonly QuickNoteWireRow[], collection: string): QuickNoteWireRow[] {
  const newestFirst = [...notes].reverse();
  if (collection !== "active") return newestFirst;
  return [...newestFirst.filter((note) => note.pinned), ...newestFirst.filter((note) => !note.pinned)];
}

/**
 * Builds a Quick notes data set. Rows are generated on the first call, not at import.
 *
 * @param options Size and spread of the data set; defaults give 600 active notes over six tags.
 * @returns The rows and the IPC handlers that serve them.
 */
export function createQuickNotesFixture(options: QuickNotesFixtureOptions = {}): QuickNotesFixture {
  const resolved: Required<QuickNotesFixtureOptions> = { ...DEFAULTS, ...options };
  const notes = Array.from({ length: resolved.count }, (_, index) => noteRow(index, resolved));
  const tags = Array.from({ length: resolved.tags }, (_, index) => tagRow(index, resolved.baseInstantMs));
  const byId = new Map(notes.map((note) => [note.id, note]));

  const list = (args: IpcArgs): unknown => {
    const request = record(record(args, "args").request, "request");
    const collection = optionalString(request.collection, "collection") ?? "active";
    const query = (optionalString(request.query, "query") ?? "").toLowerCase();
    const tagId = optionalString(request.tagId, "tagId");
    const pageSize = request.pageSize;
    if (typeof pageSize !== "number" || !Number.isSafeInteger(pageSize) || pageSize <= 0) {
      throw new Error("bench quick notes: pageSize must be a positive integer");
    }
    const matching = viewOrder(notes, collection).filter((note) => inCollection(note, collection)
      && (tagId === null || note.tagId === tagId)
      && (query === "" || `${note.title}\n${note.bodyPlainText}`.toLowerCase().includes(query)));
    const offset = cursorOffset(optionalString(request.cursor, "cursor"));
    const end = offset + pageSize;
    return {
      notes: matching.slice(offset, end).map((note) => structuredClone(note)),
      nextCursor: end < matching.length ? `${CURSOR_PREFIX}${end}` : null,
    };
  };

  const setPinned = (args: IpcArgs): unknown => {
    const request = record(record(args, "args").request, "request");
    const id = optionalString(request.id, "id");
    const note = id === null ? undefined : byId.get(id);
    if (!note) throw { code: "failed", message: `bench quick notes: no note ${String(id)}` };
    if (request.expectedRevision !== note.revision) {
      throw { code: "revision_conflict", message: "bench quick notes: revision conflict" };
    }
    if (typeof request.pinned !== "boolean") throw new Error("bench quick notes: pinned must be a boolean");
    note.pinned = request.pinned;
    note.revision += 1;
    return structuredClone(note);
  };

  return {
    notes,
    tags,
    handlers: {
      quick_notes_list: list,
      quick_notes_list_tags: () => tags.map((tag) => ({ ...tag })),
      quick_notes_set_pinned: setPinned,
    },
    activePageCount: (pageSize) => Math.max(1, Math.ceil(notes.filter((note) => inCollection(note, "active")).length / pageSize)),
  };
}
