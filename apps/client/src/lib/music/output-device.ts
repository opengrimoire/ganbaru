/** The kinds of device that can play the music and the soundscape of an event, in the order the event panel shows them. */
export const MUSIC_OUTPUT_DEVICES = ["desktop", "mobile"] as const;
export type MusicOutputDevice = (typeof MUSIC_OUTPUT_DEVICES)[number];

/** The kind that plays a new event, whichever device creates it, and an event which names none. */
export const UNSET_MUSIC_OUTPUT_DEVICE: MusicOutputDevice = "desktop";

/** Returns whether an unknown value names a kind of device that plays event music. */
export function isMusicOutputDevice(value: unknown): value is MusicOutputDevice {
  return MUSIC_OUTPUT_DEVICES.some((device) => device === value);
}

/** Returns the catalog key of the name of a kind of device. */
export function musicOutputDeviceLabelKey(device: MusicOutputDevice) {
  return device === "mobile"
    ? "calendar.eventPanel.musicOutputPhone" as const
    : "calendar.eventPanel.musicOutputDesktop" as const;
}
