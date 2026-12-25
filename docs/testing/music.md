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

## YouTube in a browser tab

Use a desktop with a supported browser and the current extension. [YouTube playback](../features/music/playback.md#youtube-playback) specifies the behavior.

- Play a YouTube track while YouTube music is off in the extension. The player offers **Turn on**, and the track starts after the switch is on and the access is allowed.
- Turn the switch off and add YouTube music. The guide shows first, and moves to the link by itself after the switch is on. Repeat with **Deny**: the switch stays off.
- Open the welcome tour with and without the extension. The YouTube music step follows the extension step, and says to install the extension first when it is missing.
- Play a playlist that mixes YouTube and local tracks. One pinned tab opens, the previous browser tab comes back, and the order of the queue holds in both directions.
- Close the browser during a YouTube track. The next local track starts. Repeat with only YouTube tracks: playback stops and says why.
- Turn off the network during a YouTube track. Playback continues with a local track or stops.
- Let an ad play. The player says so, a seek waits, and the ad keeps its normal length and sound.
- Pause, play, seek, and close the tab in the browser. The app shows each change.
- Block `youtube.com` and start a focus phase. The music tab keeps playing, and another YouTube tab shows the block page.
- Minimize the browser before the first video. The player offers the YouTube tab, and showing it restores the window and starts playback.
- Use a new browser profile. If the page wants a click, the player offers the YouTube tab, and one click starts playback.
- Pause for more than 10 minutes. The tab closes, and Play opens it at the same position.
- Add a playlist with more than 100 videos. All entries up to 200 arrive, and no tab stays open.
- Exit the app during a YouTube track. The tab closes.
