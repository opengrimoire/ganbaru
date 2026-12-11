import { describe, expect, it } from "vitest";
import { expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";
import {
  MUSIC_BACK_TARGET,
  MUSIC_BEATS,
  MUSIC_CREATE_PRESS_MS,
  MUSIC_CURSOR_SCRIPT,
  MUSIC_PHONE_CALENDAR_TARGET,
  MUSIC_TOUCH_SCRIPT,
  MUSIC_DEFAULT_RAIL,
  MUSIC_EVENT,
  MUSIC_PLAYLISTS,
  MUSIC_EVENT_PLAYLISTS,
  MUSIC_PROJECT_PRESET,
  MUSIC_RAIL,
  MUSIC_STILL,
  MUSIC_TITLE_BUTTON_TARGET,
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
  musicPlaylistChecked,
  musicPlaylistCount,
  musicRailRecorded,
  musicSectionOpen,
  musicReviewItem,
  musicReviewProgress,
  musicReviewProgressOfTrack,
  musicNotification,
  musicTracks,
  musicTypedTitle,
  type MusicScenePlaylist,
} from "./welcome-music-scene";
import { FILM_SHEET_RISE_MS, FILM_TAP_MS } from "./welcome-film";
import {
  WELCOME_CURSOR_FADE_MS,
  WELCOME_CURSOR_IDLE_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorScriptOrdered,
} from "./welcome-cursor";

const B = MUSIC_BEATS;

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

function lookup(key: MusicScenePlaylist): { icon: string; name: string } {
  return { icon: `icon:${key}`, name: `name:${key}` };
}

describe("welcome music scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const elapsed of moments()) {
      const touches = musicBuilderTouches(elapsed);
      const values = [
        musicReviewProgressOfTrack(elapsed),
        touches.localPick,
        touches.localSave,
        touches.youtubePick,
        touches.youtubeSave,
        touches.back,
        touches.close,
        musicNowPlaying(elapsed)?.progress ?? 0,
      ];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("leaves the builder for the empty player, then closes the Music panel before the event is drawn", () => {
    expect(musicPlayerPanelPage(0)).toBe("builder");
    expect(musicPlayerPanelPage(B.youtubeSaveTap)).toBe("builder");
    expect(musicPlayerPanelPage(B.backTap - 1)).toBe("builder");
    expect(musicPlayerPanelPage(B.backTap)).toBe("player");
    expect(musicPlayerPanelPage(B.closeTap - 1)).toBe("player");
    expect(musicPlayerPanelPage(B.closeTap)).toBeNull();
    expect(musicPlayerPanelPage(B.end)).toBeNull();
    expect(B.closeTap).toBeLessThan(B.createStart - MUSIC_CREATE_PRESS_MS);
  });

  it("taps the way back and the bar's Music button on their beats", () => {
    expect(musicBuilderTouches(B.backTap - FILM_TAP_MS / 2).back).toBeGreaterThan(0);
    expect(musicBuilderTouches(B.backTap - FILM_TAP_MS / 2).close).toBe(0);
    expect(musicBuilderTouches(B.closeTap - FILM_TAP_MS / 2).close).toBeGreaterThan(0);
    expect(musicBuilderTouches(B.closeTap - FILM_TAP_MS / 2).back).toBe(0);
  });

  it("reviews the local track, then the YouTube video, then opens the next video", () => {
    expect(musicReviewItem(0)).toEqual({ source: "local", row: 2 });
    expect(musicReviewItem(B.localSaveTap)).toEqual({ source: "youtube", row: 1 });
    expect(musicReviewItem(B.youtubeSaveTap)).toEqual({ source: "youtube", row: 2 });
    expect(musicItemReviewed(B.localSaveTap - 1, "local", 2)).toBe(false);
    expect(musicItemReviewed(B.localSaveTap, "local", 2)).toBe(true);
    expect(musicItemReviewed(B.end, "youtube", 2)).toBe(false);
  });

  it("counts review progress up by one at each save", () => {
    const total = musicTracks("local").length + musicTracks("youtube").length;
    expect(musicReviewProgress(0)).toEqual({ reviewed: 3, total });
    expect(musicReviewProgress(B.localSaveTap)).toEqual({ reviewed: 4, total });
    expect(musicReviewProgress(B.youtubeSaveTap)).toEqual({ reviewed: 5, total });
  });

  it("checks a playlist at the pick tap and adds the track to it only at the save", () => {
    expect(musicPlaylistChecked(B.localPickTap - 1, "workFocus")).toBe(false);
    expect(musicPlaylistChecked(B.localPickTap, "workFocus")).toBe(true);
    expect(musicPlaylistCount(B.localPickTap, "workFocus")).toBe(12);
    expect(musicPlaylistChecked(B.localSaveTap, "workFocus")).toBe(false);
    expect(musicPlaylistCount(B.localSaveTap, "workFocus")).toBe(13);
    expect(musicPlaylistChecked(B.youtubePickTap, "breakCalm")).toBe(true);
    expect(musicPlaylistCount(B.youtubeSaveTap, "breakCalm")).toBe(8);
    expect(musicPlaylistCount(B.end, "workGanbare")).toBe(8);
  });

  it("restarts the review's progress on each track it opens", () => {
    expect(musicReviewProgressOfTrack(B.localSaveTap)).toBe(0);
    expect(musicReviewProgressOfTrack(B.localSaveTap - 1)).toBeGreaterThan(0);
  });

  it("gives the event the project's Focus rhythm but no music once the project is picked", () => {
    const before = musicEventPanelFrame(B.projectPick - 1, "Title", lookup);
    const after = musicEventPanelFrame(B.projectPick, "Title", lookup);
    expect(before.picked).toBe(false);
    expect(after.picked).toBe(true);
    expect(after.preset).toBe(MUSIC_PROJECT_PRESET);
    for (const frame of [before, after, musicEventPanelFrame(B.focusOptionTap - 1, "Title", lookup)]) {
      expect(frame.music?.enabled).toBe(false);
      expect(frame.music?.rows.map((row) => [row.phase, row.chosen])).toEqual([["focus", false], ["short-break", false], ["long-break", false]]);
    }
    expect(musicEventRail(B.projectPick - 1)).toBe(MUSIC_DEFAULT_RAIL);
    expect(musicEventRail(B.projectPick)).toBe(MUSIC_RAIL);
  });

  it("sets each row to the playlist its picker sets at once, and leaves the long break on none", () => {
    const chosen = (elapsed: number) => musicEventPanelFrame(elapsed, "Title", lookup).music?.rows.map((row) => row.chosen);
    const focusSet = musicEventPanelFrame(B.focusOptionTap, "Title", lookup);
    expect(focusSet.music?.enabled).toBe(true);
    expect(chosen(B.breakPickerTap)).toEqual([true, false, false]);
    expect(chosen(B.saveTap - 1)).toEqual([true, true, false]);
    const rows = musicEventPanelFrame(B.saveTap - 1, "Title", lookup).music?.rows ?? [];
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
    const peek = musicEventPanelFrame(B.sheetDragStart - 200, "Title", lookup);
    const dragging = musicEventPanelFrame((B.sheetDragStart + B.sheetDragEnd) / 2, "Title", lookup);
    const full = musicEventPanelFrame(B.sheetDragEnd, "Title", lookup);
    const beforeTap = musicEventPanelFrame(B.musicTap - FILM_TAP_MS - 1, "Title", lookup);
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
    const closed = musicEventPanelFrame(B.musicTap - 1, "Title", lookup);
    const open = musicEventPanelFrame(B.saveTap - 1, "Title", lookup);
    expect(closed.music?.expanded).toBe(0);
    expect(closed.scroll).toBe(0);
    expect(open.music?.expanded).toBe(1);
    expect(open.scroll).toBe(1);
    for (const elapsed of moments()) {
      const frame = musicEventPanelFrame(elapsed, "Title", lookup);
      expect(frame.scroll).toBe(frame.music?.expanded);
    }
    expect(musicPanelOpen(B.panelOpen - 1)).toBe(false);
    expect(musicPanelOpen(B.panelOpen)).toBe(true);
    expect(musicPanelOpen(B.saveTap)).toBe(false);
  });

  it("draws the event out on the empty day before its panel opens on it", () => {
    expect(musicEventDrawnIn(B.createStart - 1)).toBe(false);
    expect(musicEventDrawn(B.createStart)).toBe(0);
    expect(musicEventDrawn(B.createEnd)).toBe(1);
    expect(musicEventRail(B.panelOpen - 1)).toBeNull();
    expect(musicEventCreating(B.createStart)).toBe(true);
    expect(musicEventCreating(B.saveTap)).toBe(false);
    let previous = 0;
    for (const elapsed of moments()) {
      const drawn = musicEventDrawn(elapsed);
      expect(drawn).toBeGreaterThanOrEqual(previous);
      previous = drawn;
      if (musicPanelOpen(elapsed)) expect(drawn).toBe(1);
    }
  });

  it("types the title into the panel after the project is picked, a character at a time", () => {
    expect(musicEventPanelFrame(B.typeStart - 1, "Title", lookup).typed).toBe("");
    expect(musicEventPanelFrame(B.typeStart - 1, "Title", lookup).picked).toBe(true);
    expect(musicTypedTitle((B.typeStart + B.typeEnd) / 2, "Title").length).toBeGreaterThan(0);
    expect(musicTypedTitle((B.typeStart + B.typeEnd) / 2, "Title").length).toBeLessThan(5);
    expect(musicEventPanelFrame(B.typeEnd, "Title", lookup).typed).toBe("Title");
    expect(musicEventPanelFrame(B.musicTap, "Title", lookup).typing).toBe(false);
  });

  it("opens the Focus, then the short break picker, each on none and closed by the tap on the playlist it sets", () => {
    expect(musicEventPanelFrame(B.focusPickerTap - 1, "Title", lookup).music?.picker).toBeNull();
    const focus = musicEventPanelFrame(B.focusPickerTap, "Title", lookup).music?.picker;
    expect(focus?.phase).toBe("focus");
    expect(focus?.selected).toBeNull();
    expect(focus?.target).toBe("workFocus");
    expect(focus?.options.map((option) => [option.key, option.count])).toEqual(
      MUSIC_PLAYLISTS.map((entry) => [entry.key, entry.tracks + (entry.key === "workFocus" || entry.key === "breakCalm" ? 1 : 0)]),
    );
    expect(musicPickerPhase(B.focusOptionTap - 1)).toBe("focus");
    expect(musicPickerPhase(B.focusOptionTap)).toBeNull();
    expect(musicPickerPhase(B.breakPickerTap)).toBe("short-break");
    expect(musicEventPanelFrame(B.breakPickerTap, "Title", lookup).music?.picker?.target).toBe("breakCalm");
    expect(musicPickerPhase(B.breakOptionTap)).toBeNull();
    for (const elapsed of moments()) {
      const phase = musicPickerPhase(elapsed);
      if (phase) expect(musicSectionOpen(elapsed)).toBe(1);
      if (phase) expect(musicPanelOpen(elapsed)).toBe(true);
    }
  });

  it("moves the current time forward only", () => {
    let previous = musicClock(0);
    for (const elapsed of moments()) {
      const now = musicClock(elapsed);
      expect(now).toBeGreaterThanOrEqual(previous);
      previous = now;
    }
    expect(musicClock(B.focusStart)).toBe(MUSIC_EVENT.start);
  });

  it("runs focus, then the first break, and ends as the break runs out", () => {
    expect(musicPhase(B.focusStart - 1)).toBeNull();
    expect(musicPhase(B.focusStart)).toBe("focus");
    expect(musicPhase(B.breakStart)).toBe("short-break");
    expect(musicPhase(B.end)).toBe("short-break");
    const seconds = musicPhaseSeconds(B.breakStart);
    expect(seconds.total).toBe(Math.round((MUSIC_RAIL.breaks[0].end - MUSIC_RAIL.breaks[0].start) * 60));
    expect(seconds.remaining).toBe(seconds.total);
    expect(musicPhaseSeconds(B.end).remaining).toBe(0);
    expect(musicClock(B.end)).toBe(MUSIC_RAIL.breaks[0].end);
  });

  it("plays the playlist the event set for each phase", () => {
    expect(musicNowPlaying(B.focusStart - 1)).toBeNull();
    for (const elapsed of moments(100).filter((value) => value >= B.focusStart)) {
      const phase = musicPhase(elapsed);
      const playing = musicNowPlaying(elapsed);
      const expected = MUSIC_EVENT_PLAYLISTS.find((entry) => entry.phase === phase)?.playlist;
      expect(playing?.playlist).toBe(expected);
      expect(playing && musicTracks(playing.source)[playing.row]).toBeDefined();
    }
  });

  it("never records focus over a break", () => {
    for (const elapsed of moments()) {
      for (const span of musicRailRecorded(elapsed)) {
        expect(span.end).toBeGreaterThan(span.start);
        for (const pause of MUSIC_RAIL.breaks) {
          expect(span.end <= pause.start || span.start >= pause.end).toBe(true);
        }
      }
    }
  });

  it("shows the autoplay notification once per phase, gone before the break and kept until the scene ends", () => {
    expect(musicNotification(B.focusStart)).toBe(0);
    expect(musicNotification(B.focusNoticeIn + 400)).toBe(1);
    expect(musicNotification(B.breakStart)).toBe(0);
    expect(musicNotification(B.breakNoticeIn + 400)).toBe(1);
    expect(musicNotification(B.end)).toBe(1);
    for (const elapsed of moments()) {
      const shown = musicNotification(elapsed);
      expect(shown).toBeGreaterThanOrEqual(0);
      expect(shown).toBeLessThanOrEqual(1);
      if (shown > 0) expect(musicNowPlaying(elapsed)?.playlist).toBe(elapsed < B.breakStart ? "workFocus" : "breakCalm");
    }
  });

  it("stills on the notification with the break's video", () => {
    expect(musicNotification(MUSIC_STILL)).toBe(1);
    expect(musicPhase(MUSIC_STILL)).toBe("short-break");
    expect(musicNowPlaying(MUSIC_STILL)).toMatchObject({ source: "youtube", playlist: "breakCalm" });
  });

  describe("desktop pointer", () => {
    /** Every click the pointer makes, with the beat its touch lands on a phone. */
    const CLICKS: readonly [target: string, tap: number][] = [
      [musicCursorCard("workFocus"), B.localPickTap],
      ["music-save", B.localSaveTap],
      [musicCursorCard("breakCalm"), B.youtubePickTap],
      ["music-save", B.youtubeSaveTap],
      [MUSIC_BACK_TARGET, B.backTap],
      [MUSIC_TITLE_BUTTON_TARGET, B.closeTap],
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
      expect(musicEventPanelFrame(trigger?.depart ?? 0, "Title", lookup).scroll).toBe(1);
    });
  });

  describe("phone touch", () => {
    /** Every tap the touch makes, with its beat and the beat that draws its control. */
    const TAPS: readonly [target: string, tap: number, shown: number][] = [
      [musicCursorCard("workFocus"), B.localPickTap, 0],
      ["music-save", B.localSaveTap, B.localPickTap],
      [musicCursorCard("breakCalm"), B.youtubePickTap, B.localSaveTap],
      ["music-save", B.youtubeSaveTap, B.youtubePickTap],
      [MUSIC_BACK_TARGET, B.backTap, 0],
      [MUSIC_PHONE_CALENDAR_TARGET, B.closeTap, 0],
      ["panel-project", B.projectTap, B.panelOpen + FILM_SHEET_RISE_MS],
      ["panel-group", B.groupTap, B.projectTap],
      ["panel-project-pick", B.projectPick, B.groupTap],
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
      for (const elapsed of moments()) {
        if (elapsed >= B.createStart - MUSIC_CREATE_PRESS_MS && elapsed <= B.createEnd) continue;
        const builder = musicBuilderTouches(elapsed);
        const panel = musicEventPanelFrame(elapsed, "Title", lookup);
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
      const drags = (script: typeof MUSIC_TOUCH_SCRIPT) => script.filter((stop) => stop.target === "music-create-edge");
      expect(drags(MUSIC_TOUCH_SCRIPT)).toEqual(drags(MUSIC_CURSOR_SCRIPT));
    });

    it("hides once the event is saved, while the session plays on without it", () => {
      expect(welcomeCursorFrame(MUSIC_TOUCH_SCRIPT, B.saveTap + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS)).toMatchObject({ shown: 0, away: true });
    });
  });
});
