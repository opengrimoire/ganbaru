import { beforeEach, describe, expect, it, vi } from "vitest";
import { transcribeRecording } from "$lib/api/dictation";
import { readRecordingTranscript, saveRecordingTranscript } from "$lib/api/recording-transcripts";
import { DictationError, type DictationWord } from "$lib/dictation/types";
import type { QuickNoteRecording } from "$lib/quick-notes/types";
import { getRecordingTranscripts } from "./recording-transcripts.svelte";

vi.mock("$lib/api/dictation", () => ({ transcribeRecording: vi.fn() }));
vi.mock("$lib/api/recording-transcripts", () => ({ readRecordingTranscript: vi.fn(), saveRecordingTranscript: vi.fn() }));
vi.mock("$lib/stores/dictation.svelte", () => ({ getDictation: () => ({ recordingCandidates: () => ["en"] }) }));

interface Run {
  sha256: string;
  signal: AbortSignal;
  progress(seconds: number): void;
  finish(words: DictationWord[]): void;
  fail(error: unknown): void;
}

const WORDS: DictationWord[] = [{ text: "Hola.", join: false, start: 0, end: 0.5 }];
const transcripts = getRecordingTranscripts();
let runs: Run[] = [];
let next = 0;

/** A recording no other test uses, because the store lives as long as the window. */
function recording(): QuickNoteRecording {
  next += 1;
  return { sha256: next.toString(16).padStart(64, "0"), contentType: "audio/ogg", byteSize: 20, durationMs: 4_000 };
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("recording transcripts", () => {
  beforeEach(() => {
    runs = [];
    vi.clearAllMocks();
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    vi.mocked(readRecordingTranscript).mockResolvedValue(null);
    vi.mocked(saveRecordingTranscript).mockResolvedValue(undefined);
    vi.mocked(transcribeRecording).mockImplementation((file, _languages, progress, signal) =>
      new Promise((resolve, reject) => {
        runs.push({ sha256: file.sha256, signal, progress, finish: resolve, fail: reject });
        signal.addEventListener("abort", () => reject(new DOMException("stopped", "AbortError")));
      }));
  });

  it("recognizes a new recording without a view and keeps its words with the vault only", async () => {
    const added = recording();
    transcripts.request(added);
    transcripts.request(added);
    await settle();
    expect(runs).toHaveLength(1);
    runs[0]?.finish(WORDS);
    await settle();
    expect(saveRecordingTranscript).toHaveBeenCalledWith(added.sha256, WORDS);
    expect(transcripts.of(added.sha256)).toEqual({ kind: "reading" });

    vi.mocked(readRecordingTranscript).mockResolvedValue(WORDS);
    const hide = transcripts.show(added);
    await settle();
    expect(transcripts.of(added.sha256)).toEqual({ kind: "ready", words: WORDS });
    expect(runs).toHaveLength(1);
    hide();
  });

  it("follows the work of a recording that a view opens later", async () => {
    const added = recording();
    transcripts.request(added);
    await settle();
    const hide = transcripts.show(added);
    runs[0]?.progress(2);
    expect(transcripts.of(added.sha256)).toEqual({ kind: "transcribing", seconds: 2 });
    runs[0]?.finish(WORDS);
    await settle();
    expect(transcripts.of(added.sha256)).toEqual({ kind: "ready", words: WORDS });
    hide();
    expect(transcripts.of(added.sha256)).toEqual({ kind: "reading" });
  });

  it("recognizes one recording at a time, with the shown one first", async () => {
    const [first, second, third] = [recording(), recording(), recording()];
    for (const added of [first, second, third]) transcripts.request(added);
    await settle();
    const hide = transcripts.show(third);
    expect(transcripts.of(third.sha256)).toEqual({ kind: "queued" });
    expect(runs.map((run) => run.sha256)).toEqual([first.sha256]);
    for (let index = 0; index < 3; index += 1) {
      runs[index]?.finish(WORDS);
      await settle();
    }
    expect(runs.map((run) => run.sha256)).toEqual([first.sha256, third.sha256, second.sha256]);
    hide();
  });

  it("stops the work of a removed recording and goes on with the next one", async () => {
    const [removed, queued, kept] = [recording(), recording(), recording()];
    for (const added of [removed, queued, kept]) transcripts.request(added);
    await settle();
    transcripts.stop(queued.sha256);
    transcripts.stop(removed.sha256);
    await settle();
    expect(runs[0]?.signal.aborted).toBe(true);
    expect(runs.map((run) => run.sha256)).toEqual([removed.sha256, kept.sha256]);
    runs[1]?.finish(WORDS);
    await settle();
    expect(saveRecordingTranscript).toHaveBeenCalledTimes(1);
  });

  it("shows a failure until another try, also when another window took the recognizer", async () => {
    const added = recording();
    const hide = transcripts.show(added);
    await settle();
    runs[0]?.fail(new DOMException("replaced", "AbortError"));
    await settle();
    expect(transcripts.of(added.sha256)).toEqual({ kind: "failed", reason: "failed" });
    transcripts.request(added);
    await settle();
    runs[1]?.fail(new DictationError("recording_unavailable"));
    await settle();
    expect(transcripts.of(added.sha256)).toEqual({ kind: "failed", reason: "recording_unavailable" });
    hide();
  });

  it("shows the words even when they cannot be read from or saved to the vault", async () => {
    vi.mocked(readRecordingTranscript).mockRejectedValue(new Error("no database"));
    vi.mocked(saveRecordingTranscript).mockRejectedValue(new Error("no database"));
    const added = recording();
    const hide = transcripts.show(added);
    await settle();
    runs[0]?.finish(WORDS);
    await settle();
    expect(transcripts.of(added.sha256)).toEqual({ kind: "ready", words: WORDS });
    hide();
  });
});
