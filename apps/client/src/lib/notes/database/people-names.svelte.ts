import { SvelteMap } from "svelte/reactivity";
import { translate } from "$lib/i18n/translator.svelte";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";
import {
  notesPeopleGroupName,
  notesPersonEntryName,
  notesPersonGroupKey,
  readNotesPeopleEntries,
  type NotesPeopleFallbackNames,
  type NotesPeopleLabel,
  type NotesPeopleNameLookup,
} from "./people";

/**
 * Labels of the people and agents People values name, by id, from every database read so far. Views read names from
 * here as they render, so a name lands in every cell, group, and card once any read knows it.
 */
const labels = new SvelteMap<string, NotesPeopleLabel>();

onActiveVaultIdentityChange(() => {
  labels.clear();
});

/** Records labels a candidates read returned, replacing older labels of the same ids. */
export function rememberNotesPeopleLabels(read: readonly NotesPeopleLabel[]): void {
  for (const label of read) labels.set(label.id, label);
}

/** The label known for `id`, or undefined before a read names it. */
export function notesPeopleLabel(id: string): NotesPeopleLabel | undefined {
  return labels.get(id);
}

/** Names a person or agent by id from the known labels; the viewer is "You" when no name is set. */
export const notesPeopleNameLookup: NotesPeopleNameLookup = (id) => {
  const label = labels.get(id);
  if (!label) return null;
  return label.name ?? (label.own ? translate("contacts.you") : null);
};

/** The localized names of people and agents this device does not know. */
export function notesPeopleFallbackNames(): NotesPeopleFallbackNames {
  return { person: translate("collaboration.share.unknownPerson"), agent: translate("projects.assignees.removedAgent") };
}

/** The names the entries of People payload `payload` show, in order, from the known labels. */
export function notesPeopleNames(payload: unknown): string[] {
  const fallback = notesPeopleFallbackNames();
  return readNotesPeopleEntries(payload).map((entry) => notesPersonEntryName(entry, notesPeopleNameLookup, fallback));
}

/**
 * The name the group with key `key` of a People grouping shows.
 *
 * @param payloads The People payloads of the rows on screen, which name an imported group by its imported name.
 */
export function notesPeopleGroupLabel(key: string, payloads: readonly unknown[]): string {
  return notesPeopleGroupName(key, payloads.flatMap(readNotesPeopleEntries), notesPeopleNameLookup, notesPeopleFallbackNames());
}

/** The group keys of People payload `payload`, without repeats, matching the native group keys. */
export function notesPeopleGroupKeys(payload: unknown): string[] {
  return [...new Set(readNotesPeopleEntries(payload).map(notesPersonGroupKey))];
}
