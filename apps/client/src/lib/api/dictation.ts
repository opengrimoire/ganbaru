import { Channel, invoke } from "@tauri-apps/api/core";
import { QuickNoteRecordingError, readQuickNoteRecording } from "$lib/api/quick-notes";
import { createDictationAudioQueue } from "$lib/dictation/audio";
import { decodeRecording, recordingAudio } from "$lib/dictation/recording-audio";
import { isDictationLanguage, type DictationCandidates } from "$lib/dictation/languages";
import {
  DictationError,
  type DictationFailure,
  type DictationMessage,
  type DictationSession,
  type DictationWord,
} from "$lib/dictation/types";
import { openWebMicrophone, type WebMicrophoneEvents } from "$lib/dictation/web-microphone";
import type { QuickNoteRecordingFile } from "$lib/quick-notes/types";
import { readPreferredVoiceInput } from "$lib/quick-notes/voice-input-preference";
import { encodeBase64 } from "$lib/utils/base64";

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${label} must be an object`);
  return value as Record<string, unknown>;
}

function finiteNumber(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`${label} must be a finite number`);
  return value;
}

/** Validates recognized words with their times. */
export function mapDictationWords(value: unknown, label: string): DictationWord[] {
  if (!Array.isArray(value)) throw new Error(`${label} must be an array`);
  return value.map((entry: unknown, index) => {
    const row = record(entry, `${label}[${index}]`);
    if (typeof row.text !== "string") throw new Error(`${label}[${index}].text must be a string`);
    if (typeof row.join !== "boolean") throw new Error(`${label}[${index}].join must be a boolean`);
    return {
      text: row.text,
      join: row.join,
      start: finiteNumber(row.start, `${label}[${index}].start`),
      end: finiteNumber(row.end, `${label}[${index}].end`),
    };
  });
}

/** Validates one message of a dictation session. */
export function mapDictationMessage(value: unknown): DictationMessage {
  const row = record(value, "dictation message");
  switch (row.kind) {
    case "ready":
    case "finished":
    case "microphoneLost":
    case "replaced":
      return { kind: row.kind };
    case "text":
      return {
        kind: "text",
        committed: mapDictationWords(row.committed, "dictation message.committed"),
        pending: mapDictationWords(row.pending, "dictation message.pending"),
      };
    case "language":
      if (!isDictationLanguage(row.language)) throw new Error("dictation message.language is invalid");
      return { kind: "language", language: row.language };
    case "progress":
      return { kind: "progress", seconds: Math.max(0, finiteNumber(row.seconds, "dictation message.seconds")) };
    case "failed":
      return { kind: "failed", message: typeof row.message === "string" ? row.message : "" };
    case "level":
      return { kind: "level", level: Math.min(1, Math.max(0, finiteNumber(row.level, "dictation message.level"))) };
    default:
      throw new Error("dictation message.kind is invalid");
  }
}

/** The reason to show for an error of a dictation command. */
export function dictationCommandFailure(error: unknown): DictationFailure {
  const code = typeof error === "object" && error !== null && "code" in error ? error.code : null;
  return code === "unavailable" || code === "no_microphone" || code === "recording_unavailable" ? code : "failed";
}

async function invokeDictation(command: string, args: Record<string, unknown>): Promise<unknown> {
  try {
    return await invoke<unknown>(command, args);
  } catch (error: unknown) {
    const message = typeof error === "object" && error !== null && "message" in error && typeof error.message === "string"
      ? error.message
      : command;
    throw new DictationError(dictationCommandFailure(error), message);
  }
}

function messageChannel(onMessage: (message: DictationMessage) => void): Channel<unknown> {
  const channel = new Channel<unknown>();
  channel.onmessage = (value) => {
    let message: DictationMessage;
    try {
      message = mapDictationMessage(value);
    } catch (error: unknown) {
      message = { kind: "failed", message: error instanceof Error ? error.message : "dictation message" };
    }
    onMessage(message);
  };
  return channel;
}

function pushAudio(session: number, audio: Uint8Array): Promise<unknown> {
  return invokeDictation("dictation_push", { session, audio: encodeBase64(audio) });
}

/** Cancels a native session. One that already ended needs nothing more. */
function cancelSession(session: number): void {
  void invokeDictation("dictation_cancel", { session }).catch((error: unknown) => {
    console.warn("dictation cancel failed", error);
  });
}

/**
 * Hears the microphone the user prefers and streams the words to `onMessage`.
 *
 * @param languages The languages the user may speak, the most likely one first.
 * @param webMicrophone Whether the webview reads the microphone, because the native side does not on this platform.
 * @throws DictationError When the microphone or the recognizer does not open.
 */
export async function startDictation(
  languages: DictationCandidates,
  webMicrophone: boolean,
  onMessage: (message: DictationMessage) => void,
): Promise<DictationSession> {
  const channel = messageChannel(onMessage);
  let session: number | null = null;
  /** Audio heard while the recognizer opens, so the first words are not lost. */
  let early: Uint8Array[] = [];
  let receive = (audio: Uint8Array): void => { early.push(audio); };
  const events: WebMicrophoneEvents = {
    onAudio: (audio) => receive(audio),
    onLevel: (level) => onMessage({ kind: "level", level }),
    onLost: () => onMessage({ kind: "microphoneLost" }),
  };
  const closeMicrophone = webMicrophone ? await openWebMicrophone(events) : () => undefined;
  try {
    const started = record(
      await invokeDictation("dictation_start", { languages, inputId: readPreferredVoiceInput(), onEvent: channel }),
      "dictation start",
    );
    session = finiteNumber(started.session, "dictation start.session");
    if (started.needsAudio === true && !webMicrophone) throw new DictationError("unavailable", "no microphone source");
  } catch (error: unknown) {
    closeMicrophone();
    if (session !== null) cancelSession(session);
    throw error;
  }
  const running = session;
  const queue = createDictationAudioQueue(
    async (audio) => { await pushAudio(running, audio); },
    (error) => onMessage({ kind: "failed", message: error instanceof Error ? error.message : "dictation audio" }),
  );
  for (const audio of early) queue.push(audio);
  early = [];
  receive = (audio) => queue.push(audio);

  return {
    async setLanguage(next) {
      await invokeDictation("dictation_set_language", { session: running, language: next });
    },
    async finish() {
      closeMicrophone();
      await queue.drain();
      await invokeDictation("dictation_finish", { session: running });
    },
    cancel() {
      closeMicrophone();
      channel.onmessage = () => undefined;
      cancelSession(running);
    },
  };
}

/**
 * Recognizes a voice recording. A later transcription stops this one.
 *
 * @param languages The languages the speaker may use, the most likely one first.
 * @param onProgress Hears how many seconds of the recording are recognized.
 * @returns The words of the whole recording.
 * @throws DictationError When the recording cannot be read or recognized.
 * @throws DOMException Named `AbortError` when `signal` aborts or another transcription takes over.
 */
export async function transcribeRecording(
  recording: QuickNoteRecordingFile,
  languages: DictationCandidates,
  onProgress: (seconds: number) => void,
  signal: AbortSignal,
): Promise<DictationWord[]> {
  signal.throwIfAborted();
  const heard: DictationWord[] = [];
  let settle: { resolve(words: DictationWord[]): void; reject(error: unknown): void } | null = null;
  const recognized = new Promise<DictationWord[]>((resolve, reject) => { settle = { resolve, reject }; });
  // The steps below can fail first, and then nobody waits for this one.
  recognized.catch(() => undefined);
  const stopped = (): void => settle?.reject(new DOMException("the transcription was stopped", "AbortError"));
  const channel = messageChannel((message) => {
    if (message.kind === "text") heard.push(...message.committed);
    else if (message.kind === "progress") onProgress(message.seconds);
    else if (message.kind === "finished") settle?.resolve(heard);
    else if (message.kind === "failed") settle?.reject(new DictationError("failed", message.message));
    else if (message.kind === "replaced") stopped();
  });
  signal.addEventListener("abort", stopped, { once: true });
  let session: number | null = null;
  try {
    const { sha256, contentType, byteSize } = recording;
    const started = record(
      await invokeDictation("dictation_transcribe", { languages, file: { sha256, contentType, byteSize }, onEvent: channel }),
      "dictation transcribe",
    );
    session = finiteNumber(started.session, "dictation transcribe.session");
    if (started.needsAudio === true) await Promise.race([sendRecording(session, recording, signal), recognized]);
    return await recognized;
  } catch (error: unknown) {
    channel.onmessage = () => undefined;
    if (session !== null) cancelSession(session);
    throw error;
  } finally {
    signal.removeEventListener("abort", stopped);
  }
}

/** Decodes a recording in the webview and sends it to a session, on platforms that cannot decode it natively. */
async function sendRecording(session: number, recording: QuickNoteRecordingFile, signal: AbortSignal): Promise<void> {
  let audio: Iterable<Uint8Array>;
  try {
    audio = recordingAudio(await decodeRecording(await readQuickNoteRecording(recording)));
  } catch (error: unknown) {
    const unavailable = error instanceof QuickNoteRecordingError && error.code === "unavailable";
    throw new DictationError(unavailable ? "recording_unavailable" : "failed", "the recording could not be decoded");
  }
  for (const part of audio) {
    signal.throwIfAborted();
    await pushAudio(session, part);
  }
  signal.throwIfAborted();
  await invokeDictation("dictation_finish", { session });
}
