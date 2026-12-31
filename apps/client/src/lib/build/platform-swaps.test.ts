import { describe, expect, it } from "vitest";
import viteConfig from "../../../vite.config.ts?raw";

const SOURCES = import.meta.glob<string>(["/src/**/*.ts", "/src/**/*.svelte", "!/src/**/*.test.ts", "!/src/**/*.test.svelte"], {
  query: "?raw",
  import: "default",
  eager: true,
});

describe("Android module swaps", () => {
  it("reach the Android build through an alias or a direct import", () => {
    const mobileFiles = Object.keys(SOURCES).filter((file) => /\.mobile\.(svelte\.ts|ts|svelte)$/.test(file));
    const unaliased = mobileFiles.filter((file) => !viteConfig.includes(`"${file.slice(1)}"`));
    const unreachable = unaliased.filter((file) => {
      const importName = file.slice(file.lastIndexOf("/") + 1).replace(/\.ts$/, "");
      return !Object.values(SOURCES).some((source) => source.includes(`/${importName}"`));
    });

    expect(mobileFiles.length).toBeGreaterThan(0);
    expect(unreachable).toEqual([]);
  });
});
