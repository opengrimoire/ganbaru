import { createDictationWriter, type DictationClock, type DictationWriter } from "./writer";
import type { DictationPage } from "./page";
import type { DictationCandidates, DictationLanguage } from "./languages";
import {
  dictationFailureOf,
  type DictationFailure,
  type DictationMessage,
  type DictationSession,
} from "./types";

/** Loudness above which audio counts as sound rather than the noise floor of a muted or dead microphone. */
export const DICTATION_SOUND_LEVEL = 0.004;
/** How long a microphone stays silent before the control says it hears nothing. */
export const DICTATION_SILENCE_HINT_MS = 3_000;
/** A dictation without words for this long stops, so a forgotten microphone does not stay open. */
export const DICTATION_IDLE_LIMIT_MS = 120_000;
/** The longest wait for the last words. */
export const DICTATION_FINISH_LIMIT_MS = 15_000;
const TICK_MS = 500;

/** The phases of dictation. `Place` identifies the control that started it. */
export type DictationPhase<Place> =
  | { kind: "idle" }
  /** The microphone and the recognizer open. */
  | { kind: "starting"; place: Place }
  /** The user talks. `silent` tells that the microphone delivered nothing above the noise floor for a while. */
  | { kind: "listening"; place: Place; silent: boolean }
  /** The microphone is closed and the last words arrive. */
  | { kind: "finishing"; place: Place }
  | { kind: "failed"; place: Place; failure: DictationFailure };

/** Everything the controller needs from the device, injectable for tests. */
export interface DictationDependencies<Target> {
  page: DictationPage<Target>;
  clock: DictationClock;
  /** Opens the microphone and starts to recognize it in one of `languages`; rejects with a `DictationError`. */
  open(languages: DictationCandidates, onMessage: (message: DictationMessage) => void): Promise<DictationSession>;
}

/** Hears the user and writes the words where the caret is. One dictation runs at a time. */
export interface DictationController<Place> {
  readonly phase: DictationPhase<Place>;
  /** Starts to dictate in one of `languages`. A running dictation finishes first. The caller puts the caret in a text before the call. */
  start(place: Place, languages: DictationCandidates): Promise<void>;
  /** Hears the open sentence and the words after it in `language`, for a guess that is wrong. */
  setLanguage(language: DictationLanguage): void;
  /** Closes the microphone. Resolves when the last words are in the text. */
  finish(): Promise<void>;
  /** Shows why a dictation cannot start. A running dictation goes on instead. */
  refuse(place: Place, failure: DictationFailure): void;
  /** Hides a failure. */
  dismiss(): void;
  /** Writes waiting words after the focus or the selection changed. */
  caretMoved(): void;
}

interface ActiveDictation<Place> {
  place: Place;
  /** The language of the words, as far as it is known. */
  language: DictationLanguage;
  /** The language the user picked, which ends the guessing. */
  chosen: DictationLanguage | null;
  writer: DictationWriter;
  session: DictationSession | null;
  /** Shown once the dictation ended, for a microphone that stopped by itself. */
  failure: DictationFailure | null;
  lastSoundAt: number;
  lastWordAt: number;
  timer: ReturnType<typeof setTimeout> | null;
  ended: Promise<void>;
  end(): void;
}

/**
 * Creates a controller.
 *
 * @param onPhase Hears each phase.
 * @param onLevel Hears the loudness of the microphone.
 * @param onLanguage Hears the language the recognizer found in the voice.
 */
