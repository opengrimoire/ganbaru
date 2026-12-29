import { invoke } from "@tauri-apps/api/core";
import {
  isKnownDistractionsCategoryId,
  parseDistractionsConfig,
  parseDistractionsRulesEditOutcome,
  type DistractionsCategoryId,
  type DistractionsConfig,
  type DistractionsDailyLimitEntryTotal,
  type DistractionsHostList,
  type DistractionsLimitCategoryTotal,
  type DistractionsLimitSourceTotal,
  type DistractionsLimitTotal,
  type DistractionsListedApp,
  type DistractionsMode,
  type DistractionsRuleTarget,
  type DistractionsRulesEditOutcome,
} from "$lib/distractions";
import type { EventColor } from "$lib/calendar/types";

/** A limit entry as the usage limit editor submits it; blank fields mean no source. */
export interface DistractionsUsageLimitEntryDraft {
  id: string;
  name: string;
  color?: EventColor | null;
  websiteHost: string;
  mobileAppName: string;
  mobileAppPackage: string;
  desktopAppName: string;
  desktopAppMatchNames: readonly string[];
}

/** A usage limit as the editor submits it. */
export interface DistractionsUsageLimitDraft {
  name: string;
  minutesPerDay: number | null;
  minutesPerWeek: number | null;
  entries: readonly DistractionsUsageLimitEntryDraft[];
  /** Built-in and custom categories whose sites and apps all count. */
  categories: readonly string[];
}

/** Read the rules of the active vault, assembled from SQLite. */
export async function loadDistractionsRules(): Promise<DistractionsConfig> {
  return parseDistractionsConfig(await invoke<unknown>("distractions_rules_load"));
}

async function editRules(command: string, args?: Record<string, unknown>): Promise<DistractionsRulesEditOutcome> {
  return parseDistractionsRulesEditOutcome(await invoke<unknown>(command, args));
}

/** Switch between blocking listed sites and allowing only listed sites. */
export function setDistractionsRulesMode(mode: DistractionsMode): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_set_mode", { mode });
}

/** Turn a setting or rule on or off; a rule that no longer exists is left alone. */
export function setDistractionsRuleEnabled(
  target: DistractionsRuleTarget,
  enabled: boolean,
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_set_enabled", { target, enabled });
}

/** List the hosts that typed or pasted text names, in order and without repeats. */
export async function parseDistractionsHostsText(text: string): Promise<string[]> {
  const hosts = await invoke<unknown>("distractions_hosts_parse", { text });
  if (!Array.isArray(hosts) || !hosts.every((host) => typeof host === "string")) {
    throw new Error("Invalid native Distractions hosts");
  }
  return hosts;
}

/** Add the hosts that each text names to a global list; hosts already listed keep their state. */
export function addDistractionsHosts(
  list: DistractionsHostList,
  hosts: readonly string[],
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_add_hosts", { list, hosts });
}

/** Block a desktop app under its display name and the process names it matches. */
export function addDistractionsDesktopApp(
  name: string,
  matchNames: readonly string[],
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_add_desktop_app", { name, matchNames });
}

/** Block an Android app by its package. */
export function addDistractionsMobileApp(name: string, packageName: string): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_add_mobile_app", { name, packageName });
}

/** An app a phone can open, which rules and limits name by its package. */
export interface DistractionsPhoneApp {
  name: string;
  packageName: string;
  /** Built-in category that covers the app. */
  category: DistractionsCategoryId | null;
}

/** A category this build does not know reads as no category. */
function parseAppCategory(value: unknown): DistractionsCategoryId | null {
  return typeof value === "string" && isKnownDistractionsCategoryId(value) ? value : null;
}

function parsePhoneApp(value: unknown): DistractionsPhoneApp {
  if (typeof value === "object" && value !== null && "name" in value && "packageName" in value
    && typeof value.name === "string" && typeof value.packageName === "string") {
    const category = "category" in value ? parseAppCategory(value.category) : null;
    return { name: value.name, packageName: value.packageName, category };
  }
  throw new Error("Invalid native Distractions phone app");
}

/** List the apps of this phone, or of the phones in sync on a computer, which is empty until a phone shares its own. */
export async function listDistractionsPhoneApps(): Promise<DistractionsPhoneApp[]> {
  const apps = await invoke<unknown>("distractions_device_apps_list");
  if (!Array.isArray(apps)) throw new Error("Invalid native Distractions phone apps");
  return apps.map(parsePhoneApp);
}

