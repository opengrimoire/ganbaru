import { describe, expect, it, vi } from "vitest";
import {
  chooseVoiceRecordingMimeType,
  createWebVoiceCaptureBackend,
  voiceRecorderFailureFrom,
  webVoiceInputs,
  type MediaRecorderEvents,
  type WebVoiceCaptureDependencies,
} from "$lib/quick-notes/web-voice-capture";
import { VoiceCaptureFailure, type VoiceCaptureEvents } from "$lib/quick-notes/voice-recorder";
import type { QuickNoteRecordingFile } from "$lib/quick-notes/types";

const FILE: QuickNoteRecordingFile = { sha256: "a".repeat(64), contentType: "audio/webm", byteSize: 3 };

function device(deviceId: string, label: string, groupId = deviceId, kind: MediaDeviceKind = "audioinput"): MediaDeviceInfo {
  return { deviceId, label, groupId, kind, toJSON: () => ({}) };
}

function harness(overrides: Partial<WebVoiceCaptureDependencies> = {}) {
  const track = {
    stop: vi.fn(),
    label: "USB microphone",
    getSettings: () => ({ deviceId: "usb" }),
  };
  const stream = { getTracks: () => [track], getAudioTracks: () => [track] } as unknown as MediaStream;
  let recorderEvents: MediaRecorderEvents | null = null;
  const recorder = { start: vi.fn(), stop: vi.fn(() => recorderEvents?.onStop()) };
  const stopMeter = vi.fn();
  let meterCallback: ((level: number) => void) | null = null;
  const getUserMedia = vi.fn(async (_constraints: MediaStreamConstraints) => stream);
  const importRecording = vi.fn(async (bytes: Uint8Array) => ({ ...FILE, byteSize: bytes.length }));
  const dependencies: WebVoiceCaptureDependencies = {
    getUserMedia,
    enumerateDevices: async () => [],
    isTypeSupported: (type) => type === "audio/webm;codecs=opus",
    createRecorder(_stream, _options, events) {
      recorderEvents = events;
      return recorder;
    },
    meterLevel(_stream, onLevel) {
      meterCallback = onLevel;
      return stopMeter;
    },
    importRecording,
    ...overrides,
  };
  const events: VoiceCaptureEvents = { onLevel: vi.fn(), onBytes: vi.fn(), onFailed: vi.fn() };
  return {
    backend: createWebVoiceCaptureBackend(dependencies),
    events,
    track,
    recorder,
    stopMeter,
    getUserMedia,
    importRecording,
    recorderEvents: () => {
      if (recorderEvents === null) throw new Error("recorder was not created");
      return recorderEvents;
    },
    meter: (level: number) => meterCallback?.(level),
  };
}

describe("chooseVoiceRecordingMimeType", () => {
  it("prefers Opus in WebM and falls back through the containers the vault accepts", () => {
    expect(chooseVoiceRecordingMimeType(() => true)).toBe("audio/webm;codecs=opus");
    expect(chooseVoiceRecordingMimeType((type) => type === "audio/mp4")).toBe("audio/mp4");
    expect(chooseVoiceRecordingMimeType(() => false)).toBeNull();
  });

  it("treats a throwing support check as unsupported", () => {
    expect(chooseVoiceRecordingMimeType((type) => {
      if (type.startsWith("audio/webm")) throw new Error("boom");
      return type === "audio/ogg;codecs=opus";
    })).toBe("audio/ogg;codecs=opus");
  });
});

describe("voiceRecorderFailureFrom", () => {
  it("separates refused, missing, and failed microphones", () => {
    expect(voiceRecorderFailureFrom({ name: "NotAllowedError" })).toBe("denied");
    expect(voiceRecorderFailureFrom({ name: "SecurityError" })).toBe("denied");
    expect(voiceRecorderFailureFrom({ name: "NotFoundError" })).toBe("no_microphone");
    expect(voiceRecorderFailureFrom({ name: "NotReadableError" })).toBe("failed");
    expect(voiceRecorderFailureFrom("boom")).toBe("failed");
  });
});

