import {
  DEFAULT_DISTRACTIONS_CONFIG,
  isProtectedDistractionsDesktopAppName,
  distractionsEditProblem,
  type DistractionsEditProblem,
  type DistractionsAppPlatform,
  type DistractionsAppRule,
  type DistractionsCategoryId,
  type DistractionsCategoryRule,
  type DistractionsConfig,
  type DistractionsCustomCategory,
  type DistractionsLimitPeriod,
  type DistractionsDesktopConfig,
  type DistractionsHostList,
  type DistractionsHostRule,
  type DistractionsListedApp,
  type DistractionsMobileAppRule,
  type DistractionsMobileConfig,
  type DistractionsMode,
  type DistractionsRuleTarget,
  type DistractionsRulesEditOutcome,
  type DistractionsSettingFlag,
  type DistractionsUsageLimit,
} from "$lib/distractions";
import {
  addDistractionsCategoryLimits,
  addDistractionsDesktopApp,
  addDistractionsExceptionApps,
  addDistractionsHosts,
  addDistractionsMobileApp,
  loadDistractionsRules,
  removeDistractionsRule,
  resetDistractionsRules,
  saveDistractionsCustomCategory,
  saveDistractionsUsageLimit,
  setDistractionsRuleEnabled,
  setDistractionsRulesMode,
  type DistractionsCategoryLimitDraft,
  type DistractionsUsageLimitDraft,
} from "$lib/api/distractions";
import { listenSyncApplied } from "$lib/api/sync";
import { publishMobileDistractionsConfig } from "$lib/scheduling/mobile-distractions";
import { createVaultChangeChannel } from "$lib/windows/vault-change-channel";

export type { DistractionsUsageLimitDraft, DistractionsUsageLimitEntryDraft } from "$lib/api/distractions";

/** Change key other windows receive after a rule edit; the whole rule set reloads. */
const RULES_CHANGE_KEY = "rules";

/** Sync applied topic and tables that carry distraction rules. */
const RULES_SYNC_TABLES: ReadonlySet<string> = new Set([
  "distractions_rules",
  "distractions_settings",
  "distractions_category_rules",
  "distractions_app_category_rules",
  "distractions_app_list_rules",
  "distractions_custom_categories",
  "distractions_host_rules",
  "distractions_app_rules",
  "distractions_usage_limits",
  "distractions_usage_limit_entries",
  "distractions_usage_limit_categories",
]);

/** An own copy of the defaults: reactive state cannot wrap the frozen shared object. */
function defaultRules(): DistractionsConfig {
  return structuredClone(DEFAULT_DISTRACTIONS_CONFIG);
}

let config = $state<DistractionsConfig>(defaultRules());
/** Why the latest rule edit without an open form was not saved; the next saved edit clears it. */
let editProblem = $state<DistractionsEditProblem | null>(null);

/** Edits and reloads run one at a time, in the order they were made. */
let queue: Promise<void> = Promise.resolve();
/** Increments with every local edit, so only the newest edit's or a later reload's rules replace what is shown. */
let editGeneration = 0;

const ruleChanges = createVaultChangeChannel("distractions-rules-changed");

/** Replace the shown rules with the stored ones unless a local edit started meanwhile. */
async function reloadRules(): Promise<void> {
  const generation = editGeneration;
  try {
    const next = await loadDistractionsRules();
    if (generation === editGeneration) config = next;
  } catch (error) {
    console.warn("Distractions rules could not be loaded", error);
  }
}

function queueReload(): void {
  queue = queue.then(reloadRules);
}

/**
 * Show an edit at once, then store it through its native command. The command's rules replace the shown ones when no
 * newer edit is pending; a refusal or failure reloads the stored rules, so the screen never keeps an unsaved change.
 */
