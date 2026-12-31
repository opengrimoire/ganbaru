import { FIND_SHORTCUT, NEW_QUICK_NOTE_SHORTCUT, TITLE_BAR_SHORTCUTS, shortcutParts as platformShortcutParts } from "$lib/keyboard-shortcuts";
import type { Translate } from "$lib/i18n/translator.svelte";
import { QUICK_NOTE_SHORTCUTS } from "$lib/quick-notes/shortcuts";
import { UNDO_SHORTCUT } from "$lib/undo-shortcut";

export interface ShortcutItem {
  keys: string[];
  action: string;
  context?: string;
}

export interface ShortcutGroup {
  title: string;
  items: ShortcutItem[];
}

export const SHORTCUT_GROUPS: readonly ShortcutGroup[] = Object.freeze([
  {
    title: "General",
    items: [
      { keys: ["Mod + T"], action: "New tab" },
      { keys: ["Mod + W"], action: "Close tab" },
      { keys: ["Mod + Shift + T"], action: "Reopen closed tab" },
      { keys: ["F6", "Mod + L"], action: "Go to a place in this tab" },
      { keys: ["F5", "Mod + R"], action: "Reload tab" },
      { keys: ["Mod + Tab", "Mod + Page down"], action: "Next tab" },
      { keys: ["Mod + Shift + Tab", "Mod + Page up"], action: "Previous tab" },
      { keys: ["Alt + 1-8"], action: "Go to tab by position" },
      { keys: ["Alt + 9"], action: "Go to last tab" },
      { keys: [TITLE_BAR_SHORTCUTS.music], action: "Toggle music panel" },
      { keys: [TITLE_BAR_SHORTCUTS.quickNotes], action: "Toggle Quick notes" },
      { keys: [NEW_QUICK_NOTE_SHORTCUT], action: "New quick note" },
      { keys: [FIND_SHORTCUT], action: "Search in Quick notes" },
      { keys: [TITLE_BAR_SHORTCUTS.notifications], action: "Toggle notifications" },
      { keys: ["Mod + Shift + B"], action: "Toggle sidebar" },
      { keys: [TITLE_BAR_SHORTCUTS.settings], action: "Open or close settings" },
      { keys: ["Mod + +"], action: "Zoom in" },
      { keys: ["Mod + -"], action: "Zoom out" },
      { keys: ["Mod + 0"], action: "Reset zoom" },
      { keys: [UNDO_SHORTCUT], action: "Undo while a message offers it" },
      { keys: [TITLE_BAR_SHORTCUTS.themeToggle], action: "Toggle light/dark mode" },
      { keys: [TITLE_BAR_SHORTCUTS.themePicker], action: "Open theme picker" },
      { keys: [TITLE_BAR_SHORTCUTS.diagnostics], action: "Toggle diagnostics panel" },
      { keys: ["F12", "Ctrl + Shift + I"], action: "Toggle DevTools (dev only)" },
      { keys: ["Mod + Shift + W"], action: "Close app" },
      { keys: ["F1"], action: "Open shortcuts" },
    ],
  },
  {
    title: "Calendar",
    items: [
      { keys: ["0"], action: "Go to today" },
      { keys: ["1"], action: "Day view" },
      { keys: ["2"], action: "Work cycle view" },
      { keys: ["3"], action: "Week view" },
      { keys: ["4"], action: "Month view" },
      { keys: ["Arrow left", "Arrow right"], action: "Previous or next date range" },
      {
        keys: ["Arrow up", "Arrow down"],
        action: "Scroll timeline",
      },
      { keys: ["Shift + +", "+"], action: "Zoom in the calendar timeline" },
      { keys: ["Shift + -", "-"], action: "Zoom out the calendar timeline" },
      { keys: ["Shift + 0"], action: "Reset calendar timeline zoom" },
      { keys: ["Mod + Enter"], action: "Save event" },
      { keys: ["Mod + D"], action: "Delete event" },
    ],
  },
  {
    title: "Projects",
    items: [
      { keys: ["Mod + 1"], action: "Dashboard view" },
      { keys: ["Mod + 2"], action: "List view" },
      { keys: ["Mod + 3"], action: "Kanban view" },
      { keys: ["Mod + 4"], action: "Project calendar view" },
      { keys: ["Mod + 5"], action: "Gantt view" },
      { keys: ["Mod + 6"], action: "Project notes" },
      { keys: ["Mod + 7"], action: "Project Chat" },
    ],
  },
  {
    title: "Chat",
    items: [
      { keys: ["Mod + N"], action: "New channel" },
      { keys: ["Mod + F"], action: "Focus channel search" },
      { keys: ["Mod + L"], action: "Focus composer" },
      { keys: ["Alt + Arrow up", "Alt + Arrow down"], action: "Previous or next channel" },
      { keys: ["Mod + Shift + J"], action: "Toggle Chat inspector" },
      { keys: ["Mod + ."], action: "Stop active turn" },
      { keys: ["Enter", "Mod + Enter"], action: "Send Chat message" },
      { keys: ["Enter"], action: "Queue Chat reply while an agent works" },
      { keys: ["Mod + Enter"], action: "Steer the working agent" },
      { keys: ["Shift + Enter"], action: "Insert Chat newline" },
      { keys: ["Mod + B"], action: "Bold Chat text" },
      { keys: ["Mod + I"], action: "Italicize Chat text" },
      { keys: ["Mod + Shift + X"], action: "Strike through Chat text" },
      { keys: ["Mod + Shift + C"], action: "Format Chat text as code" },
      { keys: ["Mod + Shift + 7"], action: "Numbered list in Chat" },
      { keys: ["Mod + Shift + 8"], action: "Bulleted list in Chat" },
      { keys: ["Mod + Shift + 9"], action: "Quote in Chat" },
      { keys: ["Mod + Alt + Shift + C"], action: "Code block in Chat" },
      { keys: ["Alt + F10"], action: "Focus Chat formatting toolbar" },
      { keys: ["Mod + Shift + P"], action: "Open Chat command menu" },
    ],
  },
  {
    title: "Quick notes",
    items: [
      { keys: ["Arrow left", "Arrow right", "Arrow up", "Arrow down"], action: "Select a quick note" },
      {
        keys: ["Shift + Arrow left", "Shift + Arrow right", "Shift + Arrow up", "Shift + Arrow down"],
        action: "Select the quick notes nearby too",
      },
      {
        keys: ["Alt + Arrow left", "Alt + Arrow right", "Alt + Arrow up", "Alt + Arrow down"],
        action: "Move a quick note in the order",
      },
      { keys: [QUICK_NOTE_SHORTCUTS.open], action: "Open the selected quick note" },
      { keys: [QUICK_NOTE_SHORTCUTS.selectAll], action: "Select all quick notes" },
      { keys: [QUICK_NOTE_SHORTCUTS.copyText], action: "Copy the text of the selected quick notes" },
      { keys: [QUICK_NOTE_SHORTCUTS.pin], action: "Pin or unpin quick notes" },
      { keys: [QUICK_NOTE_SHORTCUTS.color], action: "Pick a quick note color" },
      { keys: [QUICK_NOTE_SHORTCUTS.tag], action: "Pick a quick note tag" },
      { keys: [QUICK_NOTE_SHORTCUTS.reminder], action: "Add a reminder to the open quick note" },
      { keys: [QUICK_NOTE_SHORTCUTS.checklist], action: "Show or hide checkboxes in the open quick note" },
      { keys: [QUICK_NOTE_SHORTCUTS.archive], action: "Archive quick notes, or bring them back" },
      { keys: [QUICK_NOTE_SHORTCUTS.trash], action: "Move the selected quick notes to Trash" },
      { keys: [QUICK_NOTE_SHORTCUTS.trashOpenNote], action: "Move the open quick note to Trash" },
    ],
  },
  {
    title: "Music",
    items: [
      { keys: ["Spacebar"], action: "Play or pause" },
      { keys: ["P", "L", "Mod + P", "Mod + L"], action: "Show or hide playlist" },
      { keys: ["M"], action: "Mute or unmute" },
      { keys: ["S", "R"], action: "Toggle shuffle" },
      { keys: ["0-9"], action: "Jump to playback position" },
      { keys: ["Arrow left", "Arrow right"], action: "Jump 10 seconds" },
      { keys: ["Arrow up", "Arrow down"], action: "Adjust volume" },
      {
        keys: ["Mod + Arrow left", "Mod + Shift + Arrow left", "Shift + Arrow left"],
        action: "Last track",
      },
      {
        keys: ["Mod + Arrow right", "Mod + Shift + Arrow right", "Shift + Arrow right"],
        action: "Next track",
      },
      { keys: ["+", "-"], action: "Adjust playback speed" },
    ],
  },
]);

