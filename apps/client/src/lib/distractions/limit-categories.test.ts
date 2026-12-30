import { describe, expect, it } from "vitest";
import { distractionsLimitCategories, distractionsLimitCategoryOptions, distractionsLimitName } from "./limit-categories";
import { DISTRACTIONS_CATEGORY_IDS } from "./rules";

const custom = { id: "custom-1", name: "Forums", enabled: true, hosts: [], apps: [] };

describe("limit categories", () => {
  it("lists built-in categories before the ones the user made", () => {
    const options = distractionsLimitCategoryOptions([custom], (_key, id) => `name of ${id}`);
    expect(options.map((option) => option.id)).toEqual([...DISTRACTIONS_CATEGORY_IDS, "custom-1"]);
    expect(options[0]?.name).toBe(`name of ${DISTRACTIONS_CATEGORY_IDS[0]}`);
    expect(options.at(-1)?.name).toBe("Forums");
  });

  it("gives every category its own color", () => {
    const options = distractionsLimitCategoryOptions([custom], (_key, id) => id);
    expect(new Set(options.map((option) => option.color)).size).toBe(options.length);
  });

  it("names the limit of a category after the category, and any other limit by its stored name", () => {
    const options = distractionsLimitCategoryOptions([custom], (_key, id) => `name of ${id}`);
    expect(distractionsLimitName({ name: "Gaming", ownerCategory: "gaming" }, options)).toBe("name of gaming");
    expect(distractionsLimitName({ name: "Old name", ownerCategory: "custom-1" }, options)).toBe("Forums");
    expect(distractionsLimitName({ name: "Evenings", ownerCategory: null }, options)).toBe("Evenings");
    expect(distractionsLimitName({ name: "Evenings" }, options)).toBe("Evenings");
    expect(distractionsLimitName({ name: "Kept", ownerCategory: "custom-gone" }, options)).toBe("Kept");
  });

  it("keeps chooser order and leaves out a category that was removed", () => {
    const options = distractionsLimitCategoryOptions([], (_key, id) => id);
    expect(distractionsLimitCategories(options, ["custom-1", "gaming", "social-media"]).map((option) => option.id))
      .toEqual(DISTRACTIONS_CATEGORY_IDS.filter((id) => id === "gaming" || id === "social-media"));
  });
});
