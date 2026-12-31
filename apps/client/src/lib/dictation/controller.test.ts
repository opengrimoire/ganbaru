import { describe, expect, it, vi } from "vitest";
import {
  createDictationController,
  DICTATION_FINISH_LIMIT_MS,
  DICTATION_IDLE_LIMIT_MS,
  DICTATION_SILENCE_HINT_MS,
  type DictationPhase,
} from "./controller";
import { createTestClock, createTestPage, dictatedWords, testText } from "./test-kit";
import type { DictationCandidates, DictationLanguage } from "./languages";
import { DictationError, type DictationMessage } from "./types";

interface OpenedSession {
  languages: DictationCandidates;
  send(message: DictationMessage): void;
  setLanguage: ReturnType<typeof vi.fn<(language: DictationLanguage) => Promise<void>>>;
  finish: ReturnType<typeof vi.fn<() => Promise<void>>>;
  cancel: ReturnType<typeof vi.fn<() => void>>;
}

function setup() {
  const text = testText();
  const page = createTestPage(text);
  const clock = createTestClock();
  const sessions: OpenedSession[] = [];
  const phases: DictationPhase<string>[] = [];
  const levels: number[] = [];
  const languages: DictationLanguage[] = [];
  let gate: Promise<void> = Promise.resolve();
  const controller = createDictationController<string, ReturnType<typeof testText>>({
    page,
    clock,
    async open(candidates, onMessage) {
      const session: OpenedSession = {
        languages: candidates,
        send: onMessage,
        setLanguage: vi.fn(async () => undefined),
        finish: vi.fn(async () => undefined),
        cancel: vi.fn(),
      };
      sessions.push(session);
      await gate;
      return session;
    },
  }, (phase) => phases.push(phase), (level) => levels.push(level), (language) => languages.push(language));
  return { text, page, clock, sessions, phases, levels, languages, controller, holdOpen(until: Promise<void>) { gate = until; } };
}

function deferred() {
  let resolve: () => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<void>((accept, refuse) => { resolve = accept; reject = refuse; });
  return { promise, resolve, reject };
}

