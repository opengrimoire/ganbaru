/** Speech models of the dictation languages: what the recognizer offers, and the downloads of this device. */

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isDictationLanguage, type DictationLanguage } from "$lib/dictation/languages";

/** Emitted by Rust with every wanted model whenever one of them changes. */
export const DICTATION_MODELS_EVENT = "dictation-models";

/** How far the download of a speech model is. */
export type DictationModelState =
  /** Another model downloads first. */
  | { kind: "waiting" }
  | { kind: "downloading"; percent: number }
  | { kind: "installed" }
  | { kind: "failed" };

/** A downloaded model that the user wants on this device. */
export interface WantedDictationModel {
  languages: readonly DictationLanguage[];
  state: DictationModelState;
}

/** A speech model that the user can choose languages of. */
export interface DictationModel {
  languages: readonly DictationLanguage[];
  /** Null for the model that comes with the app. */
  downloadBytes: number | null;
  /** Null while the user wants none of its languages, and for the model that comes with the app. */
  state: DictationModelState | null;
}

function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error("dictation model is invalid");
  return value as Record<string, unknown>;
}

function list(value: unknown): unknown[] {
  if (!Array.isArray(value)) throw new Error("dictation models are invalid");
  return value;
}

function mapLanguages(value: unknown): DictationLanguage[] {
  const languages = list(value);
  if (!languages.every(isDictationLanguage)) throw new Error("dictation model.languages is invalid");
  return languages;
}

function mapState(value: unknown): DictationModelState {
  const { kind, percent } = record(value);
  switch (kind) {
    case "waiting":
    case "installed":
    case "failed":
      return { kind };
    case "downloading":
      if (typeof percent !== "number" || !(percent >= 0 && percent <= 100)) throw new Error("dictation model.percent is invalid");
      return { kind, percent };
    default:
      throw new Error("dictation model.state is invalid");
  }
}

/** Checks the models of a `dictation-models` event. */
export function mapWantedDictationModels(value: unknown): WantedDictationModel[] {
  return list(value).map((entry) => {
    const { languages, state } = record(entry);
    return { languages: mapLanguages(languages), state: mapState(state) };
  });
}

/** Checks the answer of `dictation_models`. */
export function mapDictationModels(value: unknown): DictationModel[] {
  return list(value).map((entry) => {
    const { languages, downloadBytes, state } = record(entry);
    if (downloadBytes !== null && !(typeof downloadBytes === "number" && downloadBytes > 0)) {
      throw new Error("dictation model.downloadBytes is invalid");
    }
    return { languages: mapLanguages(languages), downloadBytes, state: state === null ? null : mapState(state) };
  });
}

/** Every speech model, with the state of the wanted ones. */
export async function readDictationModels(): Promise<DictationModel[]> {
  return mapDictationModels(await invoke<unknown>("dictation_models"));
}

/**
 * Downloads the missing speech models of `languages`, again after a failure, and removes every other downloaded one.
 * Resolves before the downloads end; their progress arrives as events.
 */
export async function wantDictationLanguages(languages: readonly DictationLanguage[]): Promise<void> {
  await invoke("dictation_want_languages", { languages });
}

/** Calls `handler` with every wanted model whenever one of them changes. */
export function onDictationModelsChanged(handler: (models: WantedDictationModel[]) => void): Promise<() => void> {
  return listen<unknown>(DICTATION_MODELS_EVENT, (event) => {
    try {
      handler(mapWantedDictationModels(event.payload));
    } catch (error: unknown) {
      console.error("dictation models event was refused", error);
    }
  });
}