function localizedGroupTitle(title: string, t: Translate): string {
  if (title === "General") return t("shortcutList.group.general");
  if (title === "Calendar") return t("shortcutList.group.calendar");
  if (title === "Projects") return t("shortcutList.group.projects");
  if (title === "Chat") return t("shortcutList.group.chat");
  if (title === "Quick notes") return t("shortcutList.group.quickNotes");
  if (title === "Music") return t("shortcutList.group.music");
  return title;
}

function localizedAction(action: string, t: Translate): string {
  switch (action) {
    case "Select a quick note":
      return t("shortcutList.action.selectQuickNote");
    case "Select the quick notes nearby too":
      return t("shortcutList.action.extendQuickNoteSelection");
    case "Move a quick note in the order":
      return t("shortcutList.action.reorderQuickNote");
    case "Open the selected quick note":
      return t("shortcutList.action.openQuickNote");
    case "Select all quick notes":
      return t("shortcutList.action.selectAllQuickNotes");
    case "Copy the text of the selected quick notes":
      return t("shortcutList.action.copyQuickNoteText");
    case "Pin or unpin quick notes":
      return t("shortcutList.action.pinQuickNote");
    case "Pick a quick note color":
      return t("shortcutList.action.colorQuickNote");
    case "Pick a quick note tag":
      return t("shortcutList.action.tagQuickNote");
    case "Add a reminder to the open quick note":
      return t("shortcutList.action.remindQuickNote");
    case "Show or hide checkboxes in the open quick note":
      return t("shortcutList.action.checklistQuickNote");
    case "Archive quick notes, or bring them back":
      return t("shortcutList.action.archiveQuickNote");
    case "Move the selected quick notes to Trash":
      return t("shortcutList.action.trashQuickNote");
    case "Move the open quick note to Trash":
      return t("shortcutList.action.trashOpenQuickNote");
    case "New tab":
      return t("shortcutList.action.newTab");
    case "Close tab":
      return t("shortcutList.action.closeTab");
    case "Reopen closed tab":
      return t("shortcutList.action.reopenClosedTab");
    case "Next tab":
      return t("shortcutList.action.nextView");
    case "Previous tab":
      return t("shortcutList.action.previousView");
    case "Go to a place in this tab":
      return t("shortcutList.action.addressTab");
    case "Reload tab":
      return t("shortcutList.action.reloadTab");
    case "Go to tab by position":
      return t("shortcutList.action.goToTab");
    case "Go to last tab":
      return t("shortcutList.action.goToLastTab");
    case "New channel":
      return t("shortcutList.action.newChat");
    case "Focus channel search":
      return t("shortcutList.action.focusThreadSearch");
    case "Focus composer":
      return t("shortcutList.action.focusComposer");
    case "Previous or next channel":
      return t("shortcutList.action.previousNextThread");
    case "Toggle sidebar":
      return t("shortcutList.action.toggleSidebar");
    case "Toggle Chat inspector":
      return t("shortcutList.action.toggleChatInspector");
    case "Stop active turn":
      return t("shortcutList.action.stopActiveTurn");
    case "Send Chat message":
      return t("shortcutList.action.sendChatMessage");
    case "Queue Chat reply while an agent works":
      return t("shortcutList.action.queueChatReply");
    case "Steer the working agent":
      return t("shortcutList.action.steerChatTurn");
    case "Insert Chat newline":
      return t("shortcutList.action.insertChatNewline");
    case "Bold Chat text":
      return t("shortcutList.action.boldChatText");
    case "Italicize Chat text":
      return t("shortcutList.action.italicChatText");
    case "Strike through Chat text":
      return t("shortcutList.action.strikeChatText");
    case "Format Chat text as code":
      return t("shortcutList.action.codeChatText");
    case "Numbered list in Chat":
      return t("shortcutList.action.orderedChatList");
    case "Bulleted list in Chat":
      return t("shortcutList.action.bulletedChatList");
    case "Quote in Chat":
      return t("shortcutList.action.quoteChatText");
    case "Code block in Chat":
      return t("shortcutList.action.chatCodeBlock");
    case "Focus Chat formatting toolbar":
      return t("shortcutList.action.focusChatFormattingToolbar");
    case "Open Chat command menu":
      return t("shortcutList.action.openChatCommandMenu");
    case "Toggle Quick notes":
      return t("shortcutList.action.toggleQuickNotes");
    case "Undo while a message offers it":
      return t("shortcutList.action.undoOffered");
    case "New quick note":
      return t("shortcutList.action.newQuickNote");
    case "Search in Quick notes":
      return t("shortcutList.action.searchQuickNotes");
    case "Toggle notifications":
      return t("shortcutList.action.toggleNotifications");
    case "Toggle music panel":
      return t("shortcutList.action.toggleMusicPanel");
    case "Open or close settings":
      return t("shortcutList.action.openOrCloseSettings");
    case "Zoom in":
      return t("shortcutList.action.zoomIn");
    case "Zoom out":
      return t("shortcutList.action.zoomOut");
    case "Reset zoom":
      return t("shortcutList.action.resetZoom");
    case "Toggle light/dark mode":
      return t("shortcutList.action.toggleTheme");
    case "Open theme picker":
      return t("shortcutList.action.openThemePicker");
    case "Toggle diagnostics panel":
      return t("shortcutList.action.toggleDiagnostics");
    case "Toggle DevTools (dev only)":
      return t("shortcutList.action.toggleDevtools");
    case "Close app":
      return t("shortcutList.action.closeApp");
    case "Open shortcuts":
      return t("shortcutList.action.openShortcuts");
    case "Go to today":
      return t("shortcutList.action.goToToday");
    case "Day view":
      return t("shortcutList.action.dayView");
    case "Work cycle view":
      return t("shortcutList.action.workCycleView");
    case "Week view":
      return t("shortcutList.action.weekView");
    case "Month view":
      return t("shortcutList.action.monthView");
    case "Previous or next date range":
      return t("shortcutList.action.previousNextDateRange");
    case "Scroll timeline":
      return t("shortcutList.action.scrollTimeline");
    case "Zoom in the calendar timeline":
      return t("shortcutList.action.zoomInCalendar");
    case "Zoom out the calendar timeline":
      return t("shortcutList.action.zoomOutCalendar");
    case "Reset calendar timeline zoom":
      return t("shortcutList.action.resetCalendarZoom");
    case "Save event":
      return t("shortcutList.action.saveEvent");
    case "Delete event":
      return t("shortcutList.action.deleteEvent");
    case "Dashboard view":
      return t("shortcutList.action.dashboardView");
    case "List view":
      return t("shortcutList.action.projectListView");
    case "Kanban view":
      return t("shortcutList.action.kanbanView");
    case "Project calendar view":
      return t("shortcutList.action.projectCalendarView");
    case "Gantt view":
      return t("shortcutList.action.ganttView");
    case "Project notes":
      return t("shortcutList.action.projectNotes");
    case "Project Chat":
      return t("shortcutList.action.projectChat");
    case "Play or pause":
      return t("shortcutList.action.playPause");
    case "Show or hide playlist":
      return t("shortcutList.action.showHidePlaylist");
    case "Mute or unmute":
      return t("shortcutList.action.muteUnmute");
    case "Toggle shuffle":
      return t("shortcutList.action.toggleShuffle");
    case "Jump to playback position":
      return t("shortcutList.action.jumpPlaybackPosition");
    case "Jump 10 seconds":
      return t("shortcutList.action.jump10Seconds");
    case "Adjust volume":
      return t("shortcutList.action.adjustVolume");
    case "Last track":
      return t("shortcutList.action.lastTrack");
    case "Next track":
      return t("shortcutList.action.nextTrack");
    case "Adjust playback speed":
      return t("shortcutList.action.adjustPlaybackSpeed");
    default:
      return action;
  }
}

