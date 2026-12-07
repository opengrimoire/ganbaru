import { describe, expect, it } from "vitest";
import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  cursorSwipe,
  cursorSwipes,
  WELCOME_CURSOR_KEYBOARD_TARGET,
  WELCOME_CURSOR_FADE_MS,
  WELCOME_CURSOR_IDLE_MS,
  WELCOME_CURSOR_MIN_REST_MS,
  WELCOME_CURSOR_MIN_TRAVEL_MS,
  WELCOME_CURSOR_REST_MS,
  WELCOME_CURSOR_TRAVEL_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorOffscreen,
  welcomeCursorOn,
  welcomeCursorScriptOrdered,
  WELCOME_TOUCH_KEYBOARD_TRAVEL_MS,
  WELCOME_TOUCH_RISE_MIN_MS,
  WELCOME_TOUCH_TYPED_PAUSE_MS,
  welcomeTouchLook,
  WELCOME_TOUCH_FLICK_RELEASE,
  WELCOME_TOUCH_SWIPE_GRIP_MS,
  welcomeSwipedScroll,
  welcomeSwipeSpans,
  type WelcomeCursorScript,
} from "./welcome-cursor";
import { FILM_TAP_MS } from "./welcome-film";
import { expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";

const SCRIPT: WelcomeCursorScript = [
  cursorRest("start", 0),
  cursorClick("field", 2000, { glyph: "text" }),
  cursorClick("save", 4000),
];

describe("welcome cursor", () => {
  it("times a click so the pointer travels, rests, and holds the button until the tap lands", () => {
    const click = cursorClick("save", 4000);
    expect(click.press).toEqual({ start: 4000 - FILM_TAP_MS, end: 4000 });
    expect(click.arrive).toBe(4000 - FILM_TAP_MS - WELCOME_CURSOR_REST_MS);
    expect(click.depart).toBe(click.arrive - WELCOME_CURSOR_TRAVEL_MS);
  });

  it("waits for `after` before leaving, shortening the rest before the glide when time is short", () => {
    const pressStart = 4000 - FILM_TAP_MS;
    const late = cursorClick("save", 4000, { after: 3200 });
    expect(late.depart).toBe(3200);
    expect(late.arrive).toBe(pressStart - WELCOME_CURSOR_MIN_REST_MS);
    expect(late.arrive - late.depart).toBeGreaterThan(WELCOME_CURSOR_MIN_TRAVEL_MS);
    const roomy = cursorClick("save", 4000, { after: pressStart - WELCOME_CURSOR_TRAVEL_MS - WELCOME_CURSOR_REST_MS / 2 });
    expect(roomy.arrive - roomy.depart).toBe(WELCOME_CURSOR_TRAVEL_MS);
    expect(pressStart - roomy.arrive).toBe(WELCOME_CURSOR_REST_MS / 2);
    const cramped = cursorClick("save", 4000, { after: pressStart - WELCOME_CURSOR_MIN_TRAVEL_MS - 50 });
    expect(cramped.depart).toBe(pressStart - WELCOME_CURSOR_MIN_TRAVEL_MS - 50);
    expect(cramped.arrive - cramped.depart).toBe(WELCOME_CURSOR_MIN_TRAVEL_MS);
    const tooLate = cursorClick("save", 4000, { after: 3900 });
    expect(tooLate.arrive).toBe(4000 - FILM_TAP_MS);
    expect(tooLate.arrive - tooLate.depart).toBe(WELCOME_CURSOR_MIN_TRAVEL_MS);
    const early = cursorClick("save", 4000, { after: 1000 });
    expect(early.depart).toBe(early.arrive - WELCOME_CURSOR_TRAVEL_MS);
  });

  it("rests on the first place until the next one's departure, then travels and arrives", () => {
    expect(welcomeCursorFrame(SCRIPT, 0)).toMatchObject({ from: null, progress: 1 });
    expect(welcomeCursorFrame(SCRIPT, SCRIPT[1].depart - 1).to.target).toBe("start");
    const midway = welcomeCursorFrame(SCRIPT, (SCRIPT[1].depart + SCRIPT[1].arrive) / 2);
    expect(midway.from?.target).toBe("start");
    expect(midway.to.target).toBe("field");
    expect(midway.progress).toBeGreaterThan(0);
    expect(midway.progress).toBeLessThan(1);
    expect(welcomeCursorFrame(SCRIPT, SCRIPT[1].arrive).progress).toBe(1);
  });

  it("takes a place's shape as it reaches it and keeps it until it leaves", () => {
    expect(welcomeCursorFrame(SCRIPT, (SCRIPT[1].depart + SCRIPT[1].arrive) / 2).glyph).toBe("arrow");
    expect(welcomeCursorFrame(SCRIPT, SCRIPT[1].arrive).glyph).toBe("text");
    expect(welcomeCursorFrame(SCRIPT, SCRIPT[2].depart).glyph).toBe("text");
    expect(welcomeCursorFrame(SCRIPT, SCRIPT[2].arrive).glyph).toBe("arrow");
  });

  it("holds the button only through each click", () => {
    expect(welcomeCursorFrame(SCRIPT, 2000 - FILM_TAP_MS - 1).pressed).toBe(0);
    expect(welcomeCursorFrame(SCRIPT, 2000 - FILM_TAP_MS / 2).pressed).toBe(1);
    expect(welcomeCursorFrame(SCRIPT, 2000).pressed).toBe(0);
  });

  it("sees the pointer on a place from its arrival until it leaves", () => {
    expect(welcomeCursorOn(SCRIPT, SCRIPT[1].depart, "field")).toBe(false);
    expect(welcomeCursorOn(SCRIPT, SCRIPT[1].arrive, "field")).toBe(true);
    expect(welcomeCursorOn(SCRIPT, SCRIPT[2].depart, "field")).toBe(true);
    expect(welcomeCursorOn(SCRIPT, SCRIPT[2].arrive, "field")).toBe(false);
  });

  it("checks that places come one after another", () => {
    expect(welcomeCursorScriptOrdered(SCRIPT)).toBe(true);
    expect(welcomeCursorScriptOrdered([cursorRest("a", 0), cursorClick("b", 5000), cursorClick("c", 4000)])).toBe(false);
  });
});

describe("welcome cursor idling", () => {
  /** A pointer that rests from the start and next clicks long after, with nothing else to do in between. */
  const IDLE_SCRIPT: WelcomeCursorScript = [cursorRest("start", 0), cursorClick("save", 6000)];
  const saveDepart = IDLE_SCRIPT[1].depart;

  it("shows from the scene's first frame, so it fades in with the rest of the scene", () => {
    expect(welcomeCursorFrame(SCRIPT, 0)).toMatchObject({ shown: 1, away: false });
  });

  it("stays shown through short waits between its moves and clicks", () => {
    for (let elapsed = 0; elapsed <= 4000 + WELCOME_CURSOR_IDLE_MS; elapsed += 10) {
      expect(welcomeCursorFrame(SCRIPT, elapsed)).toMatchObject({ shown: 1, away: false });
    }
  });

  it("fades out once it has rested idle through a long wait, hovers nothing while hidden, and fades back in place before it moves", () => {
    expect(welcomeCursorFrame(IDLE_SCRIPT, WELCOME_CURSOR_IDLE_MS).shown).toBe(1);
    expect(welcomeCursorFrame(IDLE_SCRIPT, WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS / 2).shown).toBeCloseTo(0.5);
    expect(welcomeCursorFrame(IDLE_SCRIPT, WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS)).toMatchObject({ shown: 0, away: true });
    expect(welcomeCursorHovered(IDLE_SCRIPT, 2000)).toBeNull();
    expect(welcomeCursorFrame(IDLE_SCRIPT, saveDepart - WELCOME_CURSOR_FADE_MS / 2)).toMatchObject({ to: { target: "start" } });
    expect(welcomeCursorFrame(IDLE_SCRIPT, saveDepart - WELCOME_CURSOR_FADE_MS / 2).shown).toBeCloseTo(0.5);
    expect(welcomeCursorFrame(IDLE_SCRIPT, saveDepart)).toMatchObject({ shown: 1, away: false });
  });

  it("stays after its last click, so it fades out with the rest of the scene", () => {
    for (const elapsed of [6000, 6000 + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS, 60_000]) {
      expect(welcomeCursorFrame(IDLE_SCRIPT, elapsed)).toMatchObject({ shown: 1, away: false });
    }
  });

  it("hides for good after its last click when its place says so, as a scene plays on without it", () => {
    const script: WelcomeCursorScript = [cursorRest("start", 0), cursorClick("save", 2000, { hides: true })];
    expect(welcomeCursorFrame(script, 2000 + WELCOME_CURSOR_IDLE_MS).shown).toBe(1);
    expect(welcomeCursorFrame(script, 2000 + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS / 2).shown).toBeCloseTo(0.5);
    for (const elapsed of [2000 + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS, 60_000]) {
      expect(welcomeCursorFrame(script, elapsed)).toMatchObject({ shown: 0, away: true });
    }
  });

  it("stays shown while it is in use where it rests, such as while it scrolls, and idles only around that", () => {
    const busy = { start: 2000, end: 3000 };
    const script: WelcomeCursorScript = [cursorRest("start", 0, { busy: [busy] }), cursorClick("save", 6000)];
    expect(welcomeCursorFrame(script, busy.start - WELCOME_CURSOR_FADE_MS - 10).away).toBe(true);
    for (let elapsed = busy.start; elapsed <= busy.end + WELCOME_CURSOR_IDLE_MS; elapsed += 10) expect(welcomeCursorFrame(script, elapsed).shown).toBe(1);
    expect(welcomeCursorHovered(script, (busy.start + busy.end) / 2)).toBe("start");
    expect(welcomeCursorFrame(script, busy.end + WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS).away).toBe(true);
  });

  it("does not leave a place while its button is still held", () => {
    expect(welcomeCursorScriptOrdered([cursorClick("a", 1000), cursorRest("b", 1000)])).toBe(false);
    expect(welcomeCursorScriptOrdered([cursorClick("a", 1000), cursorRest("b", 1000 + WELCOME_CURSOR_TRAVEL_MS)])).toBe(true);
  });
});

describe("welcome touch keyboard", () => {
  const typed = 4000;
  const keyboard = cursorKeyboard(2000, typed);
  const script: WelcomeCursorScript = [
    cursorRest("start", 0),
    cursorClick("field", 2000),
    keyboard,
    cursorClick("save", 5000, cursorRise(keyboard)),
  ];
  const save = script[3];

  it("leaves for the keyboard as the focusing tap lets go, with its own glide down", () => {
    expect(keyboard).toEqual({
      target: WELCOME_CURSOR_KEYBOARD_TARGET,
      depart: 2000,
      arrive: 2000 + WELCOME_TOUCH_KEYBOARD_TRAVEL_MS,
      below: true,
      rises: typed + WELCOME_TOUCH_TYPED_PAUSE_MS,
    });
    expect(welcomeCursorScriptOrdered(script)).toBe(true);
  });

  it("shortens the glide down when the typing ends soon, but never below the shortest glide, and never rises before it lands", () => {
    const short = cursorKeyboard(2000, 2300);
    expect(short.arrive - short.depart).toBe(300);
    expect(short.rises).toBe(2300 + WELCOME_TOUCH_TYPED_PAUSE_MS);
    const instant = cursorKeyboard(2000, 2000 - WELCOME_TOUCH_TYPED_PAUSE_MS);
    expect(instant.arrive - instant.depart).toBe(WELCOME_CURSOR_MIN_TRAVEL_MS);
    expect(instant.rises).toBe(instant.arrive);
  });

  it("waits below the drawing until the typing has ended and it has paused, then glides up and rests before the press", () => {
    expect(save.depart).toBe(typed + WELCOME_TOUCH_TYPED_PAUSE_MS);
    expect(save.arrive - save.depart).toBeGreaterThanOrEqual(WELCOME_TOUCH_RISE_MIN_MS);
    expect(save.press?.start ?? 0).toBeGreaterThanOrEqual(save.arrive + WELCOME_CURSOR_MIN_REST_MS);
    expectTouchLeavesForTyping(script, [{ start: 2000, end: typed }]);
  });

  it("keeps the rise a glide when the next tap comes soon after the typing, rather than darting up", () => {
    const tight = cursorKeyboard(2000, typed);
    const pressStart = typed + WELCOME_TOUCH_TYPED_PAUSE_MS + WELCOME_TOUCH_RISE_MIN_MS + WELCOME_CURSOR_MIN_REST_MS;
    const back = cursorClick("save", pressStart + FILM_TAP_MS, cursorRise(tight));
    expect(back).toMatchObject({ depart: tight.rises, arrive: pressStart - WELCOME_CURSOR_MIN_REST_MS });
    expect(back.arrive - back.depart).toBe(WELCOME_TOUCH_RISE_MIN_MS);
    const cramped = cursorClick("save", pressStart + FILM_TAP_MS - 100, cursorRise(tight));
    expect(cramped.arrive - cramped.depart).toBe(WELCOME_TOUCH_RISE_MIN_MS);
  });

  it("rises no earlier than anything else the next place waits for", () => {
    expect(cursorRise(keyboard, typed + 900).after).toBe(typed + 900);
    expect(cursorRise(keyboard, typed).after).toBe(keyboard.rises);
    const rest = cursorRest("grabber", keyboard.rises + 400, cursorRise(keyboard));
    expect(rest).toMatchObject({ depart: keyboard.rises, arrive: keyboard.rises + 400 });
    const late = cursorRest("grabber", keyboard.rises + 100, cursorRise(keyboard));
    expect(late.arrive - late.depart).toBe(WELCOME_TOUCH_RISE_MIN_MS);
    expect(cursorRest("grabber", 1000, { after: 0 }).depart).toBe(1000 - WELCOME_CURSOR_TRAVEL_MS);
  });

  it("is out of view from the moment it leaves until it is back on its next place", () => {
    for (let elapsed = keyboard.depart; elapsed < save.arrive; elapsed += 10) expect(welcomeCursorOffscreen(script, elapsed), `at ${elapsed}`).toBe(true);
    expect(welcomeCursorOffscreen(script, keyboard.depart - 1)).toBe(false);
    expect(welcomeCursorOffscreen(script, save.arrive)).toBe(false);
  });

  it("hovers and presses nothing below the drawing, and stays shown there however long it waits", () => {
    expect(save.depart - keyboard.arrive).toBeGreaterThan(WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS);
    expect(welcomeCursorFrame(script, keyboard.depart + 10).away).toBe(false);
    for (let elapsed = keyboard.arrive; elapsed < save.depart; elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ away: true, pressed: 0, shown: 1 });
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBeNull();
    }
  });

  it("comes back up onto its next place, hovering it only as it arrives, in time for its press", () => {
    expect(save.arrive).toBeLessThanOrEqual(5000 - FILM_TAP_MS);
    expect(welcomeCursorHovered(script, save.depart + 10)).toBeNull();
    expect(welcomeCursorFrame(script, save.depart + 10)).toMatchObject({ away: false, shown: 1 });
    expect(welcomeCursorHovered(script, save.arrive)).toBe("save");
    expect(welcomeCursorFrame(script, 5000 - FILM_TAP_MS / 2).pressed).toBe(1);
  });
});

