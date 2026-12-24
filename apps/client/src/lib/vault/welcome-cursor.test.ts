import { describe, expect, it } from "vitest";
import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  cursorSwipes,
  WELCOME_CURSOR_KEYBOARD_TARGET,
  WELCOME_CURSOR_FADE_MS,
  WELCOME_CURSOR_HIDDEN_AFTER_MS,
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
  WELCOME_TOUCH_TYPING_DELAY_MS,
  welcomeTouchLook,
  WELCOME_TOUCH_DRAG_MS,
  WELCOME_TOUCH_SWIPE_GRIP_MS,
  WELCOME_TOUCH_SWIPE_PAUSE_MS,
  WELCOME_TOUCH_SWIPE_REACH,
  WELCOME_TOUCH_SWIPE_RETURN_MS,
  WELCOME_TOUCH_SWIPE_SETTLE_MS,
  welcomeSwipeDragged,
  welcomeSwipeDrags,
  welcomeSwipeLength,
  welcomeSwipeProgress,
  welcomeSwipeReach,
  type WelcomeCursorScript,
} from "./welcome-cursor";
import { FILM_TAP_MS } from "./welcome-film";
import { expectPressesOnTaps, expectScrollFollowsDrags, expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";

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

  it("waits unseen at its starting place and fades in just before it leaves for its first click", () => {
    const script: WelcomeCursorScript = [cursorRest("start", 0, { unseen: true }), cursorClick("save", 3000)];
    const leave = script[1].depart;
    for (const elapsed of [0, 500, leave - WELCOME_CURSOR_FADE_MS]) {
      expect(welcomeCursorFrame(script, elapsed)).toMatchObject({ shown: 0, away: true });
    }
    expect(welcomeCursorFrame(script, leave - WELCOME_CURSOR_FADE_MS / 2).shown).toBeCloseTo(0.5);
    expect(welcomeCursorFrame(script, leave).shown).toBe(1);
  });

  it("hides after a click before an unseen place and moves there out of sight, never fading back in on the control", () => {
    const back = 2000 + WELCOME_CURSOR_HIDDEN_AFTER_MS + WELCOME_CURSOR_TRAVEL_MS;
    const script: WelcomeCursorScript = [
      cursorRest("start", 0),
      cursorClick("open", 2000),
      cursorRest("start", back, { unseen: true }),
      cursorClick("open", 8000),
    ];
    expect(welcomeCursorFrame(script, 2000 + WELCOME_CURSOR_HIDDEN_AFTER_MS).shown).toBe(0);
    for (const elapsed of [script[2].depart, back - 1, back + 1000]) {
      expect(welcomeCursorFrame(script, elapsed)).toMatchObject({ shown: 0, away: true });
    }
    expect(welcomeCursorFrame(script, script[3].depart).shown).toBe(1);
  });

  it("stays in sight through a long wait after a click when its place says it stays", () => {
    const script: WelcomeCursorScript = [cursorRest("start", 0), cursorClick("save", 1000, { stays: true }), cursorClick("open", 9000)];
    for (const elapsed of [1000 + WELCOME_CURSOR_HIDDEN_AFTER_MS, 5000, script[2].depart]) {
      expect(welcomeCursorFrame(script, elapsed)).toMatchObject({ shown: 1, away: false });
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

  it("waits below the drawing from a moment before the typing until it has ended and paused, then glides up and rests before the press", () => {
    expect(save.depart).toBe(typed + WELCOME_TOUCH_TYPED_PAUSE_MS);
    expect(save.arrive - save.depart).toBeGreaterThanOrEqual(WELCOME_TOUCH_RISE_MIN_MS);
    expect(save.press?.start ?? 0).toBeGreaterThanOrEqual(save.arrive + WELCOME_CURSOR_MIN_REST_MS);
    expectTouchLeavesForTyping(script, [{ start: keyboard.arrive + WELCOME_TOUCH_TYPING_DELAY_MS, end: typed }]);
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
    expect(held.edge).toBeGreaterThan(resting.edge);
    expect(held.edgeWidth).toBeGreaterThan(resting.edgeWidth);
    expect(held.scale).toBeGreaterThan(0.75);
  });

  it("clamps how far it is held, so an eased press never overshoots", () => {
    expect(welcomeTouchLook(-0.2)).toEqual(welcomeTouchLook(0));
    expect(welcomeTouchLook(1.3)).toEqual(welcomeTouchLook(1));
  });
});

describe("welcome touch swipe", () => {
  const single = welcomeSwipeDrags(3000, 1);
  const [drag] = cursorSwipes("list", "list-content", single, { anchor: [0.5, 0.85], after: 2000 });
  const lift = single[0].press.end;
  const script: WelcomeCursorScript = [cursorRest("start", 0), cursorClick("open", 2000), drag, cursorClick("save", lift + 700, { after: lift })];
  const double = welcomeSwipeDrags(3000, 2);
  const feed = cursorSwipes("feed", "feed-content", double, { anchor: [0.5, 0.85], after: 2000 });
  const fed: WelcomeCursorScript = [cursorRest("start", 0), cursorClick("open", 2000), ...feed, cursorClick("save", (double.at(-1)?.press.end ?? 0) + 700, { after: double.at(-1)?.press.end })];

  it("drags at a calm pace: a long, eased movement between a grip and a settle", () => {
    expect(WELCOME_TOUCH_DRAG_MS).toBeGreaterThanOrEqual(700);
    expect(WELCOME_TOUCH_DRAG_MS).toBeLessThanOrEqual(1000);
    expect(WELCOME_TOUCH_SWIPE_REACH).toBeGreaterThanOrEqual(0.5);
    expect(WELCOME_TOUCH_SWIPE_REACH).toBeLessThanOrEqual(2 / 3);
    expect(single).toEqual([
      {
        press: { start: 3000, end: 3000 + WELCOME_TOUCH_SWIPE_GRIP_MS + WELCOME_TOUCH_DRAG_MS + WELCOME_TOUCH_SWIPE_SETTLE_MS },
        move: { start: 3000 + WELCOME_TOUCH_SWIPE_GRIP_MS, end: 3000 + WELCOME_TOUCH_SWIPE_GRIP_MS + WELCOME_TOUCH_DRAG_MS },
      },
    ]);
    expect(welcomeSwipeLength(1)).toBe(lift - 3000);
    expect(welcomeSwipeLength(2)).toBe((double.at(-1)?.press.end ?? 0) - 3000);
    expect(welcomeSwipeLength(0)).toBe(0);
  });

  it("arrives and rests on its place, then presses before the content moves", () => {
    expect(drag).toMatchObject({ target: "list", anchor: [0.5, 0.85], holds: "list-content", press: single[0].press });
    expect(drag.depart).toBeGreaterThanOrEqual(2000);
    expect(drag.arrive).toBeLessThanOrEqual(drag.press.start - WELCOME_CURSOR_MIN_REST_MS);
    expect(welcomeCursorScriptOrdered(script)).toBe(true);
  });

  it("stays pressed and holds the content for the whole of its movement, and lifts only after it has settled", () => {
    const { move } = single[0];
    expect(welcomeCursorFrame(script, drag.press.start - 1)).toMatchObject({ pressed: 0, held: null });
    for (let elapsed = move.start; elapsed <= move.end + WELCOME_TOUCH_SWIPE_SETTLE_MS - 100; elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ pressed: 1, held: "list-content", shown: 1 });
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBe("list");
    }
    expect(welcomeCursorFrame(script, lift)).toMatchObject({ pressed: 0, held: null });
  });

  it("holds nothing while it travels, rests, or taps", () => {
    for (let elapsed = 0; elapsed < drag.press.start; elapsed += 10) expect(welcomeCursorFrame(script, elapsed).held, `at ${elapsed}`).toBeNull();
    for (let elapsed = lift; elapsed <= lift + 700; elapsed += 10) expect(welcomeCursorFrame(script, elapsed).held, `at ${elapsed}`).toBeNull();
    expectPressesOnTaps(script, [2000, lift + 700], lift + 1000, [{ content: "list-content", drags: single }]);
  });

  it("splits a longer scroll into drags, lifting and travelling back to the same place before each next one", () => {
    expect(double).toHaveLength(2);
    expect(double[1].press.start - double[0].press.end).toBe(WELCOME_TOUCH_SWIPE_RETURN_MS + WELCOME_TOUCH_SWIPE_PAUSE_MS);
    expect(feed[1]).toMatchObject({ target: "feed", anchor: [0.5, 0.85], depart: double[0].press.end });
    expect(feed[1].arrive - feed[1].depart).toBe(WELCOME_TOUCH_SWIPE_RETURN_MS);
    expect(feed[1].press.start - feed[1].arrive).toBe(WELCOME_TOUCH_SWIPE_PAUSE_MS);
    expectPressesOnTaps(fed, [2000, (double.at(-1)?.press.end ?? 0) + 700], (double.at(-1)?.press.end ?? 0) + 1000, [
      { content: "feed-content", drags: double, scrolled: (elapsed) => welcomeSwipeProgress(elapsed, double) },
    ]);
  });

  it("moves the content only while the finger drags it, by an equal share for each drag", () => {
    const [first, second] = double;
    expect(welcomeSwipeDragged(first.press.start, double)).toBe(0);
    expect(welcomeSwipeDragged(first.move.start, double)).toBe(0);
    expect(welcomeSwipeDragged(first.move.end, double)).toBeCloseTo(1);
    expect(welcomeSwipeDragged(first.press.end, double)).toBeCloseTo(1);
    expect(welcomeSwipeDragged(second.press.start, double)).toBeCloseTo(1);
    expect(welcomeSwipeDragged(second.press.end, double)).toBeCloseTo(2);
    expect(welcomeSwipeProgress(first.press.end, double)).toBeCloseTo(0.5);
    expect(welcomeSwipeProgress(second.press.end + 1000, double)).toBe(1);
    expect(welcomeSwipeProgress(4000, [])).toBe(0);
    expectScrollFollowsDrags(double, (elapsed) => welcomeSwipeDragged(elapsed, double));
  });

  it("eases each drag gently, never faster than a calm stroke", () => {
    const { move } = single[0];
    let fastest = 0;
    for (let elapsed = move.start; elapsed < move.end; elapsed += 10) {
      fastest = Math.max(fastest, welcomeSwipeDragged(elapsed + 10, single) - welcomeSwipeDragged(elapsed, single));
    }
    expect(fastest).toBeLessThanOrEqual((Math.PI / 2) * (10 / WELCOME_TOUCH_DRAG_MS) + 1e-9);
  });

  it("reaches at least its share of the visible length past where it starts when the range allows", () => {
    expect(welcomeSwipeReach({ low: 40, high: 900 }, 100, 500)).toBe(100 + WELCOME_TOUCH_SWIPE_REACH * 500);
    expect(welcomeSwipeReach({ low: 600, high: 900 }, 100, 500)).toBe(600);
    expect(welcomeSwipeReach({ low: 40, high: 250 }, 100, 500)).toBe(250);
    expect(welcomeSwipeReach({ low: 300, high: 200 }, 100, 500)).toBe(300);
  });
});
