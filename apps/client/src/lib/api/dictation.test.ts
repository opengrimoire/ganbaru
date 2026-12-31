import { beforeEach, describe, expect, it, vi } from "vitest";
import { DictationError, type DictationMessage } from "$lib/dictation/types";
import type { WebMicrophoneEvents } from "$lib/dictation/web-microphone";

const { invokeMock, microphone } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  microphone: { events: null as WebMicrophoneEvents | null, close: vi.fn(), open: vi.fn() },
}));

const recordingFile = vi.hoisted(() => ({ read: vi.fn(), decode: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: class {
    onmessage: (value: unknown) => void = () => undefined;
  },
}));

vi.mock("$lib/dictation/web-microphone", () => ({
  openWebMicrophone: (events: WebMicrophoneEvents) => microphone.open(events),
}));

vi.mock("$lib/api/quick-notes", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/quick-notes")>(),
  readQuickNoteRecording: recordingFile.read,
}));

vi.mock("$lib/dictation/recording-audio", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/dictation/recording-audio")>(),
  decodeRecording: recordingFile.decode,
}));

import { QuickNoteRecordingError } from "$lib/api/quick-notes";
import type { QuickNoteRecordingFile } from "$lib/quick-notes/types";
import { dictationCommandFailure, mapDictationMessage, startDictation, transcribeRecording } from "./dictation";

function calls(command: string): unknown[] {
  return invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
}

beforeEach(() => {
  invokeMock.mockReset();
  microphone.close.mockReset();
  microphone.events = null;
  microphone.open.mockReset().mockImplementation(async (events: WebMicrophoneEvents) => {
    microphone.events = events;
    return microphone.close;
  });
});

describe("dictation messages", () => {
  it("accepts every kind the native side sends", () => {
    const word = { text: "Hola", join: false, start: 0.1, end: 0.5 };
    expect(mapDictationMessage({ kind: "text", committed: [word], pending: [] })).toEqual({ kind: "text", committed: [word], pending: [] });
    expect(mapDictationMessage({ kind: "ready", confined: true })).toEqual({ kind: "ready" });
    expect(mapDictationMessage({ kind: "level", level: 3 })).toEqual({ kind: "level", level: 1 });
    expect(mapDictationMessage({ kind: "language", language: "zh-Hans" })).toEqual({ kind: "language", language: "zh-Hans" });
    expect(mapDictationMessage({ kind: "failed" })).toEqual({ kind: "failed", message: "" });
  });

  it("refuses malformed messages", () => {
    for (const value of [
      null,
      [],
      { kind: "other" },
      { kind: "language", language: "xx" },
      { kind: "text", committed: [] },
      { kind: "text", committed: [{ text: 1, join: false, start: 0, end: 1 }], pending: [] },
      { kind: "text", committed: [], pending: [{ text: "a", join: false, start: null, end: 1 }] },
      { kind: "level", level: Number.NaN },
    ]) expect(() => mapDictationMessage(value)).toThrow("dictation message");
  });

  it("maps command errors to a reason", () => {
    expect(dictationCommandFailure({ code: "no_microphone" })).toBe("no_microphone");
    expect(dictationCommandFailure({ code: "ended" })).toBe("failed");
    expect(dictationCommandFailure("text")).toBe("failed");
  });
});

describe("starting a dictation", () => {
  it("leaves the microphone to the native side where it records", async () => {
    invokeMock.mockResolvedValue({ session: 4, input: "Desk", needsAudio: false });
    const session = await startDictation(["es", "en"], false, () => undefined);
    expect(microphone.open).not.toHaveBeenCalled();
    expect(calls("dictation_start")).toEqual([expect.objectContaining({ languages: ["es", "en"], inputId: null })]);
    await session.finish();
    expect(calls("dictation_finish")).toEqual([{ session: 4 }]);
  });

  it("keeps the audio heard while the recognizer opens and sends all of it before the end", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command !== "dictation_start") return undefined;
      microphone.events?.onAudio(new Uint8Array([1, 2]));
      return { session: 9, input: null, needsAudio: true };
    });
    const session = await startDictation(["en"], true, () => undefined);
    microphone.events?.onAudio(new Uint8Array([3, 4]));
    await session.finish();
    const audio = calls("dictation_push").map((args) => atob((args as { audio: string }).audio)).join("");
    expect([...audio].map((character) => character.charCodeAt(0))).toEqual([1, 2, 3, 4]);
    expect(microphone.close).toHaveBeenCalledOnce();
    expect(invokeMock.mock.calls.at(-1)?.[0]).toBe("dictation_finish");
  });

  it("closes the microphone when the recognizer does not start", async () => {
    invokeMock.mockRejectedValue({ code: "unavailable", message: "no model" });
    const failure = await startDictation(["en"], true, () => undefined).catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(DictationError);
    expect(failure).toMatchObject({ failure: "unavailable", message: "no model" });
    expect(microphone.close).toHaveBeenCalledOnce();
  });

  it("reports audio the recognizer does not take", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "dictation_push") throw { code: "ended" };
      return { session: 1, input: null, needsAudio: true };
    });
    const heard: DictationMessage[] = [];
    await startDictation(["en"], true, (message) => heard.push(message));
    microphone.events?.onAudio(new Uint8Array([1, 2]));
    await vi.waitFor(() => expect(heard).toEqual([{ kind: "failed", message: "dictation_push" }]));
  });
});