describe("dictation controller", () => {
  it("writes the words after the stop until the recognizer finishes", async () => {
    const { controller, sessions, text, phases } = setup();
    await controller.start("chat", ["en"]);
    sessions[0]?.send({ kind: "text", committed: [], pending: dictatedWords("Hello") });
    const finished = controller.finish();
    expect(controller.phase).toEqual({ kind: "finishing", place: "chat" });
    sessions[0]?.send({ kind: "text", committed: dictatedWords("Hello world."), pending: [] });
    sessions[0]?.send({ kind: "finished" });
    await finished;
    expect(text.value).toBe("Hello world.");
    expect(phases.map(({ kind }) => kind)).toEqual(["starting", "listening", "finishing", "idle"]);
  });

  it("finishes a dictation before another one starts elsewhere", async () => {
    const { controller, sessions } = setup();
    await controller.start("chat", ["en"]);
    const next = controller.start("notes", ["es"]);
    expect(sessions).toHaveLength(1);
    sessions[0]?.send({ kind: "finished" });
    await next;
    expect(sessions[1]?.languages).toEqual(["es"]);
    expect(controller.phase).toMatchObject({ kind: "listening", place: "notes" });
  });

  it("closes a session that opens after the user stopped", async () => {
    const { controller, sessions, holdOpen } = setup();
    const opening = deferred();
    holdOpen(opening.promise);
    const started = controller.start("chat", ["en"]);
    await vi.waitFor(() => expect(sessions).toHaveLength(1));
    await controller.finish();
    expect(controller.phase).toEqual({ kind: "idle" });
    opening.resolve();
    await started;
    expect(sessions[0]?.cancel).toHaveBeenCalledOnce();
    expect(controller.phase).toEqual({ kind: "idle" });
  });

  it("shows why a dictation did not start and forgets it on request", async () => {
    const { controller, holdOpen } = setup();
    holdOpen(Promise.reject(new DictationError("denied")));
    await controller.start("chat", ["en"]);
    expect(controller.phase).toEqual({ kind: "failed", place: "chat", failure: "denied" });
    controller.dismiss();
    expect(controller.phase).toEqual({ kind: "idle" });
  });

  it("keeps the words heard before the microphone disconnected", async () => {
    const { controller, sessions, text } = setup();
    await controller.start("chat", ["en"]);
    sessions[0]?.send({ kind: "microphoneLost" });
    expect(sessions[0]?.finish).toHaveBeenCalledOnce();
    sessions[0]?.send({ kind: "text", committed: dictatedWords("Saved"), pending: [] });
    sessions[0]?.send({ kind: "finished" });
    expect(text.value).toBe("Saved");
    expect(controller.phase).toMatchObject({ kind: "failed", failure: "microphone_lost" });
  });

  it("reports a microphone that disconnects while the recognizer opens", async () => {
    const { controller, sessions, holdOpen } = setup();
    const opening = deferred();
    holdOpen(opening.promise);
    const started = controller.start("chat", ["en"]);
    await vi.waitFor(() => expect(sessions).toHaveLength(1));
    sessions[0]?.send({ kind: "microphoneLost" });
    opening.resolve();
    await started;
    expect(sessions[0]?.cancel).toHaveBeenCalledOnce();
    expect(controller.phase).toMatchObject({ kind: "failed", failure: "microphone_lost" });
  });

  it("tells when the microphone delivers nothing and when it does again", async () => {
    const { controller, sessions, clock } = setup();
    await controller.start("chat", ["en"]);
    clock.advance(DICTATION_SILENCE_HINT_MS + 500);
    expect(controller.phase).toMatchObject({ kind: "listening", silent: true });
    sessions[0]?.send({ kind: "level", level: 0.2 });
    clock.advance(500);
    expect(controller.phase).toMatchObject({ kind: "listening", silent: false });
  });

  it("stops a forgotten dictation, and counts from the last word", async () => {
    const { controller, sessions, clock } = setup();
    await controller.start("chat", ["en"]);
    clock.advance(DICTATION_IDLE_LIMIT_MS - 1_000);
    sessions[0]?.send({ kind: "text", committed: dictatedWords("Still here"), pending: [] });
    clock.advance(DICTATION_IDLE_LIMIT_MS - 1_000);
    expect(controller.phase.kind).toBe("listening");
    clock.advance(2_000);
    expect(controller.phase.kind).toBe("finishing");
  });

  it("does not wait forever for the last words", async () => {
    const { controller, sessions, clock } = setup();
    await controller.start("chat", ["en"]);
    const finished = controller.finish();
    clock.advance(DICTATION_FINISH_LIMIT_MS);
    await finished;
    expect(sessions[0]?.cancel).toHaveBeenCalledOnce();
    expect(controller.phase).toEqual({ kind: "idle" });
  });

  it("applies a language chosen while the recognizer opens", async () => {
    const { controller, sessions, holdOpen } = setup();
    const opening = deferred();
    holdOpen(opening.promise);
    const started = controller.start("chat", ["en"]);
    await vi.waitFor(() => expect(controller.phase.kind).toBe("starting"));
    controller.setLanguage("pt");
    opening.resolve();
    await started;
    expect(sessions[0]?.setLanguage).toHaveBeenCalledExactlyOnceWith("pt");
  });

  it("follows the language it hears, and writes the words by its rules", async () => {
    const { controller, sessions, text, languages } = setup();
    text.value = "und";
    text.start = 3;
    text.end = 3;
    await controller.start("chat", ["en", "de"]);
    sessions[0]?.send({ kind: "text", committed: [], pending: dictatedWords("Hoond") });
    expect(text.value).toBe("und hoond");
    sessions[0]?.send({ kind: "language", language: "de" });
    sessions[0]?.send({ kind: "text", committed: dictatedWords("Hunde"), pending: [] });
    expect(text.value).toBe("und Hunde");
    expect(languages).toEqual(["de"]);
    expect(sessions[0]?.setLanguage).not.toHaveBeenCalled();
  });

  it("keeps the language the user picks, also when it was the guess", async () => {
    const { controller, sessions, languages } = setup();
    await controller.start("chat", ["en", "es"]);
    controller.setLanguage("en");
    controller.setLanguage("en");
    expect(sessions[0]?.setLanguage).toHaveBeenCalledExactlyOnceWith("en");
    sessions[0]?.send({ kind: "language", language: "es" });
    expect(languages).toEqual([]);
  });

  it("does not send back a language it heard while the recognizer opened", async () => {
    const { controller, sessions, holdOpen } = setup();
    const opening = deferred();
    holdOpen(opening.promise);
    const started = controller.start("chat", ["en", "es"]);
    await vi.waitFor(() => expect(sessions).toHaveLength(1));
    sessions[0]?.send({ kind: "language", language: "es" });
    opening.resolve();
    await started;
    expect(sessions[0]?.setLanguage).not.toHaveBeenCalled();
  });

  it("ignores late messages of an earlier session", async () => {
    const { controller, sessions, text } = setup();
    await controller.start("chat", ["en"]);
    sessions[0]?.send({ kind: "replaced" });
    expect(controller.phase).toEqual({ kind: "idle" });
    await controller.start("chat", ["en"]);
    sessions[0]?.send({ kind: "text", committed: dictatedWords("Late"), pending: [] });
    sessions[0]?.send({ kind: "failed", message: "late" });
    expect(text.value).toBe("");
    expect(controller.phase.kind).toBe("listening");
  });

  it("clears the loudness when it stops listening", async () => {
    const { controller, sessions, levels } = setup();
    await controller.start("chat", ["en"]);
    sessions[0]?.send({ kind: "level", level: 0.5 });
    void controller.finish();
    sessions[0]?.send({ kind: "level", level: 0.5 });
    expect(levels).toEqual([0.5, 0]);
  });
});
