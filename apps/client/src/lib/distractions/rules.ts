import rawDistractionsCategoryDefinitions from "./categories.json";
import protectedDesktopApps from "./protected-desktop-apps.json";
import { PALETTE_SIZE, type EventColor } from "$lib/calendar/types";

export type DistractionsMode = "blacklist" | "whitelist";

export const DISTRACTIONS_CATEGORY_IDS = [
  "social-media",
  "streaming",
  "news",
  "sports",
  "nsfw",
  "gambling",
  "gaming",
  "shopping",
  "dating",
  "trading",
] as const;

export type DistractionsCategoryId = (typeof DISTRACTIONS_CATEGORY_IDS)[number];

interface DistractionsCategoryDefinition {
  id: DistractionsCategoryId;
  label: string;
  /** Whether the category blocks until the vault records a choice; native assembly reads the same file. */
  defaultEnabled: boolean;
  hosts: readonly string[];
  /** Hosts, with their subdomains, that the category never blocks. */
  allowedHosts: readonly string[];
  domainKeywords?: readonly string[];
  /** Harmless words that contain a domain keyword; they are ignored in the keyword search. */
  allowedDomainWords: readonly string[];
  /** Complete subreddit names, for words too common to search inside other names. */
  redditSubreddits: readonly string[];
  redditSubredditKeywords?: readonly string[];
}

const DISTRACTIONS_CATEGORY_ID_SET = new Set<string>(DISTRACTIONS_CATEGORY_IDS);

/** Whether `value` names a built-in category. */
export function isKnownDistractionsCategoryId(value: string): value is DistractionsCategoryId {
  return DISTRACTIONS_CATEGORY_ID_SET.has(value);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseCategoryStringList(
  value: unknown,
  categoryId: string,
  field: string,
): readonly string[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) {
    throw new Error(`Invalid distraction category ${categoryId}.${field}`);
  }
  const strings: string[] = [];
  for (const item of value) {
    if (typeof item !== "string" || item.trim() === "") {
      throw new Error(`Invalid distraction category ${categoryId}.${field}`);
    }
    strings.push(item);
  }
  return strings;
}

function loadDistractionsCategoryDefinitions(value: unknown): readonly DistractionsCategoryDefinition[] {
  if (!Array.isArray(value)) {
    throw new Error("Distractions category definitions must be an array");
  }
  const definitions: DistractionsCategoryDefinition[] = [];
  const seenIds = new Set<string>();
  for (const item of value) {
    if (!isRecord(item)) {
      throw new Error("Distractions category definitions must contain objects");
    }
    const id = item.id;
    const label = item.label;
    if (typeof id !== "string" || !isKnownDistractionsCategoryId(id)) {
      throw new Error("Distractions category definition has an unsupported id");
    }
    if (seenIds.has(id)) {
      throw new Error(`Duplicate distraction category id: ${id}`);
    }
    if (typeof label !== "string" || label.trim() === "") {
      throw new Error(`Distractions category ${id} has an invalid label`);
    }
    const defaultEnabled = item.defaultEnabled ?? true;
    if (typeof defaultEnabled !== "boolean") {
      throw new Error(`Distractions category ${id} has an invalid default`);
    }
    seenIds.add(id);
    definitions.push({
      id,
      label,
      defaultEnabled,
      hosts: parseCategoryStringList(item.hosts, id, "hosts"),
      allowedHosts: parseCategoryStringList(item.allowedHosts, id, "allowedHosts"),
      domainKeywords: parseCategoryStringList(item.domainKeywords, id, "domainKeywords"),
      allowedDomainWords: parseCategoryStringList(item.allowedDomainWords, id, "allowedDomainWords"),
      redditSubreddits: parseCategoryStringList(item.redditSubreddits, id, "redditSubreddits"),
      redditSubredditKeywords: parseCategoryStringList(
        item.redditSubredditKeywords,
        id,
        "redditSubredditKeywords",
      ),
    });
  }
  for (const id of DISTRACTIONS_CATEGORY_IDS) {
    if (!seenIds.has(id)) {
      throw new Error(`Missing distraction category id: ${id}`);
    }
  }
  return definitions;
}

