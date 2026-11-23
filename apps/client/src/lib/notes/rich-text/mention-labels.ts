import { getLocalization } from "$lib/i18n/translator.svelte";
import type { NotesRichText } from "$lib/notes/types";

/** The mention kinds that store a target id and no title. Date mentions keep their own text. */
export type NotesIdOnlyMentionKind = "page" | "database" | "user" | "ganbaru_object";

/** The id and label key of an id-only mention, or null for other rich text. */
export interface NotesMentionTargetKey {
  kind: NotesIdOnlyMentionKind;
  key: string;
}

const labels = new Map<string, string>();

/** Read the target of an id-only mention, or null when the item is not one. */
export function notesMentionTargetKey(item: NotesRichText): NotesMentionTargetKey | null {
  if (item.type !== "mention") return null;
  const { mention } = item;
  switch (mention.type) {
    case "page":
      return { kind: "page", key: `page:${mention.page.id}` };
    case "database":
      return { kind: "database", key: `database:${mention.database.id}` };
    case "user":
      return { kind: "user", key: `user:${mention.user.id}` };
    case "ganbaru_object":
      return {
        kind: "ganbaru_object",
        key: `${mention.ganbaru_object.type}:${mention.ganbaru_object.id}`,
      };
    default:
      return null;
  }
}

/** Remember the title a local source knows for a mention target, so later renders resolve it locally. */
export function rememberNotesMentionLabel(
  kind: NotesIdOnlyMentionKind | string,
  id: string,
  label: string,
): void {
  const trimmed = label.trim();
  if (!trimmed) return;
  labels.set(`${kind}:${id}`, trimmed);
}

/** Forget every remembered label, for tests and vault switches. */
export function clearNotesMentionLabels(): void {
  labels.clear();
}

/** The text of a target that no local source can resolve: "No access", or "Unknown person" for people. */
export function notesUnresolvedMentionLabel(kind: NotesIdOnlyMentionKind): string {
  const { t } = getLocalization();
  return kind === "user" ? t("notes.mentionUnknownPerson") : t("notes.mentionNoAccess");
}

/** Resolve the text of an id-only mention from local data, never from what the stored item carries. */
export function notesMentionLabel(target: NotesMentionTargetKey): string {
  return labels.get(target.key) ?? notesUnresolvedMentionLabel(target.kind);
}

/** Give each id-only mention its locally resolved text and leave every other item unchanged. */
export function hydrateNotesMentionLabels(items: NotesRichText[]): NotesRichText[] {
  return items.map((item) => {
    const target = notesMentionTargetKey(item);
    return target ? { ...item, plain_text: notesMentionLabel(target) } : item;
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
