// @vitest-environment jsdom

import { beforeEach, describe, expect, it } from "vitest";
import {
  parseMobileProjectPictures,
  readMobileProjectPictures,
  saveMobileProjectPictures,
  type MobileProjectPicture,
} from "./project-pictures";

const picture: MobileProjectPicture = {
  id: "p1",
  name: "Garden",
  color: 3,
  image: { path: "project-icons/garden.png", shown: true, crop: { x: 0.4, y: 0.6, zoom: 1.5 } },
  icon: { name: "book-open", shown: false },
};

describe("mobile project pictures", () => {
  beforeEach(() => localStorage.clear());

  it("reads back the pictures of one vault only, without the other project fields", () => {
    saveMobileProjectPictures("vault-a", [{ ...picture, status: "active" } as MobileProjectPicture]);

    expect(readMobileProjectPictures("vault-a")).toEqual([picture]);
    expect(readMobileProjectPictures("vault-b")).toEqual([]);
  });

  it("drops entries without an identity and parts that could not be drawn", () => {
    expect(parseMobileProjectPictures({ p1: picture })).toEqual([]);
    expect(parseMobileProjectPictures([
      null,
      { ...picture, id: "" },
      { ...picture, name: 4 },
      { id: "p2", name: "Plain", image: { ...picture.image, crop: { x: 2, y: 0, zoom: 1 } }, icon: { name: "Not an icon", shown: true } },
    ])).toEqual([{ id: "p2", name: "Plain", color: undefined, image: undefined, icon: undefined }]);
  });

  it("starts without pictures when the stored text is damaged", () => {
    saveMobileProjectPictures("vault-a", [picture]);
    const key = localStorage.key(0);
    if (key === null) throw new Error("expected a stored entry");
    localStorage.setItem(key, "{");

    expect(readMobileProjectPictures("vault-a")).toEqual([]);
  });
});