export const DISTRACTIONS_CATEGORY_DEFINITIONS = loadDistractionsCategoryDefinitions(
  rawDistractionsCategoryDefinitions,
);

export interface DistractionsHostRule {
  host: string;
  enabled: boolean;
}

export interface DistractionsAppRule {
  /** Stored row identity that actions address; a synced row's identity can differ from its name. */
  identity: string;
  name: string;
  enabled: boolean;
  matchNames: string[];
}

export interface DistractionsMobileAppRule {
  name: string;
  packageName: string;
  enabled: boolean;
}

export interface DistractionsCategoryRule {
  id: DistractionsCategoryId;
  enabled: boolean;
}

/** Where an app of a list runs. */
export type DistractionsAppPlatform = "desktop" | "mobile";

/** An app of a custom category, or one that no category covers. */
export interface DistractionsListedApp {
  platform: DistractionsAppPlatform;
  /** The Android package, or the lowercase name of a desktop app. */
  identity: string;
  name: string;
  /** Process names of a desktop app. */
  matchNames: string[];
}

export interface DistractionsCustomCategory {
  id: string;
  name: string;
  enabled: boolean;
  hosts: DistractionsHostRule[];
  apps: DistractionsListedApp[];
}

export interface DistractionsDesktopConfig {
  enabled: boolean;
  blockDuringFocus: boolean;
  blockDuringShortBreaks: boolean;
  blockDuringLongBreaks: boolean;
  pauseDuringFocusPause: boolean;
  blockedApps: DistractionsAppRule[];
}

export interface DistractionsMobileConfig {
  enabled: boolean;
  blockDuringFocus: boolean;
  blockDuringShortBreaks: boolean;
  blockDuringLongBreaks: boolean;
  pauseDuringFocusPause: boolean;
  blockedApps: DistractionsMobileAppRule[];
}

export interface DistractionsLimitEntry {
  id: string;
  name: string | null;
  color?: EventColor | null;
  websiteHost: string | null;
  mobileAppName: string | null;
  mobileAppPackage?: string | null;
  desktopAppName: string | null;
  desktopAppMatchNames: string[];
}

export interface DistractionsUsageLimit {
  id: string;
  name: string;
  enabled: boolean;
  minutesPerDay: number | null;
  minutesPerWeek?: number | null;
  entries: DistractionsLimitEntry[];
  /** Built-in and custom categories whose sites and apps all count. */
  categories: string[];
  /**
   * The category that the limit belongs to, when it is the limit of a category. Such a limit shows the name of its
   * category and cannot be renamed, removed, or stop counting that category.
   */
  ownerCategory?: string | null;
}

export interface DistractionsUsageLimitsConfig {
  enabled: boolean;
  items: DistractionsUsageLimit[];
}

export interface DistractionsConfig {
  mode: DistractionsMode;
  enabled: boolean;
  blockDuringFocus: boolean;
  blockDuringShortBreaks: boolean;
  blockDuringLongBreaks: boolean;
  pauseDuringFocusPause: boolean;
  /** Categories of websites that blocking covers. */
  blockedCategories: DistractionsCategoryRule[];
  /** Categories of phone and desktop apps that blocking covers. */
  blockedAppCategories: DistractionsCategoryRule[];
  customCategoryStacks: DistractionsCustomCategory[];
  blockedHosts: DistractionsHostRule[];
  exceptionHosts: DistractionsHostRule[];
  /** Apps that stay open while a category that covers them is blocked. */
  exceptionApps: DistractionsListedApp[];
  allowedHosts: DistractionsHostRule[];
  mobile: DistractionsMobileConfig;
  desktop: DistractionsDesktopConfig;
  limits: DistractionsUsageLimitsConfig;
}

export type DistractionsLimitPeriod = "day" | "week";

export interface DistractionsLimitTotal {
  limitId: string;
  period?: DistractionsLimitPeriod;
  windowStartLocalDate?: string;
  windowEndLocalDate?: string;
  usedSeconds: number;
  limitSeconds: number;
  remainingSeconds: number;
  exhausted: boolean;
}