/** Remove a custom category, host, app, or usage limit. */
export function removeDistractionsRule(target: DistractionsRuleTarget): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_remove", { target });
}

/** Keep apps open while a category that covers them is blocked; apps already listed stay as they are. */
export function addDistractionsExceptionApps(
  apps: readonly DistractionsListedApp[],
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_add_exception_apps", { apps });
}

/** Create a custom category when `id` is null, otherwise rename it and replace its hosts and apps. */
export function saveDistractionsCustomCategory(
  id: string | null,
  name: string,
  hosts: readonly string[],
  apps: readonly DistractionsListedApp[],
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_save_custom_category", { id, name, hosts, apps });
}

/** Create a usage limit when `id` is null, otherwise replace its name, budget, entries, and categories. */
export function saveDistractionsUsageLimit(
  id: string | null,
  draft: DistractionsUsageLimitDraft,
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_save_usage_limit", { id, draft });
}

/** A category and the name of the limit it gets by default. */
export interface DistractionsCategoryLimitDraft {
  category: string;
  name: string;
}

/**
 * Give each named category a limit of its own, with a daily time and an optional weekly one, once per vault. A
 * category keeps the limit it has, and one whose limit was removed stays without it once sync published the removal.
 */
export function addDistractionsCategoryLimits(
  limits: readonly DistractionsCategoryLimitDraft[],
  minutesPerDay: number,
  minutesPerWeek: number | null,
): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_add_category_limits", { limits, minutesPerDay, minutesPerWeek });
}

/** Restore every default rule. */
export function resetDistractionsRules(): Promise<DistractionsRulesEditOutcome> {
  return editRules("distractions_rules_reset");
}

export interface DistractionsExtensionStatus {
  connected: boolean;
  lastSeenAt: string | null;
  lastMessageType: string | null;
  /** Whether the extension may use YouTube, or null while it has not reported it. */
  youtubeAccess: boolean | null;
  /** Whether the extension may use Spotify, or null while it has not reported it. */
  spotifyAccess: boolean | null;
  checkedAt: string;
  staleSeconds: number;
  reason: string | null;
}

export interface DistractionsDesktopAppCandidate {
  name: string;
  source: string;
  detail: string | null;
  processNames: string[];
  /** Built-in category that covers the app. */
  category: DistractionsCategoryId | null;
}

export interface DistractionsBudgetTotal extends DistractionsLimitTotal {
  period: "day" | "week";
  windowStartLocalDate: string;
  windowEndLocalDate: string;
  entries: DistractionsDailyLimitEntryTotal[];
  categories: DistractionsLimitCategoryTotal[];
}

export interface DistractionsUsageProjection {
  vaultId: string;
  localDate: string;
  weekStartLocalDate: string;
  updatedAt: string;
  totals: DistractionsBudgetTotal[];
  foregroundStatus: DistractionsForegroundDesktopAppStatus;
}

export interface DistractionsForegroundDesktopAppStatus {
  available: boolean;
  appName: string | null;
  processName: string | null;
  processId: number | null;
  matchNames: string[];
  reason: string | null;
}

export async function getDistractionsExtensionStatus(
  freshAfter?: string,
): Promise<DistractionsExtensionStatus> {
  return await invoke<DistractionsExtensionStatus>(
    "distractions_extension_status",
    { freshAfter: freshAfter ?? null },
  );
}

/** What the app prepared for the person to load the browser extension. */
export interface BrowserExtensionInstall {
  /** Folder the person loads as an unpacked extension. */
  extensionFolder: string;
  /** Names of the browsers on this computer that can connect. */
  browsers: string[];
}

function parseBrowserExtensionInstall(value: unknown): BrowserExtensionInstall {
  if (typeof value !== "object" || value === null) {
    throw new Error("Invalid browser extension install result");
  }
  const { extensionFolder, browsers } = value as Record<string, unknown>;
  if (
    typeof extensionFolder !== "string"
    || !Array.isArray(browsers)
    || !browsers.every((browser): browser is string => typeof browser === "string")
  ) {
    throw new Error("Invalid browser extension install result");
  }
  return { extensionFolder, browsers };
}

