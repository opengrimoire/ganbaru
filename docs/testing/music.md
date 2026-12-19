# Music desktop acceptance

**Status: Partial.** Automated tests do not establish real audio or operating-system lifecycle behavior. Check the cases below in the installed desktop app. [Music playback](../features/music/playback.md) specifies the behavior. Android checks, including soundscapes, live in the [Android acceptance matrix](android.md#music).

- Suspend WebView JavaScript while local audio advances, a timed Calendar event starts or ends, and a Focus phase changes. Afterward, queue position, soundscapes, tray, and media keys are correct.
- Overlap two timed events, including a moved recurrence override and an excluded original. The earliest-ending eligible occurrence wins. A running Focus run blocks Calendar takeover.
- Enter Review across an automatic activation, then return. Review playback is kept, and automation reconciles afterward. A manual override stays until the next accepted activation.
- Assign only a soundscape. Main queue ownership does not change.
- Remove a referenced soundscape, or every layer of one. The error is visible, and unrelated music continues.
- Restart after automatic background playback. Saved intent alone does not start audio.
- Close the app during local audio playback and during YouTube playlist playback, then relaunch. Each opens paused on the next track. Play starts it, and Previous returns to the earlier track.
- Delay source preparation during a phase change, a vault switch, and a snapshot bootstrap. Obsolete preparation never becomes audible. The bootstrap waits or reports its timeout.
