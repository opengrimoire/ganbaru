import { describe, expect, it } from "vitest";
import {
  MUSIC_OUTPUT_DEVICES,
  isMusicOutputDevice,
  musicOutputDeviceLabelKey,
} from "./output-device";

describe("event music output device", () => {
  it("accepts only the known kinds", () => {
    expect(MUSIC_OUTPUT_DEVICES.every(isMusicOutputDevice)).toBe(true);
    for (const value of ["server", "Mobile", "", null, undefined, 1]) {
      expect(isMusicOutputDevice(value)).toBe(false);
    }
  });

  it("names each kind with its own label", () => {
    expect(musicOutputDeviceLabelKey("desktop")).toBe("calendar.eventPanel.musicOutputDesktop");
    expect(musicOutputDeviceLabelKey("mobile")).toBe("calendar.eventPanel.musicOutputPhone");
  });
});