export function localizedShortcutGroups(
  groups: readonly ShortcutGroup[],
  t: Translate,
): ShortcutGroup[] {
  return groups.map((group) => ({
    title: localizedGroupTitle(group.title, t),
    items: group.items.map((item) => ({
      ...item,
      action: localizedAction(item.action, t),
    })),
  }));
}

export function shortcutParts(shortcut: string): string[] {
  return platformShortcutParts(shortcut);
}

function rawShortcutParts(shortcut: string): string[] {
  return shortcut.split(" + ");
}

function unique(values: readonly string[]): string[] {
  return [...new Set(values.filter((value) => value.length > 0))];
}

function normalizeText(value: string): string {
  return value
    .toLowerCase()
    .normalize("NFKD")
    .replace(/\p{Diacritic}/gu, "")
    .replace(/\bcontrol\b/g, "ctrl")
    .replace(/\bcommand\b/g, "cmd")
    .replace(/\boption\b/g, "alt")
    .replace(/\breturn\b/g, "enter")
    .replace(/\bspace\s*bar\b/g, "space")
    .replace(/\bspacebar\b/g, "space")
    .replace(/,/g, "comma")
    .replace(/-/g, "minus")
    .replace(/\+/g, "plus")
    .replace(/[^a-z0-9]+/g, "");
}

