import type { DictationLanguage } from "./languages";

/** A recognized word with its punctuation, and when it was said. */
export interface DictationWord {
  text: string;
  /** Whether the word follows the one before it without a space. */
  join: boolean;
  /** Seconds from the start of the audio. */
  start: number;
  end: number;
}

/** What the recognizer and the microphone of a session report, in order. */
export type DictationMessage =
  | { kind: "ready" }
  /** The recognizer hears `language` from here on. The text that follows can replace pending words in another one. */
  | { kind: "language"; language: DictationLanguage }
  /** New final words, and the words after them that can still change. `pending` replaces the earlier pending words. */
  | { kind: "text"; committed: DictationWord[]; pending: DictationWord[] }
  /** Seconds of a recording that are recognized. */
  | { kind: "progress"; seconds: number }
  /** Every word is final. Nothing follows. */
  | { kind: "finished" }
  /** Recognition stopped. Nothing follows. */
  | { kind: "failed"; message: string }
  /** Loudness of the microphone, between 0 and 1. */
  | { kind: "level"; level: number }
  | { kind: "microphoneLost" }
  /** Another dictation took the place of this one. Nothing follows. */
  | { kind: "replaced" };

/** Why speech did not become text. */
export type DictationFailure =
  /** This build or device cannot recognize speech. */
  | "unavailable"
  /** The user or the system refused the microphone. */
  | "denied"
  /** The caret is in no text that takes words. */
  | "no_text"
  | "no_microphone"
  /** The microphone stopped while the user dictated. */
  | "microphone_lost"
  /** The recording is not on this device. */
  | "recording_unavailable"
  | "failed";

/** A dictation error with the reason the interface shows. */
export class DictationError extends Error {
  constructor(readonly failure: DictationFailure, message: string = failure) {
    super(message);
    this.name = "DictationError";
  }
}

/** The reason to show for an error a dictation raised. */
export function dictationFailureOf(error: unknown): DictationFailure {
  return error instanceof DictationError ? error.failure : "failed";
}

/** A session that hears one microphone or reads one recording. */
export interface DictationSession {
  /** Hears the open sentence again and everything after it in `language`, whatever language the voice seems to have. */
  setLanguage(language: DictationLanguage): Promise<void>;
  /** Stops the audio. The last words and a `finished` message follow. */
  finish(): Promise<void>;
  /** Stops at once. No message follows. */
  cancel(): void;
}