/** Where usage comes from: a site in a browser, an app on a phone, or an app on a computer. */
export type DistractionsUsageSourceType = "website" | "mobile-app" | "desktop-app";

/** Time that one website, phone app, or desktop app added to an entry or a category of a limit. */
export interface DistractionsLimitSourceTotal {
  sourceType: DistractionsUsageSourceType;
  /** The host, the Android package, or the desktop app name that the usage was recorded under. */
  sourceKey: string;
  usedSeconds: number;
}

export interface DistractionsDailyLimitEntryTotal {
  entryId: string;
  usedSeconds: number;
  /** The sources that used the most time; the rest only count in `usedSeconds`. */
  sources: DistractionsLimitSourceTotal[];
}

/** What the sites and apps of one category used of a limit, without the ones an entry of the limit names. */
export interface DistractionsLimitCategoryTotal {
  categoryId: string;
  usedSeconds: number;
  /** The sources that used the most time; the rest only count in `usedSeconds`. */
  sources: DistractionsLimitSourceTotal[];
}

function defaultCategoryRules(): DistractionsCategoryRule[] {
  return DISTRACTIONS_CATEGORY_DEFINITIONS.map((category) => ({
    id: category.id,
    enabled: category.defaultEnabled,
  }));
}

/** Every category blocks its apps until the vault records a choice, as the native defaults do. */
function defaultAppCategoryRules(): DistractionsCategoryRule[] {
  return DISTRACTIONS_CATEGORY_IDS.map((id) => ({ id, enabled: true }));
}

function defaultDesktopConfig(): DistractionsDesktopConfig {
  return {
    enabled: true,
    blockDuringFocus: true,
    blockDuringShortBreaks: true,
    blockDuringLongBreaks: true,
    pauseDuringFocusPause: true,
    blockedApps: [],
  };
}

function defaultMobileConfig(): DistractionsMobileConfig {
  return {
    enabled: true,
    blockDuringFocus: true,
    blockDuringShortBreaks: true,
    blockDuringLongBreaks: true,
    pauseDuringFocusPause: true,
    blockedApps: [],
  };
}

function defaultUsageLimitsConfig(): DistractionsUsageLimitsConfig {
  return {
    enabled: true,
    items: [],
  };
}

export const DEFAULT_DISTRACTIONS_CONFIG: DistractionsConfig = Object.freeze({
  mode: "blacklist",
  enabled: true,
  blockDuringFocus: true,
  blockDuringShortBreaks: true,
  blockDuringLongBreaks: true,
  pauseDuringFocusPause: true,
  blockedCategories: defaultCategoryRules(),
  blockedAppCategories: defaultAppCategoryRules(),
  customCategoryStacks: [],
  blockedHosts: [],
  exceptionHosts: [],
  exceptionApps: [],
  allowedHosts: [],
  mobile: defaultMobileConfig(),
  desktop: defaultDesktopConfig(),
  limits: defaultUsageLimitsConfig(),
});

export function getDistractionsCategoryDefinition(
  id: DistractionsCategoryId,
): DistractionsCategoryDefinition | undefined {
  return DISTRACTIONS_CATEGORY_DEFINITIONS.find((category) => category.id === id);
}

/** Lowercase names of desktop software that no rule may close, from the table the native rules read. */
const PROTECTED_DESKTOP_APP_KEYS: ReadonlySet<string> = new Set(
  [...protectedDesktopApps.appNames, ...protectedDesktopApps.processNames].map((name) => name.toLowerCase()),
);

/**
 * Whether a desktop app is protected, so the app picker leaves it out and its rule cannot be turned on.
 *
 * @param name Display or process name.
 */
export function isProtectedDistractionsDesktopAppName(name: string): boolean {
  return PROTECTED_DESKTOP_APP_KEYS.has(name.trim().replace(/\s+/g, " ").toLowerCase());
}

export function distractionsLimitEntryKey(entry: DistractionsLimitEntry): string {
  return entry.id;
}

