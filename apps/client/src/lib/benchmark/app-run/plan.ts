/**
 * Pure parts of the measured app run driver: the plan the native claim returns, the tour order,
 * and the keyboard events that toggle title bar panels the way their shortcuts do.
 */
import { SHORTCUT_MODIFIER_TOKEN, isApplePlatform } from "$lib/keyboard-shortcuts";
import type { View } from "$lib/navigation";
import type { SectionId } from "$lib/settings/types";

/**
 * What one round of a run visits: every surface, or only the four main views with one opened row
 * each, which every app of a comparison has.
 */
export type AppRunTour = "full" | "reduced";

/** Waits and step counts the app run script chose, as `benchmark_app_run_claim` returns them. */
export interface AppRunPlan {
  tour: AppRunTour;
  sampleHoldMs: number;
  tourStepMs: number;
  calendarWeekSteps: number;
  calendarSettleMs: number;
  /** How many projects, Notes pages, and Chat channels each round opens, when there are that many. */
  visitedItems: number;
  /** How often the whole round of use runs. */
  rounds: number;
  /** Wait after each round before its memory sample, when the round repeats. */
  roundSettleMs: number;
}

/** Content a round opens one after another inside its view. */
export type VisitedKind = "projects" | "notes pages" | "chat channels";

/** Phases the script samples memory at; the driver holds still for `sampleHoldMs` after each. */
export type SampledAppRunPhase =
  | "launched"
  | `view ${View}`
  | "calendar-before"
  | "calendar-after"
  | VisitedKind
  | "toured"
  | `round ${number}`;

/** Phase the driver reports when it stops, or when it fails. */
export type FinalAppRunPhase = "idle" | "failed";

/** One stop of the tour. */
export type AppRunTourStep =
  | { kind: "view"; view: View }
  | { kind: "panel"; shortcut: string }
  | { kind: "settings"; section: SectionId };

/** Where a view stands between opening and showing its data. */
export type ViewLoad =
  | { phase: "loading"; waiting?: string }
  | { phase: "failed"; error: string }
  | { phase: "loaded"; items: number };

/** The Notes store fields that tell its load state. */
export interface NotesLoadFields {
  loaded: boolean;
  loading: boolean;
  loadError: string | null;
  navigationPages: readonly unknown[];
}

/** The Chat store fields that tell its load state and the shown channel's. */
export interface ChatLoadFields {
  loaded: boolean;
  loading: boolean;
  error: string | null;
  channelMessagesLoading: boolean;
  channelMessagesError: string | null;
  channelMessages: readonly unknown[];
}

/** Where Notes stands; its items are the pages of its navigation. */
export function notesViewLoad(notes: NotesLoadFields): ViewLoad {
  if (notes.loadError !== null) return { phase: "failed", error: notes.loadError };
  if (!notes.loaded || notes.loading) return { phase: "loading" };
  return { phase: "loaded", items: notes.navigationPages.length };
}

/** Where Chat stands; its items are the messages of the shown channel. */
export function chatViewLoad(chat: ChatLoadFields): ViewLoad {
  const error = chat.error ?? chat.channelMessagesError;
  if (error !== null) return { phase: "failed", error };
  const waiting = [
    !chat.loaded && "not loaded",
    chat.loading && "Chat loading",
    chat.channelMessagesLoading && "channel messages loading",
  ].filter((reason) => reason !== false);
  if (waiting.length > 0) return { phase: "loading", waiting: waiting.join(", ") };
  return { phase: "loaded", items: chat.channelMessages.length };
}

/** A surface the tour leaves out, with the reason. */
export interface TourExclusion {
  surface: string;
  reason: string;
}

/**
 * Settings sections the tour never opens. A measured run must stay on loopback, and the app run
 * script fails on any socket that does not.
 */
export const EXCLUDED_SETTINGS_SECTIONS: Readonly<Partial<Record<SectionId, string>>> = {
  profile:
    "Its contact card asks for this person's signed card, which starts the LAN listener the card names on every "
    + "local address and looks up the routed source address with a UDP connect to 192.0.2.1:9.",
};

/** Every surface the tour leaves out on purpose. */
export const TOUR_EXCLUSIONS: readonly TourExclusion[] = [
  ...Object.entries(EXCLUDED_SETTINGS_SECTIONS).map(([section, reason]) => ({ surface: `settings ${section}`, reason })),
  { surface: "add device onboarding", reason: "It creates a pairing invitation, which starts the same LAN listener." },
  { surface: "theme picker", reason: "Its shortcut only opens it, so the tour could not close it." },
  { surface: "Focus menu", reason: "It has no shortcut." },
];

/** What the reduced tour leaves out. */
const REDUCED_TOUR_EXCLUSIONS: readonly TourExclusion[] = [
  { surface: "title bar panels", reason: "The reduced tour opens only the four main views." },
  { surface: "settings", reason: "The reduced tour opens only the four main views." },
];

