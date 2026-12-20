/**
 * Timing for the end of the welcome scene on Chat, where the channel's tab and the Characters tab become a tab group
 * with a name. On a phone the reply thread's sheet is dragged down, a swipe uncovers the tabs, and one tab's card is
 * held and dropped onto the other. On desktop the first tab's menu makes the group and the second tab's menu joins it.
 */

import { cursorClick, cursorKeyboard, cursorRest, cursorRise, cursorSwipes, type WelcomeCursorScript, type WelcomeSwipeDrag } from "./welcome-cursor";
import { filmSpan, filmTyped } from "./welcome-film";
import { WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_PAGE_TARGET, WELCOME_SWIPE_LEFT_ANCHOR, welcomeDrawerSwipe, welcomeDrawerSwiped } from "./welcome-sidebar";

/** Moments of the phone's ending, in milliseconds from the start of the scene. */
export const CHAT_PHONE_TAB_BEATS = {
  /** The thread's sheet starts to move down, and then the page starts to move off the tabs. */
  sheetClose: 16800,
  tabsOpen: 18600,
  /** The Characters tab's card is pressed, moves once the hold has lifted it, and drops onto the channel's. */
  cardPress: 20400,
  cardMove: 21000,
  cardMoved: 21800,
  cardDrop: 22100,
  /** The new group's name is typed into its dialog, and Done closes it. */
  nameStart: 22900,
  nameEnd: 23500,
  done: 24800,
} as const;

/** Moments of the desktop's ending, in milliseconds from the start of the scene. */
export const CHAT_DESKTOP_TAB_BEATS = {
  /** The channel's tab is right clicked, and its menu puts it in a new group. */
  menuOpen: 17200,
  newGroup: 18500,
  /** The group's name is typed into its editor, and Enter closes it. */
  nameStart: 19300,
  nameEnd: 19900,
  nameDone: 20700,
  /** The Characters tab is right clicked, its menu lists the groups, and the new one is picked. */
  joinMenu: 22000,
  groupsOpen: 23200,
  join: 24400,
} as const;

/** The end of the scene on either shell. */
export const CHAT_TABS_END = 26000;

const P = CHAT_PHONE_TAB_BEATS;
const D = CHAT_DESKTOP_TAB_BEATS;

/** The names the pointer and the finger find the ending's parts by. */
export const CHAT_SHEET_TARGET = "chat-thread-sheet";
export const CHAT_SHEET_HANDLE_TARGET = "chat-sheet-handle";
export const CHAT_TAB_CARD_TARGET = "chat-tab-card";
export const CHAT_GROUP_DONE_TARGET = "chat-group-done";
export const CHAT_CHANNEL_TAB_TARGET = "chat-tab-channel";
export const CHAT_GROUP_LABEL_TARGET = "chat-tab-group-label";
export const CHAT_NOTE_TAB_TARGET = "chat-tab-note";
export const CHAT_NEW_GROUP_TARGET = "chat-tab-new-group";
export const CHAT_GROUPS_TARGET = "chat-tab-groups";
export const CHAT_JOIN_GROUP_TARGET = "chat-tab-join";

/** The phone's drags: the thread's sheet down, the page off the tabs, and the held card onto the other. */
export const CHAT_SHEET_CLOSE_SWIPE: readonly WelcomeSwipeDrag[] = welcomeDrawerSwipe(P.sheetClose);
export const CHAT_TABS_OPEN_SWIPE: readonly WelcomeSwipeDrag[] = welcomeDrawerSwipe(P.tabsOpen);
export const CHAT_CARD_DRAG: readonly WelcomeSwipeDrag[] = [
  { press: { start: P.cardPress, end: P.cardDrop }, move: { start: P.cardMove, end: P.cardMoved } },
];

/** How long a card is held before it lifts, how long it takes to change size, and its sizes lifted and over another. */
const CARD_HOLD_MS = 400;
const CARD_SCALE_MS = 150;
const CARD_LIFTED_SCALE = 1.05;
const CARD_OVER_SCALE = 0.75;
/** The part of the card's way to the other at which dropping it would group them. */
const CARD_OVER_AT = 0.6;

/** How far the phone's thread sheet has been dragged down, from 0 to 1. */
export function chatSheetClosed(elapsed: number): number {
  return welcomeDrawerSwiped(elapsed, CHAT_SHEET_CLOSE_SWIPE);
}

