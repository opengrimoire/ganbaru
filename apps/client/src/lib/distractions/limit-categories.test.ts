import { describe, expect, it } from "vitest";
import { distractionsLimitCategories, distractionsLimitCategoryOptions } from "./limit-categories";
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

  it("keeps chooser order and leaves out a category that was removed", () => {
    const options = distractionsLimitCategoryOptions([], (_key, id) => id);
    expect(distractionsLimitCategories(options, ["custom-1", "gaming", "social-media"]).map((option) => option.id))
      .toEqual(DISTRACTIONS_CATEGORY_IDS.filter((id) => id === "gaming" || id === "social-media"));
  });
});