function edit(next: DistractionsConfig | null, run: () => Promise<DistractionsRulesEditOutcome>): void {
  if (next) config = next;
  editGeneration += 1;
  const generation = editGeneration;
  queue = queue.then(async () => {
    try {
      const outcome = await run();
      editProblem = distractionsEditProblem(outcome);
      if (outcome.status === "saved") {
        ruleChanges.publish([RULES_CHANGE_KEY]);
        if (generation === editGeneration) config = outcome.config;
        return;
      }
      console.warn("Distractions rule edit was refused", outcome.reason);
    } catch (error) {
      editProblem = { kind: "failed" };
      console.warn("Distractions rule edit could not be saved", error);
    }
    if (generation === editGeneration) await reloadRules();
  });
}

/**
 * Store what a form submits and answer the form, which stays open on a refusal or failure. The rules appear once the
 * native command has normalized them.
 *
 * @returns Why the edit was not saved, or `null` when it was.
 */
function submit(run: () => Promise<DistractionsRulesEditOutcome>): Promise<DistractionsEditProblem | null> {
  editGeneration += 1;
  const generation = editGeneration;
  const answer = queue.then(async (): Promise<DistractionsEditProblem | null> => {
    let problem: DistractionsEditProblem | null = { kind: "failed" };
    try {
      const outcome = await run();
      problem = distractionsEditProblem(outcome);
      if (outcome.status === "saved") {
        editProblem = null;
        ruleChanges.publish([RULES_CHANGE_KEY]);
        if (generation === editGeneration) config = outcome.config;
        return null;
      }
    } catch (error) {
      console.warn("Distractions rule could not be saved", error);
    }
    if (generation === editGeneration) await reloadRules();
    return problem;
  });
  queue = answer.then(() => undefined);
  return answer;
}

function update(partial: Partial<DistractionsConfig>, run: () => Promise<DistractionsRulesEditOutcome>): void {
  edit({ ...config, ...partial }, run);
}

function updateDesktop(
  partial: Partial<DistractionsDesktopConfig>,
  run: () => Promise<DistractionsRulesEditOutcome>,
): void {
  update({ desktop: { ...config.desktop, ...partial } }, run);
}

function updateMobile(
  partial: Partial<DistractionsMobileConfig>,
  run: () => Promise<DistractionsRulesEditOutcome>,
): void {
  update({ mobile: { ...config.mobile, ...partial } }, run);
}

function updateLimits(
  partial: Partial<DistractionsConfig["limits"]>,
  run: () => Promise<DistractionsRulesEditOutcome>,
): void {
  update({ limits: { ...config.limits, ...partial } }, run);
}

function setSetting(setting: DistractionsSettingFlag, enabled: boolean): () => Promise<DistractionsRulesEditOutcome> {
  return () => setDistractionsRuleEnabled({ kind: "setting", setting }, enabled);
}

function setTarget(target: DistractionsRuleTarget, enabled: boolean): () => Promise<DistractionsRulesEditOutcome> {
  return () => setDistractionsRuleEnabled(target, enabled);
}

function removeTarget(target: DistractionsRuleTarget): () => Promise<DistractionsRulesEditOutcome> {
  return () => removeDistractionsRule(target);
}

function hostListKey(list: DistractionsHostList): "blockedHosts" | "exceptionHosts" | "allowedHosts" {
  if (list === "blocked") return "blockedHosts";
  return list === "exception" ? "exceptionHosts" : "allowedHosts";
}

function addHostsText(list: DistractionsHostList, text: string): Promise<DistractionsEditProblem | null> {
  return submit(() => addDistractionsHosts(list, [text]));
}

function removeListedHost(list: DistractionsHostList, host: string): void {
  const key = hostListKey(list);
  update({ [key]: removeHost(config[key], host) }, removeTarget({ kind: "host", list, host }));
}

function setListedHostEnabled(list: DistractionsHostList, host: string, enabled: boolean): void {
  const key = hostListKey(list);
  update({ [key]: setHostEnabled(config[key], host, enabled) }, setTarget({ kind: "host", list, host }, enabled));
}

