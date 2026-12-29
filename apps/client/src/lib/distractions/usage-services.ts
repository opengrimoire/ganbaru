import categories from "./categories.json";
import serviceNames from "./service-names.json";
import type { DistractionsLimitSourceTotal, DistractionsUsageSourceType } from "./rules";

/** One website, phone app, or desktop app of a service, with a name to show. */
export interface DistractionsUsageServiceSource {
  sourceType: DistractionsUsageSourceType;
  sourceKey: string;
  label: string;
  usedSeconds: number;
}

/** What one service used through its website, its phone app, and its desktop app together. */
export interface DistractionsUsageService {
  /** Identity of the service, the same for every place it is used from. */
  key: string;
  label: string;
  usedSeconds: number;
  /** The places the service was used from, the longest used first. */
  sources: DistractionsUsageServiceSource[];
}

/** Second-level labels that belong to the public suffix of a host, as in `bbc.co.uk`. */
const SUFFIX_SECOND_LEVEL_LABELS: ReadonlySet<string> = new Set(["ac", "co", "com", "edu", "gov", "net", "org"]);

/** Package segments that name a publisher's platform or build instead of the app. */
const GENERIC_PACKAGE_SEGMENTS: ReadonlySet<string> = new Set([
  "android", "app", "apps", "client", "google", "lite", "mobile", "official",
]);

/** Names that a service keeps in a host or a package after it changed its name or uses a short link host. */
const SERVICE_ALIASES: Readonly<Record<string, string>> = {
  fb: "facebook",
  plentyoffish: "pof",
  steamcommunity: "steam",
  steampowered: "steam",
  twitter: "x",
  youtu: "youtube",
};

const SOURCE_TYPE_ORDER: Readonly<Record<DistractionsUsageSourceType, number>> = {
  website: 0,
  "mobile-app": 1,
  "desktop-app": 2,
};

function compact(name: string): string {
  return name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
}

function firstWord(name: string): string {
  return compact(name.trim().split(/[^\p{L}\p{N}]+/u)[0] ?? "");
}

function resolveAlias(key: string): string {
  return SERVICE_ALIASES[key] ?? key;
}

function capitalize(text: string): string {
  return text === text.toLowerCase() ? text.charAt(0).toUpperCase() + text.slice(1) : text;
}

/** The label of a host that names its site: `reddit` in `old.reddit.com`, `bbc` in `bbc.co.uk`. */
function hostServiceKey(host: string): string {
  const labels = host.toLowerCase().split(".").filter(Boolean);
  if (labels.length > 1) labels.pop();
  if (labels.length > 1 && SUFFIX_SECOND_LEVEL_LABELS.has(labels[labels.length - 1] ?? "")) labels.pop();
  return resolveAlias(labels[labels.length - 1] ?? host.toLowerCase());
}

/** Names of services that are not their key with a capital letter, by service key. */
const SERVICE_NAMES: Readonly<Record<string, string>> = serviceNames;

/** Keys of the services that the built-in categories list, whose name is safe to derive from the key. */
const CATEGORY_SERVICE_KEYS: ReadonlySet<string> = new Set(
  categories.flatMap((category) => category.hosts).filter((host) => host.includes(".")).map(hostServiceKey),
);

/** The name people know a service by, when the key is enough to tell it. */
function knownServiceName(key: string): string | null {
  return SERVICE_NAMES[key] ?? (CATEGORY_SERVICE_KEYS.has(key) ? capitalize(key) : null);
}

/** The segment of an Android package that names its app: `youtube` in `com.google.android.youtube`. */
function packageServiceKey(packageName: string): string {
  const segments = packageName.toLowerCase().split(".").filter(Boolean);
  const named = segments.slice(1).filter((segment) => !GENERIC_PACKAGE_SEGMENTS.has(segment));
  return resolveAlias(named[0] ?? segments[segments.length - 1] ?? packageName.toLowerCase());
}

function desktopAppName(sourceKey: string): string {
  return sourceKey.replace(/\.exe$/iu, "");
}

