import { describe, expect, it } from "vitest";
import { PROJECT_EMOJI_ENTRIES } from "$lib/projects/icons/emoji-catalog.generated";
import {
  drawnPictureIcon,
  isPictureIconName,
  pictureIconEmoji,
  pictureIconFromPickerValue,
  pictureIconPickerValue,
  pictureIconsEqual,
} from "./picture-icon";

describe("picture icons", () => {
  it("draws a shown icon unless an image covers it", () => {
    const icon = { name: "rocket", shown: true };
    expect(drawnPictureIcon(icon, false)).toBe("rocket");
    expect(drawnPictureIcon(icon, true)).toBeNull();
    expect(drawnPictureIcon({ ...icon, shown: false }, false)).toBeNull();
    expect(drawnPictureIcon(undefined, false)).toBeNull();
  });

  it("passes a slug through the icon picker and refuses its other values", () => {
    expect(pictureIconFromPickerValue(pictureIconPickerValue("book-open"))).toBe("book-open");
    expect(pictureIconFromPickerValue("lucide:rocket:4")).toBe("rocket");
    expect(pictureIconFromPickerValue(pictureIconPickerValue(null))).toBeNull();
    expect(pictureIconFromPickerValue("emoji:x")).toBeNull();
    expect(pictureIconFromPickerValue("custom-emoji:party")).toBeNull();
  });

  it("passes every emoji of the picker through unchanged", () => {
    const refused = PROJECT_EMOJI_ENTRIES.filter(({ emoji }) => {
      const name = pictureIconFromPickerValue(`emoji:${emoji}`);
      return name === null || pictureIconPickerValue(name) !== `emoji:${emoji}` || pictureIconEmoji(name) !== emoji;
    });
    expect(refused).toEqual([]);
    expect(isPictureIconName("emoji:👩🏽‍🚀")).toBe(true);
  });

  it("reads no emoji from a slug or from other text", () => {
    for (const name of ["rocket", "emoji:", "emoji:7", "emoji:hi 🎧", `emoji:${"🎧".repeat(30)}`]) {
      expect(pictureIconEmoji(name)).toBeNull();
    }
  });

  it("accepts only slugs and emoji as names, not what the picker would replace with a default", () => {
    expect(isPictureIconName("folder")).toBe(true);
    for (const value of ["", "Book Open", "rocket:4", "../x", "emoji:", 4, null, undefined]) {
      expect(isPictureIconName(value)).toBe(false);
    }
  });

  it("tells icons apart by name and whether they show", () => {
    const icon = { name: "rocket", shown: true };
    expect(pictureIconsEqual(icon, { ...icon })).toBe(true);
    expect(pictureIconsEqual(undefined, undefined)).toBe(true);
    expect(pictureIconsEqual(icon, undefined)).toBe(false);
    expect(pictureIconsEqual(icon, { ...icon, shown: false })).toBe(false);
    expect(pictureIconsEqual(icon, { ...icon, name: "book" })).toBe(false);
  });
});