describe("transcribeRecording", () => {
  const recording: QuickNoteRecordingFile = { sha256: "a".repeat(64), contentType: "audio/ogg", byteSize: 10 };
  let send: (message: unknown) => void;

  /** Answers the transcription command, and keeps its channel in `send`. */
  function answer(started: { session: number; needsAudio: boolean }): void {
    invokeMock.mockImplementation(async (command: string, args: { onEvent: { onmessage(value: unknown): void } }) => {
      if (command !== "dictation_transcribe") return null;
      send = (message) => args.onEvent.onmessage(message);
      return started;
    });
  }

  function text(...words: string[]): unknown {
    return { kind: "text", committed: words.map((word) => ({ text: word, join: false, start: 0, end: 1 })), pending: [] };
  }

  beforeEach(() => {
    recordingFile.read.mockReset().mockResolvedValue(new ArrayBuffer(10));
    recordingFile.decode.mockReset();
  });

  it("returns all words when the recognizer reads the file itself", async () => {
    answer({ session: 4, needsAudio: false });
    const progress = vi.fn();
    const words = transcribeRecording(recording, ["es"], progress, new AbortController().signal);
    await vi.waitFor(() => expect(calls("dictation_transcribe")).toHaveLength(1));
    send({ kind: "language", language: "es" });
    send(text("Hola"));
    send({ kind: "progress", seconds: 2 });
    send(text("mundo."));
    send({ kind: "finished" });
    expect((await words).map((word) => word.text)).toEqual(["Hola", "mundo."]);
    expect(progress).toHaveBeenCalledWith(2);
    expect(recordingFile.read).not.toHaveBeenCalled();
    expect(calls("dictation_cancel")).toEqual([]);
  });

  it("sends the decoded audio when the recognizer cannot read the file", async () => {
    answer({ session: 5, needsAudio: true });
    recordingFile.decode.mockResolvedValue({ length: 2, numberOfChannels: 1, getChannelData: () => new Float32Array([0, 1]) });
    const words = transcribeRecording(recording, ["en"], () => undefined, new AbortController().signal);
    await vi.waitFor(() => expect(calls("dictation_finish")).toEqual([{ session: 5 }]));
    expect(calls("dictation_push")).toHaveLength(1);
    send(text("Hi."));
    send({ kind: "finished" });
    expect((await words).map((word) => word.text)).toEqual(["Hi."]);
  });

  it("says when this device does not hold the recording, and frees the recognizer", async () => {
    answer({ session: 6, needsAudio: true });
    recordingFile.read.mockRejectedValue(new QuickNoteRecordingError("unavailable", "missing"));
    await expect(transcribeRecording(recording, ["en"], () => undefined, new AbortController().signal))
      .rejects.toMatchObject({ failure: "recording_unavailable" });
    expect(calls("dictation_cancel")).toEqual([{ session: 6 }]);
  });

  it("stops when the caller aborts or another transcription takes over", async () => {
    answer({ session: 7, needsAudio: false });
    const control = new AbortController();
    const aborted = transcribeRecording(recording, ["en"], () => undefined, control.signal);
    await vi.waitFor(() => expect(calls("dictation_transcribe")).toHaveLength(1));
    await Promise.resolve();
    control.abort();
    await expect(aborted).rejects.toMatchObject({ name: "AbortError" });
    expect(calls("dictation_cancel")).toEqual([{ session: 7 }]);

    const replaced = transcribeRecording(recording, ["en"], () => undefined, new AbortController().signal);
    await vi.waitFor(() => expect(calls("dictation_transcribe")).toHaveLength(2));
    send({ kind: "replaced" });
    await expect(replaced).rejects.toMatchObject({ name: "AbortError" });
  });

  it("reports a recording the recognizer cannot read", async () => {
    answer({ session: 8, needsAudio: false });
    const words = transcribeRecording(recording, ["en"], () => undefined, new AbortController().signal);
    await vi.waitFor(() => expect(calls("dictation_transcribe")).toHaveLength(1));
    send({ kind: "failed", message: "broken file" });
    await expect(words).rejects.toMatchObject({ failure: "failed", message: "broken file" });
  });
});
