import type { DistractionsDesktopAppCandidate, DistractionsPhoneApp } from "$lib/api/distractions";
import {
  distractionsListedAppKey,
  isProtectedDistractionsDesktopAppName,
  type DistractionsAppRule,
  type DistractionsCategoryId,
  type DistractionsListedApp,
  type DistractionsMobileAppRule,
} from "./rules";

/** An installed or chosen app that a picker offers. */
export interface DistractionsAppChoice extends DistractionsListedApp {
  /** Built-in category that already covers the app. */
  category: DistractionsCategoryId | null;
}

/** The choices for the apps of the phones in sync. */
export function phoneAppChoices(apps: readonly DistractionsPhoneApp[]): DistractionsAppChoice[] {
  return apps.map((app) => ({
    platform: "mobile",
    identity: app.packageName,
    name: app.name,
    matchNames: [],
    category: app.category,
  }));
}

/** The identity that a desktop app has in every list, so a rule and an installed app with one name match. */
export function desktopAppIdentity(name: string): string {
  return name.trim().toLowerCase();
}

/** The choices for the apps of this computer, without the ones Ganbaru never closes. */
export function desktopAppChoices(apps: readonly DistractionsDesktopAppCandidate[]): DistractionsAppChoice[] {
  return apps
    .filter((app) => !isProtectedDistractionsDesktopAppName(app.name)
      && !app.processNames.some(isProtectedDistractionsDesktopAppName))
    .map((app) => ({
      platform: "desktop",
      identity: desktopAppIdentity(app.name),
      name: app.name.trim(),
      matchNames: [...app.processNames],
      category: app.category,
    }));
}

/**
 * The rows of a picker: the apps in `chosen` first, also when they are not installed anymore, and then the rest by name.
 *
 * @param installed - The apps the picker found.
 * @param chosen - The apps that were chosen when the picker opened, so rows keep their place while the person taps.
 * @param query - Text to look for in the names.
 * @returns Each app once.
 */
export function distractionsAppPickerRows(
  installed: readonly DistractionsAppChoice[],
  chosen: readonly DistractionsListedApp[],
  query: string,
): DistractionsAppChoice[] {
  const installedByKey = new Map(installed.map((app) => [distractionsListedAppKey(app), app]));
  const chosenRows = new Map(chosen.map((app) => {
    const key = distractionsListedAppKey(app);
    return [key, installedByKey.get(key) ?? { ...app, category: null }];
  }));
  const text = query.trim().toLowerCase();
  const byName = (left: DistractionsAppChoice, right: DistractionsAppChoice): number =>
    left.name.localeCompare(right.name);
  const rest = [...installedByKey].filter(([key]) => !chosenRows.has(key)).map(([, app]) => app);
  return [...[...chosenRows.values()].sort(byName), ...rest.sort(byName)]
    .filter((app) => app.name.toLowerCase().includes(text));
}

/**
 * The names of the apps that each built-in category covers, by name.
 *
 * @param choices - The installed apps.
 * @returns The names by category, without the categories that cover none of the apps.
 */
export function distractionsAppNamesByCategory(
  choices: readonly DistractionsAppChoice[],
): ReadonlyMap<DistractionsCategoryId, readonly string[]> {
  const names = new Map<DistractionsCategoryId, string[]>();
  for (const { category, name } of choices) {
    if (category === null) continue;
    const covered = names.get(category);
    if (covered) covered.push(name);
    else names.set(category, [name]);
  }
  for (const covered of names.values()) covered.sort((left, right) => left.localeCompare(right));
  return names;
}

/** The apps that the blocked lists of the phone and the computer block now, as one list with the phone apps first. */
export function distractionsBlockedAppList(
  phoneRules: readonly DistractionsMobileAppRule[],
  desktopRules: readonly DistractionsAppRule[],
): DistractionsListedApp[] {
  return [
    ...phoneRules.filter((rule) => rule.enabled).map((rule): DistractionsListedApp => ({
      platform: "mobile",
      identity: rule.packageName,
      name: rule.name,
      matchNames: [],
    })),
    ...desktopRules.filter((rule) => rule.enabled).map((rule): DistractionsListedApp => ({
      platform: "desktop",
      identity: desktopAppIdentity(rule.name),
      name: rule.name,
      matchNames: rule.matchNames,
    })),
  ];
}

/** `choice` as the list of a category or of the exceptions stores it. */
export function distractionsListedAppFrom(choice: DistractionsAppChoice): DistractionsListedApp {
  const { platform, identity, name, matchNames } = choice;
  return { platform, identity, name, matchNames };
}

/**
 * `apps` with `app` added at the end or removed.
 *
 * @param apps - The current list.
 * @param app - The app that changes.
 * @param listed - Whether the result holds the app.
 * @returns A new list.
 */
export function withDistractionsListedApp(
  apps: readonly DistractionsListedApp[],
  app: DistractionsListedApp,
  listed: boolean,
): DistractionsListedApp[] {
  const key = distractionsListedAppKey(app);
  const others = apps.filter((candidate) => distractionsListedAppKey(candidate) !== key);
  return listed ? [...others, app] : others;
}
