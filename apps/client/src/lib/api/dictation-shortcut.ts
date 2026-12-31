import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { SystemShortcut, SystemShortcutSetup } from "$lib/dictation/system-shortcut";
import type { DictationCandidates } from "$lib/dictation/languages";

/** What the user reads while they dictate in another app. */
export interface DictationAnywhereTexts {
  title: string;
  listening: string;
  noSound: string;
  noText: string;
  secret: string;
  unavailable: string;
  noMicrophone: string;
  denied: string;
  microphoneLost: string;
  failed: string;
}

/** What a dictation in another app does, where it shows in a window of its own. */
export interface DictationStatus {
  /** `silent` when the microphone delivers no sound, `finishing` when it is closed already. */
  listening: "hearing" | "silent" | "finishing";
  text: string;
  /** The words that can still change. */
  pending: string;
  /** Loudness of the microphone, between 0 and 1. */
  level: number;
}

const STATUS_EVENT = "dictation-status";
const PRESSED_EVENT = "dictation-shortcut";
const PRESSED_ELSEWHERE_EVENT = "dictation-anywhere-shortcut";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function mapShortcut(value: unknown): SystemShortcut {
  if (!isRecord(value) || typeof value.key !== "string") throw new Error("dictation shortcut is invalid");
  const { control, alt, shift, meta, key } = value;
  if (typeof control !== "boolean" || typeof alt !== "boolean" || typeof shift !== "boolean" || typeof meta !== "boolean") {
    throw new Error("dictation shortcut modifiers are invalid");
  }
  return { control, alt, shift, meta, key };
}

/** Validates how this desktop starts a dictation in another app. */
export function mapSystemShortcutSetup(value: unknown): SystemShortcutSetup {
  if (!isRecord(value)) throw new Error("dictation shortcut setup must be an object");
  switch (value.kind) {
    case "managed":
      return { kind: "managed", shortcut: value.shortcut === null ? null : mapShortcut(value.shortcut) };
    case "manual":
      if (typeof value.command !== "string") throw new Error("dictation shortcut setup.command must be a string");
      return { kind: "manual", command: value.command };
    case "unavailable":
      return { kind: "unavailable" };
    default:
      throw new Error("dictation shortcut setup.kind is invalid");
  }
}

/** Validates what the native side tells about a dictation in another app. */
export function mapDictationStatus(value: unknown): DictationStatus {
  if (!isRecord(value)) throw new Error("dictation status must be an object");
  const { listening, text, pending, level } = value;
  if (listening !== "hearing" && listening !== "silent" && listening !== "finishing") {
    throw new Error("dictation status.listening is invalid");
  }
  if (typeof text !== "string" || typeof pending !== "string") throw new Error("dictation status texts must be strings");
  if (typeof level !== "number" || !Number.isFinite(level)) throw new Error("dictation status.level must be a number");
  return { listening, text, pending, level };
}

/** Reads the system shortcut, and points it to the app when the app moved. */
export async function readDictationShortcut(): Promise<SystemShortcutSetup> {
  return mapSystemShortcutSetup(await invoke<unknown>("dictation_shortcut"));
}

/** Sets the system shortcut, or removes it for null. Resolves to `taken` when something else answers to it. */
export async function setDictationShortcut(shortcut: SystemShortcut | null): Promise<"set" | "taken"> {
  try {
    await invoke<unknown>("dictation_set_shortcut", { shortcut });
    return "set";
  } catch (error: unknown) {
    if (isRecord(error) && error.code === "taken") return "taken";
    throw error;
  }
}

/**
 * Writes what the user says into the app that has the focus. Works only as the answer to a press of the shortcut.
 *
 * @param languages The languages the user may speak, the most likely one first.
 * @param inputId The id of the microphone on Linux, and its name on Windows, or null for the default one.
 */
export async function dictateAnywhere(
  languages: DictationCandidates,
  inputId: string | null,
  texts: DictationAnywhereTexts,
): Promise<void> {
  await invoke<unknown>("dictation_anywhere", { languages, inputId, texts });
}

/** Calls `listener` when the user presses the shortcut in this window. */
export function onDictationShortcut(listener: () => void): Promise<() => void> {
  return getCurrentWindow().listen<unknown>(PRESSED_EVENT, () => listener());
}

/** Calls `listener` in the host window when the user presses the shortcut in another app. */
export function onDictationShortcutElsewhere(listener: () => void): Promise<() => void> {
  return getCurrentWindow().listen<unknown>(PRESSED_ELSEWHERE_EVENT, () => listener());
}

/** Calls `listener` in the status window with each status of the dictation it shows. */
export function onDictationStatus(listener: (status: DictationStatus) => void): Promise<() => void> {
  return getCurrentWindow().listen<unknown>(STATUS_EVENT, ({ payload }) => listener(mapDictationStatus(payload)));
}
