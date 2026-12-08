/** Device-local key of the microphone the user last chose for voice recordings; microphones belong to the device. */
export const VOICE_INPUT_STORAGE_KEY = "ganbaru-quick-notes-voice-input";

/** The parts of `Storage` the preference uses. */
export type VoiceInputStorage = Pick<Storage, "getItem" | "setItem">;

function defaultStorage(): VoiceInputStorage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** The microphone the user last chose on this device, or null to record with the default one. */
export function readPreferredVoiceInput(storage: VoiceInputStorage | null = defaultStorage()): string | null {
  try {
    const value = storage?.getItem(VOICE_INPUT_STORAGE_KEY) ?? null;
    return value === null || value === "" ? null : value;
  } catch {
    // Storage the webview refuses behaves like a device without a choice.
    return null;
  }
}

/** Remembers the microphone the user chose; returns whether the choice was stored. */
export function writePreferredVoiceInput(id: string, storage: VoiceInputStorage | null = defaultStorage()): boolean {
  if (storage === null) return false;
  try {
    storage.setItem(VOICE_INPUT_STORAGE_KEY, id);
    return true;
  } catch {
    return false;
  }
}
