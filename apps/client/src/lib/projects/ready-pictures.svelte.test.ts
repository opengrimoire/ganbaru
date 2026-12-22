// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectImage } from "$lib/projects/types";

const assets = vi.hoisted(() => ({ projectIconAssetUrl: vi.fn<(path: string) => Promise<string>>() }));
const icons = vi.hoisted(() => ({ loadLucideIconNode: vi.fn(() => Promise.resolve(null)) }));
vi.mock("$lib/api/project-icons", () => assets);
vi.mock("$lib/projects/icons/lucide-node", () => icons);

import { keepProjectPicturesReady, readyProjectPicture } from "./ready-pictures.svelte";

/** An image element that decodes at once, which jsdom does not do. */
class DecodedImage {
  src = "";
  naturalWidth = 64;
  naturalHeight = 32;
  decode(): Promise<void> {
    return Promise.resolve();
  }
}

function image(path: string, shown = true): ProjectImage {
  return { path, shown, crop: { x: 0.5, y: 0.5, zoom: 1 } };
}

beforeEach(() => {
  vi.stubGlobal("Image", DecodedImage);
  assets.projectIconAssetUrl.mockImplementation((path) => Promise.resolve(`data:${path}`));
});

afterEach(async () => {
  await keepProjectPicturesReady([]);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe("ready project pictures", () => {
  it("has every shown image ready with its size, and reads none of the hidden ones", async () => {
    await keepProjectPicturesReady([{ image: image("a.png") }, { image: image("b.png", false) }, {}]);

    expect(readyProjectPicture("a.png")).toEqual({ url: "data:a.png", width: 64, height: 32 });
    expect(readyProjectPicture("b.png")).toBeUndefined();
    expect(assets.projectIconAssetUrl).toHaveBeenCalledTimes(1);
  });

  it("reads only new images when the places change, and releases the ones no place shows", async () => {
    await keepProjectPicturesReady([{ image: image("a.png") }, { image: image("b.png") }]);
    await keepProjectPicturesReady([{ image: image("b.png") }, { image: image("c.png") }]);

    expect(readyProjectPicture("a.png")).toBeUndefined();
    expect(readyProjectPicture("b.png")).toBeDefined();
    expect(readyProjectPicture("c.png")).toBeDefined();
    expect(assets.projectIconAssetUrl.mock.calls.map(([path]) => path)).toEqual(["a.png", "b.png", "c.png"]);
  });

  it("does not keep an image that stopped being shown while it loaded", async () => {
    let arrive = (_url: string): void => {};
    assets.projectIconAssetUrl.mockImplementationOnce(() => new Promise((resolve) => { arrive = resolve; }));
    const first = keepProjectPicturesReady([{ image: image("a.png") }]);
    await keepProjectPicturesReady([]);
    arrive("data:a.png");
    await first;

    expect(readyProjectPicture("a.png")).toBeUndefined();
  });

  it("keeps the other images when one cannot be read, and reads it again on the next pass", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const places = [{ image: image("missing.png") }, { image: image("a.png") }];
    assets.projectIconAssetUrl.mockRejectedValueOnce(new Error("missing"));
    await keepProjectPicturesReady(places);
    expect(readyProjectPicture("missing.png")).toBeUndefined();
    expect(readyProjectPicture("a.png")).toBeDefined();

    await keepProjectPicturesReady(places);
    expect(readyProjectPicture("missing.png")).toBeDefined();
  });

  it("leaves images past the memory limit to their avatars", async () => {
    const large = "x".repeat(9 * 1024 * 1024);
    assets.projectIconAssetUrl.mockImplementation(() => Promise.resolve(large));
    await keepProjectPicturesReady([{ image: image("a.png") }, { image: image("b.png") }]);

    expect(readyProjectPicture("a.png")).toBeDefined();
    expect(readyProjectPicture("b.png")).toBeUndefined();
  });

  it("loads the drawings of shown icons, but not of emojis or icons an image replaces", async () => {
    await keepProjectPicturesReady([
      { icon: { name: "rocket", shown: true } },
      { icon: { name: "emoji:🌱", shown: true } },
      { icon: { name: "anchor", shown: true }, image: image("a.png") },
    ]);
    expect(icons.loadLucideIconNode.mock.calls).toEqual([["rocket"]]);
  });
});
