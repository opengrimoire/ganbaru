// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_VIDEO_RATIO, loadMusicVideoStill, videoAreaRatio, videoStillPositionS } from "./video-still";

describe("video still layout", () => {
  it("follows the shape of the video but never gets narrower than a square", () => {
    expect(videoAreaRatio(1920, 1080)).toBeCloseTo(16 / 9);
    expect(videoAreaRatio(2390, 1000)).toBeCloseTo(2.39);
    expect(videoAreaRatio(640, 480)).toBeCloseTo(4 / 3);
    expect(videoAreaRatio(1080, 1920)).toBe(1);
    expect(videoAreaRatio(0, 0)).toBe(DEFAULT_VIDEO_RATIO);
  });

  it("skips the opening of a video, but not far into a long one", () => {
    expect(videoStillPositionS(200)).toBe(20);
    expect(videoStillPositionS(7_200)).toBe(30);
    expect(videoStillPositionS(Number.NaN)).toBe(0);
    expect(videoStillPositionS(Number.POSITIVE_INFINITY)).toBe(0);
  });
});

describe("loadMusicVideoStill", () => {
  const release = vi.fn();
  const drawImage = vi.fn();
  let video: HTMLVideoElement;

  beforeEach(() => {
    vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => undefined);
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage } as unknown as null);
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => { callback(0); return 1; });
    const createElement = document.createElement.bind(document);
    vi.spyOn(document, "createElement").mockImplementation((tag: string) => {
      const element = createElement(tag);
      if (element instanceof HTMLVideoElement) video = element;
      return element;
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  function decode(width: number, height: number): void {
    Object.defineProperties(video, {
      videoWidth: { value: width }, videoHeight: { value: height }, duration: { value: 100 }, readyState: { value: 2 },
    });
    video.dispatchEvent(new Event("loadeddata"));
  }

  it("draws a later frame at a small size and lets the file go", async () => {
    const loading = loadMusicVideoStill(async () => ({ url: "http://media/clip", release }), new AbortController().signal);
    await vi.waitFor(() => expect(video.getAttribute("src")).toBe("http://media/clip"));
    decode(1280, 720);
    expect(video.currentTime).toBe(10);
    expect(drawImage).not.toHaveBeenCalled();
    video.dispatchEvent(new Event("seeked"));

    const still = await loading;
    expect(still?.ratio).toBeCloseTo(16 / 9);
    expect([still?.picture.width, still?.picture.height]).toEqual([640, 360]);
    expect(video.hasAttribute("src")).toBe(false);
    expect(release).toHaveBeenCalledOnce();
  });

  it("returns no still for a file that does not decode", async () => {
    const loading = loadMusicVideoStill(async () => ({ url: "http://media/broken", release }), new AbortController().signal);
    await vi.waitFor(() => expect(video.hasAttribute("src")).toBe(true));
    video.dispatchEvent(new Event("error"));

    expect(await loading).toBeNull();
    expect(release).toHaveBeenCalledOnce();
  });

  it("stops and lets the file go when the track changes", async () => {
    const request = new AbortController();
    const loading = loadMusicVideoStill(async () => ({ url: "http://media/clip", release }), request.signal);
    await vi.waitFor(() => expect(video.hasAttribute("src")).toBe(true));
    request.abort();

    expect(await loading).toBeNull();
    expect(drawImage).not.toHaveBeenCalled();
    expect(video.hasAttribute("src")).toBe(false);
    expect(release).toHaveBeenCalledOnce();
  });
});
