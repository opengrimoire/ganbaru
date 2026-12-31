/** Texts of the system shortcut that dictates in other apps, which only desktop builds have. */
export const dictationShortcut = {
  configurationHeading: "Configuration",
  label: "Dictate in any app",
  description: "Press it with the cursor in a text to start or stop",
  manualDescription: "Give this command a keyboard shortcut in your system settings",
  change: (shortcut: string) => `Change shortcut, now ${shortcut}`,
  recording: "Press the new shortcut",
  space: "Space",
  taken: (shortcut: string) => `${shortcut} is already in use`,
  readFailed: "The dictation shortcut could not be read",
  saveFailed: "The dictation shortcut could not be saved",
  anywhere: {
    title: "Dictation",
    listening: "Listening, Esc to stop",
    secret: "Dictation does not write in password fields",
  },
} as const;
