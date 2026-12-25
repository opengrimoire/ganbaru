import { describe, expect, it } from "vitest";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import {
  localMediaErrorCode,
  MUSIC_PLAYBACK_ERROR_CODES,
  MUSIC_PLAYBACK_ERROR_MESSAGE_KEYS,
  musicPlaybackErrorMessage,
  nativeMusicIssueAction,
  nativeMusicIssueMessage,
  nativeMusicSnapshotMessage,
} from "./playback-errors";

function catalogText(catalog: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    catalog,
  );
}

describe("music playback error messages", () => {
  it("has English and Spanish text for every playback error code", () => {
    for (const code of MUSIC_PLAYBACK_ERROR_CODES) {
      const key = MUSIC_PLAYBACK_ERROR_MESSAGE_KEYS[code];
      expect(typeof catalogText(en, key), `en ${code}`).toBe("string");
      expect(typeof catalogText(es, key), `es ${code}`).toBe("string");
    }
  });


  it("maps media element error codes to stable codes", () => {
    expect(localMediaErrorCode(1)).toBe("local-aborted");
    expect(localMediaErrorCode(2)).toBe("local-network");
    expect(localMediaErrorCode(3)).toBe("local-decode");
    expect(localMediaErrorCode(4)).toBe("local-unsupported");
    expect(localMediaErrorCode(undefined)).toBe("local-failed");
  });

  it("shows the specific message for a known code", () => {
    expect(musicPlaybackErrorMessage("youtube-unavailable")).toBe(en.music.errors.youtubeUnavailable);
  });

  it("shows the generic playback message for native English text or unknown codes", () => {
    expect(musicPlaybackErrorMessage("The decoder stopped unexpectedly.")).toBe(en.music.errors.playbackFailed);
    expect(musicPlaybackErrorMessage("toString")).toBe(en.music.errors.playbackFailed);
  });
});

describe("native music snapshot messages", () => {
  const mainWindow = { decodesBrowserMedia: true, tabPlayer: "waiting" } as const;

  it("explains issues a person can act on and stays quiet for the rest", () => {
    expect(nativeMusicIssueMessage("browser-host-unavailable", mainWindow)).toBe(en.music.nativeSession.browserUnavailable);
    expect(nativeMusicIssueMessage("browser-host-unavailable", { ...mainWindow, decodesBrowserMedia: false })).toBe(en.music.nativeSession.browserUnavailableOtherWindow);
    expect(nativeMusicIssueMessage("interrupted", mainWindow)).toBe(en.music.nativeSession.interrupted);
    expect(nativeMusicIssueMessage("restored", mainWindow)).toBeNull();
    expect(nativeMusicIssueMessage(null, mainWindow)).toBeNull();
  });

  it("prefers the playback error over the issue", () => {
    expect(nativeMusicSnapshotMessage("local-decode", "interrupted", mainWindow)).toBe(en.music.errors.localDecode);
    expect(nativeMusicSnapshotMessage(null, "interrupted", mainWindow)).toBe(en.music.nativeSession.interrupted);
  });

  it("says how to get YouTube playing in the browser", () => {
    const session = en.music.nativeSession;
    expect(nativeMusicIssueMessage("youtube-player-unavailable", mainWindow)).toBe(session.youtubePlayerUnavailable);
    expect(nativeMusicIssueMessage("youtube-extension-outdated", mainWindow)).toBe(session.youtubeExtensionOutdated);
    expect(nativeMusicIssueMessage("youtube-access-needed", mainWindow)).toBe(session.youtubeAccessNeeded);
    expect(nativeMusicIssueMessage("youtube-attention", mainWindow)).toBe(session.youtubeAttention);
    expect(nativeMusicIssueMessage("youtube-player-unresponsive", mainWindow)).toBe(session.youtubePlayerUnresponsive);
  });

  it("offers a step only where one solves the issue", () => {
    expect(nativeMusicIssueAction("youtube-player-unavailable", "waiting")).toBe("open-extension-settings");
    expect(nativeMusicIssueAction("youtube-extension-outdated", "outdated")).toBe("open-extension-settings");
    expect(nativeMusicIssueAction("youtube-access-needed", "access-needed")).toBe("turn-on-youtube");
    expect(nativeMusicIssueAction("youtube-attention", "attention")).toBe("show-youtube-tab");
    expect(nativeMusicIssueAction("youtube-player-unresponsive", "cooldown")).toBeNull();
    expect(nativeMusicIssueAction("interrupted", "connected")).toBeNull();
    expect(nativeMusicIssueAction(null, "connected")).toBeNull();
  });

  it("points a platform without a YouTube tab to the computer and offers no browser step", () => {
    const phone = { decodesBrowserMedia: true, tabPlayer: "unsupported" } as const;
    expect(nativeMusicIssueMessage("youtube-player-unavailable", phone)).toBe(en.music.nativeSession.youtubeUnsupported);
    expect(nativeMusicIssueAction("youtube-player-unavailable", "unsupported")).toBeNull();
  });
});
