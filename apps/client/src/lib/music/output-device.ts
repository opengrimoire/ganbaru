import type { PlatformShell } from "$lib/platform";

/** The kinds of device that can play the music and the soundscape of an event. */
export const MUSIC_OUTPUT_DEVICES = ["desktop", "mobile"] as const;
export type MusicOutputDevice = (typeof MUSIC_OUTPUT_DEVICES)[number];

/** The kind that plays an event which names none. */
export const UNSET_MUSIC_OUTPUT_DEVICE: MusicOutputDevice = "desktop";

/** Returns whether an unknown value names a kind of device that plays event music. */
export function isMusicOutputDevice(value: unknown): value is MusicOutputDevice {
  return MUSIC_OUTPUT_DEVICES.some((device) => device === value);
}

/** Returns the kind that plays the music of a new event: the kind of the device that creates it. */
export function defaultMusicOutputDevice(shell: PlatformShell): MusicOutputDevice {
  return shell === "mobile" ? "mobile" : "desktop";
}

/** Returns the kind that one press of the event panel control selects. */
export function nextMusicOutputDevice(device: MusicOutputDevice): MusicOutputDevice {
  return device === "desktop" ? "mobile" : "desktop";
}

/** Returns the catalog key of the name of a kind of device. */
export function musicOutputDeviceLabelKey(device: MusicOutputDevice) {
  return device === "mobile"
    ? "calendar.eventPanel.musicOutputPhone" as const
    : "calendar.eventPanel.musicOutputDesktop" as const;
}