/** Every surface `tour` leaves out on purpose. */
export function tourExclusions(tour: AppRunTour): readonly TourExclusion[] {
  return tour === "full" ? TOUR_EXCLUSIONS : REDUCED_TOUR_EXCLUSIONS;
}

/** Main views of the reduced tour, in the order every app opens them. */
const REDUCED_TOUR_VIEWS = ["calendar", "notes", "chat", "projects"] as const satisfies readonly View[];

/** The main views `tour` opens, of the ones this platform has. */
export function tourViews(tour: AppRunTour, available: readonly View[]): readonly View[] {
  return tour === "full" ? available : REDUCED_TOUR_VIEWS.filter((view) => available.includes(view));
}

/** The sections the tour opens, in their given order. */
export function tourSettingsSections(sections: readonly SectionId[]): SectionId[] {
  return sections.filter((section) => EXCLUDED_SETTINGS_SECTIONS[section] === undefined);
}

const TOURS: readonly unknown[] = ["full", "reduced"] satisfies readonly AppRunTour[];

const PLAN_KEYS = [
  "sampleHoldMs",
  "tourStepMs",
  "calendarWeekSteps",
  "calendarSettleMs",
  "visitedItems",
  "rounds",
  "roundSettleMs",
] as const;

function isTour(value: unknown): value is AppRunTour {
  return TOURS.includes(value);
}

/**
 * Validates the plan the native claim returned.
 *
 * @param value Untrusted claim result.
 * @returns The plan with a known tour and every other field a non-negative integer.
 * @throws Error naming the first unknown, missing, or invalid field.
 */
export function parseAppRunPlan(value: unknown): AppRunPlan {
  if (typeof value !== "object" || value === null) throw new Error("app run plan is not an object");
  const record = value as Record<string, unknown>;
  const known: readonly string[] = ["tour", ...PLAN_KEYS];
  const unknown = Object.keys(record).find((key) => !known.includes(key));
  if (unknown !== undefined) throw new Error(`app run plan has an unknown field ${unknown}`);
  const { tour } = record;
  if (!isTour(tour)) throw new Error("app run plan tour is not full or reduced");
  const plan: Partial<AppRunPlan> = { tour };
  for (const key of PLAN_KEYS) {
    const field = record[key];
    if (typeof field !== "number" || !Number.isSafeInteger(field) || field < 0) {
      throw new Error(`app run plan ${key} is not a non-negative integer`);
    }
    plan[key] = field;
  }
  return plan as AppRunPlan;
}

/**
 * The rows a round opens: the first `count` by id, so every round and every run opens the same
 * ones whatever order a list shows, and all of them when there are fewer.
 */
export function visitedRows<Row extends { id: string }>(rows: readonly Row[], count: number): Row[] {
  return [...rows].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)).slice(0, count);
}

/**
 * Tour order: every available main view, then each title bar panel opened and closed through its
 * shortcut, then every Settings section, ending back on Calendar for the held navigation.
 *
 * @param views Main views available on this platform, in their navigation order.
 * @param panelShortcuts Written shortcuts of the title bar panels, such as `Mod + Shift + Q`.
 * @param sections Settings sections in their sidebar order.
 */
export function appRunTourSteps(
  views: readonly View[],
  panelShortcuts: readonly string[],
  sections: readonly SectionId[],
): AppRunTourStep[] {
  const steps: AppRunTourStep[] = views.map((view) => ({ kind: "view", view }));
  for (const shortcut of panelShortcuts) steps.push({ kind: "panel", shortcut });
  for (const section of sections) steps.push({ kind: "settings", section });
  if (views.includes("calendar")) steps.push({ kind: "view", view: "calendar" });
  return steps;
}

/**
 * Keyboard event fields for a written shortcut such as `Mod + Shift + Q`, with the platform's
 * modifier key, so dispatching it runs the same handler a key press runs.
 *
 * @param shortcut Written shortcut with `+` separated parts.
 * @param platform Platform string the shortcut matcher reads.
 * @throws Error when a part is not a modifier and the shortcut has no single key.
 */
export function shortcutKeyboardEventInit(shortcut: string, platform: string): KeyboardEventInit {
  const parts = shortcut.split("+").map((part) => part.trim()).filter((part) => part.length > 0);
  const key = parts.at(-1);
  if (key === undefined) throw new Error(`shortcut ${shortcut} has no key`);
  const init: KeyboardEventInit = {
    key: key.length === 1 ? key.toLowerCase() : key,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    bubbles: true,
    cancelable: true,
  };
  for (const modifier of parts.slice(0, -1)) {
    if (modifier === SHORTCUT_MODIFIER_TOKEN) {
      if (isApplePlatform(platform)) init.metaKey = true;
      else init.ctrlKey = true;
    } else if (modifier === "Shift") {
      init.shiftKey = true;
    } else if (modifier === "Alt") {
      init.altKey = true;
    } else {
      throw new Error(`shortcut ${shortcut} has an unknown modifier ${modifier}`);
    }
  }
  return init;
}