/**
 * Groups usage sources into services, so a site and the apps of the same service read as one.
 *
 * No list links a site to its apps, so names decide: the naming label of a host, the name of a phone app or a segment
 * of its package, and the name of a desktop app. An app joins a website of the same name when one is in `sources`;
 * services whose names differ stay apart.
 *
 * @param sources - The sources of one or more entries or categories; the same source may repeat.
 * @param phoneAppNames - Names of known phone apps by lowercase package.
 * @returns The services, the longest used first and then in key order.
 */
export function distractionsUsageServices(
  sources: readonly DistractionsLimitSourceTotal[],
  phoneAppNames: ReadonlyMap<string, string>,
): DistractionsUsageService[] {
  const websiteKeys = new Set(
    sources.filter((source) => source.sourceType === "website").map((source) => hostServiceKey(source.sourceKey)),
  );
  /** The first candidate that a website of the window shares, or else the first one. */
  const pick = (candidates: readonly string[]): string => {
    const keys = candidates.filter(Boolean).map(resolveAlias);
    return keys.find((key) => websiteKeys.has(key)) ?? keys[0] ?? "";
  };
  const services = new Map<string, DistractionsUsageService>();
  for (const source of sources) {
    if (source.usedSeconds <= 0) continue;
    let key: string;
    let label: string;
    if (source.sourceType === "website") {
      key = hostServiceKey(source.sourceKey);
      label = source.sourceKey;
    } else if (source.sourceType === "mobile-app") {
      const name = phoneAppNames.get(source.sourceKey.toLowerCase())?.trim() ?? "";
      const packageKey = packageServiceKey(source.sourceKey);
      key = pick([compact(name), packageKey, firstWord(name)]);
      label = name || capitalize(packageKey);
    } else {
      const name = desktopAppName(source.sourceKey);
      key = pick([compact(name), firstWord(name)]);
      label = capitalize(name);
    }
    key ||= `${source.sourceType}:${source.sourceKey.toLowerCase()}`;
    const service = services.get(key) ?? { key, label: "", usedSeconds: 0, sources: [] };
    services.set(key, service);
    service.usedSeconds += source.usedSeconds;
    const listed = service.sources.find((item) => item.sourceType === source.sourceType
      && item.sourceKey === source.sourceKey);
    if (listed) listed.usedSeconds += source.usedSeconds;
    else service.sources.push({ sourceType: source.sourceType, sourceKey: source.sourceKey, label, usedSeconds: source.usedSeconds });
  }
  for (const service of services.values()) {
    service.sources.sort((left, right) => right.usedSeconds - left.usedSeconds
      || SOURCE_TYPE_ORDER[left.sourceType] - SOURCE_TYPE_ORDER[right.sourceType]
      || left.sourceKey.localeCompare(right.sourceKey));
    // A known service shows its usual name; otherwise an app names it, and a host only stands in when no app was used.
    service.label = knownServiceName(service.key)
      ?? (service.sources.find((source) => source.sourceType !== "website") ?? service.sources[0])?.label
      ?? service.key;
  }
  return [...services.values()].sort((left, right) => right.usedSeconds - left.usedSeconds
    || left.key.localeCompare(right.key));
}

function hash(text: string): number {
  let value = 2166136261;
  for (let index = 0; index < text.length; index += 1) {
    value = Math.imul(value ^ text.charCodeAt(index), 16777619);
  }
  return value >>> 0;
}

/**
 * Gives each service a slot of a palette that depends on its name, so a service keeps its color while others come
 * and go. Two services that want the same slot take neighboring ones, in key order.
 *
 * @param keys - The service keys that show together.
 * @param slots - How many colors the palette has.
 * @param taken - Slots that something else beside the services already shows.
 * @returns The slot of each key; slots repeat only when there are more keys than free slots.
 */
export function distractionsUsageServiceSlots(
  keys: readonly string[],
  slots: number,
  taken: ReadonlySet<number> = new Set(),
): Map<string, number> {
  const result = new Map<string, number>();
  if (slots <= 0) return result;
  const used = new Set(taken);
  for (const key of [...new Set(keys)].sort()) {
    let slot = hash(key) % slots;
    for (let probe = 0; probe < slots && used.has(slot); probe += 1) slot = (slot + 1) % slots;
    used.add(slot);
    result.set(key, slot);
  }
  return result;
}
