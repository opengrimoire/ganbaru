import {
  followDictationModels,
  wantDictationLanguages,
  type DictationModel,
  type WantedDictationModel,
} from "$lib/api/dictation-models";
import {
  DEFAULT_DICTATION_LANGUAGE_CONFIG_KEY,
  readDefaultLanguage,
  saveDefaultLanguage,
  type DefaultDictationLanguage,
} from "$lib/dictation/default-language";
import {
  DICTATION_LANGUAGES_CONFIG_KEY,
  enabledLanguages,
  languagesToDownload,
  readAddedLanguages,
  saveAddedLanguages,
  toggledLanguage,
} from "$lib/dictation/enabled-languages";
import { isIncludedDictationLanguage, type DictationLanguage } from "$lib/dictation/languages";
import { configKeyChanged, ensureConfigLoaded, onConfigChangedElsewhere } from "$lib/vault/config";

let added = $state.raw<readonly string[]>(readAddedLanguages());
let chosenDefault = $state<DefaultDictationLanguage>(readDefaultLanguage());
/** Every model the recognizer offers, or null until this window read them. */
let models = $state.raw<readonly DictationModel[] | null>(null);
let following: Promise<void> | null = null;

const enabled = $derived(enabledLanguages(added));
const usable = $derived(enabled.filter(isUsable));
/** A default language that the user turned off does not count. */
const defaultLanguage = $derived<DefaultDictationLanguage>(
  chosenDefault === "automatic" || enabled.some((language) => language === chosenDefault) ? chosenDefault : "display",
);

onConfigChangedElsewhere((keys) => {
  if (configKeyChanged(keys, DICTATION_LANGUAGES_CONFIG_KEY)) added = readAddedLanguages();
  if (configKeyChanged(keys, DEFAULT_DICTATION_LANGUAGE_CONFIG_KEY)) chosenDefault = readDefaultLanguage();
});

function modelOf(language: DictationLanguage): DictationModel | null {
  return models?.find((model) => model.languages.includes(language)) ?? null;
}

function isUsable(language: DictationLanguage): boolean {
  return isIncludedDictationLanguage(language) || models === null || modelOf(language)?.state?.kind === "installed";
}

function applyWanted(offered: readonly DictationModel[], wanted: readonly WantedDictationModel[]): readonly DictationModel[] {
  return offered.map((model) => ({
    ...model,
    state: wanted.find((candidate) => candidate.languages[0] === model.languages[0])?.state ?? null,
  }));
}

/** Reads the models and keeps the changes that arrive before them, so no change falls between the two. */
async function follow(): Promise<void> {
  let latest: readonly WantedDictationModel[] | null = null;
  const offered = await followDictationModels((wanted) => {
    latest = wanted;
    if (models !== null) models = applyWanted(models, wanted);
  });
  models = latest === null ? offered : applyWanted(offered, latest);
}

/** The languages the user dictates in, and the speech models they need on this device. */
export function getDictationLanguages() {
  return {
    /** Every language the user dictates in, the included ones first. */
    get enabled(): readonly DictationLanguage[] { return enabled; },
    /**
     * The enabled languages whose speech model is on this device. All of them until this window knows the models; the
     * recognizer leaves out those it cannot hear.
     */
    get usable(): readonly DictationLanguage[] { return usable; },
    get isDefault(): boolean { return added.length === 0; },
    /** What every dictation starts in. */
    get defaultLanguage(): DefaultDictationLanguage { return defaultLanguage; },
    setDefaultLanguage(choice: DefaultDictationLanguage): void {
      chosenDefault = choice;
      saveDefaultLanguage(choice);
    },
    /** The speech model of `language`, or null until this window knows the models. */
    modelOf,
    /** Enables `language`, or disables it when it is enabled. */
    toggle(language: DictationLanguage): void {
      added = toggledLanguage(added, language);
      saveAddedLanguages(added);
    },
    /** Leaves only the included languages. */
    reset(): void {
      added = [];
      saveAddedLanguages(added);
    },
    /** Keeps the state of the models current in this window. */
    follow(): Promise<void> {
      following ??= follow().catch((error: unknown) => {
        following = null;
        console.error("dictation models could not be read", error);
      });
      return following;
    },
    /** Downloads the missing models of the enabled languages, again after a failure, and removes unwanted ones. */
    async download(): Promise<void> {
      try {
        // Before the saved choice is known, this would remove the models of its languages.
        await ensureConfigLoaded();
        added = readAddedLanguages();
        chosenDefault = readDefaultLanguage();
        await wantDictationLanguages(languagesToDownload(added));
      } catch (error: unknown) {
        console.error("dictation models could not be requested", error);
      }
    },
  };
}