/** A switch of the rules settings, as the native rule commands name it. */
export type DistractionsSettingFlag =
  | "enabled"
  | "blockDuringFocus"
  | "blockDuringShortBreaks"
  | "blockDuringLongBreaks"
  | "pauseDuringFocusPause"
  | "desktopEnabled"
  | "desktopBlockDuringFocus"
  | "desktopBlockDuringShortBreaks"
  | "desktopBlockDuringLongBreaks"
  | "desktopPauseDuringFocusPause"
  | "mobileEnabled"
  | "mobileBlockDuringFocus"
  | "mobileBlockDuringShortBreaks"
  | "mobileBlockDuringLongBreaks"
  | "mobilePauseDuringFocusPause"
  | "limitsEnabled";

/** A global host list. */
export type DistractionsHostList = "blocked" | "exception" | "allowed";

/** The rule a toggle or removal names. */
export type DistractionsRuleTarget =
  | { kind: "setting"; setting: DistractionsSettingFlag }
  | { kind: "category"; id: DistractionsCategoryId }
  | { kind: "appCategory"; id: DistractionsCategoryId }
  | { kind: "customCategory"; id: string }
  | { kind: "host"; list: DistractionsHostList; host: string }
  | { kind: "desktopApp"; identity: string }
  | { kind: "mobileApp"; packageName: string }
  | { kind: "exceptionApp"; platform: DistractionsAppPlatform; identity: string }
  | { kind: "usageLimit"; id: string };

/** Why the native rules refused an edit without changing anything. */
export const DISTRACTIONS_RULE_REFUSALS = [
  "missing",
  "invalid-target",
  "invalid-category",
  "invalid-name",
  "invalid-hosts",
  "duplicate-name",
  "invalid-app",
  "protected-source",
  "invalid-minutes",
  "invalid-budget",
  "invalid-sources",
  "duplicate-source",
  "too-large",
] as const;

export type DistractionsRuleRefusal = (typeof DISTRACTIONS_RULE_REFUSALS)[number];

/** Result of a native rule edit: the rules after it, or why nothing changed. */
export type DistractionsRulesEditOutcome =
  | { status: "saved"; config: DistractionsConfig }
  | { status: "refused"; reason: DistractionsRuleRefusal };

const DISTRACTIONS_SETTINGS_SHAPE = [
  "enabled",
  "blockDuringFocus",
  "blockDuringShortBreaks",
  "blockDuringLongBreaks",
  "pauseDuringFocusPause",
] as const;

function requireRecord(value: unknown, label: string): Record<string, unknown> {
  if (!isRecord(value)) throw new Error(`Invalid native Distractions ${label}`);
  return value;
}

function requireBooleans(record: Record<string, unknown>, keys: readonly string[], label: string): void {
  for (const key of keys) {
    if (typeof record[key] !== "boolean") throw new Error(`Invalid native Distractions ${label}.${key}`);
  }
}

function requireStrings(record: Record<string, unknown>, keys: readonly string[], label: string): void {
  for (const key of keys) {
    if (typeof record[key] !== "string") throw new Error(`Invalid native Distractions ${label}.${key}`);
  }
}

function parseRows<T>(value: unknown, label: string, parse: (row: Record<string, unknown>) => T): T[] {
  if (!Array.isArray(value)) throw new Error(`Invalid native Distractions ${label}`);
  return value.map((row) => parse(requireRecord(row, label)));
}

function parseNames(value: unknown, label: string): string[] {
  if (!Array.isArray(value) || !value.every((name) => typeof name === "string")) {
    throw new Error(`Invalid native Distractions ${label}`);
  }
  return value;
}

function parseOptionalText(value: unknown, label: string): string | null {
  if (value === null || typeof value === "string") return value;
  throw new Error(`Invalid native Distractions ${label}`);
}

function parseOptionalMinutes(value: unknown, label: string): number | null {
  if (value === null || (typeof value === "number" && Number.isInteger(value))) return value;
  throw new Error(`Invalid native Distractions ${label}`);
}

function parseHostRules(value: unknown, label: string): DistractionsHostRule[] {
  return parseRows(value, label, (row) => {
    requireStrings(row, ["host"], label);
    requireBooleans(row, ["enabled"], label);
    return { host: row.host as string, enabled: row.enabled as boolean };
  });
}

