import { tick } from "svelte";
import { startDictation } from "$lib/api/dictation";
import { createDictationController, type DictationController, type DictationPhase } from "$lib/dictation/controller";
import { startingLanguage } from "$lib/dictation/default-language";
import { readDictationCandidates, writeDictationLanguage } from "$lib/dictation/language-preference";
import type { DictationCandidates, DictationLanguage } from "$lib/dictation/languages";
import { createDocumentDictationPage, dictationTargetOf, dictationTargetsIn } from "$lib/dictation/page";
import type { DictationFailure } from "$lib/dictation/types";
import { easedVoiceLevel } from "$lib/dictation/voice-level";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { BUILD_PLATFORM, BUILD_PLATFORM_PROFILE } from "$lib/platform";
import { getDictationLanguages } from "./dictation-languages.svelte";

/** The element whose texts a dictation control writes to, or null for whatever text has the focus. */
export type DictationPlace = HTMLElement | null;

/** WebKitGTK cannot record reliably, so the Linux app reads the microphone itself. */
const WEB_MICROPHONE = BUILD_PLATFORM !== "linux";
const MOBILE = BUILD_PLATFORM_PROFILE.shell === "mobile";

let phase = $state.raw<DictationPhase<DictationPlace>>({ kind: "idle" });
let level = $state(0);
/** The language of the last dictation that started, or null when it finds the language by itself. */
let language = $state<DictationLanguage | null>(null);
let runtime: DictationRuntime | null = null;
/** The places whose controls can dictate now. */
const places = new Set<HTMLElement>();

interface DictationRuntime {
  controller: DictationController<DictationPlace>;
  /** The text that has the focus and takes words. */
  activeText(): HTMLElement | null;
  /** Puts the caret in `text`, or else in a text of `place`, preferring the one the user was in. */
  focusText(place: DictationPlace, text?: HTMLElement | null): void;
}

/** The languages to expect when nothing says which one it is, the most likely one first. */
function likelyLanguages(): DictationCandidates {
  const locales = typeof navigator === "undefined" ? [] : navigator.languages;
  return readDictationCandidates(getDictationLanguages().usable, [getLocalization().locale, ...locales]);
}

/** The language the user dictates in by default, or null when dictation finds it. */
function defaultLanguage(): DictationLanguage | null {
  const languages = getDictationLanguages();
  return startingLanguage(languages.defaultLanguage, languages.usable, getLocalization().locale);
}

/** What to expect in `known`. A known language stands alone, so nothing has to find it. */
function expectedLanguages(known: DictationLanguage | null): DictationCandidates {
  return known === null ? likelyLanguages() : [known];
}

function hearing(): boolean {
  return phase.kind === "starting" || phase.kind === "listening";
}

function hearsAt(place: DictationPlace): boolean {
  return (phase.kind === "starting" || phase.kind === "listening") && phase.place === place;
}

function createRuntime(root: Document): DictationRuntime {
  const page = createDocumentDictationPage(root);
  /** The text the user was in last, for a dictation without a place. */
  let recent: WeakRef<HTMLElement> | null = null;
  /** When the user was in each text, as a growing count, so a control finds the last one of its place. */
  const visits = new WeakMap<HTMLElement, number>();
  let visitCount = 0;
  /** The text whose soft keyboard is held back, with its own `inputmode`. */
  let quieted: { target: HTMLElement; inputMode: string | null } | null = null;

  function allowKeyboard(): void {
    if (quieted === null) return;
    const { target, inputMode } = quieted;
    quieted = null;
    if (inputMode === null) target.removeAttribute("inputmode");
    else target.setAttribute("inputmode", inputMode);
  }

  const controller = createDictationController<DictationPlace, HTMLElement>(
    {
      page,
      clock: {
        now: () => Date.now(),
        setTimeout: (callback, delayMs) => setTimeout(callback, delayMs),
        clearTimeout: (handle) => clearTimeout(handle),
      },
      open: (languages, onMessage) => startDictation(languages, WEB_MICROPHONE, onMessage),
    },
    (next) => {
      phase = next;
      if (next.kind !== "listening") level = 0;
      if (next.kind === "idle" || next.kind === "failed") allowKeyboard();
    },
    (loudness) => {
      level = easedVoiceLevel(level, loudness);
    },
    writeDictationLanguage,
  );

  root.addEventListener("focusin", (event) => {
    const target = dictationTargetOf(event.target);
    if (target === null) return;
    recent = new WeakRef(target);
    visitCount += 1;
    visits.set(target, visitCount);
    controller.caretMoved();
  });
  root.addEventListener("focusout", (event) => {
    const target = dictationTargetOf(event.target);
    if (target !== null) page.rememberCaret(target);
  });
  root.addEventListener("selectionchange", () => controller.caretMoved());
  root.addEventListener("pointerdown", (event) => {
    if (dictationTargetOf(event.target) !== null) allowKeyboard();
  }, true);
  root.addEventListener("keydown", (event) => {
    // Only while the user is in a text, so an open menu or dialog keeps its own Escape.
    if (event.key !== "Escape" || !hearing() || page.active() === null) return;
    event.preventDefault();
    event.stopPropagation();
    void controller.finish();
  }, true);
  if (MOBILE) {
    root.addEventListener("visibilitychange", () => {
      if (root.visibilityState === "hidden") void controller.finish();
    });
  }

  /** The text of `place` the user was in last, or its last text. */
  function textIn(place: HTMLElement): HTMLElement | null {
    let found: HTMLElement | null = null;
    for (const target of dictationTargetsIn(place)) {
      if (found === null || (visits.get(target) ?? 0) >= (visits.get(found) ?? 0)) found = target;
    }
    return found;
  }

  /** The text the user was in last, when it still takes words. */
  function recentText(): HTMLElement | null {
    const last = recent?.deref() ?? null;
    return last !== null && last.isConnected && dictationTargetOf(last) === last ? last : null;
  }

  return {
    controller,
    activeText: () => page.active(),
    focusText(place, text = null) {
      const active = page.active();
      if (active !== null && (text === null ? place === null || place.contains(active) : text === active)) return;
      const target = text ?? (place === null ? recentText() : textIn(place));
      if (target === null) return;
      if (MOBILE) {
        allowKeyboard();
        quieted = { target, inputMode: target.getAttribute("inputmode") };
        target.setAttribute("inputmode", "none");
      }
      page.focus(target);
    },
  };
}

