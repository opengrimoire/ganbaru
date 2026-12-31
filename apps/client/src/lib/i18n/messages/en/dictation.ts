export const dictation = {
  start: "Dictate",
  stop: "Stop dictating",
  listening: "Listening",
  language: "Dictation language",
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
