import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { comparePackageNames } from "../codegen/dependency-manifests.mjs";
import { chooseLicenses, licenseExpression } from "./license-policy.mjs";

/** Separates the packages of one notice from the notice before it. The app splits the files on these lines too. */
export const NOTICE_SEPARATOR = "=".repeat(80);
/** Separates the packages of a notice from their license text. */
export const TEXT_SEPARATOR = "-".repeat(80);
/** Separates authors, whose names can hold commas. The app splits on it too. */
const AUTHOR_SEPARATOR = "; ";

const TEXTS_DIRECTORY = path.join(path.dirname(fileURLToPath(import.meta.url)), "texts");
const LICENSE_FILE = /^(?:licen[sc]e|copying|copyright|notice|unlicense|third[-_]?party)/iu;
/** Files that name themselves after a license but hold code or metadata. */
const NOT_A_TEXT = /\.(?:rs|js|ts|svelte|map|json|spdx|html|toml)$/iu;
/** Notices that the Apache license requires next to its text. */
const ATTRIBUTION_FILE = /^(?:copyright|notice|third[-_]?party)/iu;
const UNSHIPPED_DIRECTORY = /^(?:tests?|benches|examples|node_modules)$/u;
/** Licenses whose text is the same for every package, so one copy serves all of them. */
const SHARED_TEXT_LICENSES = new Set(["Apache-2.0", "MPL-2.0"]);

/** Copyright lines of MIT packages that ship without a license file, from their repositories and manifests. */
const MIT_COPYRIGHT = {
  "dlopen2": "Copyright (c) 2017 Szymon Wieloch\nCopyright (C) 2019 Ahmed Masud\nCopyright (C) 2022 OpenByte",
  "dlopen2_derive": "Copyright (c) 2017 Szymon Wieloch\nCopyright (C) 2019 Ahmed Masud\nCopyright (C) 2022 OpenByte",
  "is-reference": "Copyright (c) Rich Harris",
  "locate-character": "Copyright (c) Rich Harris",
  "lru_map": "Copyright (c) 2010-2016 Rasmus Andersson <https://rsms.me/>",
  "webview2-com": "Copyright (c) 2021 Bill Avery",
  "webview2-com-macros": "Copyright (c) 2021 Bill Avery",
  "webview2-com-sys": "Copyright (c) 2021 Bill Avery",
};

/** Packages without a license file whose text comes with a sibling package of the same repository. */
const TEXT_FROM_SIBLING = { "alloc-stdlib": "alloc-no-stdlib" };

/** License files below the top folder: `true` when the code they cover is compiled in, `false` when it is not. */
const NESTED_LICENSE_FILES = {
  "dompurify/src/license_header": false,
  "libdbus-sys/vendor/dbus/COPYING": false,
  "libdbus-sys/vendor/dbus/cmake/modules/COPYING-CMAKE-SCRIPTS": false,
  "libsqlite3-sys/sqlcipher/LICENSE": false,
  "regex-syntax/src/unicode_tables/LICENSE-UNICODE": true,
  "ring/src/polyfill/once_cell/LICENSE-APACHE": false,
  "ring/src/polyfill/once_cell/LICENSE-MIT": true,
  "ring/third_party/fiat/LICENSE": true,
  "tracing-core/src/spin/LICENSE": true,
  "wayland-protocols/protocols/COPYING": true,
};

/** Lists the license files of a package, those of its own top folder and those of code it carries. */
async function readLicenseFiles({ name, directory }) {
  const entries = await readdir(directory, { withFileTypes: true, recursive: true });
  const own = [];
  const nested = [];
  for (const entry of entries) {
    if (!entry.isFile() || !LICENSE_FILE.test(entry.name) || NOT_A_TEXT.test(entry.name)) continue;
    const file = path.join(entry.parentPath, entry.name);
    const relative = path.relative(directory, file).split(path.sep);
    if (relative.length === 1) {
      own.push(file);
      continue;
    }
    if (relative.slice(0, -1).some((part) => UNSHIPPED_DIRECTORY.test(part))) continue;
    const key = `${name}/${relative.join("/")}`;
    if (!(key in NESTED_LICENSE_FILES)) throw new Error(`Review the license file ${key} and list it in NESTED_LICENSE_FILES`);
    if (NESTED_LICENSE_FILES[key]) nested.push(file);
  }
  return { own: own.sort(comparePackageNames), nested: nested.sort(comparePackageNames) };
}