function normalizeKeyPart(part: string): string {
  const trimmed = part.trim();
  if (trimmed === "+") return "plus";
  if (trimmed === "-") return "minus";
  if (trimmed === ",") return "comma";
  return normalizeText(trimmed);
}

function keyPartVariants(part: string): string[] {
  const trimmed = part.trim();
  if (trimmed === "Mod") {
    return ["ctrl", "cmd"];
  }

  if (trimmed.includes("/")) {
    return unique([
      normalizeKeyPart(trimmed),
      ...trimmed.split("/").map((candidate) => normalizeKeyPart(candidate)),
    ]);
  }

  if (trimmed.toLowerCase().startsWith("arrow ")) {
    return unique([normalizeKeyPart(trimmed), normalizeKeyPart(trimmed.slice(6))]);
  }

  if (trimmed === "0-9") {
    return ["09", "digits", "digit", "numbers", "number"];
  }

  return [normalizeKeyPart(trimmed)];
}

function combinePartVariants(parts: readonly string[][]): string[][] {
  return parts.reduce<string[][]>(
    (prefixes, partVariants) =>
      prefixes.flatMap((prefix) =>
        partVariants.map((variant) => [...prefix, variant]),
      ),
    [[]],
  );
}

function shortcutPartSequences(shortcut: string): string[][] {
  return combinePartVariants(rawShortcutParts(shortcut).map(keyPartVariants));
}

