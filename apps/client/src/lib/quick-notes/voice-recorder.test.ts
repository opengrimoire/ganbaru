import { describe, expect, it, vi } from "vitest";
import {
  chooseVoiceRecordingMimeType,
  createVoiceRecorder,
  VOICE_RECORDING_SIZE_MARGIN_BYTES,
  voiceRecorderFailureFrom,
  voiceRecordingDurationMs,
  type VoiceRecorderDependencies,
  type VoiceRecorderEvents,
  type VoiceRecorderPhase,
} from "$lib/quick-notes/voice-recorder";
import {
  QUICK_NOTE_RECORDING_MAX_BYTES,
  QUICK_NOTE_RECORDING_MAX_DURATION_MS,
  type QuickNoteRecordingFile,
} from "$lib/quick-notes/types";

const FILE: QuickNoteRecordingFile = { sha256: "a".repeat(64), contentType: "audio/webm", byteSize: 3 };

interface Harness {
  dependencies: VoiceRecorderDependencies;
  phases: VoiceRecorderPhase[];
  events: () => VoiceRecorderEvents;
  recorder: { start: ReturnType<typeof vi.fn>; stop: ReturnType<typeof vi.fn> };
  options: () => MediaRecorderOptions;
  track: { stop: ReturnType<typeof vi.fn> };
  advance(ms: number): void;
  importRecording: ReturnType<typeof vi.fn>;
  resolveMedia(): void;
  rejectMedia(error: unknown): void;
}

function harness(overrides: Partial<VoiceRecorderDependencies> = {}): Harness {
  let clock = 1_000;
  let tickCallback: (() => void) | null = null;
  let capturedEvents: VoiceRecorderEvents | null = null;
  let capturedOptions: MediaRecorderOptions | null = null;
  const track = { stop: vi.fn() };
  const stream = { getTracks: () => [track] } as unknown as MediaStream;
  let resolveMedia: (stream: MediaStream) => void = () => {};
  let rejectMedia: (error: unknown) => void = () => {};
  const recorder = {
    start: vi.fn(),
    stop: vi.fn(() => capturedEvents?.onStop()),
  };
  const importRecording = vi.fn(async (bytes: Uint8Array) => ({ ...FILE, byteSize: bytes.length }));
  const phases: VoiceRecorderPhase[] = [];
  const dependencies: VoiceRecorderDependencies = {
    getUserMedia: () => new Promise<MediaStream>((resolve, reject) => {
      resolveMedia = resolve;
      rejectMedia = reject;
    }),
    isTypeSupported: (type) => type === "audio/webm;codecs=opus",
    createRecorder(_stream, options, events) {
      capturedOptions = options;
      capturedEvents = events;
      return recorder;
    },
    importRecording,
    now: () => clock,
    setInterval: (callback) => {
      tickCallback = callback;
      return 1 as unknown as ReturnType<typeof setInterval>;
    },
    clearInterval: () => {
      tickCallback = null;
    },
    ...overrides,
  };
  return {
    dependencies,
    phases,
    events: () => {
      if (capturedEvents === null) throw new Error("recorder was not created");
      return capturedEvents;
    },
    recorder,
    options: () => {
      if (capturedOptions === null) throw new Error("recorder was not created");
      return capturedOptions;
    },
    track,
    advance(ms) {
      clock += ms;
      tickCallback?.();
    },
    importRecording,
    resolveMedia: () => resolveMedia(stream),
    rejectMedia: (error) => rejectMedia(error),
  };
}

async function startRecording(test: Harness) {
  const recorder = createVoiceRecorder(test.dependencies, (phase) => test.phases.push(phase));
  const started = recorder.start();
  test.resolveMedia();
  await started;
  return recorder;
}