/** Send budgets as whole minutes, the unit the native rules store. */
function wholeMinuteDraft(draft: DistractionsUsageLimitDraft): DistractionsUsageLimitDraft {
  return {
    ...draft,
    minutesPerDay: draft.minutesPerDay === null ? null : Math.trunc(draft.minutesPerDay),
    minutesPerWeek: draft.minutesPerWeek === null ? null : Math.trunc(draft.minutesPerWeek),
  };
}

function startRulesListeners(): void {
  void listenSyncApplied((tables) => {
    if (tables.some((table) => RULES_SYNC_TABLES.has(table))) queueReload();
  }).catch((error: unknown) => console.warn("Distractions rules could not listen for sync", error));
  void ruleChanges.listen(() => queueReload())
    .catch((error: unknown) => console.warn("Distractions rules could not listen for other windows", error));
}

startRulesListeners();
queueReload();

function removeHost(
  existingHosts: readonly DistractionsHostRule[],
  host: string,
): DistractionsHostRule[] {
  return existingHosts.filter((rule) => rule.host !== host);
}

function setHostEnabled(
  existingHosts: readonly DistractionsHostRule[],
  host: string,
  enabled: boolean,
): DistractionsHostRule[] {
  return existingHosts.map((rule) => rule.host === host ? { ...rule, enabled } : rule);
}

function removeApp(
  existingApps: readonly DistractionsAppRule[],
  identity: string,
): DistractionsAppRule[] {
  return existingApps.filter((rule) => rule.identity !== identity);
}

function setAppEnabled(
  existingApps: readonly DistractionsAppRule[],
  identity: string,
  enabled: boolean,
): DistractionsAppRule[] {
  return existingApps.map((rule) => rule.identity === identity ? { ...rule, enabled } : rule);
}

function setCategoryEnabled(
  categories: readonly DistractionsCategoryRule[],
  id: DistractionsCategoryId,
  enabled: boolean,
): DistractionsCategoryRule[] {
  return categories.map((rule) => rule.id === id ? { ...rule, enabled } : rule);
}

function setCustomCategoryEnabled(
  customCategories: readonly DistractionsCustomCategory[],
  id: string,
  enabled: boolean,
): DistractionsCustomCategory[] {
  return customCategories.map((customCategory) => customCategory.id === id ? { ...customCategory, enabled } : customCategory);
}

function removeCustomCategory(
  customCategories: readonly DistractionsCustomCategory[],
  id: string,
): DistractionsCustomCategory[] {
  return customCategories.filter((customCategory) => customCategory.id !== id);
}