export function createDictationController<Place, Target>(
  { page, clock, open }: DictationDependencies<Target>,
  onPhase: (phase: DictationPhase<Place>) => void,
  onLevel: (level: number) => void = () => undefined,
  onLanguage: (language: DictationLanguage) => void = () => undefined,
): DictationController<Place> {
  let phase: DictationPhase<Place> = { kind: "idle" };
  let active: ActiveDictation<Place> | null = null;
  /** Identifies the latest start, so a start that waited for the dictation before it yields to a newer one. */
  let attempt = 0;

  function enter(next: DictationPhase<Place>): void {
    phase = next;
    onPhase(next);
  }

  function end(dictation: ActiveDictation<Place>, failure: DictationFailure | null): void {
    if (active !== dictation) return;
    active = null;
    if (dictation.timer !== null) clock.clearTimeout(dictation.timer);
    onLevel(0);
    dictation.writer.finish();
    const reason = failure ?? dictation.failure;
    enter(reason === null ? { kind: "idle" } : { kind: "failed", place: dictation.place, failure: reason });
    dictation.end();
  }

  function schedule(dictation: ActiveDictation<Place>, callback: () => void, delayMs: number): void {
    if (dictation.timer !== null) clock.clearTimeout(dictation.timer);
    dictation.timer = clock.setTimeout(callback, delayMs);
  }

  function tick(dictation: ActiveDictation<Place>): void {
    if (active !== dictation || phase.kind !== "listening") return;
    const now = clock.now();
    if (now - dictation.lastWordAt >= DICTATION_IDLE_LIMIT_MS) {
      stop(dictation);
      return;
    }
    const silent = now - dictation.lastSoundAt >= DICTATION_SILENCE_HINT_MS;
    if (silent !== phase.silent) enter({ ...phase, silent });
    schedule(dictation, () => tick(dictation), TICK_MS);
  }

  function stop(dictation: ActiveDictation<Place>): void {
    if (active !== dictation || phase.kind === "finishing") return;
    if (dictation.session === null) {
      // The session closes as soon as it opens, because it is not the active one any more.
      end(dictation, null);
      return;
    }
    const { session } = dictation;
    enter({ kind: "finishing", place: dictation.place });
    onLevel(0);
    schedule(dictation, () => {
      session.cancel();
      end(dictation, null);
    }, DICTATION_FINISH_LIMIT_MS);
    session.finish().catch((error: unknown) => {
      if (active !== dictation) return;
      session.cancel();
      end(dictation, dictationFailureOf(error));
    });
  }

  function hear(dictation: ActiveDictation<Place>, message: DictationMessage): void {
    if (active !== dictation) return;
    switch (message.kind) {
      case "level":
        if (message.level >= DICTATION_SOUND_LEVEL) dictation.lastSoundAt = clock.now();
        if (phase.kind === "listening") onLevel(message.level);
        return;
      case "language":
        // A guess can be on its way when the user picks a language.
        if (dictation.chosen !== null && dictation.chosen !== message.language) return;
        dictation.language = message.language;
        onLanguage(message.language);
        return;
      case "text":
        dictation.lastWordAt = clock.now();
        dictation.writer.receive(message.committed, message.pending);
        return;
      case "finished":
      case "replaced":
        end(dictation, null);
        return;
      case "failed":
        console.warn("dictation failed", message.message);
        end(dictation, "failed");
        return;
      case "microphoneLost":
        if (phase.kind === "finishing") return;
        dictation.failure = "microphone_lost";
        stop(dictation);
        return;
      case "ready":
      case "progress":
        return;
    }
  }

  function finish(): Promise<void> {
    attempt += 1;
    const dictation = active;
    if (dictation === null) return Promise.resolve();
    stop(dictation);
    return dictation.ended;
  }

  return {
    get phase() {
      return phase;
    },
    async start(place, languages) {
      const waited = finish();
      const token = attempt;
      await waited;
      if (token !== attempt) return;
      let resolveEnded: () => void = () => undefined;
      const ended = new Promise<void>((resolve) => { resolveEnded = resolve; });
      const now = clock.now();
      const dictation: ActiveDictation<Place> = {
        place,
        language: languages[0],
        chosen: null,
        writer: createDictationWriter(page, clock, () => dictation.language),
        session: null,
        failure: null,
        lastSoundAt: now,
        lastWordAt: now,
        timer: null,
        ended,
        end: resolveEnded,
      };
      active = dictation;
      enter({ kind: "starting", place });
      let session: DictationSession;
      try {
        session = await open(languages, (message) => hear(dictation, message));
      } catch (error: unknown) {
        end(dictation, dictationFailureOf(error));
        return;
      }
      if (active !== dictation) {
        session.cancel();
        return;
      }
      dictation.session = session;
      dictation.lastSoundAt = dictation.lastWordAt = clock.now();
      enter({ kind: "listening", place, silent: false });
      if (dictation.chosen !== null) changeLanguage(dictation, session, dictation.chosen);
      schedule(dictation, () => tick(dictation), TICK_MS);
    },
    setLanguage(language) {
      if (active === null || active.chosen === language) return;
      active.language = active.chosen = language;
      if (active.session !== null) changeLanguage(active, active.session, language);
    },
    finish,
    refuse(place, failure) {
      if (active === null) enter({ kind: "failed", place, failure });
    },
    dismiss() {
      if (phase.kind === "failed") enter({ kind: "idle" });
    },
    caretMoved() {
      active?.writer.write();
    },
  };

  function changeLanguage(
    dictation: ActiveDictation<Place>,
    session: DictationSession,
    language: DictationLanguage,
  ): void {
    session.setLanguage(language).catch((error: unknown) => {
      if (active !== dictation || phase.kind !== "listening") return;
      session.cancel();
      end(dictation, dictationFailureOf(error));
    });
  }
}
