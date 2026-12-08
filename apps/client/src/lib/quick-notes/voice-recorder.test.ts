import { describe, expect, it, vi } from "vitest";
import {
  createVoiceRecorder,
  VOICE_RECORDING_SIZE_MARGIN_BYTES,
  VOICE_SILENCE_HINT_MS,
  VoiceCaptureFailure,
  voiceCaptureFailureOf,
  voiceRecordingDurationMs,
  type VoiceCaptureEvents,
  type VoiceCaptureSession,
  type VoiceInput,
  type VoiceRecorderDependencies,
  type VoiceRecorderPhase,
} from "$lib/quick-notes/voice-recorder";
import {
  QUICK_NOTE_RECORDING_MAX_BYTES,
  QUICK_NOTE_RECORDING_MAX_DURATION_MS,
  type QuickNoteRecordingFile,
} from "$lib/quick-notes/types";

const FILE: QuickNoteRecordingFile = { sha256: "a".repeat(64), contentType: "audio/ogg", byteSize: 3 };
const BUILT_IN: VoiceInput = { id: "built-in", label: "Built-in microphone", isDefault: true };
const USB: VoiceInput = { id: "usb", label: "USB microphone", isDefault: false };

interface PendingOpen {
  inputId: string | null;
  events: VoiceCaptureEvents;
  resolve(input?: VoiceInput | null): FakeSession;
  reject(error: unknown): void;
}

interface FakeSession extends VoiceCaptureSession {
  finish: ReturnType<typeof vi.fn<() => Promise<QuickNoteRecordingFile>>>;
  cancel: ReturnType<typeof vi.fn<() => void>>;
}

function harness() {
  let clock = 1_000;
  let tickCallback: (() => void) | null = null;
  const opens: PendingOpen[] = [];
  const phases: VoiceRecorderPhase[] = [];
  const levels: number[] = [];
  const dependencies: VoiceRecorderDependencies = {
    backend: {
      listInputs: async () => [BUILT_IN, USB],
      open: (inputId, events) => new Promise((resolve, reject) => {
        opens.push({
          inputId,
          events,
          resolve(input = BUILT_IN) {
            const session: FakeSession = {
              input,
              finish: vi.fn(async () => FILE),
              cancel: vi.fn(),
            };
            resolve(session);
            return session;
          },
          reject,
        });
      }),
    },
    now: () => clock,
    setInterval: (callback) => {
      tickCallback = callback;
      return 1 as unknown as ReturnType<typeof setInterval>;
    },
    clearInterval: () => {
      tickCallback = null;
    },
  };
  const recorder = createVoiceRecorder(dependencies, (phase) => phases.push(phase), (level) => levels.push(level));
  return {
    recorder,
    phases,
    levels,
    opens,
    advance(ms: number) {
      clock += ms;
      tickCallback?.();
    },
    ticking: () => tickCallback !== null,
    async open(inputId: string | null = null, input: VoiceInput | null = BUILT_IN) {
      const started = recorder.start(inputId);
      const session = opens[opens.length - 1].resolve(input);
      await started;
      return session;
    },
  };
}

