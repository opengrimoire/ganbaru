import type { QuickNoteChecklistItem } from "./types";

/**
 * Merges the change from `base` to `local` into `remote`, the same merge the native save runs.
 *
 * A field takes the local value when the local side changed it and the remote value otherwise.
 * An item deleted on either side stays deleted. Items the local side added or moved are placed
 * after their local predecessor; every other item keeps its remote place. The editor uses it to
 * keep edits made while a save was in flight on top of the items the save returned.
 */
export function mergeChecklist(
  base: readonly QuickNoteChecklistItem[],
  local: readonly QuickNoteChecklistItem[],
  remote: readonly QuickNoteChecklistItem[],
): QuickNoteChecklistItem[] {
  const baseById = new Map(base.map((item, index) => [item.id, { index, item }]));
  const localById = new Map(local.map((item) => [item.id, item]));
  const merged: QuickNoteChecklistItem[] = [];
  for (const item of remote) {
    const localItem = localById.get(item.id);
    const baseItem = baseById.get(item.id)?.item;
    if (localItem === undefined) {
      if (baseItem === undefined) merged.push({ ...item });
      continue;
    }
    if (baseItem === undefined) {
      merged.push({ ...localItem });
      continue;
    }
    merged.push({
      id: item.id,
      text: localItem.text !== baseItem.text ? localItem.text : item.text,
      checked: localItem.checked !== baseItem.checked ? localItem.checked : item.checked,
    });
  }

  const placed = locallyPlaced(baseById, local);
  const held = new Map<string, QuickNoteChecklistItem>();
  const kept = merged.filter((item) => {
    if (!placed.has(item.id)) return true;
    held.set(item.id, item);
    return false;
  });
  local.forEach((item, index) => {
    if (!placed.has(item.id)) return;
    const value = held.get(item.id) ?? (baseById.has(item.id) ? undefined : { ...item });
    if (value === undefined) return;
    let at = 0;
    for (let previous = index - 1; previous >= 0; previous -= 1) {
      const position = kept.findIndex((candidate) => candidate.id === local[previous].id);
      if (position >= 0) {
        at = position + 1;
        break;
      }
    }
    kept.splice(at, 0, value);
  });
  return kept;
}

/** Ids the local side added, and ids it moved out of the longest run that keeps base order. */
function locallyPlaced(
  baseById: ReadonlyMap<string, { index: number }>,
  local: readonly QuickNoteChecklistItem[],
): Set<string> {
  const known = local.flatMap((item) => {
    const entry = baseById.get(item.id);
    return entry === undefined ? [] : [{ id: item.id, rank: entry.index }];
  });
  const kept = longestIncreasing(known.map((entry) => entry.rank));
  const placed = new Set(local.filter((item) => !baseById.has(item.id)).map((item) => item.id));
  known.forEach((entry, index) => {
    if (!kept[index]) placed.add(entry.id);
  });
  return placed;
}

/** Marks one longest strictly increasing subsequence, preferring earlier entries like the native merge. */
function longestIncreasing(sequence: readonly number[]): boolean[] {
  const tails: number[] = [];
  const previous: (number | null)[] = sequence.map(() => null);
  sequence.forEach((value, index) => {
    let low = 0;
    let high = tails.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (sequence[tails[middle]] < value) low = middle + 1;
      else high = middle;
    }
    if (low > 0) previous[index] = tails[low - 1];
    if (low === tails.length) tails.push(index);
    else tails[low] = index;
  });
  const kept = sequence.map(() => false);
  let cursor = tails.length > 0 ? tails[tails.length - 1] : null;
  while (cursor !== null) {
    kept[cursor] = true;
    cursor = previous[cursor];
  }
  return kept;
}

/** Whether two checklists hold the same items in the same order. */
export function sameChecklist(
  left: readonly QuickNoteChecklistItem[],
  right: readonly QuickNoteChecklistItem[],
): boolean {
  return left.length === right.length && left.every((item, index) => {
    const other = right[index];
    return item.id === other.id && item.text === other.text && item.checked === other.checked;
  });
}

/** Items in display order: unchecked items in list order, then checked items in list order. */
export function partitionChecklist(items: readonly QuickNoteChecklistItem[]): {
  unchecked: QuickNoteChecklistItem[];
  checked: QuickNoteChecklistItem[];
} {
  return {
    unchecked: items.filter((item) => !item.checked),
    checked: items.filter((item) => item.checked),
  };
}

/** Item text on one line, as the native save stores it. */
export function checklistItemText(text: string): string {
  return text.replace(/[\r\n\t]/gu, " ");
}

/** One unchecked item for each non-empty line of `text`. */
export function checklistFromText(text: string, newId: () => string): QuickNoteChecklistItem[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .map((line) => ({ id: newId(), text: checklistItemText(line), checked: false }));
}

/** Plain text with one line per non-empty item, in list order. */
export function checklistToText(items: readonly QuickNoteChecklistItem[]): string {
  return items
    .map((item) => item.text.trim())
    .filter((text) => text.length > 0)
    .join("\n");
}
