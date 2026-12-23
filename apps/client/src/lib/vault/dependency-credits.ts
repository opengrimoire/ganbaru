/** An open source package Ganbaru depends on directly. */
export interface DependencyCredit {
  name: string;
  /** Who the package or its license names as authors. */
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
