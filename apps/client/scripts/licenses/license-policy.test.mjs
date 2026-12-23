import { describe, expect, it } from "vitest";
import { chooseLicenses, licenseAlternatives, licenseExpression } from "./license-policy.mjs";

describe("licenseAlternatives", () => {
  it("reads every form that packages declare", () => {
    expect(licenseAlternatives("MIT/Apache-2.0")).toEqual([["MIT"], ["Apache-2.0"]]);
    expect(licenseAlternatives("apache-2.0")).toEqual([["Apache-2.0"]]);
    expect(licenseAlternatives("(MPL-2.0 OR Apache-2.0)")).toEqual([["MPL-2.0"], ["Apache-2.0"]]);
    expect(licenseAlternatives("Apache-2.0 WITH LLVM-exception OR MIT")).toEqual([["Apache-2.0 WITH LLVM-exception"], ["MIT"]]);
  });

  it("binds AND tighter than OR and distributes it over parentheses", () => {
    expect(licenseAlternatives("(MIT OR Apache-2.0) AND Unicode-3.0")).toEqual([["MIT", "Unicode-3.0"], ["Apache-2.0", "Unicode-3.0"]]);
    expect(licenseAlternatives("MIT OR ISC AND Zlib")).toEqual([["MIT"], ["ISC", "Zlib"]]);
  });

  it.each(["", "MIT OR", "(MIT", "MIT ISC", "AND MIT"])("rejects the malformed expression %j", (expression) => {
    expect(() => licenseAlternatives(expression)).toThrow();
  });
});

describe("chooseLicenses", () => {
  it("prefers Apache-2.0 and skips an incompatible alternative", () => {
    expect(chooseLicenses("a", "MIT OR Apache-2.0")).toEqual(["Apache-2.0"]);
    expect(chooseLicenses("a", "GPL-2.0-only OR MIT")).toEqual(["MIT"]);
  });

  it("refuses a package when any license that applies is incompatible", () => {
    expect(chooseLicenses("a", "GPL-2.0-only")).toBeNull();
    expect(chooseLicenses("a", "MIT AND SSPL-1.0")).toBeNull();
  });

  it("accepts a package-specific license only for its package", () => {
    expect(chooseLicenses("webpki-root-certs", "CDLA-Permissive-2.0")).toEqual(["CDLA-Permissive-2.0"]);
    expect(chooseLicenses("a", "CDLA-Permissive-2.0")).toBeNull();
  });
});

describe("licenseExpression", () => {
  it("writes older forms as SPDX and keeps parentheses that group", () => {
    expect(licenseExpression("MIT/Apache-2.0")).toBe("MIT OR Apache-2.0");
    expect(licenseExpression("(MPL-2.0 OR Apache-2.0)")).toBe("MPL-2.0 OR Apache-2.0");
    expect(licenseExpression("(MIT OR ISC) AND (Zlib OR MIT)")).toBe("(MIT OR ISC) AND (Zlib OR MIT)");
  });
});