export function getDistractions() {
  return {
    get enabled(): boolean {
      return config.enabled;
    },
    /** Why the latest rule edit was not saved, or `null` once an edit saves. */
    get editProblem(): DistractionsEditProblem | null {
      return editProblem;
    },
    /** Shows the problem of a save whose form closed before the answer arrived. */
    reportEditProblem(problem: DistractionsEditProblem): void {
      editProblem = problem;
    },
    get mode(): DistractionsMode {
      return config.mode;
    },
    get blockDuringFocus(): boolean {
      return config.blockDuringFocus;
    },
    get blockDuringShortBreaks(): boolean {
      return config.blockDuringShortBreaks;
    },
    get blockDuringLongBreaks(): boolean {
      return config.blockDuringLongBreaks;
    },
    get pauseDuringFocusPause(): boolean {
      return config.pauseDuringFocusPause;
    },
    get blockedCategories(): readonly DistractionsCategoryRule[] {
      return config.blockedCategories;
    },
    /** The categories of phone and desktop apps that blocking covers. */
    get blockedAppCategories(): readonly DistractionsCategoryRule[] {
      return config.blockedAppCategories;
    },
    get customCategories(): readonly DistractionsCustomCategory[] {
      return config.customCategoryStacks;
    },
    get blockedHosts(): readonly DistractionsHostRule[] {
      return config.blockedHosts;
    },
    get exceptionHosts(): readonly DistractionsHostRule[] {
      return config.exceptionHosts;
    },
    /** Apps that stay open while a category that covers them is blocked. */
    get exceptionApps(): readonly DistractionsListedApp[] {
      return config.exceptionApps;
    },
    get allowedHosts(): readonly DistractionsHostRule[] {
      return config.allowedHosts;
    },
    get desktopEnabled(): boolean {
      return config.desktop.enabled;
    },
    get desktopBlockDuringFocus(): boolean {
      return config.desktop.blockDuringFocus;
    },
    get desktopBlockDuringShortBreaks(): boolean {
      return config.desktop.blockDuringShortBreaks;
    },
    get desktopBlockDuringLongBreaks(): boolean {
      return config.desktop.blockDuringLongBreaks;
    },
    get desktopPauseDuringFocusPause(): boolean {
      return config.desktop.pauseDuringFocusPause;
    },
    get blockedApps(): readonly DistractionsAppRule[] {
      return config.desktop.blockedApps;
    },
    get mobileEnabled(): boolean {
      return config.mobile.enabled;
    },
    get mobileBlockDuringFocus(): boolean {
      return config.mobile.blockDuringFocus;
    },
    get mobileBlockDuringShortBreaks(): boolean {
      return config.mobile.blockDuringShortBreaks;
    },
    get mobileBlockDuringLongBreaks(): boolean {
      return config.mobile.blockDuringLongBreaks;
    },
    get mobilePauseDuringFocusPause(): boolean {
      return config.mobile.pauseDuringFocusPause;
    },
    get blockedMobileApps(): readonly DistractionsMobileAppRule[] {
      return config.mobile.blockedApps;
    },
    get limitsEnabled(): boolean {
      return config.limits.enabled;
    },
    get usageLimits(): readonly DistractionsUsageLimit[] {
      return config.limits.items;
    },
    get config(): DistractionsConfig {
      return config;
    },
    publishMobileRules(): Promise<void> {
      return publishMobileDistractionsConfig();
    },
    setMode(mode: DistractionsMode): void {
      update({ mode }, () => setDistractionsRulesMode(mode));
    },
    setEnabled(enabled: boolean): void {
      update({ enabled }, setSetting("enabled", enabled));
    },
    setBlockDuringFocus(blockDuringFocus: boolean): void {
      update({ blockDuringFocus }, setSetting("blockDuringFocus", blockDuringFocus));
    },
    setBlockDuringShortBreaks(blockDuringShortBreaks: boolean): void {
      update({ blockDuringShortBreaks }, setSetting("blockDuringShortBreaks", blockDuringShortBreaks));
    },
    setBlockDuringLongBreaks(blockDuringLongBreaks: boolean): void {
      update({ blockDuringLongBreaks }, setSetting("blockDuringLongBreaks", blockDuringLongBreaks));
    },
    setPauseDuringFocusPause(pauseDuringFocusPause: boolean): void {
      update({ pauseDuringFocusPause }, setSetting("pauseDuringFocusPause", pauseDuringFocusPause));
    },
    setDesktopEnabled(enabled: boolean): void {
      updateDesktop({ enabled }, setSetting("desktopEnabled", enabled));
    },
    setDesktopBlockDuringFocus(blockDuringFocus: boolean): void {
      updateDesktop({ blockDuringFocus }, setSetting("desktopBlockDuringFocus", blockDuringFocus));
    },
    setDesktopBlockDuringShortBreaks(blockDuringShortBreaks: boolean): void {
      updateDesktop({ blockDuringShortBreaks }, setSetting("desktopBlockDuringShortBreaks", blockDuringShortBreaks));
    },
    setDesktopBlockDuringLongBreaks(blockDuringLongBreaks: boolean): void {
      updateDesktop({ blockDuringLongBreaks }, setSetting("desktopBlockDuringLongBreaks", blockDuringLongBreaks));
    },
    setDesktopPauseDuringFocusPause(pauseDuringFocusPause: boolean): void {
      updateDesktop({ pauseDuringFocusPause }, setSetting("desktopPauseDuringFocusPause", pauseDuringFocusPause));
    },
    setMobileEnabled(enabled: boolean): void {
      updateMobile({ enabled }, setSetting("mobileEnabled", enabled));
    },
    setMobileBlockDuringFocus(blockDuringFocus: boolean): void {
      updateMobile({ blockDuringFocus }, setSetting("mobileBlockDuringFocus", blockDuringFocus));
    },
    setMobileBlockDuringShortBreaks(blockDuringShortBreaks: boolean): void {
      updateMobile({ blockDuringShortBreaks }, setSetting("mobileBlockDuringShortBreaks", blockDuringShortBreaks));
    },
    setMobileBlockDuringLongBreaks(blockDuringLongBreaks: boolean): void {
      updateMobile({ blockDuringLongBreaks }, setSetting("mobileBlockDuringLongBreaks", blockDuringLongBreaks));
    },
    setMobilePauseDuringFocusPause(pauseDuringFocusPause: boolean): void {
      updateMobile({ pauseDuringFocusPause }, setSetting("mobilePauseDuringFocusPause", pauseDuringFocusPause));
    },
    setLimitsEnabled(enabled: boolean): void {
      updateLimits({ enabled }, setSetting("limitsEnabled", enabled));
    },
    setBlockedCategoryEnabled(id: DistractionsCategoryId, enabled: boolean): void {
      update(
        { blockedCategories: setCategoryEnabled(config.blockedCategories, id, enabled) },
        setTarget({ kind: "category", id }, enabled),
      );
    },
    setBlockedAppCategoryEnabled(id: DistractionsCategoryId, enabled: boolean): void {
      update(
        { blockedAppCategories: setCategoryEnabled(config.blockedAppCategories, id, enabled) },
        setTarget({ kind: "appCategory", id }, enabled),
      );
    },
    /** Creates a custom category, or replaces the one stored under `id`. */
    saveCustomCategory(
      id: string | null,
      name: string,
      hosts: readonly string[],
      apps: readonly DistractionsListedApp[],
    ): Promise<DistractionsEditProblem | null> {
      return submit(() => saveDistractionsCustomCategory(id, name, hosts, apps));
    },
    /** Keeps apps open while a category that covers them is blocked. */
    addExceptionApps(apps: readonly DistractionsListedApp[]): void {
      edit(null, () => addDistractionsExceptionApps(apps));
    },
    removeExceptionApp(platform: DistractionsAppPlatform, identity: string): void {
      update(
        {
          exceptionApps: config.exceptionApps.filter((app) => app.platform !== platform || app.identity !== identity),
        },
        removeTarget({ kind: "exceptionApp", platform, identity }),
      );
    },
    removeCustomCategory(id: string): void {
      update(
        { customCategoryStacks: removeCustomCategory(config.customCategoryStacks, id) },
        removeTarget({ kind: "customCategory", id }),
      );
    },
    setCustomCategoryEnabled(id: string, enabled: boolean): void {
      update(
        { customCategoryStacks: setCustomCategoryEnabled(config.customCategoryStacks, id, enabled) },
        setTarget({ kind: "customCategory", id }, enabled),
      );
    },
    /** Blocks the hosts that typed or pasted text names. */
    addBlockedHostsText(text: string): Promise<DistractionsEditProblem | null> {
      return addHostsText("blocked", text);
    },
    /** Keeps the hosts that typed or pasted text names open while their parent domain is blocked. */
    addExceptionHostsText(text: string): Promise<DistractionsEditProblem | null> {
      return addHostsText("exception", text);
    },
    /** Allows the hosts that typed or pasted text names in whitelist mode. */
    addAllowedHostsText(text: string): Promise<DistractionsEditProblem | null> {
      return addHostsText("allowed", text);
    },
    /** Blocks a desktop app picked from the installed list. */
    addBlockedApp(name: string, matchNames: readonly string[]): void {
      edit(null, () => addDistractionsDesktopApp(name, matchNames));
    },
    /** Blocks an Android app picked from the installed list. */
    addBlockedMobileApp(name: string, packageName: string): void {
      edit(null, () => addDistractionsMobileApp(name, packageName));
    },
    removeBlockedHost(host: string): void {
      removeListedHost("blocked", host);
    },
    removeExceptionHost(host: string): void {
      removeListedHost("exception", host);
    },
    removeAllowedHost(host: string): void {
      removeListedHost("allowed", host);
    },
    /** Removes the desktop rule stored under `identity`, leaving rows that share its display name. */
    removeBlockedApp(identity: string): void {
      updateDesktop(
        { blockedApps: removeApp(config.desktop.blockedApps, identity) },
        removeTarget({ kind: "desktopApp", identity }),
      );
    },
    removeBlockedMobileApp(packageName: string): void {
      const key = packageName.toLowerCase();
      updateMobile(
        { blockedApps: config.mobile.blockedApps.filter((rule) => rule.packageName.toLowerCase() !== key) },
        removeTarget({ kind: "mobileApp", packageName }),
      );
    },
    setBlockedHostEnabled(host: string, enabled: boolean): void {
      setListedHostEnabled("blocked", host, enabled);
    },
    setExceptionHostEnabled(host: string, enabled: boolean): void {
      setListedHostEnabled("exception", host, enabled);
    },
    setAllowedHostEnabled(host: string, enabled: boolean): void {
      setListedHostEnabled("allowed", host, enabled);
    },
    /** Toggles the desktop rule stored under `identity`, leaving rows that share its display name. */
    setBlockedAppEnabled(identity: string, enabled: boolean): void {
      const rule = config.desktop.blockedApps.find((candidate) => candidate.identity === identity);
      if (!rule || isProtectedDistractionsDesktopAppName(rule.name)) return;
      updateDesktop(
        { blockedApps: setAppEnabled(config.desktop.blockedApps, identity, enabled) },
        setTarget({ kind: "desktopApp", identity }, enabled),
      );
    },
    setBlockedMobileAppEnabled(packageName: string, enabled: boolean): void {
      const key = packageName.toLowerCase();
      updateMobile(
        {
          blockedApps: config.mobile.blockedApps.map((rule) => (
            rule.packageName.toLowerCase() === key ? { ...rule, enabled } : rule
          )),
        },
        setTarget({ kind: "mobileApp", packageName }, enabled),
      );
    },
    /** Creates a usage limit, or replaces the one stored under `id`. */
    saveUsageLimit(id: string | null, draft: DistractionsUsageLimitDraft): Promise<DistractionsEditProblem | null> {
      return submit(() => saveDistractionsUsageLimit(id, wholeMinuteDraft(draft)));
    },
    /**
     * Gives each category its own limit, unless it has or had one.
     *
     * @param limitsOf - Names the limit of each category, given the custom categories as stored when the edit runs.
     * @param minutes - The daily and the weekly time of every added limit.
     */
    addCategoryLimits(
      limitsOf: (customCategories: readonly DistractionsCustomCategory[]) => readonly DistractionsCategoryLimitDraft[],
      minutes: Readonly<Record<DistractionsLimitPeriod, number>>,
    ): Promise<DistractionsEditProblem | null> {
      return submit(() =>
        addDistractionsCategoryLimits(limitsOf(config.customCategoryStacks), minutes.day, minutes.week)
      );
    },
    removeUsageLimit(id: string): void {
      updateLimits(
        { items: config.limits.items.filter((limit) => limit.id !== id) },
        removeTarget({ kind: "usageLimit", id }),
      );
    },
    setUsageLimitEnabled(id: string, enabled: boolean): void {
      updateLimits(
        { items: config.limits.items.map((limit) => limit.id === id ? { ...limit, enabled } : limit) },
        setTarget({ kind: "usageLimit", id }, enabled),
      );
    },
    reset(): void {
      edit(defaultRules(), resetDistractionsRules);
    },
  };
}
