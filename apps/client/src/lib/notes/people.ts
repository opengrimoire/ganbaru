/**
 * How Notes views name a person, such as the author of a history version or a conflict version.
 */

import { readBoolean, readNonNegativeSafeInteger, readNullable, readRecord, readString } from "$lib/utils/readers";

/** Hues are degrees on the color wheel. */
const HUE_DEGREES = 360;

/** One person as a Notes view shows them. */
export interface NotesPersonLabel {
  /** The name to show, or `null` when no source knows the person. */
  name: string | null;
  /** The person's stable hue in degrees, or `null` when the person is unknown. */
  hue: number | null;
  /** Whether the person is the viewer. */
  own: boolean;
}

function readHue(value: unknown, label: string): number {
  const hue = readNonNegativeSafeInteger(value, label);
  if (hue >= HUE_DEGREES) throw new Error(`${label} must be below ${HUE_DEGREES}`);
  return hue;
}

/** Validates a person label from the native side. */
export function mapNotesPersonLabel(value: unknown, label: string): NotesPersonLabel {
  const row = readRecord(value, label);
  return {
    name: readNullable(row.name, `${label}.name`, readString),
    hue: readNullable(row.hue, `${label}.hue`, readHue),
    own: readBoolean(row.own, `${label}.own`),
  };
}

/**
 * The text that names a person: `you` for the viewer, the known name, or `unknown` when no source knows them.
 */
export function notesPersonName(person: NotesPersonLabel, you: string, unknown: string): string {
  if (person.own) return you;
  return person.name ?? unknown;
}
