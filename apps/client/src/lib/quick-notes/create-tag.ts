import { createQuickNoteTag, QuickNoteTagError } from "$lib/api/quick-notes";
import type { EventColor } from "$lib/calendar/types";
import type { Translate } from "$lib/i18n/translator.svelte";
import { LocalizedError } from "$lib/i18n/user-errors";
import { cacheQuickNoteTags } from "./initial-snapshot";
import { compareQuickNoteTags } from "./tags";
import type { QuickNoteBackground, QuickNoteTag } from "./types";
import { publishQuickNotesChanged } from "./window-sync";

/**
 * Creates a tag and tells every Quick notes view about it, rejecting with an error whose message can be shown as is.
 *
 * @param tags - The tags known now, returned with the new one in its place.
 */
export async function createTagAmong(
  tags: readonly QuickNoteTag[],
  tag: { name: string; color: EventColor; background: QuickNoteBackground | null },
  t: Translate,
): Promise<{ created: QuickNoteTag; tags: QuickNoteTag[] }> {
  try {
    const created = await createQuickNoteTag(crypto.randomUUID(), tag.name, tag.color, tag.background);
    const next = [...tags, created].sort(compareQuickNoteTags);
    cacheQuickNoteTags(next);
    publishQuickNotesChanged();
    return { created, tags: next };
  } catch (error: unknown) {
    throw new LocalizedError(createErrorMessage(error, t), { cause: error });
  }
}

function createErrorMessage(error: unknown, t: Translate): string {
  if (error instanceof QuickNoteTagError && error.code === "duplicate_name") return t("quickNotes.tag.duplicateName");
  if (error instanceof QuickNoteTagError && error.code === "limit_reached") return t("quickNotes.tag.limitReached");
  return t("quickNotes.tag.saveFailed");
}
