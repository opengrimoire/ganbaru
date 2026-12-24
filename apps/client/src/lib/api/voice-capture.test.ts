import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class {
    onmessage: (value: unknown) => void = () => undefined;
  },
}));

import {
  createNativeVoiceCaptureBackend,
  mapNativeVoiceCaptureEvent,
  mapVoiceInput,
  nativeVoiceCaptureFailure,
} from "$lib/api/voice-capture";
import { VoiceCaptureFailure, type VoiceCaptureEvents } from "$lib/quick-notes/voice-recorder";

const FILE = { sha256: "a".repeat(64), contentType: "audio/ogg", byteSize: 10 };
const INPUT = { id: "alsa_input.usb", label: "USB microphone", isDefault: true };

interface ChannelStub {
  onmessage: (value: unknown) => void;
}

function events(): VoiceCaptureEvents {
  return { onLevel: vi.fn(), onBytes: vi.fn(), onFailed: vi.fn() };
}

beforeEach(() => {
  invoke.mockReset();
});

describe("native voice capture contracts", () => {
  it("validates microphones and events", () => {
    expect(mapVoiceInput(INPUT)).toEqual(INPUT);
    expect(() => mapVoiceInput({ ...INPUT, id: "" })).toThrow(/id/);
    expect(mapNativeVoiceCaptureEvent({ kind: "level", level: 2, bytes: 5 })).toEqual({ kind: "level", level: 1, bytes: 5 });
    expect(mapNativeVoiceCaptureEvent({ kind: "failed" })).toEqual({ kind: "failed" });
    expect(() => mapNativeVoiceCaptureEvent({ kind: "level", level: "loud", bytes: 0 })).toThrow(/level/);
  });

  it("maps native error codes to the reasons the recorder shows", () => {
    expect(nativeVoiceCaptureFailure({ code: "no_microphone" })).toBe("no_microphone");
    expect(nativeVoiceCaptureFailure({ code: "unavailable", message: "opusenc" })).toBe("unavailable");
    expect(nativeVoiceCaptureFailure({ code: "too_large" })).toBe("too_large");
    expect(nativeVoiceCaptureFailure({ code: "not_recording" })).toBe("failed");
    expect(nativeVoiceCaptureFailure("boom")).toBe("failed");
  });
});

describe("createNativeVoiceCaptureBackend", () => {
  it("starts a capture, streams its events, and stores the audio on finish", async () => {
    invoke.mockResolvedValueOnce({ session: 7, input: INPUT });
    const listener = events();
    const session = await createNativeVoiceCaptureBackend().open("alsa_input.usb", listener);
    const [command, args] = invoke.mock.calls[0] as [string, { inputId: string; onEvent: ChannelStub }];
    expect(command).toBe("quick_notes_recording_start");
    expect(args.inputId).toBe("alsa_input.usb");
    expect(session.input).toEqual(INPUT);
    args.onEvent.onmessage({ kind: "level", level: 0.25, bytes: 400 });
    args.onEvent.onmessage({ kind: "unknown" });
    expect(listener.onLevel).toHaveBeenCalledWith(0.25);
    expect(listener.onBytes).toHaveBeenCalledWith(400);
    args.onEvent.onmessage({ kind: "failed" });
    expect(listener.onFailed).toHaveBeenCalledOnce();
    invoke.mockResolvedValueOnce(FILE);
    await expect(session.finish()).resolves.toEqual(FILE);
    expect(invoke).toHaveBeenLastCalledWith("quick_notes_recording_finish", { session: 7 });
  });

  it("cancels its session once and ignores later events", async () => {
    invoke.mockResolvedValueOnce({ session: 3, input: null });
    const listener = events();
    const session = await createNativeVoiceCaptureBackend().open(null, listener);
    const channel = (invoke.mock.calls[0][1] as { onEvent: ChannelStub }).onEvent;
    invoke.mockResolvedValue(undefined);
    session.cancel();
    session.cancel();
    channel.onmessage({ kind: "level", level: 0.5, bytes: 1 });
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenLastCalledWith("quick_notes_recording_cancel", { session: 3 });
    expect(listener.onLevel).not.toHaveBeenCalled();
  });

  it("raises the reason a capture could not start", async () => {
    invoke.mockRejectedValueOnce({ code: "no_microphone" });
    await expect(createNativeVoiceCaptureBackend().open(null, events())).rejects.toMatchObject({ failure: "no_microphone" });
  });
});