/** Places the browser extension on this computer and connects it to the installed browsers; safe to repeat. */
export async function installBrowserExtension(): Promise<BrowserExtensionInstall> {
  return parseBrowserExtensionInstall(await invoke<unknown>("distractions_install_browser_extension"));
}

/** Opens the folder that holds the browser extension folder in the file manager. */
export async function revealBrowserExtension(): Promise<void> {
  await invoke("distractions_reveal_browser_extension");
}

export async function listDistractionsDesktopApps(): Promise<DistractionsDesktopAppCandidate[]> {
  const apps = await invoke<DistractionsDesktopAppCandidate[]>("distractions_list_desktop_apps");
  return apps.map((app) => ({ ...app, category: parseAppCategory(app.category) }));
}

/** Validate compact native budgets and their complete source allocation before rendering. */
export function parseDistractionsUsageProjection(value: unknown): DistractionsUsageProjection {
  function object(value: unknown): Record<string, unknown> {
    if (typeof value !== "object" || value === null || Array.isArray(value)) {
      throw new Error("Invalid native Distractions usage object");
    }
    return value as Record<string, unknown>;
  }
  function text(value: unknown, limit: number): string {
    if (typeof value !== "string" || !value.trim() || value.length > limit) {
      throw new Error("Invalid native Distractions usage text");
    }
    return value;
  }
  function id(value: unknown): string {
    const result = text(value, 80);
    if (!/^[a-z0-9][a-z0-9_-]*$/iu.test(result)) throw new Error("Invalid native usage identity");
    return result;
  }
  function date(value: unknown): string {
    const result = text(value, 10);
    const timestamp = Date.parse(`${result}T00:00:00Z`);
    if (!/^\d{4}-\d{2}-\d{2}$/u.test(result) || result.startsWith("0000")
      || !Number.isFinite(timestamp) || new Date(timestamp).toISOString().slice(0, 10) !== result) {
      throw new Error("Invalid native usage date");
    }
    return result;
  }
  function seconds(value: unknown): number {
    if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
      throw new Error("Invalid native usage seconds");
    }
    return value;
  }
  const row = object(value);
  const localDate = date(row.localDate);
  const weekStartLocalDate = date(row.weekStartLocalDate);
  const day = new Date(`${localDate}T00:00:00Z`);
  day.setUTCDate(day.getUTCDate() - (day.getUTCDay() + 6) % 7);
  if (day.toISOString().slice(0, 10) !== weekStartLocalDate) throw new Error("Invalid native usage week");
  const updatedAt = text(row.updatedAt, 40);
  if (!Number.isFinite(Date.parse(updatedAt))) throw new Error("Invalid native usage timestamp");
  if (!Array.isArray(row.totals) || row.totals.length > 512) throw new Error("Native usage budgets exceed their limit");
  const budgetIds = new Set<string>();
  let entryCount = 0;
  const totals = row.totals.map((value): DistractionsBudgetTotal => {
    const total = object(value);
    const limitId = id(total.limitId);
    const period = total.period;
    if (period !== "day" && period !== "week") throw new Error("Invalid native usage period");
    const key = `${limitId}:${period}`;
    if (budgetIds.has(key)) throw new Error("Duplicate native usage budget");
    budgetIds.add(key);
    const windowStartLocalDate = date(total.windowStartLocalDate);
    const windowEndLocalDate = date(total.windowEndLocalDate);
    if (windowStartLocalDate !== (period === "day" ? localDate : weekStartLocalDate)
      || windowEndLocalDate !== localDate) throw new Error("Invalid native usage window");
    const usedSeconds = seconds(total.usedSeconds);
    const limitSeconds = seconds(total.limitSeconds);
    const remainingSeconds = seconds(total.remainingSeconds);
    if (limitSeconds < 60 || limitSeconds > (period === "day" ? 86_400 : 604_800)
      || limitSeconds % 60 !== 0 || remainingSeconds !== Math.max(0, limitSeconds - usedSeconds)
      || total.exhausted !== (usedSeconds >= limitSeconds)) throw new Error("Inconsistent native usage budget");
    if (!Array.isArray(total.entries) || !Array.isArray(total.categories) || total.categories.length > 64
      || total.entries.length + total.categories.length === 0 || total.entries.length > 2_000) {
      throw new Error("Invalid native usage entry count");
    }
    const entryIds = new Set<string>();
    let allocated = 0;
    function allocate(value: unknown): number {
      const used = seconds(value);
      allocated += used;
      if (!Number.isSafeInteger(allocated)) throw new Error("Native usage allocation exceeds its integer limit");
      return used;
    }
    function sources(value: unknown, usedSeconds: number): DistractionsLimitSourceTotal[] {
      if (!Array.isArray(value) || value.length > 12) throw new Error("Invalid native usage source count");
      const keys = new Set<string>();
      let listed = 0;
      const result = value.map((value): DistractionsLimitSourceTotal => {
        const source = object(value);
        const sourceType = source.sourceType;
        if (sourceType !== "website" && sourceType !== "mobile-app" && sourceType !== "desktop-app") {
          throw new Error("Invalid native usage source type");
        }
        const sourceKey = text(source.sourceKey, 512);
        if (keys.has(`${sourceType}:${sourceKey}`)) throw new Error("Duplicate native usage source");
        keys.add(`${sourceType}:${sourceKey}`);
        const used = seconds(source.usedSeconds);
        listed += used;
        return { sourceType, sourceKey, usedSeconds: used };
      });
      if (listed > usedSeconds) throw new Error("Native usage sources exceed their total");
      return result;
    }
    const entries = total.entries.map((value): DistractionsDailyLimitEntryTotal => {
      entryCount += 1;
      if (entryCount > 4_000) throw new Error("Native usage entries exceed their limit");
      const entry = object(value);
      const entryId = id(entry.entryId);
      if (entryIds.has(entryId)) throw new Error("Duplicate native usage entry");
      entryIds.add(entryId);
      const used = allocate(entry.usedSeconds);
      return { entryId, usedSeconds: used, sources: sources(entry.sources, used) };
    });
    const categoryIds = new Set<string>();
    const categories = total.categories.map((value): DistractionsLimitCategoryTotal => {
      const category = object(value);
      const categoryId = id(category.categoryId);
      if (categoryIds.has(categoryId)) throw new Error("Duplicate native usage category");
      categoryIds.add(categoryId);
      const used = allocate(category.usedSeconds);
      return { categoryId, usedSeconds: used, sources: sources(category.sources, used) };
    });
    if (allocated !== usedSeconds) throw new Error("Native usage entries do not match their total");
    return { limitId, period, windowStartLocalDate, windowEndLocalDate, usedSeconds,
      limitSeconds, remainingSeconds, exhausted: usedSeconds >= limitSeconds, entries, categories };
  });
  const observed = object(row.foregroundStatus);
  const nullableText = (value: unknown): string | null => value === null ? null : text(value, 512);
  if (typeof observed.available !== "boolean" || !Array.isArray(observed.matchNames)
    || observed.matchNames.length > 64 || (observed.processId !== null
      && (typeof observed.processId !== "number" || !Number.isSafeInteger(observed.processId)
        || observed.processId <= 0 || observed.processId > 4_294_967_295))) {
    throw new Error("Invalid native foreground status");
  }
  const foregroundStatus: DistractionsForegroundDesktopAppStatus = {
    available: observed.available, appName: nullableText(observed.appName),
    processName: nullableText(observed.processName), processId: observed.processId,
    matchNames: observed.matchNames.map((name) => text(name, 512)),
    reason: nullableText(observed.reason),
  };
  if ((foregroundStatus.available && foregroundStatus.appName === null)
    || (!foregroundStatus.available && (foregroundStatus.appName !== null
      || foregroundStatus.processName !== null || foregroundStatus.processId !== null
      || foregroundStatus.matchNames.length !== 0))) {
    throw new Error("Inconsistent native foreground availability");
  }
  return { vaultId: text(row.vaultId, 1_024), localDate, weekStartLocalDate, updatedAt, totals, foregroundStatus };
}

/** Read native totals without sending frontend budgets, clock values, or exhaustion decisions. */
export async function loadDistractionsUsageProjection(): Promise<DistractionsUsageProjection> {
  const command = typeof __GANBARU_BUILD_PLATFORM__ !== "undefined" && __GANBARU_BUILD_PLATFORM__ === "android"
    ? "distractions_mobile_load_usage_projection" : "distractions_load_usage_projection";
  return parseDistractionsUsageProjection(await invoke<unknown>(command));
}
