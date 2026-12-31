import { describe, expect, it } from "vitest";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import { MUSIC_ISSUE_MESSAGE_KEYS, musicAttentionCount, musicIssueMessageKey, musicSourceNotices } from "./issue-presentation";
import type { MusicIssue } from "./contracts";

function issue(id: string, overrides: Partial<MusicIssue> = {}): MusicIssue {
  return { id, issueKind: "media-inspection-failed", itemId: null, playlistId: null, collectionId: "folder", rootId: "root", relativePath: null, actionRequired: true, message: id, createdAtMs: 1, ...overrides };
}

describe("music source notices", () => {
  it("merges the same problem of one source and lists its files", () => {
    const notices = musicSourceNotices([
      issue("1", { relativePath: "a.mp3" }),
      issue("2", { relativePath: "b.mp3" }),
      issue("3", { collectionId: "other", relativePath: "c.mp3" }),
      issue("4", { issueKind: "refresh-incomplete" }),
    ]);
    expect(notices.map((notice) => [notice.issueKind, notice.collectionId, notice.paths])).toEqual([
      ["media-inspection-failed", "folder", ["a.mp3", "b.mp3"]],
      ["media-inspection-failed", "other", ["c.mp3"]],
      ["refresh-incomplete", "folder", []],
    ]);
  });

  it("leaves out issues that ask for nothing", () => {
    expect(musicSourceNotices([issue("1", { issueKind: "metadata-fallback", actionRequired: false })])).toEqual([]);
  });

  it("leaves out a track that a relink missed when it is listed as a track", () => {
    const issues = [
      issue("availability:a", { issueKind: "item-missing", itemId: "a" }),
      issue("1", { issueKind: "relink-missing", itemId: "a" }),
      issue("2", { issueKind: "relink-missing", itemId: "b", relativePath: "b.mp3" }),
    ];
    expect(musicSourceNotices(issues).map((notice) => notice.paths)).toEqual([["b.mp3"]]);
    expect(musicAttentionCount(issues)).toBe(2);
  });
});

function catalogText(catalog: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    catalog,
  );
}

describe("music issue messages", () => {
  it("has English and Spanish text for every known issue kind and the generic message", () => {
    for (const key of [...Object.values(MUSIC_ISSUE_MESSAGE_KEYS), "music.issueMessages.unknown"]) {
      expect(typeof catalogText(en, key), `en ${key}`).toBe("string");
      expect(typeof catalogText(es, key), `es ${key}`).toBe("string");
    }
  });

  it("explains each native issue kind with its own message", () => {
    expect(musicIssueMessageKey("item-missing")).toBe("music.issueMessages.itemMissing");
    expect(musicIssueMessageKey("relink-ambiguous")).toBe("music.issueMessages.relinkAmbiguous");
  });

  it("uses the generic message for kinds this client does not know", () => {
    expect(musicIssueMessageKey("item-unknown")).toBe("music.issueMessages.unknown");
    expect(musicIssueMessageKey("toString")).toBe("music.issueMessages.unknown");
  });
});
