import { describe, expect, it } from "vitest";
import {
  readPreferredVoiceInput,
  VOICE_INPUT_STORAGE_KEY,
  writePreferredVoiceInput,
  type VoiceInputStorage,
} from "$lib/quick-notes/voice-input-preference";

function memoryStorage(): VoiceInputStorage & { values: Map<string, string> } {
  const values = new Map<string, string>();
  return {
    values,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => {
      values.set(key, value);
    },
  };
}

const refusing: VoiceInputStorage = {
  getItem: () => {
    throw new Error("denied");
  },
  setItem: () => {
    throw new Error("denied");
  },
};

describe("voice input preference", () => {
  it("remembers the chosen microphone on this device", () => {
    const storage = memoryStorage();
    expect(readPreferredVoiceInput(storage)).toBeNull();
    expect(writePreferredVoiceInput("usb", storage)).toBe(true);
    expect(storage.values.get(VOICE_INPUT_STORAGE_KEY)).toBe("usb");
    expect(readPreferredVoiceInput(storage)).toBe("usb");
  });

  it("records with the default microphone when nothing usable is stored", () => {
    const storage = memoryStorage();
    storage.setItem(VOICE_INPUT_STORAGE_KEY, "");
    expect(readPreferredVoiceInput(storage)).toBeNull();
    expect(readPreferredVoiceInput(refusing)).toBeNull();
    expect(readPreferredVoiceInput(null)).toBeNull();
    expect(writePreferredVoiceInput("usb", refusing)).toBe(false);
    expect(writePreferredVoiceInput("usb", null)).toBe(false);
  });
});
