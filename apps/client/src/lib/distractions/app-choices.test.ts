import { describe, expect, it } from "vitest";
import {
  desktopAppChoices,
  distractionsAppPickerRows,
  phoneAppChoices,
  withDistractionsListedApp,
} from "./app-choices";

const INSTALLED = phoneAppChoices([
  { name: "Zebra run", packageName: "com.example.zebra", category: "gaming" },
  { name: "Atlas", packageName: "com.example.atlas", category: null },
]);

describe("distractions app choices", () => {
  it("leaves out the desktop apps that Ganbaru never closes", () => {
    const choices = desktopAppChoices([
      { name: " Steam ", source: "desktop", detail: null, processNames: ["steam"], category: "gaming" },
      { name: "Ganbaru", source: "desktop", detail: null, processNames: ["ganbaru"], category: null },
    ]);
    expect(choices).toEqual([
      { platform: "desktop", identity: "steam", name: "Steam", matchNames: ["steam"], category: "gaming" },
    ]);
  });

  it("puts the chosen apps first and keeps one that is not installed", () => {
    const chosen = [
      { platform: "mobile" as const, identity: "com.example.zebra", name: "Zebra run", matchNames: [] },
      { platform: "mobile" as const, identity: "com.example.gone", name: "Gone", matchNames: [] },
    ];
    const rows = distractionsAppPickerRows(INSTALLED, chosen, "");
    expect(rows.map((row) => row.name)).toEqual(["Gone", "Zebra run", "Atlas"]);
    expect(rows[1].category).toBe("gaming");
  });

  it("filters by name without regard to case", () => {
    expect(distractionsAppPickerRows(INSTALLED, [], " ATL ").map((row) => row.name)).toEqual(["Atlas"]);
  });

  it("does not list one app twice and tells the same name on two platforms apart", () => {
    const phone = { platform: "mobile" as const, identity: "steam", name: "Steam", matchNames: [] };
    const computer = { platform: "desktop" as const, identity: "steam", name: "Steam", matchNames: ["steam"] };
    expect(withDistractionsListedApp([phone], phone, true)).toEqual([phone]);
    expect(withDistractionsListedApp([phone, computer], phone, false)).toEqual([computer]);
  });
});