function parseCategoryRules(value: unknown, label: string): DistractionsCategoryRule[] {
  return parseRows(value, label, (row) => {
    requireBooleans(row, ["enabled"], label);
    if (typeof row.id !== "string" || !isKnownDistractionsCategoryId(row.id)) {
      throw new Error(`Invalid native Distractions ${label}.id`);
    }
    return { id: row.id, enabled: row.enabled as boolean };
  });
}

/** Apps with an empty identity are left out: no action can address them and enforcement skips them. */
function parseListedApps(value: unknown, label: string): DistractionsListedApp[] {
  return parseRows(value, label, (row): DistractionsListedApp => {
    requireStrings(row, ["identity", "name"], label);
    if (row.platform !== "desktop" && row.platform !== "mobile") {
      throw new Error(`Invalid native Distractions ${label}.platform`);
    }
    return {
      platform: row.platform,
      identity: row.identity as string,
      name: row.name as string,
      matchNames: parseNames(row.matchNames, `${label}.matchNames`),
    };
  }).filter((app) => app.identity !== "");
}

function parseCustomCategories(value: unknown): DistractionsCustomCategory[] {
  const label = "customCategoryStacks";
  return parseRows(value, label, (row) => {
    requireStrings(row, ["id", "name"], label);
    requireBooleans(row, ["enabled"], label);
    return {
      id: row.id as string,
      name: row.name as string,
      enabled: row.enabled as boolean,
      hosts: parseHostRules(row.hosts, `${label}.hosts`),
      apps: parseListedApps(row.apps, `${label}.apps`),
    };
  });
}

/** Desktop rows with an empty identity are left out: no action can address them and enforcement skips them. */
function parseDesktopAppRules(value: unknown): DistractionsAppRule[] {
  const label = "desktop.blockedApps";
  return parseRows(value, label, (row) => {
    requireStrings(row, ["identity", "name"], label);
    requireBooleans(row, ["enabled"], label);
    return {
      identity: row.identity as string,
      name: row.name as string,
      enabled: row.enabled as boolean,
      matchNames: parseNames(row.matchNames, `${label}.matchNames`),
    };
  }).filter((rule) => rule.identity !== "");
}

function parseMobileAppRules(value: unknown): DistractionsMobileAppRule[] {
  const label = "mobile.blockedApps";
  return parseRows(value, label, (row) => {
    requireStrings(row, ["name", "packageName"], label);
    requireBooleans(row, ["enabled"], label);
    return {
      name: row.name as string,
      packageName: row.packageName as string,
      enabled: row.enabled as boolean,
    };
  });
}

/** A color outside the palette shows as no color, because it is only decoration. */
function parseEntryColor(value: unknown): EventColor | null {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value < PALETTE_SIZE ? value : null;
}

function parseLimitEntries(value: unknown): DistractionsLimitEntry[] {
  const label = "limits.items.entries";
  return parseRows(value, label, (row) => {
    requireStrings(row, ["id"], label);
    return {
      id: row.id as string,
      name: parseOptionalText(row.name, `${label}.name`),
      color: parseEntryColor(row.color),
      websiteHost: parseOptionalText(row.websiteHost, `${label}.websiteHost`),
      mobileAppName: parseOptionalText(row.mobileAppName, `${label}.mobileAppName`),
      mobileAppPackage: parseOptionalText(row.mobileAppPackage, `${label}.mobileAppPackage`),
      desktopAppName: parseOptionalText(row.desktopAppName, `${label}.desktopAppName`),
      desktopAppMatchNames: parseNames(row.desktopAppMatchNames, `${label}.desktopAppMatchNames`),
    };
  });
}

function parseUsageLimits(value: unknown): DistractionsUsageLimit[] {
  const label = "limits.items";
  return parseRows(value, label, (row) => {
    requireStrings(row, ["id", "name"], label);
    requireBooleans(row, ["enabled"], label);
    return {
      id: row.id as string,
      name: row.name as string,
      enabled: row.enabled as boolean,
      minutesPerDay: parseOptionalMinutes(row.minutesPerDay, `${label}.minutesPerDay`),
      minutesPerWeek: parseOptionalMinutes(row.minutesPerWeek, `${label}.minutesPerWeek`),
      entries: parseLimitEntries(row.entries),
      categories: parseNames(row.categories, `${label}.categories`),
      ownerCategory: parseOptionalText(row.ownerCategory, `${label}.ownerCategory`),
    };
  });
}

