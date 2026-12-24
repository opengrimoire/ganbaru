import { Temporal } from "@js-temporal/polyfill";
import type { UtcTimestamp } from "$lib/chat/contracts";
import type { ScopeCode } from "$lib/api/collaboration";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * When an invite code stops working. A code that gives Full access works for one day by default and any other code
 * for one week, the longest a code may live and the lifetime every code is signed for. The issuing computer keeps the
 * expiry within that week, so changing it keeps the code. The default follows the code's level until the person picks
 * an expiry; a picked expiry stays when the level changes, and a switch to Full access counts its day from the switch.
 */

const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;
/** The longest a code works, in days, matching the native limit on an invitation's lifetime. */
export const MAX_CODE_LIFETIME_DAYS = 7;
/** The longest a code works, in milliseconds. */
export const MAX_CODE_LIFETIME_MS = MAX_CODE_LIFETIME_DAYS * DAY_MS;

/** The expiry presets a code's menu offers, shortest first. */
export const CODE_EXPIRY_PRESETS = ["hour", "day", "threeDays", "week"] as const;
export type CodeExpiryPreset = (typeof CODE_EXPIRY_PRESETS)[number];

const PRESET_MS: Readonly<Record<CodeExpiryPreset, number>> = {
  hour: HOUR_MS,
  day: DAY_MS,
  threeDays: 3 * DAY_MS,
  week: MAX_CODE_LIFETIME_MS,
};

/**
 * How long a code at `level` works when nobody picked an expiry.
 *
 * @param level The access the code gives.
 * @returns The lifetime in milliseconds.
 */
export function defaultCodeLifetimeMs(level: GrantableAccessLevel): number {
  return level === "full_access" ? DAY_MS : MAX_CODE_LIFETIME_MS;
}

/** The lifetime of a preset in milliseconds. */
export function presetLifetimeMs(preset: CodeExpiryPreset): number {
  return PRESET_MS[preset];
}

function timestampAt(ms: number): UtcTimestamp {
  return Temporal.Instant.fromEpochMilliseconds(ms).toString({ fractionalSecondDigits: 3 });
}

/**
 * The expiry to ask for when a code at `level` is made now: null, which the native side reads as the longest
 * lifetime, or a time one default lifetime away.
 *
 * @param level The access the code gives.
 * @param nowMs The current time in Unix milliseconds.
 * @returns The expiry to send with the new code.
 */
export function defaultCodeExpiry(level: GrantableAccessLevel, nowMs: number): UtcTimestamp | null {
  const lifetime = defaultCodeLifetimeMs(level);
  return lifetime === MAX_CODE_LIFETIME_MS ? null : timestampAt(nowMs + lifetime);
}

/**
 * The expiry a preset asks for from now.
 *
 * @param preset The chosen preset.
 * @param nowMs The current time in Unix milliseconds.
 * @returns The expiry to send, null for the longest lifetime.
 */
export function presetExpiry(preset: CodeExpiryPreset, nowMs: number): UtcTimestamp | null {
  const lifetime = presetLifetimeMs(preset);
  return lifetime === MAX_CODE_LIFETIME_MS ? null : timestampAt(nowMs + lifetime);
}

/**
 * Whether a picked date and time works as a code's expiry: after now and no later than the longest lifetime.
 *
 * @param expiresAtMs The picked time in Unix milliseconds.
 * @param nowMs The current time in Unix milliseconds.
 */
export function isAllowedCodeExpiry(expiresAtMs: number, nowMs: number): boolean {
  return expiresAtMs > nowMs && expiresAtMs - nowMs <= MAX_CODE_LIFETIME_MS;
}

/** The codes whose expiry the person picked, and those a level change set, in this session. */
export interface CodeExpiryChoices {
  readonly picked: ReadonlySet<string>;
  readonly setByLevel: ReadonlySet<string>;
}

/** How far a code's lifetime may stray from its default and still count as it, covering the time a request takes. */
const DEFAULT_LIFETIME_SLACK_MS = 60_000;

/**
 * Whether a code's expiry still follows its level's default: nobody picked one in this session, and either a level
 * change in this session set it or the code was made with the default lifetime for `level`, give or take the time the
 * request took.
 *
 * @param code The listed code.
 * @param level The level the code gives now.
 * @param choices The codes whose expiry the person picked, and those a level change set, in this session.
 */
export function expiryFollowsLevel(code: ScopeCode, level: GrantableAccessLevel, choices: CodeExpiryChoices): boolean {
  if (choices.picked.has(code.id)) return false;
  if (choices.setByLevel.has(code.id)) return true;
  const lifetime = Date.parse(code.expiresAt) - Date.parse(code.issuedAt);
  return Math.abs(lifetime - defaultCodeLifetimeMs(level)) <= DEFAULT_LIFETIME_SLACK_MS;
}

/**
 * The expiry a code keeps when `expiresAt` is asked for: that time, or the longest lifetime when null, never past the
 * week the code was signed for from its issue.
 *
 * @param code The listed code.
 * @param expiresAt The asked-for expiry, null for the longest lifetime.
 * @returns The expiry the issuing device keeps.
 */
export function keptCodeExpiry(code: ScopeCode, expiresAt: UtcTimestamp | null): UtcTimestamp {
  const signedMs = signedExpiryMs(code);
  if (expiresAt === null) return timestampAt(signedMs);
  return timestampAt(Math.min(Date.parse(expiresAt), signedMs));
}

/** When the week a code was signed for ends, in Unix milliseconds. */
function signedExpiryMs(code: ScopeCode): number {
  return Date.parse(code.issuedAt) + MAX_CODE_LIFETIME_MS;
}

/**
 * The expiry a code needs after its level changes: none when the person picked one or both levels share a default.
 * Otherwise a shorter default counts from now, so an older code never expires on the spot, and the week default is the
 * week the code was signed for; both stay within that week. The code stays the same, since its issuing device keeps
 * the expiry.
 *
 * @param code The listed code.
 * @param from The level the code gives now.
 * @param to The level it changes to.
 * @param choices The codes whose expiry the person picked, and those a level change set, in this session.
 * @param nowMs The current time in Unix milliseconds.
 * @returns `{ kind: "keep" }`, or the expiry to keep from now on.
 */
export function expiryAfterLevelChange(
  code: ScopeCode,
  from: GrantableAccessLevel,
  to: GrantableAccessLevel,
  choices: CodeExpiryChoices,
  nowMs: number,
): { kind: "keep" } | { kind: "set"; expiresAt: UtcTimestamp } {
  if (!expiryFollowsLevel(code, from, choices)) return { kind: "keep" };
  const lifetime = defaultCodeLifetimeMs(to);
  if (defaultCodeLifetimeMs(from) === lifetime) return { kind: "keep" };
  const signedMs = signedExpiryMs(code);
  const expiresMs = lifetime === MAX_CODE_LIFETIME_MS ? signedMs : Math.min(nowMs + lifetime, signedMs);
  return { kind: "set", expiresAt: timestampAt(expiresMs) };
}
