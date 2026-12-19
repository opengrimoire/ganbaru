import { describe, expect, it } from "vitest";
import {
  CHAT_DESKTOP_TAB_BEATS,
  CHAT_PHONE_TAB_BEATS,
  CHAT_TABS_END,
  chatCardLifted,
  chatCardMoved,
  chatCardOver,
  chatCardScale,
  chatSheetClosed,
  chatTabGroup,
  chatTabMenu,
  chatTabsShown,
} from "./welcome-chat-tabs";

const P = CHAT_PHONE_TAB_BEATS;
const D = CHAT_DESKTOP_TAB_BEATS;
const NAME = "Writing";

describe("welcome chat tabs", () => {
  it("keeps the beats of both shells in order, before the end", () => {
    for (const beats of [Object.values(P), Object.values(D)]) {
      expect(beats).toEqual([...beats].sort((a, b) => a - b));
      expect(beats.at(-1)).toBeLessThan(CHAT_TABS_END);
    }
  });

  it("closes the phone's thread sheet before the tabs show, and shows them in full before a card is held", () => {
    expect(chatSheetClosed(P.sheetClose)).toBe(0);
    expect(chatSheetClosed(P.tabsOpen)).toBe(1);
    expect(chatTabsShown(P.tabsOpen)).toBe(0);
    expect(chatTabsShown(P.cardPress)).toBe(1);
  });

  it("lifts the held card before it moves, and shrinks it over the other card until it drops", () => {
    expect(chatCardLifted(P.cardPress)).toBe(false);
    expect(chatCardLifted(P.cardMove)).toBe(true);
    expect(chatCardMoved(P.cardMove)).toBe(0);
    expect(chatCardScale(P.cardMove)).toBeGreaterThan(1);
    expect(chatCardOver(P.cardMove)).toBe(false);
    expect(chatCardOver(P.cardMoved)).toBe(true);
    expect(chatCardScale(P.cardMoved)).toBeLessThan(1);
    expect(chatCardLifted(P.cardDrop)).toBe(false);
    expect(chatCardOver(P.cardDrop)).toBe(false);
  });

  it("groups both tabs at once as the phone's card drops, then names the group until Done", () => {
    expect(chatTabGroup(P.cardDrop - 1, true, NAME)).toEqual({ members: 0, editing: false, name: "" });
    expect(chatTabGroup(P.cardDrop, true, NAME)).toEqual({ members: 2, editing: true, name: "" });
    expect(chatTabGroup(P.nameEnd, true, NAME)).toEqual({ members: 2, editing: true, name: NAME });
    expect(chatTabGroup(P.done, true, NAME)).toEqual({ members: 2, editing: false, name: NAME });
  });

  it("makes the desktop group with one tab, names it, and adds the other tab", () => {
    expect(chatTabGroup(D.newGroup - 1, false, NAME).members).toBe(0);
    expect(chatTabGroup(D.newGroup, false, NAME)).toEqual({ members: 1, editing: true, name: "" });
    expect(chatTabGroup(D.nameDone, false, NAME)).toEqual({ members: 1, editing: false, name: NAME });
    expect(chatTabGroup(D.join, false, NAME)).toEqual({ members: 2, editing: false, name: NAME });
  });

  it("opens each desktop tab's menu until its choice, and lists the groups only once there is one", () => {
    expect(chatTabMenu(D.menuOpen - 1)).toBeNull();
    expect(chatTabMenu(D.menuOpen)).toEqual({ tab: "channel", groups: false });
    expect(chatTabMenu(D.newGroup)).toBeNull();
    expect(chatTabMenu(D.joinMenu)).toEqual({ tab: "note", groups: false });
    expect(chatTabMenu(D.groupsOpen)).toEqual({ tab: "note", groups: true });
    expect(chatTabMenu(D.join)).toBeNull();
  });
});
