import { filterByWords } from "$lib/utils/word-search";

/** An open source package Ganbaru depends on directly. */
export interface DependencyCredit {
  name: string;
  /** Whom the package names as its authors, or its license as copyright holders. */
  authors: readonly string[];
  /** The package's license as an SPDX expression. */
  license: string;
}

/** The registry a dependency comes from. */
export type DependencyRegistry = "rust" | "npm";

const REGISTRY_PAGE_BASE_URLS: Record<DependencyRegistry, string> = {
  rust: "https://crates.io/crates/",
  npm: "https://www.npmjs.com/package/",
};

/** Returns the registry page of a dependency, which links its source and license text. */
export function dependencyPageUrl(registry: DependencyRegistry, name: string): string {
  return `${REGISTRY_PAGE_BASE_URLS[registry]}${name}`;
}

/** Credits whose name, authors, and license together hold every word of `query`. */
export function filterDependencyCredits(
  credits: readonly DependencyCredit[],
  query: string,
): readonly DependencyCredit[] {
  return filterByWords(credits, query, ({ name, authors, license }) => [name, ...authors, license].join(" "));
}
