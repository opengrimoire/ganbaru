import { getLocalization } from "$lib/i18n/translator.svelte";
import type { NotesRichText } from "$lib/notes/types";

/** The mention kinds that store a target id and no title. Date mentions keep their own text. */
export type NotesIdOnlyMentionKind = "page" | "database" | "user" | "ganbaru_object";

/** The id and kind of an id-only mention target. `labelKind` names the source that resolves it. */
export interface NotesMentionTargetKey {
  kind: NotesIdOnlyMentionKind;
  /** `page`, `database`, `user`, or the object type (`project`, `project_task`, `calendar_event`). */
  labelKind: string;
  id: string;
}

/** Look up the current title of a target in local data, or null when this device cannot read it. */
export type NotesMentionLabelSource = (id: string) => string | null | undefined;

const sources = new Map<string, Set<NotesMentionLabelSource>>();

/**
 * Kinds whose live sources read only part of local data (the navigation index, the loaded projects, the Calendar
 * window): the title the local creator knew is kept for the session for a target outside them.
 */
const SESSION_LABEL_KINDS: ReadonlySet<string> = new Set(["database", "project_task", "calendar_event"]);
const sessionLabels = new Map<string, string>();

/** Read the target of an id-only mention, or null when the item is not one. */
export function notesMentionTargetKey(item: NotesRichText): NotesMentionTargetKey | null {
  if (item.type !== "mention") return null;
  const { mention } = item;
  switch (mention.type) {
    case "page":
      return { kind: "page", labelKind: "page", id: mention.page.id };
    case "database":
      return { kind: "database", labelKind: "database", id: mention.database.id };
    case "user":
      return { kind: "user", labelKind: "user", id: mention.user.id };
    case "ganbaru_object":
      return { kind: "ganbaru_object", labelKind: mention.ganbaru_object.type, id: mention.ganbaru_object.id };
    default:
      return null;
  }
}

/**
 * Register a reader of local data for one label kind, such as the pages a device holds. Sources read
 * reactive stores, so a label resolved in a render follows renames. Returns a function that removes it.
 */
export function registerNotesMentionLabelSource(
  labelKind: string,
  source: NotesMentionLabelSource,
): () => void {
  const kindSources = sources.get(labelKind) ?? new Set<NotesMentionLabelSource>();
  kindSources.add(source);
  sources.set(labelKind, kindSources);
  return () => {
    kindSources.delete(source);
  };
}

/** Keep the title a local creator knew for a kind that has no live source. Other kinds are ignored. */
export function rememberNotesMentionLabel(labelKind: string, id: string, label: string): void {
  const trimmed = label.trim();
  if (!trimmed || !SESSION_LABEL_KINDS.has(labelKind)) return;
  sessionLabels.set(`${labelKind}:${id}`, trimmed);
}

/** Forget every session label and source, for tests. */
export function clearNotesMentionLabels(): void {
  sessionLabels.clear();
  sources.clear();
}

/** The text of a target that no local source can resolve: "No access", or "Unknown person" for people. */
export function notesUnresolvedMentionLabel(kind: NotesIdOnlyMentionKind): string {
  const { t } = getLocalization();
  return kind === "user" ? t("notes.mentionUnknownPerson") : t("notes.mentionNoAccess");
}

/** Resolve the text of an id-only mention from local data, never from what the stored item carries. */
export function notesMentionLabel(target: NotesMentionTargetKey): string {
  for (const source of sources.get(target.labelKind) ?? []) {
    const label = source(target.id)?.trim();
    if (label) return label;
  }
  return sessionLabels.get(`${target.labelKind}:${target.id}`) ?? notesUnresolvedMentionLabel(target.kind);
}

/** The label a mention shows now, or null for rich text that keeps its own text. */
export function notesMentionItemLabel(item: NotesRichText): string | null {
  const target = notesMentionTargetKey(item);
  return target ? notesMentionLabel(target) : null;
}

/** Give each id-only mention its locally resolved text and leave every other item unchanged. */
export function hydrateNotesMentionLabels(items: NotesRichText[]): NotesRichText[] {
  return items.map((item) => {
    const label = notesMentionItemLabel(item);
    return label === null ? item : { ...item, plain_text: label };
  });
}

/** Copy a value with the text of every id-only mention in rich text emptied, as the backend stores them. */
export function stripNotesMentionLabels<Value>(value: Value): Value {
  if (Array.isArray(value)) return value.map((entry) => stripNotesMentionLabels(entry)) as Value;
  if (typeof value !== "object" || value === null) return value;
  const record = value as Record<string, unknown>;
  const copy: Record<string, unknown> = {};
  for (const [key, entry] of Object.entries(record)) copy[key] = stripNotesMentionLabels(entry);
  if (record.type === "mention" && typeof record.mention === "object" && record.mention !== null) {
    const mentionType = (record.mention as Record<string, unknown>).type;
    if (mentionType !== "date" && typeof record.plain_text === "string") copy.plain_text = "";
  }
  return copy as Value;
}
