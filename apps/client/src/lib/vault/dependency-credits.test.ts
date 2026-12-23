import { describe, expect, it } from "vitest";
import androidCapability from "../../../src-tauri/capabilities/android.json?raw";
import desktopCapability from "../../../src-tauri/capabilities/desktop.json?raw";
import { dependencyPageUrl } from "./dependency-credits";

describe("dependency credits", () => {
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