describe("webVoiceInputs", () => {
  it("lists microphones once, with the device Chromium's default alias points at first", () => {
    expect(webVoiceInputs([
      device("default", "Default - Headset", "headset"),
      device("communications", "Communications - Headset", "headset"),
      device("built-in", "Built-in", "built-in"),
      device("headset", "Headset", "headset"),
      device("speaker", "Speaker", "speaker", "audiooutput"),
    ])).toEqual([
      { id: "headset", label: "Headset", isDefault: true },
      { id: "built-in", label: "Built-in", isDefault: false },
    ]);
  });

  it("treats the first microphone as the default without an alias, and skips unnamed placeholders", () => {
    expect(webVoiceInputs([device("", ""), device("a", "A"), device("b", "B")])).toEqual([
      { id: "a", label: "A", isDefault: true },
      { id: "b", label: "B", isDefault: false },
    ]);
  });
});

describe("createWebVoiceCaptureBackend", () => {
  it("records the chosen microphone, reports level and size, and stores the audio", async () => {
    const test = harness();
    const session = await test.backend.open("usb", test.events);
    expect(test.getUserMedia).toHaveBeenCalledWith({
      audio: { echoCancellation: true, noiseSuppression: true, deviceId: { exact: "usb" } },
      video: false,
    });
    expect(session.input).toEqual({ id: "usb", label: "USB microphone", isDefault: false });
    expect(test.recorder.start).toHaveBeenCalledWith(1_000);
    test.meter(0.3);
    expect(test.events.onLevel).toHaveBeenCalledWith(0.3);
    test.recorderEvents().onData(new Blob([new Uint8Array([1, 2, 3])]));
    expect(test.events.onBytes).toHaveBeenCalledWith(3);
    await expect(session.finish()).resolves.toEqual({ ...FILE, byteSize: 3 });
    expect(test.track.stop).toHaveBeenCalled();
    expect(test.stopMeter).toHaveBeenCalledOnce();
  });

  it("falls back to the default microphone when the chosen one is gone", async () => {
    const test = harness();
    test.getUserMedia.mockRejectedValueOnce({ name: "OverconstrainedError" });
    await test.backend.open("unplugged", test.events);
    expect(test.getUserMedia).toHaveBeenLastCalledWith({
      audio: { echoCancellation: true, noiseSuppression: true },
      video: false,
    });
  });

  it("reports a refused microphone and a webview that cannot record", async () => {
    const refused = harness();
    refused.getUserMedia.mockRejectedValueOnce({ name: "NotAllowedError" });
    await expect(refused.backend.open(null, refused.events)).rejects.toEqual(new VoiceCaptureFailure("denied"));
    const unable = harness({ isTypeSupported: null });
    await expect(unable.backend.open(null, unable.events)).rejects.toEqual(new VoiceCaptureFailure("unavailable"));
  });

  it("reports an empty recording without storing it", async () => {
    const test = harness();
    const session = await test.backend.open(null, test.events);
    await expect(session.finish()).rejects.toEqual(new VoiceCaptureFailure("empty"));
    expect(test.importRecording).not.toHaveBeenCalled();
  });

  it("reports a recording the vault refuses as too large", async () => {
    const test = harness();
    test.importRecording.mockRejectedValue({ code: "too_large", message: "too large" });
    const session = await test.backend.open(null, test.events);
    test.recorderEvents().onData(new Blob([new Uint8Array([1])]));
    await expect(session.finish()).rejects.toEqual(new VoiceCaptureFailure("too_large"));
  });

  it("drops the audio and releases the microphone on cancel", async () => {
    const test = harness();
    const session = await test.backend.open(null, test.events);
    test.recorderEvents().onData(new Blob([new Uint8Array([1])]));
    session.cancel();
    expect(test.track.stop).toHaveBeenCalled();
    expect(test.stopMeter).toHaveBeenCalledOnce();
  });

  it("reports a recorder error once and releases the microphone", async () => {
    const test = harness();
    await test.backend.open(null, test.events);
    test.recorderEvents().onError();
    test.recorderEvents().onError();
    expect(test.events.onFailed).toHaveBeenCalledOnce();
    expect(test.track.stop).toHaveBeenCalled();
  });

  it("releases the microphone when the recorder cannot start", async () => {
    const test = harness({ createRecorder: () => { throw new Error("unsupported"); } });
    await expect(test.backend.open(null, test.events)).rejects.toEqual(new VoiceCaptureFailure("unavailable"));
    expect(test.track.stop).toHaveBeenCalled();
    expect(test.stopMeter).not.toHaveBeenCalled();
  });
});