async function settled(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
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

describe("voiceRecordingDurationMs", () => {
  it("keeps the length within the limits a note accepts", () => {
    expect(voiceRecordingDurationMs(1_000, 6_400)).toBe(5_400);
    expect(voiceRecordingDurationMs(1_000, 1_000)).toBe(1);
    expect(voiceRecordingDurationMs(0, QUICK_NOTE_RECORDING_MAX_DURATION_MS * 2)).toBe(QUICK_NOTE_RECORDING_MAX_DURATION_MS);
    expect(voiceRecordingDurationMs(0, Number.NaN)).toBe(1);
  });
});

describe("createVoiceRecorder", () => {
  it("records, then stores the audio with the length it measured", async () => {
    const test = harness();
    const recorder = await startRecording(test);
    expect(test.options()).toEqual({ audioBitsPerSecond: 64_000, mimeType: "audio/webm;codecs=opus" });
    expect(test.recorder.start).toHaveBeenCalledWith(1_000);
    test.advance(2_000);
    expect(recorder.phase).toMatchObject({ kind: "recording", elapsedMs: 2_000 });
    test.events().onData(new Blob([new Uint8Array([1, 2, 3])]));
    test.advance(500);
    recorder.finish();
    await settled();
    expect(test.importRecording).toHaveBeenCalledOnce();
    expect(recorder.phase).toEqual({ kind: "saved", recording: { ...FILE, durationMs: 2_500 } });
    expect(test.track.stop).toHaveBeenCalled();
    expect(test.phases.map((phase) => phase.kind)).toEqual([
      "starting", "recording", "recording", "recording", "saving", "saved",
    ]);
  });

  it("lets the recorder choose its format when no preferred one is supported", async () => {
    const test = harness({ isTypeSupported: () => false });
    await startRecording(test);
    expect(test.options()).toEqual({ audioBitsPerSecond: 64_000 });
  });

  it("drops the audio and releases the microphone on cancel", async () => {
    const test = harness();
    const recorder = await startRecording(test);
    test.events().onData(new Blob([new Uint8Array([1])]));
    recorder.cancel();
    await settled();
    expect(recorder.phase).toEqual({ kind: "cancelled" });
    expect(test.importRecording).not.toHaveBeenCalled();
    expect(test.track.stop).toHaveBeenCalled();
  });

  it("releases a microphone granted after the user cancelled", async () => {
    const test = harness();
    const recorder = createVoiceRecorder(test.dependencies, () => {});
    const started = recorder.start();
    recorder.cancel();
    test.resolveMedia();
    await started;
    expect(recorder.phase).toEqual({ kind: "cancelled" });
    expect(test.track.stop).toHaveBeenCalled();
    expect(test.recorder.start).not.toHaveBeenCalled();
  });

  it("reports a refused microphone", async () => {
    const test = harness();
    const recorder = createVoiceRecorder(test.dependencies, () => {});
    const started = recorder.start();
    test.rejectMedia({ name: "NotAllowedError" });
    await started;
    expect(recorder.phase).toEqual({ kind: "failed", failure: "denied" });
  });

  it("reports a webview that cannot record", async () => {
    const recorder = createVoiceRecorder(harness({ isTypeSupported: null }).dependencies, () => {});
    await recorder.start();
    expect(recorder.phase).toEqual({ kind: "failed", failure: "unavailable" });
  });

  it("stops by itself at the longest length a note accepts", async () => {
    const test = harness();
    const recorder = await startRecording(test);
    test.events().onData(new Blob([new Uint8Array([1])]));
    test.advance(QUICK_NOTE_RECORDING_MAX_DURATION_MS + 50);
    await settled();
    expect(test.recorder.stop).toHaveBeenCalledOnce();
    expect(recorder.phase).toMatchObject({
      kind: "saved",
      recording: { durationMs: QUICK_NOTE_RECORDING_MAX_DURATION_MS },
    });
  });

  it("stops by itself before the audio outgrows the size limit", async () => {
    const test = harness();
    test.importRecording.mockResolvedValue(FILE);
    const recorder = await startRecording(test);
    test.events().onData(new Blob([new Uint8Array(QUICK_NOTE_RECORDING_MAX_BYTES - VOICE_RECORDING_SIZE_MARGIN_BYTES)]));
    await settled();
    expect(test.recorder.stop).toHaveBeenCalledOnce();
    expect(recorder.phase.kind).toBe("saved");
  });

  it("reports an empty recording without storing it", async () => {
    const test = harness();
    const recorder = await startRecording(test);
    recorder.finish();
    await settled();
    expect(recorder.phase).toEqual({ kind: "failed", failure: "empty" });
    expect(test.importRecording).not.toHaveBeenCalled();
  });

  it("reports a recording the vault refuses", async () => {
    const test = harness();
    test.importRecording.mockRejectedValue({ code: "too_large", message: "too large" });
    const recorder = await startRecording(test);
    test.events().onData(new Blob([new Uint8Array([1])]));
    recorder.finish();
    await settled();
    expect(recorder.phase).toEqual({ kind: "failed", failure: "too_large" });
  });

  it("fails and releases the microphone when the recorder errors", async () => {
    const test = harness();
    const recorder = await startRecording(test);
    test.events().onError();
    expect(recorder.phase).toEqual({ kind: "failed", failure: "failed" });
    expect(test.track.stop).toHaveBeenCalled();
    test.events().onStop();
    expect(recorder.phase).toEqual({ kind: "failed", failure: "failed" });
  });
});
