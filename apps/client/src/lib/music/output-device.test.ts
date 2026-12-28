import { describe, expect, it } from "vitest";
import {
  MUSIC_OUTPUT_DEVICES,
  defaultMusicOutputDevice,
  isMusicOutputDevice,
  musicOutputDeviceLabelKey,
  nextMusicOutputDevice,
} from "./output-device";

describe("event music output device", () => {
  it("accepts only the known kinds", () => {
    expect(MUSIC_OUTPUT_DEVICES.every(isMusicOutputDevice)).toBe(true);
    for (const value of ["server", "Mobile", "", null, undefined, 1]) {
      expect(isMusicOutputDevice(value)).toBe(false);
    }
  });

  it("starts a new event on the kind of device that creates it", () => {
    expect(defaultMusicOutputDevice("desktop")).toBe("desktop");
    expect(defaultMusicOutputDevice("mobile")).toBe("mobile");
  });

  it("switches between the two kinds and returns after two presses", () => {
    expect(nextMusicOutputDevice("desktop")).toBe("mobile");
    expect(nextMusicOutputDevice("mobile")).toBe("desktop");
  });

  it("names each kind with its own label", () => {
    expect(musicOutputDeviceLabelKey("desktop")).toBe("calendar.eventPanel.musicOutputDesktop");
    expect(musicOutputDeviceLabelKey("mobile")).toBe("calendar.eventPanel.musicOutputPhone");
  });
});
