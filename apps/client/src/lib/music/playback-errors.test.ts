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
  const mainWindow = { decodesBrowserMedia: true, tabPlayers: { youtube: "waiting", spotify: "waiting" } } as const;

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

  it("says how to get Spotify playing in the browser", () => {
    const session = en.music.nativeSession;
    expect(nativeMusicIssueMessage("spotify-player-unavailable", mainWindow)).toBe(session.spotifyPlayerUnavailable);
    expect(nativeMusicIssueMessage("spotify-extension-outdated", mainWindow)).toBe(session.spotifyExtensionOutdated);
    expect(nativeMusicIssueMessage("spotify-access-needed", mainWindow)).toBe(session.spotifyAccessNeeded);
    expect(nativeMusicIssueMessage("spotify-attention", mainWindow)).toBe(session.spotifyAttention);
    expect(nativeMusicIssueMessage("spotify-player-unresponsive", mainWindow)).toBe(session.spotifyPlayerUnresponsive);
    expect(musicPlaybackErrorMessage("spotify-unavailable")).toBe(en.music.errors.spotifyUnavailable);
  });

  it.each(["youtube", "spotify"] as const)("offers a step only where one solves an issue with %s", (service) => {
    const { tabPlayers } = mainWindow;
    expect(nativeMusicIssueAction(`${service}-player-unavailable`, tabPlayers)).toEqual({ kind: "open-extension-settings", service });
    expect(nativeMusicIssueAction(`${service}-extension-outdated`, tabPlayers)).toEqual({ kind: "open-extension-settings", service });
    expect(nativeMusicIssueAction(`${service}-access-needed`, tabPlayers)).toEqual({ kind: "turn-on", service });
    expect(nativeMusicIssueAction(`${service}-attention`, tabPlayers)).toEqual({ kind: "show-tab", service });
    expect(nativeMusicIssueAction(`${service}-player-unresponsive`, tabPlayers)).toBeNull();
    expect(nativeMusicIssueAction("interrupted", tabPlayers)).toBeNull();
    expect(nativeMusicIssueAction(null, tabPlayers)).toBeNull();
  });

  it("points a platform without browser tabs to the computer and offers no browser step", () => {
    const phone = { decodesBrowserMedia: true, tabPlayers: { youtube: "unsupported", spotify: "unsupported" } } as const;
    expect(nativeMusicIssueMessage("youtube-player-unavailable", phone)).toBe(en.music.nativeSession.youtubeUnsupported);
    expect(nativeMusicIssueAction("youtube-player-unavailable", phone.tabPlayers)).toBeNull();
    expect(nativeMusicIssueMessage("spotify-player-unavailable", phone)).toBe(en.music.nativeSession.spotifyUnsupported);
    expect(nativeMusicIssueAction("spotify-player-unavailable", phone.tabPlayers)).toBeNull();
  });
});