/** Collects the texts that a package needs under the licenses chosen for it. */
async function readPackageTexts(entry, licenses, packagesByName) {
  const { own, nested } = await readLicenseFiles(entry);
  const read = (files) => Promise.all(files.map((file) => readFile(file, "utf8")));
  const isShared = licenses.length === 1 && SHARED_TEXT_LICENSES.has(licenses[0]);
  if (isShared) {
    const shared = path.join(TEXTS_DIRECTORY, `${licenses[0]}.txt`);
    return read([shared, ...own.filter((file) => ATTRIBUTION_FILE.test(path.basename(file))), ...nested]);
  }
  if (own.length > 0) return read([...own, ...nested]);
  const sibling = packagesByName.get(TEXT_FROM_SIBLING[entry.name]);
  if (sibling) return readPackageTexts(sibling, licenses, packagesByName);
  const copyright = MIT_COPYRIGHT[entry.name];
  if (!copyright || licenses.join() !== "MIT") throw new Error(`${entry.name} (${entry.license}) has no license file; add its copyright to MIT_COPYRIGHT`);
  return [`MIT License\n\n${copyright}\n\n${await readFile(path.join(TEXTS_DIRECTORY, "MIT.txt"), "utf8")}`];
}

/**
 * Lists each package once, as `name (license) by author; author`. Two versions of one package can declare different
 * licenses and authors, so its line joins them.
 *
 * @param {readonly import("./shipped-packages.mjs").ShippedPackage[]} packages
 * @returns {string[]}
 */
export function listPackages(packages) {
  const declared = new Map();
  // Packages arrive in any order, and the order of the joined authors must not depend on it.
  const ordered = packages.toSorted((left, right) => comparePackageNames(left.authors.join(), right.authors.join()));
  for (const { name, authors, license } of ordered) {
    const entry = declared.get(name) ?? { authors: new Set(), licenses: new Set() };
    for (const author of authors) entry.authors.add(author);
    entry.licenses.add(licenseExpression(license));
    declared.set(name, entry);
  }
  return [...declared]
    .sort(([left], [right]) => comparePackageNames(left, right))
    .map(([name, { authors, licenses }]) => {
      const credit = authors.size > 0 ? ` by ${[...authors].join(AUTHOR_SEPARATOR)}` : "";
      return `${name} (${[...licenses].sort(comparePackageNames).join(", ")})${credit}`;
    });
}

/**
 * Writes the notices of a set of packages as plain text: a list of the packages with their licenses and authors, then one copy of each license text.
 *
 * Versions stay out, so an update changes the notices only when a package or a license changes.
 *
 * @param {{ introduction: string, packages: import("./shipped-packages.mjs").ShippedPackage[] }} input
 * @returns {Promise<string>}
 * @throws When a license is incompatible with AGPL-3.0 or a package has no known license text.
 */
export async function renderNotices({ introduction, packages }) {
  const chosen = packages.map((entry) => ({ entry, licenses: entry.license ? chooseLicenses(entry.name, entry.license) : null }));
  const refused = chosen.filter(({ licenses }) => !licenses);
  if (refused.length > 0) {
    const list = refused.map(({ entry }) => `  ${entry.name}: ${entry.license || "no license declared"}`).join("\n");
    throw new Error(`These packages have no license known to be compatible with AGPL-3.0:\n${list}`);
  }
  const packagesByName = new Map(packages.map((entry) => [entry.name, entry]));
  /** Notices by text without layout, so copies that only wrap differently count as one. */
  const notices = new Map();
  const texts = await Promise.all(chosen.map(({ entry, licenses }) => readPackageTexts(entry, licenses, packagesByName)));
  for (const [index, { entry }] of chosen.entries()) {
    for (const text of texts[index]) {
      const key = text.replace(/\s+/gu, " ").trim();
      if (!key) continue;
      const layout = text.replace(/\r\n?/gu, "\n").replace(/[ \t]+$/gmu, "").replace(/^\n+|\n+$/gu, "");
      if (layout.split("\n").includes(NOTICE_SEPARATOR)) throw new Error(`A license text of ${entry.name} holds the notice separator`);
      const notice = notices.get(key) ?? { names: new Set(), layout };
      notice.names.add(entry.name);
      // Packages arrive in any order, so the kept layout must not depend on it.
      if (layout < notice.layout) notice.layout = layout;
      notices.set(key, notice);
    }
  }
  const list = listPackages(packages);
  const blocks = [...notices.values()]
    .map(({ names, layout }) => ({ names: [...names].sort(comparePackageNames), layout }))
    .sort((left, right) => comparePackageNames(left.names[0], right.names[0]) || comparePackageNames(left.layout, right.layout));
  return `${[introduction, list.join("\n"), ...blocks.map(({ names, layout }) => `${NOTICE_SEPARATOR}\n${names.join(", ")}\n${TEXT_SEPARATOR}\n${layout}`)].join("\n\n")}\n`;
}
