import { pluralCategory } from "$lib/i18n/formatters";

export const dictation = {
  start: "Dictate",
  stop: "Stop dictating",
  listening: "Listening",
  language: "Dictation language",
  automaticLanguage: "Automatic",
  automaticLanguageShort: "AUTO",
  automaticLanguageHelp: "Recommended only if you constantly switch between languages",
  defaultLanguage: {
    description: "Language that every dictation starts in",
    display: "Same as display language",
  },
  languages: {
    label: "Enabled dictation languages",
    description: "Languages that you can choose or have detected",
    count: (count: number) => pluralCategory("en", count) === "one" ? "1 language" : `${count} languages`,
    search: "Search languages",
    none: "No languages found",
    included: "Always included",
    downloading: (language: string) => `Downloading ${language}`,
    failed: (language: string) => `${language} could not be downloaded`,
  },
  noSound: "No sound is coming from this microphone",
  failure: {
    unavailable: "Dictation is not available on this device",
    denied: "Allow microphone access to dictate",
    noText: "Place the cursor in a text to dictate",
    noMicrophone: "No microphone was found",
    microphoneLost: "The microphone was disconnected",
    recordingUnavailable: "The recording is not on this device",
    failed: "Dictation stopped because of an error",
  },
} as const;