const MODIFIER_KEYS = new Set(["ctrl", "cmd", "alt", "shift"]);
const DIRECTION_KEYS = new Set(["left", "right", "up", "down"]);
const NAMED_KEYS = new Set([
  ...MODIFIER_KEYS,
  ...DIRECTION_KEYS,
  "arrowleft",
  "arrowright",
  "arrowup",
  "arrowdown",
  "enter",
  "tab",
  "space",
  "comma",
  "plus",
  "minus",
  "digits",
  "digit",
  "numbers",
  "number",
  "09",
]);

interface ParsedShortcutQuery {
  parts: string[];
  candidate: string;
}

function parsedShortcutQuery(parts: readonly string[]): ParsedShortcutQuery {
  return {
    parts: [...parts],
    candidate: parts.join(""),
  };
}

function isKnownShortcutPart(part: string): boolean {
  return NAMED_KEYS.has(part) || /^f\d{1,2}$/.test(part) || /^[a-z0-9]$/.test(part);
}

function searchLabelsForKeyPart(part: string): string[] {
  if (part === "ctrl") return ["ctrl"];
  if (part === "cmd") return ["cmd"];
  if (part === "alt") return ["alt"];
  if (part === "space") return ["space"];
  if (DIRECTION_KEYS.has(part)) return [part, `arrow${part}`];
  return [part];
}

function isSearchableShortcutPart(part: string): boolean {
  return isKnownShortcutPart(part)
    || [...NAMED_KEYS].some((knownPart) =>
      searchLabelsForKeyPart(knownPart).some((label) => label.startsWith(part)),
    );
}

function canMatchKeyPartPrefix(keyPart: string, queryPart: string): boolean {
  if (MODIFIER_KEYS.has(keyPart)) return queryPart.length >= 1;
  if (DIRECTION_KEYS.has(keyPart) || keyPart.startsWith("arrow")) {
    return queryPart.length >= 2;
  }
  if (keyPart === "plus" || keyPart === "minus" || keyPart === "comma") {
    return queryPart.length >= 2;
  }
  if (keyPart === "space") return queryPart.length >= 2;
  if (keyPart === "09") return queryPart === "0" || queryPart === "09";
  return queryPart.length >= 1;
}

function normalizeQueryParts(parts: readonly string[]): string[] {
  const normalized = parts.map((part) => normalizeKeyPart(part)).filter(Boolean);
  const merged: string[] = [];
  for (let index = 0; index < normalized.length; index += 1) {
    const part = normalized[index];
    const next = normalized[index + 1];
    if (
      part === "arrow"
      && next
      && [...DIRECTION_KEYS].some((direction) => direction.startsWith(next))
    ) {
      merged.push(next);
      index += 1;
    } else {
      merged.push(part);
    }
  }
  return merged;
}

function shortcutPartsAreSearchable(parts: readonly string[]): boolean {
  return parts.length > 0 && parts.every(isSearchableShortcutPart);
}