describe("welcome touch", () => {
  it("presses deeper as it is held: smaller, with a darker fill and a stronger ring", () => {
    const resting = welcomeTouchLook(0);
    const half = welcomeTouchLook(0.5);
    const held = welcomeTouchLook(1);
    expect(resting.scale).toBe(1);
    expect(held.scale).toBeLessThan(half.scale);
    expect(half.scale).toBeLessThan(resting.scale);
    expect(held.fill).toBeGreaterThan(half.fill);
    expect(half.fill).toBeGreaterThan(resting.fill);
    expect(held.ring).toBeGreaterThan(resting.ring);
    expect(held.ringWidth).toBeGreaterThan(resting.ringWidth);
    expect(held.scale).toBeGreaterThan(0.75);
  });

  it("clamps how far it is held, so an eased press never overshoots", () => {
    expect(welcomeTouchLook(-0.2)).toEqual(welcomeTouchLook(0));
    expect(welcomeTouchLook(1.3)).toEqual(welcomeTouchLook(1));
  });
});

describe("welcome touch swipe", () => {
  const scroll = { start: 3000, end: 3700 };
  const drag = cursorSwipe("list", "list-content", scroll, { anchor: [0.5, 0.8], after: 2000 });
  const flick = cursorSwipe("list", "list-content", scroll, { flick: true });
  const script: WelcomeCursorScript = [cursorRest("start", 0), cursorClick("open", 2000), drag, cursorClick("save", 5000, { after: scroll.end - 350 })];

  it("arrives and rests on its place, then presses just before the content moves", () => {
    expect(drag).toMatchObject({ target: "list", anchor: [0.5, 0.8], holds: "list-content" });
    expect(drag.press?.start).toBe(scroll.start - WELCOME_TOUCH_SWIPE_GRIP_MS);
    expect(drag.depart).toBeGreaterThanOrEqual(2000);
    expect(drag.arrive).toBeLessThanOrEqual((drag.press?.start ?? 0) - WELCOME_CURSOR_MIN_REST_MS);
    expect(welcomeCursorScriptOrdered(script)).toBe(true);
  });

  it("holds the content and presses as deep as a tap through a drag, and lets go as the scroll ends", () => {
    expect(drag.press?.end).toBe(scroll.end);
    expect(welcomeCursorFrame(script, scroll.start - WELCOME_TOUCH_SWIPE_GRIP_MS - 1)).toMatchObject({ pressed: 0, held: null });
    for (let elapsed = scroll.start; elapsed < scroll.end - 100; elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ pressed: 1, held: "list-content", shown: 1 });
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBe("list");
    }
    expect(welcomeCursorFrame(script, scroll.end)).toMatchObject({ pressed: 0, held: null });
  });

  it("lets go of a flick as the content moves fastest, while the content glides on", () => {
    const release = scroll.start + (scroll.end - scroll.start) * WELCOME_TOUCH_FLICK_RELEASE;
    expect(flick.press).toEqual({ start: scroll.start - WELCOME_TOUCH_SWIPE_GRIP_MS, end: release });
    const flicked: WelcomeCursorScript = [cursorRest("start", 0), flick];
    expect(welcomeCursorFrame(flicked, release - 100).held).toBe("list-content");
    expect(welcomeCursorFrame(flicked, release)).toMatchObject({ pressed: 0, held: null });
    expect(welcomeCursorFrame(flicked, scroll.end - 100).held).toBeNull();
  });

  it("holds nothing while it travels, rests, or taps", () => {
    for (let elapsed = 0; elapsed < scroll.start - WELCOME_TOUCH_SWIPE_GRIP_MS; elapsed += 10) expect(welcomeCursorFrame(script, elapsed).held, `at ${elapsed}`).toBeNull();
    for (let elapsed = scroll.end; elapsed <= 5000; elapsed += 10) expect(welcomeCursorFrame(script, elapsed).held, `at ${elapsed}`).toBeNull();
  });

  it("returns to its place between repeated swipes, each pressed only through its own scroll", () => {
    const swipes = welcomeSwipeSpans({ start: 2000, end: 4000 }, 3, 250);
    expect(swipes).toHaveLength(3);
    expect(swipes[0].start).toBe(2000);
    expect(swipes[2].end).toBeCloseTo(4000);
    expect(swipes[1].start - swipes[0].end).toBeCloseTo(250);
    const stops = cursorSwipes("feed", "feed-content", swipes, { flick: true, after: 1000 });
    const steps: WelcomeCursorScript = [cursorRest("start", 0), ...stops];
    expect(welcomeCursorScriptOrdered(steps)).toBe(true);
    stops.forEach((stop, index) => {
      expect(stop.press?.start).toBe(swipes[index].start - WELCOME_TOUCH_SWIPE_GRIP_MS);
      if (index > 0) expect(stop.depart).toBe(stops[index - 1].press?.end);
      expect(stop.arrive - stop.depart).toBeGreaterThanOrEqual(WELCOME_CURSOR_MIN_TRAVEL_MS);
    });
  });

  it("scrolls in steps that each move an equal share and rest in between", () => {
    const swipes = welcomeSwipeSpans({ start: 2000, end: 4000 }, 2, 400);
    expect(welcomeSwipedScroll(1000, swipes)).toBe(0);
    expect(welcomeSwipedScroll(swipes[0].end, swipes)).toBeCloseTo(0.5);
    expect(welcomeSwipedScroll(swipes[1].start - 1, swipes)).toBeCloseTo(0.5);
    expect(welcomeSwipedScroll(4000, swipes)).toBe(1);
    expect(welcomeSwipedScroll(4000, [])).toBe(0);
  });
});
