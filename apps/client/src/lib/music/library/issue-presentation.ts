import type { TranslationKey } from "$lib/i18n/translator.svelte";
import type { MusicIssue } from "./contracts";

/** Catalog keys under `music.issueMessages`. */
export type MusicIssueMessageKey = Extract<TranslationKey, `music.issueMessages.${string}`>;

/**
 * Message for every issue kind the native library reports. The stored issue text is English
 * diagnostic detail, so the person sees these messages instead.
 */
export const MUSIC_ISSUE_MESSAGE_KEYS = {
  "youtube-unavailable": "music.issueMessages.youtubeUnavailable",
  "spotify-unavailable": "music.issueMessages.spotifyUnavailable",
  "item-missing": "music.issueMessages.itemMissing",
  "item-ambiguous": "music.issueMessages.itemAmbiguous",
  "item-unavailable": "music.issueMessages.itemUnavailable",
  "ambiguous-identity": "music.issueMessages.ambiguousIdentity",
  "metadata-fallback": "music.issueMessages.metadataFallback",
  "media-inspection-failed": "music.issueMessages.mediaInspectionFailed",
  "refresh-incomplete": "music.issueMessages.refreshIncomplete",
  "relink-ambiguous": "music.issueMessages.relinkAmbiguous",
  "relink-missing": "music.issueMessages.relinkMissing",
} as const satisfies Readonly<Record<string, MusicIssueMessageKey>>;

export type KnownMusicIssueKind = keyof typeof MUSIC_ISSUE_MESSAGE_KEYS;

/**
 * The catalog key that explains an issue, with a generic message for kinds this client does not
 * know.
 *
 * @param issueKind The native issue kind.
 */
export function musicIssueMessageKey(issueKind: string): MusicIssueMessageKey {
  return isKnownMusicIssueKind(issueKind) ? MUSIC_ISSUE_MESSAGE_KEYS[issueKind] : "music.issueMessages.unknown";
}

function isKnownMusicIssueKind(issueKind: string): issueKind is KnownMusicIssueKind {
  return Object.hasOwn(MUSIC_ISSUE_MESSAGE_KEYS, issueKind);
}

/** Issues of the same kind in one source, shown as one notice. */
export interface MusicSourceNotice {
  id: string;
  issueKind: string;
  collectionId: string | null;
  rootId: string | null;
  /** Files that the notice covers, empty when it is about the whole source. */
  paths: string[];
}

/** Whether an issue is about a track that cannot play here, which the attention dialog lists as a track. */
export function isMusicTrackIssue(issue: MusicIssue): boolean {
  return issue.id.startsWith("availability:");
}

/**
 * Collects what needs attention in a source besides its unplayable tracks. Issues that ask for
 * nothing are left out, and so are tracks that a relink did not find when they are listed as
 * unplayable already.
 */
export function musicSourceNotices(issues: readonly MusicIssue[]): MusicSourceNotice[] {
  const listedItemIds = new Set(issues.flatMap((issue) => isMusicTrackIssue(issue) && issue.itemId ? [issue.itemId] : []));
  const notices = new Map<string, MusicSourceNotice>();
  for (const issue of issues) {
    if (isMusicTrackIssue(issue) || !issue.actionRequired) continue;
    if (issue.issueKind === "relink-missing" && issue.itemId && listedItemIds.has(issue.itemId)) continue;
    const id = JSON.stringify([issue.issueKind, issue.collectionId]);
    let notice = notices.get(id);
    if (!notice) {
      notice = { id, issueKind: issue.issueKind, collectionId: issue.collectionId, rootId: issue.rootId, paths: [] };
      notices.set(id, notice);
    }
    if (issue.relativePath) notice.paths.push(issue.relativePath);
  }
  return [...notices.values()];
}

/** How many entries the attention dialog shows for these issues. */
export function musicAttentionCount(issues: readonly MusicIssue[]): number {
  return issues.filter(isMusicTrackIssue).length + musicSourceNotices(issues).length;
}
