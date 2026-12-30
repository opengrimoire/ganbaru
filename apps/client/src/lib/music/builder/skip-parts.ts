import type { MusicAdvancedMembershipWrite, MusicInspectorDetail } from "$lib/music/library/contracts";
import { formatMusicDuration } from "$lib/music/builder/presentation";

/** End of a part that runs to the end of its track. Mirrors `SKIP_TO_END_MS` of the native session policy. */
export const MUSIC_SKIP_TO_END_MS = 86_400_000;
/** Most parts one track of a playlist can skip, as the native write accepts. */
export const MUSIC_SKIP_PART_LIMIT = 64;

/** A part of a track that playback jumps over. */
export interface MusicSkipPart {
  startMs: number;
  endMs: number;
}

/** One edited part. An empty start is the start of the track, and an empty end is its end. */
export interface MusicSkipPartDraft {
  start: string;
  end: string;
  /** The saved part of this row, which keeps its exact times while their text is unchanged. */
  saved: MusicSkipPart | null;
}

export type MusicSkipPartsIssue = "time" | "order" | "outside" | "whole-track";
export type MusicSkipPartsResult =
  | { kind: "valid"; parts: MusicSkipPart[] }
  | { kind: "invalid"; issue: MusicSkipPartsIssue; index: number | null };

/**
 * Reads a time a person typed. Digits alone also work, since the number pad of a phone has no colon:
 * up to two are seconds, and longer ones end in two digits of seconds, so `130` is 1:30.
 *
 * @returns The time in milliseconds, or null when the text is not a time.
 */
export function parseMusicSkipTime(text: string): number | null {
  const value = text.trim();
  if (/^\d{1,2}$/.test(value)) return Number(value) * 1_000;
  const match = /^(?:(\d{1,2})[:.])?(\d{1,2})[:.](\d{2})$/.exec(value)
    ?? /^(\d{1,2})?(\d{2})(\d{2})$/.exec(value)
    ?? /^()(\d)(\d{2})$/.exec(value);
  if (!match) return null;
  const hours = Number(match[1] || 0);
  const minutes = Number(match[2]);
  const seconds = Number(match[3]);
  if (seconds > 59 || (hours > 0 && minutes > 59)) return null;
  return ((hours * 60 + minutes) * 60 + seconds) * 1_000;
}

/** Shows a typed time in the usual form, or returns the text unchanged when it is not a time. */
export function normalizeMusicSkipTime(text: string): string {
  const parsed = parseMusicSkipTime(text);
  return parsed === null ? text.trim() : formatMusicDuration(parsed);
}

export function musicSkipPartDraft(part: MusicSkipPart | null): MusicSkipPartDraft {
  return {
    start: part && part.startMs > 0 ? formatMusicDuration(part.startMs) : "",
    end: part && part.endMs < MUSIC_SKIP_TO_END_MS ? formatMusicDuration(part.endMs) : "",
    saved: part,
  };
}

/** Turns the edited rows into ordered parts, joining the ones that touch and leaving out rows with no time. */
export function readMusicSkipParts(
  drafts: readonly MusicSkipPartDraft[],
  durationMs: number | null,
): MusicSkipPartsResult {
  const parts: MusicSkipPart[] = [];
  for (const [index, draft] of drafts.entries()) {
    const start = draft.start.trim();
    const end = draft.end.trim();
    if (!start && !end) continue;
    const saved = draft.saved ? { text: musicSkipPartDraft(draft.saved), part: draft.saved } : null;
    const startMs = !start ? 0 : saved?.text.start === start ? saved.part.startMs : parseMusicSkipTime(start);
    const endMs = !end ? MUSIC_SKIP_TO_END_MS : saved?.text.end === end ? saved.part.endMs : parseMusicSkipTime(end);
    if (startMs === null || endMs === null) return { kind: "invalid", issue: "time", index };
    if (endMs <= startMs) return { kind: "invalid", issue: "order", index };
    if (durationMs !== null && durationMs > 0 && startMs >= durationMs) return { kind: "invalid", issue: "outside", index };
    parts.push({ startMs, endMs });
  }
  parts.sort((left, right) => left.startMs - right.startMs);
  const joined: MusicSkipPart[] = [];
  for (const part of parts) {
    const last = joined.at(-1);
    if (last && part.startMs <= last.endMs) last.endMs = Math.max(last.endMs, part.endMs);
    else joined.push({ ...part });
  }
  const trackEndMs = durationMs !== null && durationMs > 0 ? durationMs : MUSIC_SKIP_TO_END_MS;
  if (joined[0]?.startMs === 0 && joined[0].endMs >= trackEndMs) return { kind: "invalid", issue: "whole-track", index: null };
  return { kind: "valid", parts: joined };
}

function savedParts(detail: MusicInspectorDetail, membershipId: string): MusicSkipPart[] {
  return detail.membershipSkipRanges
    .filter((range) => range.membershipId === membershipId)
    .sort((left, right) => left.ordinal - right.ordinal)
    .map(({ startMs, endMs }) => ({ startMs, endMs }));
}

/** What the editor of one playlist shows for a track. */
export interface MusicSkipPartsSelection {
  parts: MusicSkipPart[];
  /** Whether other playlists hold the track too. */
  shared: boolean;
  /** Whether every playlist with the track skips the same parts. */
  uniform: boolean;
}

/** @returns The saved parts of the track in the playlist, or null when the playlist does not hold the track. */
export function selectMusicSkipParts(detail: MusicInspectorDetail, playlistId: string): MusicSkipPartsSelection | null {
  const membership = detail.memberships.find((entry) => entry.playlistId === playlistId);
  if (!membership) return null;
  const parts = savedParts(detail, membership.id);
  const key = JSON.stringify(parts);
  return {
    parts,
    shared: detail.memberships.length > 1,
    uniform: detail.memberships.every((entry) => JSON.stringify(savedParts(detail, entry.id)) === key),
  };
}

/** Builds the writes that set `parts` in one playlist or in all of them, keeping every other setting of the track. */
export function musicSkipPartsWrites(
  detail: MusicInspectorDetail,
  playlistId: string,
  parts: readonly MusicSkipPart[],
  everyPlaylist: boolean,
  updatedAtMs: number,
): MusicAdvancedMembershipWrite[] {
  return detail.memberships
    .filter((entry) => everyPlaylist || entry.playlistId === playlistId)
    .map((entry) => ({
      membership: {
        playlistId: entry.playlistId,
        itemId: entry.itemId,
        weight: entry.weight,
        enabled: entry.enabled,
        startMs: entry.startMs,
        endMs: entry.endMs,
        volumeMilli: entry.volumeMilli,
        rateMilli: entry.rateMilli,
        expectedVersion: entry.version,
        updatedAtMs,
      },
      skipRanges: parts.map((part) => ({ ...part })),
    }));
}
