import { describe, expect, it } from "vitest";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import { DEFAULT_MUSIC_PLAYLISTS } from "$lib/music/playlists/default-playlists";
import { reviewTreeOf } from "$lib/music/review/tree.fixtures";
import { expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";
import {
  MUSIC_ADD_TARGET,
  MUSIC_BACK_TARGET,
  MUSIC_BEATS,
  MUSIC_CREATE_PRESS_MS,
  MUSIC_CURSOR_SCRIPT,
  MUSIC_MOBILE_BEATS,
  MUSIC_PHONE_CALENDAR_TARGET,
  MUSIC_SAVE_TARGET,
  MUSIC_SHEET_CLOSE_TARGET,
  MUSIC_SHEET_RISE_MS,
  MUSIC_TOUCH_SCRIPT,
  MUSIC_DEFAULT_RAIL,
  MUSIC_EVENT,
  MUSIC_PLAYLISTS,
  MUSIC_EVENT_PLAYLISTS,
  MUSIC_PROJECT_PRESET,
  MUSIC_RAIL,
  musicSceneBeats,
  musicSceneStill,
  MUSIC_BACKDROP_TARGET,
  musicBuilderTouches,
  musicPlayerPanelPage,
  musicClock,
  musicCursorCard,
  musicEventCreating,
  musicEventDrawn,
  musicEventDrawnIn,
  musicEventPanelFrame,
  musicEventRail,
  musicItemReviewed,
  musicNowPlaying,
  musicPanelOpen,
  musicPhase,
  musicPhaseSeconds,
  musicPickerPhase,
  musicCheckedPlaylist,
  musicPlaylistCount,
  musicPlaylistSheet,
  musicRailRecorded,
  musicSectionOpen,
  musicFolderTracks,
  musicReviewGroups,
  musicReviewItem,
  musicReviewOpenHeading,
  musicReviewProgress,
  musicReviewProgressOfTrack,
  musicReviewTreeScroll,
  musicNotification,
  musicSceneSources,
  musicTracks,
  musicTypedTitle,
  type MusicReviewFolder,
  type MusicSceneItem,
  type MusicScenePlaylist,
  type MusicSceneSource,
} from "./welcome-music-scene";
import { FILM_SHEET_RISE_MS, FILM_TAP_MS } from "./welcome-film";
import {
  WELCOME_CURSOR_FADE_MS,
  WELCOME_CURSOR_IDLE_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorScriptOrdered,
} from "./welcome-cursor";

/** Every step of a scene that lasts until `end`, for properties that must hold throughout. */
function momentsUntil(end: number, step = 10): number[] {
  return Array.from({ length: Math.floor(end / step) + 1 }, (_, index) => index * step);
}

/** One of the scene's tracks as the music library lists it. */
function libraryItem(title: string, source: MusicSceneSource): MusicItemListEntry {
  const local = source === "local";
  return {
    id: title, identityKey: title, sourceKind: local ? "local-file" : "youtube-video", mediaKind: local ? "audio" : "video", title,
    artist: "", album: "", localRootId: local ? "root-1" : null, relativePath: local ? `${title}.flac` : null,
    sourceCollectionIds: [], originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null,
    spotifyImageId: null, durationMs: null, availability: "available", reviewState: "unreviewed", discoveredAtMs: 1,
    updatedAtMs: 1, version: 1, playlistCount: 0, activeSnoozeCount: 0, lastPlayedAtMs: null, playCount: 0,
    membershipId: null, membershipOrderKey: null, membershipWeight: null, membershipEnabled: null, membershipVersion: null,
    fileReceived: false, skipRangeCount: 0,
  };
}

function lookup(key: MusicScenePlaylist): { icon: string; name: string } {
  return { icon: `icon:${key}`, name: `name:${key}` };
}

describe.each([
  ["desktop", false],
  ["phone", true],
])("welcome music scene on a %s", (_shell, mobile) => {
  const B = musicSceneBeats(mobile);
  const moments = (step?: number) => momentsUntil(B.end, step);
  /** The break track and the track the review ends on: videos on a desktop, and local tracks on a phone. */
  const calmItem: MusicSceneItem = mobile ? { source: "local", row: 3 } : { source: "youtube", row: 1 };
  const lastItem: MusicSceneItem = { source: calmItem.source, row: calmItem.row + 1 };

  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const elapsed of moments()) {
      const touches = musicBuilderTouches(elapsed, mobile);
      const values = [
        musicReviewProgressOfTrack(elapsed, mobile),
        ...Object.values(touches),
        musicNowPlaying(elapsed, mobile)?.progress ?? 0,
      ];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("leaves the builder for the empty player, then closes the Music panel before the event is drawn", () => {
    expect(musicPlayerPanelPage(0, mobile)).toBe("builder");
    expect(musicPlayerPanelPage(B.calmSaveTap, mobile)).toBe("builder");
    expect(musicPlayerPanelPage(B.backTap - 1, mobile)).toBe("builder");
    expect(musicPlayerPanelPage(B.backTap, mobile)).toBe("player");
    expect(musicPlayerPanelPage(B.closeTap - 1, mobile)).toBe("player");
    expect(musicPlayerPanelPage(B.closeTap, mobile)).toBeNull();
    expect(musicPlayerPanelPage(B.end, mobile)).toBeNull();
    expect(B.closeTap).toBeLessThan(B.createStart - MUSIC_CREATE_PRESS_MS);
  });

  it("taps the way back and the bar's Music button on their beats", () => {
    expect(musicBuilderTouches(B.backTap - FILM_TAP_MS / 2, mobile).back).toBeGreaterThan(0);
    expect(musicBuilderTouches(B.backTap - FILM_TAP_MS / 2, mobile).close).toBe(0);
    expect(musicBuilderTouches(B.closeTap - FILM_TAP_MS / 2, mobile).close).toBeGreaterThan(0);
    expect(musicBuilderTouches(B.closeTap - FILM_TAP_MS / 2, mobile).back).toBe(0);
  });

  it("reviews a work track, then a break track, then opens the next one", () => {
    expect(musicReviewItem(0, mobile)).toEqual({ source: "local", row: 2 });
    expect(musicReviewItem(B.workSaveTap, mobile)).toEqual(calmItem);
    expect(musicReviewItem(B.calmSaveTap, mobile)).toEqual(lastItem);
    expect(musicItemReviewed(B.workSaveTap - 1, "local", 2, mobile)).toBe(false);
    expect(musicItemReviewed(B.workSaveTap, "local", 2, mobile)).toBe(true);
    expect(musicItemReviewed(B.end, lastItem.source, lastItem.row, mobile)).toBe(false);
  });

  it("counts review progress up by one at each save", () => {
    const total = musicSceneSources(mobile).reduce((sum, source) => sum + musicTracks(source, mobile).length, 0);
    const reviewed = mobile ? 2 : 3;
    expect(musicReviewProgress(0, mobile)).toEqual({ reviewed, total });
    expect(musicReviewProgress(B.workSaveTap, mobile)).toEqual({ reviewed: reviewed + 1, total });
    expect(musicReviewProgress(B.calmSaveTap, mobile)).toEqual({ reviewed: reviewed + 2, total });
  });

  it("checks a playlist at the pick tap and adds the track to it only at the save", () => {
    expect(musicCheckedPlaylist(B.workPickTap - 1, mobile)).toBeNull();
    expect(musicCheckedPlaylist(B.workPickTap, mobile)).toBe("workFocus");
    expect(musicPlaylistCount(B.workPickTap, "workFocus", mobile)).toBe(12);
    expect(musicCheckedPlaylist(B.workSaveTap, mobile)).toBeNull();
    expect(musicPlaylistCount(B.workSaveTap, "workFocus", mobile)).toBe(13);
    expect(musicCheckedPlaylist(B.calmPickTap, mobile)).toBe("breakCalm");
    expect(musicPlaylistCount(B.calmSaveTap, "breakCalm", mobile)).toBe(8);
    expect(musicPlaylistCount(B.end, "workGanbare", mobile)).toBe(8);
  });

  it("restarts the review's progress on each track it opens", () => {
    expect(musicReviewProgressOfTrack(B.workSaveTap, mobile)).toBe(0);
    expect(musicReviewProgressOfTrack(B.workSaveTap - 1, mobile)).toBeGreaterThan(0);
  });

  it("gives the event the project's Focus rhythm but no music once the project is picked", () => {
    const before = musicEventPanelFrame(B.projectPick - 1, "Title", lookup, mobile);
    const after = musicEventPanelFrame(B.projectPick, "Title", lookup, mobile);
    expect(before.picked).toBe(false);
    expect(after.picked).toBe(true);
    expect(after.preset).toBe(MUSIC_PROJECT_PRESET);
    for (const frame of [before, after, musicEventPanelFrame(B.focusOptionTap - 1, "Title", lookup, mobile)]) {
      expect(frame.music?.enabled).toBe(false);
      expect(frame.music?.rows.map((row) => [row.phase, row.chosen])).toEqual([["focus", false], ["short-break", false], ["long-break", false]]);
    }
    expect(musicEventRail(B.projectPick - 1, mobile)).toBe(MUSIC_DEFAULT_RAIL);
    expect(musicEventRail(B.projectPick, mobile)).toBe(MUSIC_RAIL);
  });

  it("sets each row to the playlist its picker sets at once, and leaves the long break on none", () => {
    const chosen = (elapsed: number) => musicEventPanelFrame(elapsed, "Title", lookup, mobile).music?.rows.map((row) => row.chosen);
    const focusSet = musicEventPanelFrame(B.focusOptionTap, "Title", lookup, mobile);
    expect(focusSet.music?.enabled).toBe(true);
    expect(chosen(B.breakPickerTap)).toEqual([true, false, false]);
    expect(chosen(B.saveTap - 1)).toEqual([true, true, false]);
    const rows = musicEventPanelFrame(B.saveTap - 1, "Title", lookup, mobile).music?.rows ?? [];
    expect(rows.filter((row) => row.chosen).map((row) => [row.phase, row.playlistName])).toEqual(
      MUSIC_EVENT_PLAYLISTS.map(({ phase, playlist }) => [phase, `name:${playlist}`]),
    );
    let previous = [false, false, false];
    for (const elapsed of moments()) {
      const current = chosen(elapsed) ?? [];
      current.forEach((set, index) => expect(set || !previous[index]).toBe(true));
      previous = current;
    }
  });

  it("drags the phone sheet to its full height with every section closed before Music is tapped", () => {
    const peek = musicEventPanelFrame(B.sheetDragStart - 200, "Title", lookup, mobile);
    const dragging = musicEventPanelFrame((B.sheetDragStart + B.sheetDragEnd) / 2, "Title", lookup, mobile);
    const full = musicEventPanelFrame(B.sheetDragEnd, "Title", lookup, mobile);
    const beforeTap = musicEventPanelFrame(B.musicTap - FILM_TAP_MS - 1, "Title", lookup, mobile);
    expect(peek.sheetExpand).toBe(0);
    expect(dragging.touches.sheetDrag).toBe(1);
    expect(dragging.sheetExpand).toBeGreaterThan(0);
    expect(full.sheetExpand).toBe(1);
    expect(full.touches.sheetDrag).toBe(0);
    expect(beforeTap.sheetExpand).toBe(1);
    expect(beforeTap.music?.expanded).toBe(0);
    expect(beforeTap.touches.music).toBe(0);
  });

  it("opens the Music section once its header is tapped, scrolling it into view as it opens", () => {
    const closed = musicEventPanelFrame(B.musicTap - 1, "Title", lookup, mobile);
    const open = musicEventPanelFrame(B.saveTap - 1, "Title", lookup, mobile);
    expect(closed.music?.expanded).toBe(0);
    expect(closed.scroll).toBe(0);
    expect(open.music?.expanded).toBe(1);
    expect(open.scroll).toBe(1);
    for (const elapsed of moments()) {
      const frame = musicEventPanelFrame(elapsed, "Title", lookup, mobile);
      expect(frame.scroll).toBe(frame.music?.expanded);
    }
    expect(musicPanelOpen(B.panelOpen - 1, mobile)).toBe(false);
    expect(musicPanelOpen(B.panelOpen, mobile)).toBe(true);
    expect(musicPanelOpen(B.saveTap, mobile)).toBe(false);
  });

  it("draws the event out on the empty day before its panel opens on it", () => {
    expect(musicEventDrawnIn(B.createStart - 1, mobile)).toBe(false);
    expect(musicEventDrawn(B.createStart, mobile)).toBe(0);
    expect(musicEventDrawn(B.createEnd, mobile)).toBe(1);
    expect(musicEventRail(B.panelOpen - 1, mobile)).toBeNull();
    expect(musicEventCreating(B.createStart, mobile)).toBe(true);
    expect(musicEventCreating(B.saveTap, mobile)).toBe(false);
    let previous = 0;
    for (const elapsed of moments()) {
      const drawn = musicEventDrawn(elapsed, mobile);
      expect(drawn).toBeGreaterThanOrEqual(previous);
      previous = drawn;
      if (musicPanelOpen(elapsed, mobile)) expect(drawn).toBe(1);
    }
  });

  it("types the title into the panel after the project is picked, a character at a time", () => {
    expect(musicEventPanelFrame(B.typeStart - 1, "Title", lookup, mobile).typed).toBe("");
    expect(musicEventPanelFrame(B.typeStart - 1, "Title", lookup, mobile).picked).toBe(true);
    expect(musicTypedTitle((B.typeStart + B.typeEnd) / 2, "Title", mobile).length).toBeGreaterThan(0);
    expect(musicTypedTitle((B.typeStart + B.typeEnd) / 2, "Title", mobile).length).toBeLessThan(5);
    expect(musicEventPanelFrame(B.typeEnd, "Title", lookup, mobile).typed).toBe("Title");
    expect(musicEventPanelFrame(B.musicTap, "Title", lookup, mobile).typing).toBe(false);
  });

  it("opens the Focus, then the short break picker, each on none and closed by the tap on the playlist it sets", () => {
    expect(musicEventPanelFrame(B.focusPickerTap - 1, "Title", lookup, mobile).music?.picker).toBeNull();
    const focus = musicEventPanelFrame(B.focusPickerTap, "Title", lookup, mobile).music?.picker;
    expect(focus?.phase).toBe("focus");
    expect(focus?.selected).toBeNull();
    expect(focus?.target).toBe("workFocus");
    expect(focus?.options.map((option) => [option.key, option.count])).toEqual(
      MUSIC_PLAYLISTS.map((entry) => [entry.key, entry.tracks + (entry.key === "workFocus" || entry.key === "breakCalm" ? 1 : 0)]),
    );
    expect(musicPickerPhase(B.focusOptionTap - 1, mobile)).toBe("focus");
    expect(musicPickerPhase(B.focusOptionTap, mobile)).toBeNull();
    expect(musicPickerPhase(B.breakPickerTap, mobile)).toBe("short-break");
    expect(musicEventPanelFrame(B.breakPickerTap, "Title", lookup, mobile).music?.picker?.target).toBe("breakCalm");
    expect(musicPickerPhase(B.breakOptionTap, mobile)).toBeNull();
    for (const elapsed of moments()) {
      const phase = musicPickerPhase(elapsed, mobile);
      if (phase) expect(musicSectionOpen(elapsed, mobile)).toBe(1);
      if (phase) expect(musicPanelOpen(elapsed, mobile)).toBe(true);
    }
  });

  it("moves the current time forward only", () => {
    let previous = musicClock(0, mobile);
    for (const elapsed of moments()) {
      const now = musicClock(elapsed, mobile);
      expect(now).toBeGreaterThanOrEqual(previous);
      previous = now;
    }
    expect(musicClock(B.focusStart, mobile)).toBe(MUSIC_EVENT.start);
  });

  it("runs focus, then the first break, and ends as the break runs out", () => {
    expect(musicPhase(B.focusStart - 1, mobile)).toBeNull();
    expect(musicPhase(B.focusStart, mobile)).toBe("focus");
    expect(musicPhase(B.breakStart, mobile)).toBe("short-break");
    expect(musicPhase(B.end, mobile)).toBe("short-break");
    const seconds = musicPhaseSeconds(B.breakStart, mobile);
    expect(seconds.total).toBe(Math.round((MUSIC_RAIL.breaks[0].end - MUSIC_RAIL.breaks[0].start) * 60));
    expect(seconds.remaining).toBe(seconds.total);
    expect(musicPhaseSeconds(B.end, mobile).remaining).toBe(0);
    expect(musicClock(B.end, mobile)).toBe(MUSIC_RAIL.breaks[0].end);
  });

  it("plays the playlist the event set for each phase", () => {
    expect(musicNowPlaying(B.focusStart - 1, mobile)).toBeNull();
    for (const elapsed of moments(100).filter((value) => value >= B.focusStart)) {
      const phase = musicPhase(elapsed, mobile);
      const playing = musicNowPlaying(elapsed, mobile);
      const expected = MUSIC_EVENT_PLAYLISTS.find((entry) => entry.phase === phase)?.playlist;
      expect(playing?.playlist).toBe(expected);
      expect(playing && musicTracks(playing.source, mobile)[playing.row]).toBeDefined();
    }
  });

  it("never records focus over a break", () => {
    for (const elapsed of moments()) {
      for (const span of musicRailRecorded(elapsed, mobile)) {
        expect(span.end).toBeGreaterThan(span.start);
        for (const pause of MUSIC_RAIL.breaks) {
          expect(span.end <= pause.start || span.start >= pause.end).toBe(true);
        }
      }
    }
  });

  it("shows the autoplay notification once per phase, gone before the break and kept until the scene ends", () => {
    expect(musicNotification(B.focusStart, mobile)).toBe(0);
    expect(musicNotification(B.focusNoticeIn + 400, mobile)).toBe(1);
    expect(musicNotification(B.breakStart, mobile)).toBe(0);
    expect(musicNotification(B.breakNoticeIn + 400, mobile)).toBe(1);
    expect(musicNotification(B.end, mobile)).toBe(1);
    for (const elapsed of moments()) {
      const shown = musicNotification(elapsed, mobile);
      expect(shown).toBeGreaterThanOrEqual(0);
      expect(shown).toBeLessThanOrEqual(1);
      if (shown > 0) expect(musicNowPlaying(elapsed, mobile)?.playlist).toBe(elapsed < B.breakStart ? "workFocus" : "breakCalm");
    }
  });

  it("stills on the notification with the break's track", () => {
    expect(musicNotification(musicSceneStill(mobile), mobile)).toBe(1);
    expect(musicPhase(musicSceneStill(mobile), mobile)).toBe("short-break");
    expect(musicNowPlaying(musicSceneStill(mobile), mobile)).toMatchObject({ ...calmItem, playlist: "breakCalm" });
  });

  it("lists the headings, folders, and tracks that the review tree builds, in its order", () => {
    const tree = reviewTreeOf(
      musicSceneSources(mobile).flatMap((source) =>
        musicTracks(source, mobile).toReversed().map((track) => libraryItem(track.title, source))),
      { emptyServices: !mobile },
    );
    const folderNames: Record<MusicReviewFolder, string> = { local: "Music", youtube: "YouTube", spotify: "Spotify" };
    expect(tree.map((heading) => ({
      heading: heading.name,
      folders: heading.children.map((folder) => ({ name: folder.name, tracks: folder.directItems.map((item) => item.title) })),
    }))).toEqual(musicReviewGroups(mobile).map((group) => ({
      heading: group.heading === "local" ? "Local (this device)" : "Online",
      folders: group.folders.map((folder) => ({
        name: folderNames[folder],
        tracks: musicFolderTracks(folder, mobile).map((track) => track.title),
      })),
    })));
  });

  it("opens the heading that holds the open track", () => {
    expect(musicReviewOpenHeading(0, mobile)).toBe("local");
    expect(musicReviewOpenHeading(B.workSaveTap - 1, mobile)).toBe("local");
    expect(musicReviewOpenHeading(B.workSaveTap, mobile)).toBe(mobile ? "local" : "online");
    expect(musicReviewOpenHeading(B.end, mobile)).toBe(mobile ? "local" : "online");
  });

  it("scrolls each track it opens into the view of the tree, and never past the list", () => {
    const rowHeight = 32;
    for (const viewport of [48, 80, 100, 130, 400]) {
      for (const openedAt of [B.workSaveTap, B.calmSaveTap, B.backTap]) {
        const elapsed = openedAt - 1;
        const { source, row } = musicReviewItem(elapsed, mobile);
        const group = musicReviewGroups(mobile).find((entry) => entry.folders.includes(source));
        const rows = group?.folders.reduce((sum, folder) => sum + 1 + musicFolderTracks(folder, mobile).length, 0) ?? 0;
        const scroll = musicReviewTreeScroll(elapsed, mobile, viewport, rowHeight);
        const top = (1 + row) * rowHeight - scroll;
        expect(top, `viewport ${viewport} at ${elapsed}`).toBeGreaterThanOrEqual(0);
        expect(top + rowHeight, `viewport ${viewport} at ${elapsed}`).toBeLessThanOrEqual(viewport);
        expect(scroll).toBeLessThanOrEqual(Math.max(0, rows * rowHeight - viewport));
      }
    }
    expect(musicReviewTreeScroll(B.backTap, mobile, 0, 0)).toBe(0);
  });
});

describe("welcome music scene playlists", () => {
  it("draws the default playlists with their icons, in the library's order", () => {
    const keys = MUSIC_PLAYLISTS.map(({ key }) => key);
    expect(MUSIC_PLAYLISTS.map(({ key, icon }) => ({ key, icon }))).toEqual(
      DEFAULT_MUSIC_PLAYLISTS.filter(({ key }) => keys.some((entry) => entry === key)).map(({ key, icon }) => ({ key, icon })),
    );
  });
});

describe("welcome music scene on a phone", () => {
  it("lists no online music and never reviews or plays a video", () => {
    expect(musicReviewGroups(true).map(({ heading }) => heading)).toEqual(["local"]);
    for (const elapsed of momentsUntil(MUSIC_MOBILE_BEATS.end, 100)) {
      expect(musicReviewItem(elapsed, true).source).toBe("local");
      expect(musicNowPlaying(elapsed, true)?.source ?? "local").toBe("local");
    }
  });

  it.each(Object.entries({ en, es }))("describes the scene in %s without naming YouTube", (_locale, messages) => {
    expect(messages.vaultSetup.music.phoneSceneDescription).not.toMatch(/youtube/i);
  });
});

describe("welcome music scene scripts", () => {
  describe("desktop pointer", () => {
    const mobile = false;
    const B = MUSIC_BEATS;

    /** Every click the pointer makes, with the beat its touch lands on a phone. */
    const CLICKS: readonly [target: string, tap: number][] = [
      [musicCursorCard("workFocus"), B.workPickTap],
      [MUSIC_SAVE_TARGET, B.workSaveTap],
      [musicCursorCard("breakCalm"), B.calmPickTap],
      [MUSIC_SAVE_TARGET, B.calmSaveTap],
      [MUSIC_BACK_TARGET, B.backTap],
      [MUSIC_BACKDROP_TARGET, B.closeTap],
      ["panel-project", B.projectTap],
      ["panel-project-pick", B.projectPick],
      ["panel-title", B.titleTap],
      ["panel-music", B.musicTap],
      ["panel-playlist-focus", B.focusPickerTap],
      ["panel-playlist-option", B.focusOptionTap],
      ["panel-playlist-short-break", B.breakPickerTap],
      ["panel-playlist-option", B.breakOptionTap],
      ["panel-save", B.saveTap],
    ];

    it("moves from place to place in order", () => {
      expect(welcomeCursorScriptOrdered(MUSIC_CURSOR_SCRIPT)).toBe(true);
    });

    it("lets each click's button up exactly on its tap's beat, after a tap's length held", () => {
      const clicks = MUSIC_CURSOR_SCRIPT.filter((stop) => stop.press && !stop.follow);
      expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual(CLICKS);
      for (const stop of clicks) expect(stop.press?.start).toBe((stop.press?.end ?? 0) - FILM_TAP_MS);
    });

    it("rests on each control for the whole of its click", () => {
      for (const [target, tap] of CLICKS) {
        for (const elapsed of [tap - FILM_TAP_MS, tap - 1, tap]) {
          expect(welcomeCursorHovered(MUSIC_CURSOR_SCRIPT, elapsed), `${target} at ${elapsed}`).toBe(target);
        }
      }
    });

    it("hovers the group to show its projects, as the desktop picker does, without clicking it", () => {
      const group = MUSIC_CURSOR_SCRIPT.find((stop) => stop.target === "panel-group");
      expect(group?.press).toBeUndefined();
      expect(group?.arrive).toBe(B.groupTap);
      expect(group?.depart).toBeGreaterThanOrEqual(B.projectTap);
      expect(welcomeCursorHovered(MUSIC_CURSOR_SCRIPT, B.groupTap)).toBe("panel-group");
    });

    it("hides once the event is saved, while the session plays on without it", () => {
      expect(welcomeCursorFrame(MUSIC_CURSOR_SCRIPT, B.saveTap).shown).toBe(1);
      expect(welcomeCursorFrame(MUSIC_CURSOR_SCRIPT, B.saveTap + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS)).toMatchObject({ shown: 0, away: true });
      expect(welcomeCursorFrame(MUSIC_CURSOR_SCRIPT, B.end)).toMatchObject({ shown: 0, away: true });
    });

    it("never leaves a control while its button is held", () => {
      MUSIC_CURSOR_SCRIPT.forEach((stop, index) => {
        const held = MUSIC_CURSOR_SCRIPT[index - 1]?.press;
        if (held && !stop.follow) expect(stop.depart).toBeGreaterThanOrEqual(held.end);
      });
    });

    it("holds the button on the event's edge from the press that draws it until it is let go", () => {
      const drag = MUSIC_CURSOR_SCRIPT.find((stop) => stop.follow);
      expect(drag?.target).toBe("music-create-edge");
      expect(drag?.press?.end).toBe(B.createEnd);
      for (const elapsed of [B.createStart - 1, (B.createStart + B.createEnd) / 2, B.createEnd - 100]) {
        expect(welcomeCursorHovered(MUSIC_CURSOR_SCRIPT, elapsed)).toBe("music-create-edge");
        expect(welcomeCursorFrame(MUSIC_CURSOR_SCRIPT, elapsed).pressed).toBeGreaterThan(0);
      }
      expect(welcomeCursorFrame(MUSIC_CURSOR_SCRIPT, B.createEnd).pressed).toBe(0);
    });

    it("heads for the Focus picker only once the panel has scrolled the Music section into view", () => {
      const trigger = MUSIC_CURSOR_SCRIPT.find((stop) => stop.target === "panel-playlist-focus");
      expect(trigger).toBeDefined();
      expect(musicEventPanelFrame(trigger?.depart ?? 0, "Title", lookup, mobile).scroll).toBe(1);
    });
  });

  describe("phone touch", () => {
    const mobile = true;
    const B = MUSIC_MOBILE_BEATS;

    /** Every tap the touch makes, with its beat and the beat that draws its control. */
    const TAPS: readonly [target: string, tap: number, shown: number][] = [
      [MUSIC_ADD_TARGET, B.workAddTap, 0],
      [musicCursorCard("workFocus"), B.workPickTap, B.workAddTap + MUSIC_SHEET_RISE_MS],
      [MUSIC_SHEET_CLOSE_TARGET, B.workSheetClose, B.workPickTap],
      [MUSIC_SAVE_TARGET, B.workSaveTap, B.workSheetClose],
      [MUSIC_ADD_TARGET, B.calmAddTap, B.workSaveTap],
      [musicCursorCard("breakCalm"), B.calmPickTap, B.calmAddTap + MUSIC_SHEET_RISE_MS],
      [MUSIC_SHEET_CLOSE_TARGET, B.calmSheetClose, B.calmPickTap],
      [MUSIC_SAVE_TARGET, B.calmSaveTap, B.calmSheetClose],
      [MUSIC_BACK_TARGET, B.backTap, 0],
      [MUSIC_PHONE_CALENDAR_TARGET, B.closeTap, 0],
      ["panel-project", B.projectTap, B.panelOpen + FILM_SHEET_RISE_MS],
      ["panel-project-pick", B.projectPick, B.projectTap],
      ["panel-title", B.titleTap, B.panelOpen + FILM_SHEET_RISE_MS],
      ["panel-music", B.musicTap, B.sheetDragEnd],
      ["panel-playlist-focus", B.focusPickerTap, B.musicTap],
      ["panel-playlist-option", B.focusOptionTap, B.focusPickerTap],
      ["panel-playlist-short-break", B.breakPickerTap, B.focusOptionTap],
      ["panel-playlist-option", B.breakOptionTap, B.breakPickerTap],
      ["panel-save", B.saveTap, B.breakOptionTap],
    ];

    it("moves from place to place in order", () => {
      expect(welcomeCursorScriptOrdered(MUSIC_TOUCH_SCRIPT)).toBe(true);
    });

    it("drops out of view to the keyboard while the title is typed and comes back up for the grabber", () => {
      expectTouchLeavesForTyping(MUSIC_TOUCH_SCRIPT, [{ start: B.typeStart, end: B.typeEnd }]);
    });

    it("lands each tap on its beat, leaving for its control only once the control is drawn", () => {
      const taps = MUSIC_TOUCH_SCRIPT.filter((stop) => stop.press && !stop.follow);
      expect(taps.map((stop) => [stop.target, stop.press?.end])).toEqual(TAPS.map(([target, tap]) => [target, tap]));
      taps.forEach((stop, index) => {
        expect(stop.press?.start).toBe((stop.press?.end ?? 0) - FILM_TAP_MS);
        expect(stop.depart).toBeGreaterThanOrEqual(TAPS[index][2]);
      });
    });

    it("presses exactly as the phone's taps and drags show, outside the drag that draws the event", () => {
      for (const elapsed of momentsUntil(B.end)) {
        if (elapsed >= B.createStart - MUSIC_CREATE_PRESS_MS && elapsed <= B.createEnd) continue;
        const builder = musicBuilderTouches(elapsed, mobile);
        const panel = musicEventPanelFrame(elapsed, "Title", lookup, mobile);
        const expected = Math.max(
          ...Object.values(builder),
          ...Object.values(panel.touches),
          ...(panel.music?.rows.map((row) => row.touch) ?? []),
          panel.music?.picker?.touch ?? 0,
        );
        expect(welcomeCursorFrame(MUSIC_TOUCH_SCRIPT, elapsed).pressed, `at ${elapsed}`).toBeCloseTo(expected);
      }
    });

    it("holds the sheet's grabber and follows it up while it drags the sheet to its full height", () => {
      const drag = MUSIC_TOUCH_SCRIPT.find((stop) => stop.target === "panel-grabber" && stop.follow);
      expect(drag?.press?.end).toBe(B.sheetDragEnd);
      for (const elapsed of [B.sheetDragStart, (B.sheetDragStart + B.sheetDragEnd) / 2]) {
        expect(welcomeCursorFrame(MUSIC_TOUCH_SCRIPT, elapsed)).toMatchObject({ pressed: 1, shown: 1 });
      }
    });

    it("draws the event with the same press and drag as the desktop pointer", () => {
      /** The script's stops on the event's edge, timed from the press that starts drawing it. */
      const drags = (script: typeof MUSIC_TOUCH_SCRIPT, createStart: number) =>
        script
          .filter((stop) => stop.target === "music-create-edge")
          .map((stop) => ({
            ...stop,
            depart: stop.depart - createStart,
            arrive: stop.arrive - createStart,
            press: stop.press && { start: stop.press.start - createStart, end: stop.press.end - createStart },
          }));
      expect(drags(MUSIC_TOUCH_SCRIPT, B.createStart)).toEqual(drags(MUSIC_CURSOR_SCRIPT, MUSIC_BEATS.createStart));
    });

    it("raises the playlist sheet for each pick, and has it gone before the save", () => {
      expect(musicPlaylistSheet(B.workAddTap - 1)).toBeNull();
      for (const tap of [B.workPickTap, B.calmPickTap]) {
        expect(musicPlaylistSheet(tap - FILM_TAP_MS)).toEqual({ rise: 1, backdrop: 1 });
        expect(musicPlaylistSheet(tap)).toEqual({ rise: 1, backdrop: 1 });
      }
      for (const tap of [B.workSaveTap, B.calmSaveTap]) expect(musicPlaylistSheet(tap - FILM_TAP_MS)).toBeNull();
      for (const elapsed of momentsUntil(B.end)) {
        const sheet = musicPlaylistSheet(elapsed);
        for (const value of sheet ? [sheet.rise, sheet.backdrop] : []) {
          expect(value).toBeGreaterThanOrEqual(0);
          expect(value).toBeLessThanOrEqual(1);
        }
        if (sheet) expect(musicPlayerPanelPage(elapsed, mobile)).toBe("builder");
      }
    });

    it("hides once the event is saved, while the session plays on without it", () => {
      expect(welcomeCursorFrame(MUSIC_TOUCH_SCRIPT, B.saveTap + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS)).toMatchObject({ shown: 0, away: true });
    });
  });
});
