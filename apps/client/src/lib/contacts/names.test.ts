import { describe, expect, it } from "vitest";
import { addedFullName, ownRowName, personMatchesQuery, personSecondaryName } from "./names";

describe("full names", () => {
  it("shows a shared full name only when the names already shown do not include it", () => {
    expect(addedFullName(["Bee", "Beatriz"], " Beatriz Ruiz ")).toBe("Beatriz Ruiz");
    expect(addedFullName(["Beatriz Ruiz", null], "beatriz ruiz")).toBeNull();
    expect(addedFullName(["Bee", "Beatriz Ruiz"], "Beatriz Ruiz")).toBeNull();
    expect(addedFullName(["Bee", null], null)).toBeNull();
    expect(addedFullName(["Bee", null], "   ")).toBeNull();
  });

  it("puts the full name on a row's secondary line only when it differs from the display name", () => {
    expect(personSecondaryName({ displayName: "Bee", fullName: "Beatriz Ruiz" })).toBe("Beatriz Ruiz");
    expect(personSecondaryName({ displayName: "Beatriz Ruiz", fullName: " BEATRIZ RUIZ" })).toBeNull();
    expect(personSecondaryName({ displayName: "Bee", fullName: null })).toBeNull();
  });
});

describe("person search", () => {
  const bee = { displayName: "Bee", fullName: "Beatriz Ruiz" };

  it("matches the display name or the shared full name, ignoring case and outer spaces", () => {
    expect(personMatchesQuery(bee, "bee")).toBe(true);
    expect(personMatchesQuery(bee, "  RUIZ ")).toBe(true);
    expect(personMatchesQuery(bee, "ana")).toBe(false);
  });

  it("matches everyone on an empty search and never on a full name the person does not share", () => {
    expect(personMatchesQuery(bee, "   ")).toBe(true);
    expect(personMatchesQuery({ displayName: "Bee", fullName: null }, "ruiz")).toBe(false);
  });
});

describe("own row name", () => {
  const labels = { suffix: "(You)", alone: "You" };

  it("marks the profile name as the viewer's own", () => {
    expect(ownRowName("  Alice ", labels)).toBe("Alice (You)");
  });

  it("falls back to the localized name alone without a profile name", () => {
    expect(ownRowName("   ", labels)).toBe("You");
  });
});
