import type { DistractionsUsageLimitDraft, DistractionsUsageLimitEntryDraft } from "$lib/api/distractions";
import type { EventColor } from "$lib/calendar/types";
import { desktopAppIdentity } from "./app-choices";
import {
  distractionsListedAppKey,
  type DistractionsLimitEntry,
  type DistractionsListedApp,
  type DistractionsUsageLimit,
} from "./rules";
import { DISTRACTIONS_SOURCE_COLOR_ORDER, distractionsSourceColor } from "./source-colors";

const ENTRY_ID_SUFFIX_LENGTH = 12;

/** The entries of a stored limit as a form edits them, with a color for each one that has none. */
export function distractionsLimitEntryDrafts(
  entries: readonly DistractionsLimitEntry[],
): DistractionsUsageLimitEntryDraft[] {
  return entries.map((entry, index) => ({
    id: entry.id,
    name: entry.name ?? "",
    color: entry.color ?? distractionsSourceColor(index),
    websiteHost: entry.websiteHost ?? "",
    mobileAppName: entry.mobileAppName ?? "",
    mobileAppPackage: entry.mobileAppPackage ?? "",
    desktopAppName: entry.desktopAppName ?? "",
    desktopAppMatchNames: entry.desktopAppMatchNames,
  }));
}

/** A stored limit as a form submits it when nothing changed. */
export function distractionsLimitDraft(limit: DistractionsUsageLimit): DistractionsUsageLimitDraft {
  return {
    name: limit.name,
    minutesPerDay: limit.minutesPerDay,
    minutesPerWeek: limit.minutesPerWeek ?? null,
    entries: distractionsLimitEntryDrafts(limit.entries),
    categories: limit.categories,
  };
}

/** An entry without a source, in the first color that `entries` do not use yet. */
export function emptyDistractionsLimitEntryDraft(
  entries: readonly DistractionsUsageLimitEntryDraft[],
): DistractionsUsageLimitEntryDraft {
  return {
    id: `entry-${crypto.randomUUID().replace(/-/g, "").slice(0, ENTRY_ID_SUFFIX_LENGTH)}`,
    name: "",
    color: nextSourceColor(entries),
    websiteHost: "",
    mobileAppName: "",
    mobileAppPackage: "",
    desktopAppName: "",
    desktopAppMatchNames: [],
  };
}

/** Whether the entry names a website or an app. */
export function distractionsLimitEntryHasSource(entry: DistractionsUsageLimitEntryDraft): boolean {
  return entry.websiteHost.trim() !== "" || entry.mobileAppName.trim() !== "" || entry.desktopAppName.trim() !== "";
}

/** The apps that the entries count, phone app before desktop app where one entry has both. */
export function distractionsLimitEntryApps(
  entries: readonly DistractionsUsageLimitEntryDraft[],
): DistractionsListedApp[] {
  return entries.flatMap((entry) => {
    const apps: DistractionsListedApp[] = [];
    if (entry.mobileAppName.trim()) {
      apps.push({
        platform: "mobile",
        identity: entry.mobileAppPackage.trim() || entry.mobileAppName.trim(),
        name: entry.mobileAppName,
        matchNames: [],
      });
    }
    if (entry.desktopAppName.trim()) {
      apps.push({
        platform: "desktop",
        identity: desktopAppIdentity(entry.desktopAppName),
        name: entry.desktopAppName,
        matchNames: [...entry.desktopAppMatchNames],
      });
    }
    return apps;
  });
}

/**
 * The entries with `app` counted or not. An added app gets an entry of its own, and an entry that loses its last source
 * goes away.
 */
export function withDistractionsLimitApp(
  entries: readonly DistractionsUsageLimitEntryDraft[],
  app: DistractionsListedApp,
  counted: boolean,
): DistractionsUsageLimitEntryDraft[] {
  const key = distractionsListedAppKey(app);
  const counts = (entry: DistractionsUsageLimitEntryDraft): boolean =>
    distractionsLimitEntryApps([entry]).some((other) => distractionsListedAppKey(other) === key);
  if (counted) {
    if (entries.some(counts)) return [...entries];
    const added = emptyDistractionsLimitEntryDraft(entries);
    return [
      ...entries,
      app.platform === "mobile"
        ? { ...added, mobileAppName: app.name, mobileAppPackage: app.identity }
        : { ...added, desktopAppName: app.name, desktopAppMatchNames: app.matchNames },
    ];
  }
  return entries
    .map((entry) => {
      if (!counts(entry)) return entry;
      return app.platform === "mobile"
        ? { ...entry, mobileAppName: "", mobileAppPackage: "" }
        : { ...entry, desktopAppName: "", desktopAppMatchNames: [] };
    })
    .filter(distractionsLimitEntryHasSource);
}

/** The entries with each website of `hosts` that they do not count yet in an entry of its own. */
export function withDistractionsLimitWebsites(
  entries: readonly DistractionsUsageLimitEntryDraft[],
  hosts: readonly string[],
): DistractionsUsageLimitEntryDraft[] {
  return hosts.reduce<DistractionsUsageLimitEntryDraft[]>(
    (current, host) => current.some((entry) => entry.websiteHost === host)
      ? current
      : [...current, { ...emptyDistractionsLimitEntryDraft(current), websiteHost: host }],
    [...entries],
  );
}

/** The entries without the website `host`; an entry that loses its last source goes away. */
export function withoutDistractionsLimitWebsite(
  entries: readonly DistractionsUsageLimitEntryDraft[],
  host: string,
): DistractionsUsageLimitEntryDraft[] {
  return entries
    .map((entry) => entry.websiteHost === host ? { ...entry, websiteHost: "" } : entry)
    .filter(distractionsLimitEntryHasSource);
}

/** What to call a counted source, or `null` when it has nothing to name it by. */
export function distractionsLimitEntryName(entry: DistractionsLimitEntry): string | null {
  return entry.name
    ?? entry.mobileAppName
    ?? entry.desktopAppName
    ?? (entry.websiteHost ? websiteDisplayName(entry.websiteHost) : null);
}

function websiteDisplayName(host: string): string {
  const firstLabel = host.replace(/^www\./, "").split(".", 1)[0] ?? host;
  return `${firstLabel.charAt(0).toUpperCase()}${firstLabel.slice(1)}`;
}

function nextSourceColor(entries: readonly DistractionsUsageLimitEntryDraft[]): EventColor {
  const used = new Set(entries.map((entry) => entry.color));
  return DISTRACTIONS_SOURCE_COLOR_ORDER.find((color) => !used.has(color)) ?? distractionsSourceColor(entries.length);
}