async function settled(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("voiceRecordingDurationMs", () => {
  it("keeps the length within the limits a note accepts", () => {
    expect(voiceRecordingDurationMs(1_000, 6_400)).toBe(5_400);
    expect(voiceRecordingDurationMs(1_000, 1_000)).toBe(1);
    expect(voiceRecordingDurationMs(0, QUICK_NOTE_RECORDING_MAX_DURATION_MS * 2)).toBe(QUICK_NOTE_RECORDING_MAX_DURATION_MS);
    expect(voiceRecordingDurationMs(0, Number.NaN)).toBe(1);
  });
});

describe("voiceCaptureFailureOf", () => {
  it("keeps a backend's reason and treats anything else as a failure", () => {
    expect(voiceCaptureFailureOf(new VoiceCaptureFailure("denied"))).toBe("denied");
    expect(voiceCaptureFailureOf(new Error("boom"))).toBe("failed");
    expect(voiceCaptureFailureOf("boom")).toBe("failed");
  });
});

describe("createVoiceRecorder", () => {
  it("records the requested microphone, then stores the audio with the length it measured", async () => {
    const test = harness();
    const session = await test.open("usb", USB);
    expect(test.opens[0].inputId).toBe("usb");
    expect(test.recorder.phase).toEqual({ kind: "recording", elapsedMs: 0, input: USB, silent: false });
    test.advance(2_000);
    expect(test.recorder.phase).toMatchObject({ kind: "recording", elapsedMs: 2_000 });
    test.advance(500);
    test.recorder.finish();
    await settled();
    expect(session.finish).toHaveBeenCalledOnce();
    expect(test.recorder.phase).toEqual({ kind: "saved", recording: { ...FILE, durationMs: 2_500 } });
    expect(test.ticking()).toBe(false);
    expect(test.phases.map((phase) => phase.kind)).toEqual([
      "starting", "recording", "recording", "recording", "saving", "saved",
    ]);
  });

  it("forwards loudness and says when the microphone stays silent", async () => {
    const test = harness();
    const events = (await test.open(), test.opens[0].events);
    events.onLevel(0.001);
    test.advance(VOICE_SILENCE_HINT_MS);
    expect(test.recorder.phase).toMatchObject({ kind: "recording", silent: true });
    events.onLevel(0.2);
    test.advance(200);
    expect(test.recorder.phase).toMatchObject({ kind: "recording", silent: false });
    test.advance(VOICE_SILENCE_HINT_MS - 400);
    expect(test.recorder.phase).toMatchObject({ kind: "recording", silent: false });
    expect(test.levels).toEqual([0.001, 0.2]);
  });

  it("switching microphones drops the audio so far and records the new one from the start", async () => {
    const test = harness();
    const first = await test.open();
    test.advance(4_000);
    const switched = test.recorder.switchInput("usb");
    expect(first.cancel).toHaveBeenCalledOnce();
    expect(test.recorder.phase).toEqual({ kind: "starting", inputId: "usb" });
    test.opens[1].resolve(USB);
    await switched;
    expect(test.recorder.phase).toEqual({ kind: "recording", elapsedMs: 0, input: USB, silent: false });
    test.opens[0].events.onLevel(0.5);
    expect(test.levels).toEqual([0]);
  });

  it("releases a microphone that opens after a newer start", async () => {
    const test = harness();
    const first = test.recorder.start(null);
    const second = test.recorder.switchInput("usb");
    const late = test.opens[0].resolve();
    await first;
    expect(late.cancel).toHaveBeenCalledOnce();
    test.opens[1].resolve(USB);
    await second;
    expect(test.recorder.phase).toMatchObject({ kind: "recording", input: USB });
  });

  it("drops the audio and releases the microphone on cancel", async () => {
    const test = harness();
    const session = await test.open();
    test.recorder.cancel();
    await settled();
    expect(test.recorder.phase).toEqual({ kind: "cancelled" });
    expect(session.cancel).toHaveBeenCalledOnce();
    expect(session.finish).not.toHaveBeenCalled();
  });

  it("releases a microphone granted after the user cancelled", async () => {
    const test = harness();
    const started = test.recorder.start();
    test.recorder.cancel();
    const session = test.opens[0].resolve();
    await started;
    expect(test.recorder.phase).toEqual({ kind: "cancelled" });
    expect(session.cancel).toHaveBeenCalledOnce();
  });

  it("reports why the microphone did not open, and starts over on retry", async () => {
    const test = harness();
    const started = test.recorder.start();
    test.opens[0].reject(new VoiceCaptureFailure("no_microphone"));
    await started;
    expect(test.recorder.phase).toEqual({ kind: "failed", failure: "no_microphone" });
    await test.open();
    expect(test.recorder.phase.kind).toBe("recording");
  });

  it("stops by itself at the longest length a note accepts", async () => {
    const test = harness();
    const session = await test.open();
    test.advance(QUICK_NOTE_RECORDING_MAX_DURATION_MS + 50);
    await settled();
    expect(session.finish).toHaveBeenCalledOnce();
    expect(test.recorder.phase).toMatchObject({
      kind: "saved",
      recording: { durationMs: QUICK_NOTE_RECORDING_MAX_DURATION_MS },
    });
  });

  it("stops by itself before the audio outgrows the size limit", async () => {
    const test = harness();
    const session = await test.open();
    test.opens[0].events.onBytes(QUICK_NOTE_RECORDING_MAX_BYTES - VOICE_RECORDING_SIZE_MARGIN_BYTES - 1);
    expect(session.finish).not.toHaveBeenCalled();
    test.opens[0].events.onBytes(QUICK_NOTE_RECORDING_MAX_BYTES - VOICE_RECORDING_SIZE_MARGIN_BYTES);
    await settled();
    expect(session.finish).toHaveBeenCalledOnce();
    expect(test.recorder.phase.kind).toBe("saved");
  });

  it("reports a recording the capture could not store", async () => {
    const test = harness();
    const session = await test.open();
    session.finish.mockRejectedValue(new VoiceCaptureFailure("empty"));
    test.recorder.finish();
    await settled();
    expect(test.recorder.phase).toEqual({ kind: "failed", failure: "empty" });
  });

  it("fails and releases the microphone when the capture stops on its own", async () => {
    const test = harness();
    const session = await test.open();
    test.opens[0].events.onFailed();
    expect(test.recorder.phase).toEqual({ kind: "failed", failure: "failed" });
    expect(session.cancel).toHaveBeenCalledOnce();
    test.recorder.finish();
    expect(session.finish).not.toHaveBeenCalled();
  });
});
