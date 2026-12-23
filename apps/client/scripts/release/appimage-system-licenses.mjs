import { execFileSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import path from "node:path";

/** Packages whose libraries the AppImage carries. Their dependencies bring every other bundled library. */
const APPIMAGE_ROOT_PACKAGES = [
  "gstreamer1.0-plugins-base",
  "libayatana-appindicator3-1",
  "librsvg2-2",
  "libwebkit2gtk-4.1-0",
];
/** Holds the texts that the copyright files refer to, such as the GNU Lesser General Public License. */
const COMMON_LICENSES_DIRECTORY = "/usr/share/common-licenses";
const DEPENDENCY_KINDS_LEFT_OUT = ["recommends", "suggests", "conflicts", "breaks", "replaces", "enhances"];

/**
 * Reads the package names from `apt-cache depends --recurse`, which indents the dependencies below each name.
 *
 * @param {string} output
 * @returns {string[]} Names without the architecture, each one once.
 */
export function parseDependencyClosure(output) {
  const names = output.split("\n").filter((line) => /^[a-z0-9]/u.test(line)).map((line) => line.split(":")[0].trim());
  return [...new Set(names)].sort();
}

/**
 * Maps the copyright files of the system libraries in the AppImage to where the AppImage holds them.
 *
 * The list may name a package that the AppImage leaves to the system, such as the C library, which does no harm.
 *
 * @returns {Record<string, string>} Installed path to source path, for the bundler's `files`.
 */
export function appImageSystemLicenseFiles() {
  const output = execFileSync(
    "apt-cache",
    ["depends", "--recurse", "--installed", ...DEPENDENCY_KINDS_LEFT_OUT.map((kind) => `--no-${kind}`), ...APPIMAGE_ROOT_PACKAGES],
    { encoding: "utf8" },
  );
  const packages = new Set(parseDependencyClosure(output));
  const copyrightFile = (name) => `/usr/share/doc/${name}/copyright`;
  const missing = APPIMAGE_ROOT_PACKAGES.filter((name) => !packages.has(name) || !existsSync(copyrightFile(name)));
  if (missing.length > 0) throw new Error(`No copyright file for the AppImage libraries of ${missing.join(", ")}`);
  const files = [
    ...[...packages].map(copyrightFile).filter((file) => existsSync(file)),
    ...readdirSync(COMMON_LICENSES_DIRECTORY).map((name) => path.join(COMMON_LICENSES_DIRECTORY, name)),
  ];
  return Object.fromEntries(files.map((file) => [file, file]));
}