/** How far the phone's tabs are uncovered, from 0 to 1. */
export function chatTabsShown(elapsed: number): number {
  return welcomeDrawerSwiped(elapsed, CHAT_TABS_OPEN_SWIPE);
}

/** How far the held card has moved onto the other, from 0 to 1. */
export function chatCardMoved(elapsed: number): number {
  return welcomeDrawerSwiped(elapsed, CHAT_CARD_DRAG);
}

/** Whether the held card has lifted off its place. */
export function chatCardLifted(elapsed: number): boolean {
  return elapsed >= P.cardPress + CARD_HOLD_MS && elapsed < P.cardDrop;
}

/** Whether dropping the held card would group it with the one under it. */
export function chatCardOver(elapsed: number): boolean {
  return elapsed < P.cardDrop && chatCardMoved(elapsed) >= CARD_OVER_AT;
}

/** The held card's size: a little larger once lifted, and smaller over the other card, so both show. */
export function chatCardScale(elapsed: number): number {
  if (elapsed >= P.cardDrop) return 1;
  const lift = P.cardPress + CARD_HOLD_MS;
  const lifted = 1 + (CARD_LIFTED_SCALE - 1) * filmSpan(elapsed, lift, lift + CARD_SCALE_MS);
  const over = filmSpan(chatCardMoved(elapsed), CARD_OVER_AT, 1);
  return lifted + (CARD_OVER_SCALE - lifted) * over;
}

/** Where the two tabs are on their way into a group, on one shell. */
export interface ChatTabGroupState {
  /** The tabs in the group so far. */
  members: 0 | 1 | 2;
  /** Whether the group's name and color are open for editing. */
  editing: boolean;
  /** As much of the group's name as has been typed. */
  name: string;
}

/** The tab group at `elapsed`, on a phone or on desktop. */
export function chatTabGroup(elapsed: number, touch: boolean, name: string): ChatTabGroupState {
  if (touch) {
    const made = elapsed >= P.cardDrop;
    return { members: made ? 2 : 0, editing: made && elapsed < P.done, name: filmTyped(elapsed, name, P.nameStart, P.nameEnd) };
  }
  const made = elapsed >= D.newGroup;
  return {
    members: elapsed >= D.join ? 2 : made ? 1 : 0,
    editing: made && elapsed < D.nameDone,
    name: filmTyped(elapsed, name, D.nameStart, D.nameEnd),
  };
}

/** The desktop tab whose menu is open: the channel's, then the note's, which also lists the groups once `groups` is set. */
export function chatTabMenu(elapsed: number): { tab: "channel" | "note"; groups: boolean } | null {
  if (elapsed >= D.menuOpen && elapsed < D.newGroup) return { tab: "channel", groups: false };
  if (elapsed >= D.joinMenu && elapsed < D.join) return { tab: "note", groups: elapsed >= D.groupsOpen };
  return null;
}

/** The desktop pointer's path through the ending. */
export const CHAT_TABS_CURSOR: WelcomeCursorScript = [
  cursorClick(CHAT_CHANNEL_TAB_TARGET, D.menuOpen),
  cursorClick(CHAT_NEW_GROUP_TARGET, D.newGroup, { after: D.menuOpen, stays: true }),
  cursorClick(CHAT_NOTE_TAB_TARGET, D.joinMenu, { after: D.nameDone }),
  cursorRest(CHAT_GROUPS_TARGET, D.groupsOpen - 200, { after: D.joinMenu }),
  cursorClick(CHAT_JOIN_GROUP_TARGET, D.join, { after: D.groupsOpen }),
];

/** The phone finger's way down to the keyboard while the group's name is typed. */
const NAME_KEYBOARD = cursorKeyboard(P.cardDrop, P.nameEnd);

/** The phone's touch through the ending. */
export const CHAT_TABS_TOUCH: WelcomeCursorScript = [
  ...cursorSwipes(CHAT_SHEET_HANDLE_TARGET, CHAT_SHEET_TARGET, CHAT_SHEET_CLOSE_SWIPE),
  ...cursorSwipes(WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_PAGE_TARGET, CHAT_TABS_OPEN_SWIPE, { anchor: WELCOME_SWIPE_LEFT_ANCHOR }),
  ...cursorSwipes(CHAT_TAB_CARD_TARGET, CHAT_TAB_CARD_TARGET, CHAT_CARD_DRAG),
  NAME_KEYBOARD,
  cursorClick(CHAT_GROUP_DONE_TARGET, P.done, cursorRise(NAME_KEYBOARD)),
];
