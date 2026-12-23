import { parseLicenseText, type LicenseBlock } from "$lib/utils/license-text";

/** One license text and the software it applies to. */
export interface ThirdPartyNotice {
  /** The names of that software, as one readable list. */
  names: string;
  blocks: LicenseBlock[];
}

/** The separator lines that `scripts/licenses/third-party-notices.mjs` writes. */
const NOTICE_SEPARATOR = /^={80}$/mu;
const TEXT_SEPARATOR = /^-{80}$/mu;

/**
 * Reads the notices of one file in `third-party-notices/`.
 *
 * @param source - Text of the file, which starts with an introduction for people who read it outside the app.
 * @returns Notices in file order.
 */
export function parseThirdPartyNotices(source: string): ThirdPartyNotice[] {
  return source
    .replace(/\r\n?/gu, "\n")
    .split(NOTICE_SEPARATOR)
    .slice(1)
    .map((notice) => {
      const separator = TEXT_SEPARATOR.exec(notice);
      if (!separator) throw new Error("A third-party notice has no license text");
      return {
        names: notice.slice(0, separator.index).trim(),
        blocks: parseLicenseText(notice.slice(separator.index + separator[0].length)),
      };
    });
}
