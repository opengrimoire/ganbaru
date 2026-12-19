/**
 * Semantic version parsing and precedence shared by the desktop and Android update checks.
 *
 * Precedence follows semver: numeric core fields, then a release above its prereleases, then
 * prerelease identifiers in order, numbers below text. Build metadata is ignored.
 */

const SEMVER_PATTERN =
  /^(?<major>\d+)\.(?<minor>\d+)\.(?<patch>\d+)(?:-(?<prerelease>[0-9A-Za-z.-]+))?(?:\+(?<build>[0-9A-Za-z.-]+))?$/u;

/** The parts of a semantic version that decide precedence. */
export interface ParsedSemVer {
  readonly major: number;
  readonly minor: number;
  readonly patch: number;
  readonly prerelease: readonly string[];
}

/**
 * Parses a semantic version.
 *
 * @param version A version such as `1.2.0-beta.1+build.5`.
 * @returns The parsed version, or null when it is not a semantic version.
 */
export function parseVersion(version: string): ParsedSemVer | null {
  const normalized = version.trim();
  const match = SEMVER_PATTERN.exec(normalized);
  if (!match?.groups) return null;

  const major = Number.parseInt(match.groups.major, 10);
  const minor = Number.parseInt(match.groups.minor, 10);
  const patch = Number.parseInt(match.groups.patch, 10);
  if (!Number.isFinite(major) || !Number.isFinite(minor) || !Number.isFinite(patch)) return null;

  const prerelease = match.groups.prerelease
    ?.trim()
    .split(".")
    .map((value) => value.trim())
    .filter((value) => value.length > 0) ?? [];

  return {
    major,
    minor,
    patch,
    prerelease,
  };
}

function comparePrerelease(left: readonly string[], right: readonly string[]): number {
  const sharedCount = Math.min(left.length, right.length);

  for (let index = 0; index < sharedCount; index += 1) {
    const leftPart = left[index];
    const rightPart = right[index];
    if (leftPart === rightPart) continue;

    const leftIsNumeric = /^\d+$/u.test(leftPart);
    const rightIsNumeric = /^\d+$/u.test(rightPart);
    if (leftIsNumeric && rightIsNumeric) {
      const leftNumber = Number.parseInt(leftPart, 10);
      const rightNumber = Number.parseInt(rightPart, 10);
      if (Number.isFinite(leftNumber) && Number.isFinite(rightNumber)) {
        if (leftNumber > rightNumber) return 1;
        return -1;
      }
    }

    if (leftIsNumeric) return -1;
    if (rightIsNumeric) return 1;

    return leftPart > rightPart ? 1 : -1;
  }

  if (left.length === right.length) return 0;
  return left.length > right.length ? 1 : -1;
}

/**
 * Compares two versions by semver precedence.
 *
 * @returns A positive number when `leftVersion` is newer, a negative one when it is older, and 0 when both
 *   share a precedence or either does not parse.
 */
export function compareVersions(leftVersion: string, rightVersion: string): number {
  const left = parseVersion(leftVersion);
  const right = parseVersion(rightVersion);
  if (!left || !right) return 0;

  if (left.major !== right.major) return left.major > right.major ? 1 : -1;
  if (left.minor !== right.minor) return left.minor > right.minor ? 1 : -1;
  if (left.patch !== right.patch) return left.patch > right.patch ? 1 : -1;

  const leftPrerelease = left.prerelease;
  const rightPrerelease = right.prerelease;

  if (leftPrerelease.length === 0 && rightPrerelease.length === 0) return 0;
  if (leftPrerelease.length === 0) return 1;
  if (rightPrerelease.length === 0) return -1;

  return comparePrerelease(leftPrerelease, rightPrerelease);
}