type DistractionsSwitches = Record<(typeof DISTRACTIONS_SETTINGS_SHAPE)[number], boolean>;

function parseSwitches(record: Record<string, unknown>, label: string): DistractionsSwitches {
  requireBooleans(record, DISTRACTIONS_SETTINGS_SHAPE, label);
  return {
    enabled: record.enabled as boolean,
    blockDuringFocus: record.blockDuringFocus as boolean,
    blockDuringShortBreaks: record.blockDuringShortBreaks as boolean,
    blockDuringLongBreaks: record.blockDuringLongBreaks as boolean,
    pauseDuringFocusPause: record.pauseDuringFocusPause as boolean,
  };
}

/**
 * Validate the shape of the assembled rules a native command returned. The rules arrive normalized, so values are
 * kept as they are, and a broken response fails instead of silently showing defaults.
 *
 * @param value Untrusted command response.
 * @returns The rules.
 * @throws Error when a section, switch, or row is missing or has the wrong type.
 */
export function parseDistractionsConfig(value: unknown): DistractionsConfig {
  const record = requireRecord(value, "rules");
  if (record.mode !== "blacklist" && record.mode !== "whitelist") {
    throw new Error("Invalid native Distractions rules.mode");
  }
  const mobile = requireRecord(record.mobile, "mobile");
  const desktop = requireRecord(record.desktop, "desktop");
  const limits = requireRecord(record.limits, "limits");
  requireBooleans(limits, ["enabled"], "limits");
  return {
    mode: record.mode,
    ...parseSwitches(record, "rules"),
    blockedCategories: parseCategoryRules(record.blockedCategories, "blockedCategories"),
    blockedAppCategories: parseCategoryRules(record.blockedAppCategories, "blockedAppCategories"),
    customCategoryStacks: parseCustomCategories(record.customCategoryStacks),
    blockedHosts: parseHostRules(record.blockedHosts, "blockedHosts"),
    exceptionHosts: parseHostRules(record.exceptionHosts, "exceptionHosts"),
    exceptionApps: parseListedApps(record.exceptionApps, "exceptionApps"),
    allowedHosts: parseHostRules(record.allowedHosts, "allowedHosts"),
    mobile: { ...parseSwitches(mobile, "mobile"), blockedApps: parseMobileAppRules(mobile.blockedApps) },
    desktop: { ...parseSwitches(desktop, "desktop"), blockedApps: parseDesktopAppRules(desktop.blockedApps) },
    limits: { enabled: limits.enabled as boolean, items: parseUsageLimits(limits.items) },
  };
}

/**
 * Tell listed apps apart, since a phone app and a desktop app can share an identity.
 *
 * @param app App of a custom category or exception list.
 */
export function distractionsListedAppKey(app: Pick<DistractionsListedApp, "platform" | "identity">): string {
  return `${app.platform}:${app.identity.toLowerCase()}`;
}

function isDistractionsRuleRefusal(value: unknown): value is DistractionsRuleRefusal {
  return DISTRACTIONS_RULE_REFUSALS.some((refusal) => refusal === value);
}

/**
 * Validate the outcome of a native rule edit.
 *
 * @param value Untrusted command response.
 * @returns The saved rules or the refusal reason.
 * @throws Error when the status, rules, or reason is not valid.
 */
export function parseDistractionsRulesEditOutcome(value: unknown): DistractionsRulesEditOutcome {
  const record = requireRecord(value, "edit outcome");
  if (record.status === "saved") return { status: "saved", config: parseDistractionsConfig(record.config) };
  if (record.status === "refused" && isDistractionsRuleRefusal(record.reason)) {
    return { status: "refused", reason: record.reason };
  }
  throw new Error("Invalid native Distractions edit outcome");
}