/** The innermost place with a control that holds `text`, or null when no control does. */
function placeOf(text: HTMLElement): DictationPlace {
  let found: DictationPlace = null;
  for (const place of places) {
    if (place.contains(text) && (found === null || found.contains(place))) found = place;
  }
  return found;
}

function connect(): DictationRuntime {
  runtime ??= createRuntime(document);
  return runtime;
}

/** Dictation of this window: one runs at a time, and its words go where the caret is. */
export function getDictation() {
  return {
    get phase() { return phase; },
    /** Loudness of the voice between 0 and 1, as the control shows it. */
    get level() { return level; },
    /** The language of the running dictation, or null when it finds the language by itself. */
    get language() { return language; },
    /** The languages to expect by default: only the one the user set, or else all, the most likely one first. */
    candidates: (): DictationCandidates => expectedLanguages(defaultLanguage()),
    /** Why the last dictation stopped by itself, or null. */
    get failure(): DictationFailure | null { return phase.kind === "failed" ? phase.failure : null; },
    /** Follows which text the user is in, so a control knows where to write. Call it when a control appears. */
    follow(): void {
      connect();
    },
    /** Lets the shortcut dictate through the control of `place`. Returns the way to take it back. */
    offer(place: HTMLElement): () => void {
      places.add(place);
      return () => places.delete(place);
    },
    /**
     * Whether the control of `place` takes the voice. It ends as soon as the user stops, because the last words arrive
     * by themselves and leave nothing to wait for on the screen.
     */
    hearsAt,
    /** Whether a dictation of `place` runs, with its last words. A place that saves its text waits for them. */
    runsAt(place: DictationPlace): boolean {
      return phase.kind !== "idle" && phase.kind !== "failed" && phase.place === place;
    },
    /** Starts to dictate in `place`, in `text` when given, or stops when its control already does. */
    async toggle(place: DictationPlace, text: HTMLElement | null = null): Promise<void> {
      const { controller, focusText } = connect();
      if (hearsAt(place)) {
        await controller.finish();
        return;
      }
      // The last words of an earlier dictation belong to its text, so the focus moves only after them.
      await controller.finish();
      focusText(place, text);
      language = defaultLanguage();
      await controller.start(place, expectedLanguages(language));
    },
    /** Starts to dictate where the caret is, or stops the running dictation. */
    async press(): Promise<void> {
      const { controller, activeText } = connect();
      if (hearing()) {
        await controller.finish();
        return;
      }
      const text = activeText();
      if (text === null) controller.refuse(null, "no_text");
      else await this.toggle(placeOf(text), text);
    },
    /**
     * Hears the open sentence and the rest of this dictation in `next`, or finds the language with null, and returns the
     * caret to the text. The next dictation starts in the default language again.
     */
    async chooseLanguage(next: DictationLanguage | null): Promise<void> {
      const { controller, focusText } = connect();
      const wasKnown = language !== null;
      language = next;
      if (next !== null) {
        writeDictationLanguage(next);
        controller.setLanguage(next);
      }
      // The menu gives the focus back to its trigger first.
      await tick();
      if (!hearing() || phase.kind === "idle") return;
      focusText(phase.place);
      // A recognizer that was told the language does not look for it any more, so a new one takes over.
      if (next === null && wasKnown) await controller.start(phase.place, likelyLanguages());
    },
    /** Stops, and resolves when the last words are in the text. Without a dictation it resolves at once. */
    finish(): Promise<void> {
      return runtime?.controller.finish() ?? Promise.resolve();
    },
    /** Stops the dictation of a control that disappears. */
    leave(place: DictationPlace): void {
      if (phase.kind !== "idle" && phase.kind !== "failed" && phase.place === place) void runtime?.controller.finish();
    },
    /** Hides a failure. */
    dismiss(): void {
      runtime?.controller.dismiss();
    },
  };
}