function parsePlusSeparatedShortcutQuery(value: string): ParsedShortcutQuery | undefined {
  const trimmed = value.trim();
  if (!trimmed.includes("+")) return undefined;
  if (trimmed === "+") return parsedShortcutQuery(["plus"]);

  const plusKeyMatch = trimmed.match(/\+\s*\+$/);
  if (plusKeyMatch) {
    const prefix = trimmed.slice(0, plusKeyMatch.index).trim();
    const parts = normalizeQueryParts(prefix.split("+"));
    if (!shortcutPartsAreSearchable(parts)) return undefined;
    return parsedShortcutQuery([...parts, "plus"]);
  }

  const parts = normalizeQueryParts(trimmed.split("+"));
  if (!shortcutPartsAreSearchable(parts)) return undefined;
  return parsedShortcutQuery(parts);
}

function parseSpaceSeparatedShortcutQuery(value: string): ParsedShortcutQuery | undefined {
  const parts = normalizeQueryParts(value.trim().split(/\s+/));
  if (!shortcutPartsAreSearchable(parts)) return undefined;
  return parsedShortcutQuery(parts);
}

function parseShortcutQuery(query: string): ParsedShortcutQuery | undefined {
  const trimmed = query.trim();
  if (trimmed.length === 0) return undefined;
  return parsePlusSeparatedShortcutQuery(trimmed)
    ?? parseSpaceSeparatedShortcutQuery(trimmed);
}

export function normalizedShortcutQueryCandidates(query: string): string[] {
  const shortcut = parseShortcutQuery(query);
  return shortcut ? [shortcut.candidate] : [normalizeText(query.trim())].filter(Boolean);
}

function shortcutSequenceMatches(
  sequence: readonly string[],
  query: ParsedShortcutQuery,
): boolean {
  let sequenceIndex = 0;
  for (const queryPart of query.parts) {
    let found = false;
    while (sequenceIndex < sequence.length) {
      const sequencePart = sequence[sequenceIndex];
      sequenceIndex += 1;
      if (shortcutPartMatchesQueryPart(sequencePart, queryPart)) {
        found = true;
        break;
      }
    }
    if (!found) return false;
  }
  return true;
}

function shortcutPartMatchesQueryPart(
  keyPart: string,
  queryPart: string,
): boolean {
  if (keyPart === queryPart) return true;
  return searchLabelsForKeyPart(keyPart).some((label) =>
    label.startsWith(queryPart) && canMatchKeyPartPrefix(keyPart, queryPart),
  );
}

function shortcutItemMatchesShortcutQuery(
  item: ShortcutItem,
  query: ParsedShortcutQuery,
): boolean {
  return item.keys.some((key) =>
    shortcutPartSequences(key).some((sequence) =>
      shortcutSequenceMatches(sequence, query),
    ),
  );
}

export function shortcutItemMatches(
  item: ShortcutItem,
  groupTitle: string,
  query: string,
): boolean {
  const candidates = normalizedShortcutQueryCandidates(query);
  if (candidates.length === 0) return query.trim().length === 0;

  const shortcutQuery = parseShortcutQuery(query);
  if (shortcutQuery) {
    return shortcutItemMatchesShortcutQuery(item, shortcutQuery);
  }

  const haystacks = unique([
    normalizeText(item.action),
    normalizeText(item.context ?? ""),
    normalizeText(groupTitle),
  ]);

  return candidates.some((candidate) =>
    haystacks.some((haystack) => haystack.includes(candidate)),
  );
}

function filterShortcutGroupsByPredicate(
  groups: readonly ShortcutGroup[],
  predicate: (item: ShortcutItem, group: ShortcutGroup) => boolean,
): ShortcutGroup[] {
  return groups.flatMap((group) => {
    const items = group.items.filter((item) => predicate(item, group));
    return items.length > 0 ? [{ ...group, items }] : [];
  });
}

export function filterShortcutGroups(
  groups: readonly ShortcutGroup[],
  query: string,
): ShortcutGroup[] {
  if (query.trim().length === 0) return [...groups];

  const candidates = normalizedShortcutQueryCandidates(query);
  if (candidates.length === 0) return [];

  const shortcutQuery = parseShortcutQuery(query);
  if (shortcutQuery) {
    return filterShortcutGroupsByPredicate(groups, (item) =>
      shortcutItemMatchesShortcutQuery(item, shortcutQuery),
    );
  }

  return filterShortcutGroupsByPredicate(groups, (item, group) =>
    shortcutItemMatches(item, group.title, query),
  );
}
