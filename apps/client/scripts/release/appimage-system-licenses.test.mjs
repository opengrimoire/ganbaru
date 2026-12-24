import { describe, expect, it } from "vitest";
import { parseDependencyClosure } from "./appimage-system-licenses.mjs";

describe("parseDependencyClosure", () => {
  it("keeps each package once and leaves out the dependency lines and virtual packages", () => {
    const output = [
      "libwebkit2gtk-4.1-0",
      "  Depends: libgtk-3-0",
      " |Depends: <libgl1-virtual>",
      "libgtk-3-0",
      "  Depends: libc6",
      "<libgl1-virtual>",
      "libc6:i386",
      "libc6",
      "",
    ].join("\n");
    expect(parseDependencyClosure(output)).toEqual(["libc6", "libgtk-3-0", "libwebkit2gtk-4.1-0"]);
  });
});
