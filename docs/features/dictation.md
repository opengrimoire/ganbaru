# Dictation

Dictation writes what the user says into a text, while the user speaks. It also turns the voice recordings of Quick notes into text. The recognition runs on the device, on desktop and Android. It needs the Internet only once for each language that does not ship with the app.

## Status

Partial. Dictation in Chat, Notes, and Quick notes, the transcription of recordings, and the shortcut for any app on Linux and Windows are implemented in source. Acceptance on physical devices is pending. The Windows part is only compiled so far.

## Languages

Every dictation starts in the default language, which is the display language until the user sets another one. A known language gives better words than detection, above all for people who speak a second language.

- The user sets the default in Settings > Appearance, under the display language. The choice is the portable vault preference `preferences.dictationLanguage`.
- The default can also be automatic. Then dictation finds the spoken language among the enabled languages. A help mark on that option recommends it only to people who switch between languages all the time.
- The user can pick another language, or automatic, in the pill. That choice counts only for the running dictation, and the open sentence changes to it too.
- Dictation in other apps and the transcription of recordings use the default.
- While the device cannot hear the chosen language, dictation uses the display language, or else finds the language.

### Enabled languages

- English, Spanish, Italian, and Portuguese are always enabled. One model for these four languages ships with the app, so dictation works from the first launch and downloads nothing.
- The user enables more languages in Settings > Appearance, under the default language. The choice is the portable vault preference `preferences.dictationLanguages`, so it reaches every device in sync.
- A user who sets up the app in another language gets that dictation language enabled.

### Speech models

Each other language needs a speech model of about 30 to 40 MB, and related languages share one. Each device downloads the models that it misses, also when the choice comes from another device.

- The files come from the page of TinyASR on Hugging Face, at one fixed revision. The app refuses a file with another digest.
- Settings shows the progress of a download, and a failure with a retry. The app also tries again when the Internet comes back or the app starts.
- Dictation uses a language only after its model is on the device.
- Turning a language off removes its model from every device, unless another enabled language needs it.

### Automatic language

These rules apply only while the language is automatic.

- A dictation starts at once in the last language that the device heard, or in the language of the app. Its words can still change until the language is clear, which takes one to four seconds of speech.
- A short answer that ends sooner gets the most likely language.
- One dictation has one language after that. The pill shows AUTO all the time, because the user has nothing to select.
- In a recording, the language comes from the start of the audio.

## Live dictation

The microphone button is in the composer of Chat, beside the schedule button, in the header of a Notes page, and in the editor of a Quick note.

- An empty Chat composer also has a dictation button in the place of Send. Send returns when there is text. Only the user sends the message.
- Words go to the caret, in the text the user was in last. The user can move the caret during a dictation.
- Words appear while the user speaks. The last few can still change until the recognizer is sure of them.
- The button becomes a pill with the language and a stop button. Waves rise behind them with ordinary speech and rest in silence, and take no space of their own.
- In a Quick note on desktop, the pill floats in the middle above the footer instead, so the footer buttons do not move. The microphone button stays and also stops the dictation.
- Stop closes the pill at once. The last words still arrive after it.
- Escape stops the dictation and keeps the text.
- One Undo removes one dictated run. A run ends when the user types, moves the caret, or stops.
- Sending a message or closing a note waits for the last words first.
- In a Quick note with a checklist, a dictation without a focused text starts a new item.
- On a phone, the button opens the Chat composer and nothing else moves. The keyboard stays closed until the user touches the text.

A dictation stops after two minutes without words, so a forgotten microphone does not stay open. On Android it also stops when the app leaves the foreground.

Dictation does not keep audio. Use a voice recording in a Quick note when the audio matters.

## Shortcut for any app

On Linux and Windows, one keyboard shortcut starts and stops a dictation in the text with the caret, in any app. It is off until the user turns it on in the configuration section of Settings > Shortcuts.

In a Ganbaru window, the shortcut works like the microphone button of the focused text. A text without that button gets a floating pill.

These rules apply in every other app:

- Escape or the shortcut stops the dictation and keeps the text.
- The user can go to another text during a dictation. It ends after four seconds without a focused text.
- It does not write in password fields.
- Notifications show the problems, because Ganbaru has no window there.

### Linux

- On GNOME, Ganbaru registers the shortcut as a custom shortcut of the desktop, which works on Wayland and X11. GNOME is the only place that stores it, so a change there shows in Ganbaru.
- Ganbaru refuses a shortcut that GNOME already uses for something else.
- On other desktops, Settings shows the command to assign in the system settings.
- When Ganbaru does not run, the shortcut opens it.

Words go through IBus, the input method service of GNOME. A desktop where IBus does not run cannot dictate into other apps, and a notification says so. Words that can still change show underlined at the caret.

Ganbaru is the input method of the session during such a dictation, and gives the previous one back afterwards. If Ganbaru crashes in the middle, the user must select the input source again.

### Windows

- Ganbaru holds the shortcut while it runs, also in the tray. When Ganbaru does not run, the shortcut does nothing.
- Ganbaru refuses a shortcut that another app holds. The device stores the choice.
- Ganbaru types the words as characters, so they work with every keyboard layout. It waits while the user holds Ctrl, Alt, or the Windows key.
- A small window at the bottom of the screen shows the waves of the voice and the words that can still change. It never takes the focus or a click.
- Windows does not let Ganbaru type into an app that runs as administrator.

## Transcribing a recording

Ganbaru transcribes a new recording of a Quick note as soon as it is saved.

- A button on the recording shows the transcription below it, with a copy action, and hides it again. The text of the note never changes.
- During playback, the word being said is marked. A press on a word plays the recording from there.
- An open transcription in progress shows how far it is. A failure shows its reason and a retry.
- A recording without a transcription, such as one that arrived from another device, gets one when the user opens it.
- One recording is transcribed at a time. A recording that the user waits for goes before the others.
- The work goes on after the note closes. Deleting the recording stops it.

## Privacy

Audio and text never leave the device. [Dictation helper](../data/security/application-boundaries.md#dictation-helper) owns how the recognizer is isolated. The microphone is open only while the pill shows, and it is the one chosen last in the Quick note recorder.
