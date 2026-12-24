// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import PictureAvatar from "./PictureAvatar.svelte";

let mounted: { target: HTMLDivElement; component: ReturnType<typeof mount> } | null = null;

afterEach(async () => {
  if (!mounted) return;
  await unmount(mounted.component);
  mounted.target.remove();
  mounted = null;
});

function render(imagePath: string | null, loadImageUrl: (path: string) => Promise<string>): HTMLDivElement {
  const target = document.createElement("div");
  document.body.append(target);
  mounted = { target, component: mount(PictureAvatar, { target, props: { name: "Garden", imagePath, loadImageUrl } }) };
  return target;
}

async function settle(): Promise<void> {
  await Promise.resolve();
  await tick();
  flushSync();
}

describe("PictureAvatar", () => {
  it("shows neither initials nor palette color while its image is on the way", async () => {
    const reads: ((url: string) => void)[] = [];
    const target = render("project-icons/garden.png", () => new Promise((resolve) => reads.push(resolve)));
    const isPlain = () => target.textContent?.trim() === "" && target.querySelector(".image-pending") !== null;

    expect(isPlain()).toBe(true);
    flushSync();
    expect(isPlain()).toBe(true);

    reads[0]?.("data:image/png;base64,AA==");
    await settle();
    expect(target.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,AA==");
    expect(target.querySelector(".image-pending")).toBeNull();
  });

  it("draws a ready image at its size in the first frame, without reading it", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const loadImageUrl = vi.fn(() => Promise.reject(new Error("not read")));
    const readyImage = () => ({ url: "data:image/png;base64,AA==", width: 200, height: 100 });
    mounted = {
      target,
      component: mount(PictureAvatar, { target, props: { name: "Garden", imagePath: "a.png", loadImageUrl, readyImage } }),
    };

    const image = target.querySelector("img");
    expect(image?.getAttribute("src")).toBe("data:image/png;base64,AA==");
    expect(image?.classList.contains("cropped")).toBe(true);
    expect(target.querySelector("[data-picture-missing]")).toBeNull();
    flushSync();
    expect(loadImageUrl).not.toHaveBeenCalled();
  });

  it("falls back to the initials when the image cannot be read", async () => {
    const target = render("project-icons/garden.png", () => Promise.reject(new Error("missing")));
    flushSync();
    await settle();

    expect(target.querySelector("img")).toBeNull();
    expect(target.querySelector(".image-pending")).toBeNull();
    expect(target.textContent?.trim()).toBe("G");
  });

  it("shows the initials at once without an image", () => {
    const target = render(null, () => Promise.reject(new Error("not read")));
    flushSync();

    expect(target.textContent?.trim()).toBe("G");
    expect(target.querySelector(".image-pending")).toBeNull();
  });
});
