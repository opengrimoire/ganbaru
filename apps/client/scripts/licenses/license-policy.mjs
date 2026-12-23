/**
 * Licenses whose code can ship inside an AGPL-3.0 app, best choice first.
 *
 * When a package offers several, the first one listed here applies. Apache-2.0 leads because one copy of its text covers every package under it.
 */
const COMPATIBLE_LICENSES = [
  "Apache-2.0",
  "MIT",
  "MIT-0",
  "ISC",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "0BSD",
  "Zlib",
  "BSL-1.0",
  "BlueOak-1.0.0",
  "Unicode-3.0",
  "Unlicense",
  "CC0-1.0",
  "MPL-2.0",
  "Apache-2.0 WITH LLVM-exception",
];

/** Licenses accepted only for the named packages, which carry data or a font instead of code. */
const LICENSES_BY_PACKAGE = {
  "@fontsource-variable/inter": ["OFL-1.1"],
  "webpki-root-certs": ["CDLA-Permissive-2.0"],
};

/**
 * Reads a license expression, including the older `MIT/Apache-2.0` form.
 *
 * @param {string} expression
 * @returns {string[][]} The alternatives, each as the licenses that apply together.
 */
export function licenseAlternatives(expression) {
  const tokens = expression.replaceAll("/", " OR ").match(/[()]|[^\s()]+/gu) ?? [];
  let position = 0;

  function readLicense() {
    const token = tokens[position++];
    if (token === "(") {
      const inner = readOr();
      if (tokens[position++] !== ")") throw new Error(`Unclosed parenthesis in license "${expression}"`);
      return inner;
    }
    if (!token || /^(?:\)|AND|OR|WITH)$/u.test(token)) throw new Error(`Cannot read license "${expression}"`);
    const name = token.replace(/^apache-2\.0$/iu, "Apache-2.0");
    if (tokens[position] !== "WITH") return [[name]];
    position += 1;
    return [[`${name} WITH ${tokens[position++]}`]];
  }

  function readAnd() {
    let alternatives = readLicense();
    while (tokens[position] === "AND") {
      position += 1;
      const right = readLicense();
      alternatives = alternatives.flatMap((left) => right.map((other) => [...new Set([...left, ...other])]));
    }
    return alternatives;
  }

  function readOr() {
    const alternatives = readAnd();
    while (tokens[position] === "OR") {
      position += 1;
      alternatives.push(...readAnd());
    }
    return alternatives;
  }

  const alternatives = readOr();
  if (position !== tokens.length) throw new Error(`Cannot read license "${expression}"`);
  return alternatives;
}

/**
 * Writes older and informal license fields as the SPDX expression they mean.
 *
 * @param {string} license
 * @returns {string}
 */
export function licenseExpression(license) {
  return license
    .replace(/^\(([^()]*)\)$/u, "$1")
    .replaceAll(/\s*\/\s*/gu, " OR ")
    .replace(/^apache-2\.0$/u, "Apache-2.0");
}

/**
 * Picks the licenses under which the app uses a package.
 *
 * @param {string} packageName
 * @param {string} expression
 * @returns {string[] | null} `null` when no alternative is compatible with AGPL-3.0.
 */
export function chooseLicenses(packageName, expression) {
  const accepted = [...COMPATIBLE_LICENSES, ...(LICENSES_BY_PACKAGE[packageName] ?? [])];
  /** An alternative is as good as its least preferred license. */
  const rank = (licenses) => Math.max(...licenses.map((license) => accepted.indexOf(license)));
  const usable = licenseAlternatives(expression)
    .filter((licenses) => licenses.every((license) => accepted.includes(license)))
    .sort((left, right) => rank(left) - rank(right));
  return usable[0] ?? null;
}
