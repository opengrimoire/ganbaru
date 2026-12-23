import { describe, expect, it } from "vitest";
import androidCapability from "../../../src-tauri/capabilities/android.json?raw";
import desktopCapability from "../../../src-tauri/capabilities/desktop.json?raw";
import { dependencyPageUrl, filterDependencyCredits } from "./dependency-credits";

describe("dependency credits", () => {
  it("finds packages by words of the name, the authors, and the license", () => {
    const landlock = { name: "landlock", authors: ["Mickaël Salaün"], license: "MIT OR Apache-2.0" };
    const ring = { name: "ring", authors: ["Brian Smith"], license: "Apache-2.0 AND ISC" };
    expect(filterDependencyCredits([landlock, ring], "salaun LAND")).toEqual([landlock]);
    expect(filterDependencyCredits([landlock, ring], "isc")).toEqual([ring]);
    expect(filterDependencyCredits([landlock, ring], "nobody")).toEqual([]);
  });

  it("links scoped npm packages by their full name", () => {
    expect(dependencyPageUrl("npm", "@tauri-apps/api")).toBe("https://www.npmjs.com/package/@tauri-apps/api");
  });

  it("keeps every registry page inside the desktop and Android opener scopes", () => {
    for (const pages of [dependencyPageUrl("rust", "*"), dependencyPageUrl("npm", "*")]) {
      expect(desktopCapability).toContain(`"url": "${pages}"`);
      expect(androidCapability).toContain(`"url": "${pages}"`);
    }
  });
});
