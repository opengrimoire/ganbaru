import { describe, expect, it } from "vitest";
import composerSource from "$lib/components/chat/composer/ChatMessageComposer.svelte?raw";
import {
  CHAT_CARD_DRAG,
  CHAT_CHANNEL_TAB_TARGET,
  CHAT_DESKTOP_TAB_BEATS,
  CHAT_GROUP_DONE_TARGET,
  CHAT_JOIN_GROUP_TARGET,
  CHAT_NEW_GROUP_TARGET,
  CHAT_NOTE_TAB_TARGET,
  CHAT_PHONE_TAB_BEATS,
  CHAT_SHEET_CLOSE_SWIPE,
  CHAT_SHEET_TARGET,
  CHAT_TAB_CARD_TARGET,
  CHAT_TABS_OPEN_SWIPE,
  chatCardMoved,
  chatSheetClosed,
  chatTabGroup,
  chatTabMenu,
  chatTabsShown,
} from "./welcome-chat-tabs";
import { expectPressesOnTaps, expectSwipes, expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";
import { welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { FILM_TAP_MS } from "./welcome-film";
import { WELCOME_EXPLORER_COLLAPSE_TARGET, WELCOME_EXPLORER_EXPAND_TARGET, WELCOME_PHONE_PAGE_TARGET } from "./welcome-sidebar";
import {
  CHAT_BEATS,
  CHAT_CURSOR,
  CHAT_PICK_TARGET,
  CHAT_TOUCH,
  CHAT_SCENE_AGENTS,
  CHAT_SCENE_COMPOSER_TOOLS,
  CHAT_SCENE_MENTIONED,
  CHAT_SCENE_QUERY,
  CHAT_SCENE_STEPS,
  CHAT_SIDEBAR_CHANNEL_TARGET,
  CHAT_SIDEBAR_SWIPE,
  CHAT_STILL,
  CHAT_COMPOSER_EXPAND_MS,
  CHAT_THREAD_OPEN_MS,
  chatActiveSince,
  chatComposerCaretOn,
  chatComposerDraft,
  chatComposerExpanded,
  chatComposerFocused,
  chatExplorerExpanded,
  chatMentioned,
  chatMessageIn,
  chatPickerNarrowed,
  chatPickerOpen,
  chatPickerShown,
  chatReplyIn,
  chatReplyStripShown,
  chatSent,
  chatShimmerPosition,
  chatSidebarShown,
  chatStepState,
  chatStreamedReply,
  chatThinkingShown,
  chatThreadShown,
  chatTouches,
  chatTurnLine,
  chatWorking,
  type ChatSceneComposerTool,
} from "./welcome-chat-scene";

const B = CHAT_BEATS;
const QUESTION = "read chapter 2 and tell me what Llain knows about Unnde.";
const REPLY = "In chapter 2, Llain sees Unnde leave the station with the letter.";

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

describe("welcome chat scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const elapsed of moments()) {
      const values = [
        chatSidebarShown(elapsed),
        chatExplorerExpanded(elapsed),
        chatPickerShown(elapsed),
        chatMessageIn(elapsed),
        chatThreadShown(elapsed),
        chatReplyIn(elapsed),
        ...Object.values(chatTouches(elapsed)),
      ];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("opens the sidebar and closes it again before the composer is tapped", () => {
    for (const shown of [chatSidebarShown, chatExplorerExpanded]) {
      expect(shown(0)).toBe(0);
      expect(shown(B.sidebarClose - FILM_TAP_MS)).toBe(1);
      expect(shown(B.editorTap - FILM_TAP_MS)).toBe(0);
    }
  });

  it("narrows the picker to the mentioned agent alone with its query", () => {
    const matches = CHAT_SCENE_AGENTS.filter((agent) => agent.name.toLowerCase().startsWith(CHAT_SCENE_QUERY));
    expect(matches).toEqual([CHAT_SCENE_MENTIONED]);
    expect(CHAT_SCENE_QUERY.length).toBeGreaterThan(0);
  });

  it("opens the picker with the at sign typed into the clicked composer, and narrows it as the query is typed", () => {
    expect(chatComposerFocused(B.editorTap - 1)).toBe(false);
    expect(chatComposerFocused(B.editorTap)).toBe(true);
    expect(chatPickerOpen(B.mentionTyped - 1)).toBe(false);
    expect(chatComposerDraft(B.mentionTyped - 1, QUESTION).query).toBe("");
    expect(chatPickerOpen(B.mentionTyped)).toBe(true);
    expect(chatComposerDraft(B.mentionTyped, QUESTION).query).toBe("@");
    expect(chatPickerNarrowed(B.queryTypeStart - 1)).toBe(false);
    expect(chatComposerDraft(B.queryTypeEnd, QUESTION).query).toBe(`@${CHAT_SCENE_QUERY}`);
    expect(chatPickerNarrowed(B.queryTypeEnd)).toBe(true);
    expect(chatPickerShown(B.pick - 1)).toBe(1);
  });

  it("turns the query into a mention as the agent is accepted, closing the picker", () => {
    expect(chatMentioned(B.pick - 1)).toBe(false);
    expect(chatMentioned(B.pick)).toBe(true);
    expect(chatPickerOpen(B.pick)).toBe(false);
    expect(chatComposerDraft(B.pick, QUESTION)).toEqual({ query: "", mention: true, text: "" });
    expect(chatPickerShown(B.typeStart)).toBe(0);
  });

  it("types the question after the mention, steady caret while typing, and clears the composer as it sends", () => {
    expect(chatComposerDraft((B.typeStart + B.typeEnd) / 2, QUESTION).text.length).toBeGreaterThan(0);
    expect(chatComposerCaretOn((B.typeStart + B.typeEnd) / 2)).toBe(true);
    expect(chatComposerDraft(B.typeEnd, QUESTION)).toEqual({ query: "", mention: true, text: QUESTION });
    expect(chatSent(B.sendTap - 1)).toBe(false);
    expect(chatSent(B.sendTap)).toBe(true);
    expect(chatComposerDraft(B.sendTap, QUESTION)).toEqual({ query: "", mention: false, text: "" });
    expect(chatComposerCaretOn(B.sendTap)).toBe(false);
  });

  it("keeps the phone composer to one row until it is tapped, and shrinks it back as the thread opens", () => {
    expect(chatComposerExpanded(0)).toBe(0);
    expect(chatComposerExpanded(B.editorTap)).toBe(0);
    expect(chatComposerExpanded(B.editorTap + CHAT_COMPOSER_EXPAND_MS / 2)).toBeCloseTo(0.5);
    expect(chatComposerExpanded(B.editorTap + CHAT_COMPOSER_EXPAND_MS)).toBe(1);
    expect(chatComposerExpanded(B.sendTap)).toBe(1);
    expect(chatComposerExpanded(B.threadOpen)).toBe(1);
    expect(chatComposerExpanded(B.threadOpen + CHAT_COMPOSER_EXPAND_MS)).toBe(0);
    expect(chatComposerExpanded(CHAT_STILL)).toBe(0);
  });

  it("posts the message, then opens its thread, where the reply starts and the channel shows its reply strip", () => {
    expect(chatMessageIn(B.sendTap - 1)).toBe(0);
    expect(chatThreadShown(B.threadOpen)).toBe(0);
    expect(chatThreadShown(B.threadOpen + CHAT_THREAD_OPEN_MS)).toBe(1);
    expect(chatThreadShown(B.replyStart)).toBe(1);
    expect(chatReplyIn(B.replyStart - 1)).toBe(0);
    expect(chatReplyStripShown(B.replyStart - 1)).toBe(false);
    expect(chatReplyStripShown(B.replyStart)).toBe(true);
    expect(chatWorking(B.sendTap)).toBe(true);
    expect(chatWorking(B.streamEnd)).toBe(false);
  });

  it("draws the composer's tools in the order the real composer has them", () => {
    const start = composerSource.indexOf('aria-label={t("chat.composer.attachImages")}');
    const tools = composerSource.slice(start, composerSource.indexOf("<ChatSendButton", start));
    const markers: Record<ChatSceneComposerTool, string> = {
      attach: "chat.composer.attachImages",
      emoji: "chat.composer.insertEmoji",
      schedule: "scheduleMenuOpen",
      dictation: "<ChatDictationTool",
      share: "{#if threadComposer}",
    };
    const places = CHAT_SCENE_COMPOSER_TOOLS.map((tool) => tools.indexOf(markers[tool]));
    for (const [index, place] of places.entries()) expect(place, CHAT_SCENE_COMPOSER_TOOLS[index]).toBeGreaterThanOrEqual(0);
    expect(places).toEqual([...places].sort((a, b) => a - b));
  });

  it("thinks, then takes its steps in order, each active until the next starts", () => {
    expect(chatThinkingShown(B.replyStart)).toBe(true);
    expect(chatActiveSince(B.replyStart + 1)).toBe(B.replyStart);
    expect(chatThinkingShown(B.readStart)).toBe(false);
    expect(chatStepState("read", B.readStart - 1)).toBe("hidden");
    expect(chatStepState("read", B.readStart)).toBe("active");
    expect(chatActiveSince(B.readStart + 1)).toBe(B.readStart);
    expect(chatStepState("read", B.searchStart)).toBe("done");
    expect(chatStepState("search", B.searchStart)).toBe("active");
    expect(chatActiveSince(B.searchStart + 1)).toBe(B.searchStart);
    for (const key of CHAT_SCENE_STEPS) expect(chatStepState(key, B.streamStart)).toBe("done");
  });

  it("tells the work in one line: the current step, then what the steps did, then how long the ended turn took", () => {
    expect(chatTurnLine(B.readStart - 1)).toBeNull();
    expect(chatTurnLine(B.readStart)).toBe("read");
    expect(chatTurnLine(B.searchStart)).toBe("search");
    expect(chatTurnLine(B.streamStart)).toBe("summary");
    expect(chatTurnLine(B.streamEnd - 1)).toBe("summary");
    expect(chatTurnLine(B.streamEnd)).toBe("worked");
    for (const elapsed of moments()) {
      if (elapsed >= B.replyStart) expect(chatThinkingShown(elapsed)).toBe(chatTurnLine(elapsed) === null);
    }
  });

  it("never thinks and shows an active step at once", () => {
    for (const elapsed of moments()) {
      const active = CHAT_SCENE_STEPS.filter((key) => chatStepState(key, elapsed) === "active");
      expect(active.length + (chatThinkingShown(elapsed) ? 1 : 0)).toBeLessThanOrEqual(1);
    }
  });

  it("sweeps the shimmer from 100% toward 0%", () => {
    for (const elapsed of moments()) {
      const position = chatShimmerPosition(elapsed, B.replyStart);
      expect(position).toBeGreaterThanOrEqual(0);
      expect(position).toBeLessThanOrEqual(100);
    }
  });

  it("streams the reply in whole words once the steps are done, in full once the turn ends", () => {
    expect(chatStreamedReply(B.streamStart, REPLY)).toBe("");
    const halfway = chatStreamedReply((B.streamStart +B.streamEnd) / 2, REPLY);
    expect(halfway.length).toBeGreaterThan(0);
    expect(REPLY.startsWith(halfway)).toBe(true);
    expect(REPLY.split(" ")).toContain(halfway.split(" ").at(-1));
    expect(chatStreamedReply(B.streamEnd, REPLY)).toBe(REPLY);
  });

  it("shows the full reply in the open thread with every menu closed in its still frame", () => {
    expect(chatStreamedReply(CHAT_STILL, REPLY)).toBe(REPLY);
    expect(chatThreadShown(CHAT_STILL)).toBe(1);
    expect(chatTurnLine(CHAT_STILL)).toBe("worked");
    expect(chatReplyStripShown(CHAT_STILL)).toBe(true);
    expect(chatPickerShown(CHAT_STILL)).toBe(0);
    expect(chatWorking(CHAT_STILL)).toBe(false);
    expect(chatSidebarShown(CHAT_STILL)).toBe(0);
    expect(chatExplorerExpanded(CHAT_STILL)).toBe(0);
    expect(chatSheetClosed(CHAT_STILL)).toBe(0);
    expect(chatTabsShown(CHAT_STILL)).toBe(0);
    expect(chatTabMenu(CHAT_STILL)).toBeNull();
    expect(chatTabGroup(CHAT_STILL, true, "Writing").members).toBe(0);
    expect(chatTabGroup(CHAT_STILL, false, "Writing").members).toBe(0);
    expect(Object.values(chatTouches(CHAT_STILL)).every((touch) => touch === 0)).toBe(true);
  });

  it("clicks with the desktop pointer on the beats the touches land on, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(CHAT_CURSOR)).toBe(true);
    const clicks = CHAT_CURSOR.filter((stop) => stop.press);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      [WELCOME_EXPLORER_EXPAND_TARGET, B.sidebarOpen],
      [WELCOME_EXPLORER_COLLAPSE_TARGET, B.sidebarClose],
      ["chat-editor", B.editorTap],
      ["chat-send", B.sendTap],
      [CHAT_CHANNEL_TAB_TARGET, CHAT_DESKTOP_TAB_BEATS.menuOpen],
      [CHAT_NEW_GROUP_TARGET, CHAT_DESKTOP_TAB_BEATS.newGroup],
      [CHAT_NOTE_TAB_TARGET, CHAT_DESKTOP_TAB_BEATS.joinMenu],
      [CHAT_JOIN_GROUP_TARGET, CHAT_DESKTOP_TAB_BEATS.join],
    ]);
    for (const stop of clicks) {
      const press = stop.press;
      if (!press) continue;
      expect(press.start).toBe(press.end - FILM_TAP_MS);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(CHAT_CURSOR, elapsed)).toBe(stop.target);
    }
  });

  it("leaves Opus to the keyboard, waits for the question before Send, and for the thread before resting on it", () => {
    expect(CHAT_CURSOR.some((stop) => stop.target === CHAT_PICK_TARGET)).toBe(false);
    expect(CHAT_CURSOR.find((stop) => stop.target === "chat-send")?.depart).toBeGreaterThanOrEqual(B.typeEnd);
    expect(CHAT_CURSOR.find((stop) => stop.target === "chat-thread")?.depart).toBeGreaterThanOrEqual(B.threadOpen + CHAT_THREAD_OPEN_MS);
  });

  it("taps with the phone's touch on each phone tap, Opus included once the picker has narrowed to it", () => {
    expect(welcomeCursorScriptOrdered(CHAT_TOUCH)).toBe(true);
    const taps = [
      [CHAT_SIDEBAR_CHANNEL_TARGET, B.sidebarClose],
      ["chat-editor", B.editorTap],
      [CHAT_PICK_TARGET, B.pick],
      ["chat-send", B.sendTap],
      [CHAT_GROUP_DONE_TARGET, CHAT_PHONE_TAB_BEATS.done],
    ] as const;
    expect(CHAT_TOUCH.filter((stop) => stop.press && !stop.holds).map((stop) => stop.target)).toEqual(taps.map(([target]) => target));
    expectPressesOnTaps(CHAT_TOUCH, taps.map(([, tap]) => tap), B.end, [
      { content: WELCOME_PHONE_PAGE_TARGET, drags: CHAT_SIDEBAR_SWIPE, scrolled: chatSidebarShown },
      { content: CHAT_SHEET_TARGET, drags: CHAT_SHEET_CLOSE_SWIPE, scrolled: chatSheetClosed },
      { content: WELCOME_PHONE_PAGE_TARGET, drags: CHAT_TABS_OPEN_SWIPE, scrolled: chatTabsShown },
      { content: CHAT_TAB_CARD_TARGET, drags: CHAT_CARD_DRAG, scrolled: chatCardMoved },
    ]);
    const pick = CHAT_TOUCH.find((stop) => stop.target === CHAT_PICK_TARGET);
    expect(pick && chatPickerNarrowed(pick.arrive)).toBe(true);
    expect(CHAT_TOUCH.find((stop) => stop.target === "chat-thread")).toEqual(CHAT_CURSOR.find((stop) => stop.target === "chat-thread"));
  });

  it("drops the phone's touch out of view to the keyboard while the mention and the question are typed, and brings it back for each tap", () => {
    expectTouchLeavesForTyping(CHAT_TOUCH, [
      { start: B.mentionTyped, end: B.queryTypeEnd },
      { start: B.typeStart, end: B.typeEnd },
      { start: CHAT_PHONE_TAB_BEATS.nameStart, end: CHAT_PHONE_TAB_BEATS.nameEnd },
    ]);
  });
});
