import { SvelteMap } from "svelte/reactivity";
import { transcribeRecording } from "$lib/api/dictation";
import { readRecordingTranscript, saveRecordingTranscript } from "$lib/api/recording-transcripts";
import { dictationFailureOf, type DictationFailure, type DictationWord } from "$lib/dictation/types";
import type { QuickNoteRecording } from "$lib/quick-notes/types";
import { getDictation } from "$lib/stores/dictation.svelte";

/** What is known about the words of one recording. */
export type RecordingTranscript =
  /** Looking for words this device recognized earlier. */
  | { kind: "reading" }
  /** Another recording is being recognized first. */
  | { kind: "queued" }
  | { kind: "transcribing"; seconds: number }
  /** A recording without speech has no words. */
  | { kind: "ready"; words: readonly DictationWord[] }
  | { kind: "failed"; reason: DictationFailure };

/** The work for one recording, from the first read to its words or a failure. */
interface Job {
  recording: QuickNoteRecording;
  control: AbortController;
}

/** The transcript of each recording with work in progress or a viewer, by audio digest. */
const transcripts = new SvelteMap<string, RecordingTranscript>();
/** The work in progress, by audio digest. */
const jobs = new Map<string, Job>();
/** How many views show each transcript. A settled transcript without a view leaves memory. */
const viewers = new Map<string, number>();
let queue: Job[] = [];
/** The recognizer hears one recording at a time. */
let running: Job | null = null;

function isCurrent(job: Job): boolean {
  return jobs.get(job.recording.sha256) === job;
}

function settle(job: Job, transcript: RecordingTranscript): void {
  if (!isCurrent(job)) return;
  const { sha256 } = job.recording;
  jobs.delete(sha256);
  if (viewers.has(sha256)) transcripts.set(sha256, transcript);
  else transcripts.delete(sha256);
}

function runNext(): void {
  if (running !== null) return;
  const next = queue.find((job) => viewers.has(job.recording.sha256)) ?? queue[0];
  if (next === undefined) return;
  queue = queue.filter((job) => job !== next);
  running = next;
  void transcribe(next).finally(() => {
    running = null;
    runNext();
  });
}

async function transcribe(job: Job): Promise<void> {
  const { recording, control } = job;
  const { sha256 } = recording;
  transcripts.set(sha256, { kind: "transcribing", seconds: 0 });
  try {
    const words = await transcribeRecording(recording, getDictation().recordingCandidates(), (seconds) => {
      if (isCurrent(job)) transcripts.set(sha256, { kind: "transcribing", seconds });
    }, control.signal);
    try {
      await saveRecordingTranscript(sha256, words);
    } catch (error: unknown) {
      console.warn("recording transcript could not be saved", error);
    }
    settle(job, { kind: "ready", words });
  } catch (error: unknown) {
    if (!control.signal.aborted) console.warn("recording could not be transcribed", error);
    settle(job, { kind: "failed", reason: dictationFailureOf(error) });
  }
}

async function start(job: Job): Promise<void> {
  const { sha256 } = job.recording;
  let words: DictationWord[] | null = null;
  try {
    words = await readRecordingTranscript(sha256);
  } catch (error: unknown) {
    // The audio is still there, so its words can be recognized again.
    console.warn("recording transcript could not be read", error);
  }
  if (!isCurrent(job)) return;
  if (words !== null) {
    settle(job, { kind: "ready", words });
    return;
  }
  transcripts.set(sha256, { kind: "queued" });
  queue.push(job);
  runNext();
}

/** Gets the words of a recording, unless they are known or on their way. */
function request(recording: QuickNoteRecording): void {
  const { sha256 } = recording;
  if (jobs.has(sha256) || transcripts.get(sha256)?.kind === "ready") return;
  const job: Job = { recording, control: new AbortController() };
  jobs.set(sha256, job);
  transcripts.set(sha256, { kind: "reading" });
  void start(job);
}

/** Keeps the transcript of a recording while a view shows it. Returns the function that ends the view. */
function show(recording: QuickNoteRecording): () => void {
  const { sha256 } = recording;
  viewers.set(sha256, (viewers.get(sha256) ?? 0) + 1);
  request(recording);
  let shown = true;
  return () => {
    if (!shown) return;
    shown = false;
    const left = (viewers.get(sha256) ?? 1) - 1;
    if (left > 0) {
      viewers.set(sha256, left);
      return;
    }
    viewers.delete(sha256);
    if (!jobs.has(sha256)) transcripts.delete(sha256);
  };
}

/** Stops the work for a recording, for example because its note does not hold it any more. */
function stop(sha256: string): void {
  const job = jobs.get(sha256);
  if (!job) return;
  queue = queue.filter((queued) => queued !== job);
  settle(job, { kind: "failed", reason: "failed" });
  job.control.abort();
}

/**
 * The words of voice recordings, recognized on this device and kept with the vault. The work goes on after the view
 * that asked for it closes, one recording at a time, and a recording that a view waits for goes first.
 */
export function getRecordingTranscripts() {
  return {
    /** The transcript of a recording a view shows. */
    of: (sha256: string): RecordingTranscript => transcripts.get(sha256) ?? { kind: "reading" },
    request,
    show,
    stop,
  };
}
