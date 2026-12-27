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

Use a desktop with a supported browser and the current extension. [Online playback](../features/music/playback.md#online-playback) specifies the behavior.

- Play a YouTube track while YouTube music is off in the extension. The player offers **Turn on**, and the track starts after the switch is on and the access is allowed.
- Turn the switch off and add YouTube music. The guide shows first, and moves to the link by itself after the switch is on. Repeat with **Deny**: the switch stays off.
- Open the welcome tour with and without the extension. The browser music step follows the extension step, and says to install the extension first when it is missing.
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

## Spotify in a browser tab

Use the same setup, signed in to Spotify in the browser. Test slowly, with one action at a time and no repeated runs, because every step uses the servers of Spotify. No automated test may contact Spotify.

- Turn on only Spotify music in the extension. The browser asks only for access to Spotify, and the welcome tour confirms Spotify and still offers YouTube.
- Add a song link. The preview shows its title, artist, and cover.
- Add a `spotify.link` address that a phone copied. The preview shows the same song or playlist.
- Add a playlist link. The page comes to the front while the extension reads it, and then the previous tab returns. The songs keep the order of Spotify, and their count matches the page. The preview and Sources show the cover of the playlist.
- Open the dialog that adds Spotify music. It explains the playlist read with a scene before any link is typed, and shows the progress during a read.
- Go to another tab during a playlist read. The dialog asks to keep the page in view, and the read goes on when the page is back.
- Scroll the page during a playlist read. All songs still arrive.
- Refresh a saved playlist, and search in the playlist on its page during the read. The refresh says that the list changed, and no song leaves the library.
- Close the dialog during a playlist read. The playlist tab closes too.
- Add a playlist while a Spotify song plays. The app asks to pause Spotify first.
- Play three Spotify songs in a row. They play in the same tab, and no song that Spotify picked is heard between them.
- Play a playlist that mixes Spotify, YouTube, and local tracks. Only one of them sounds at a time.
- Pause for a minute, then start another Spotify song. It plays from its start.
- Pause, play, seek, and change the volume in the app while the Spotify tab is hidden. The tab stays hidden.
- Play a song that Spotify shows as unavailable. The next track starts, and the song is marked.
- Sign out of Spotify in the browser. Adding a link asks for a sign-in, and playing a song offers the Spotify tab. After the sign-in, the song starts.
- With an account that has ads, let an ad play. The player says so, and the ad keeps its normal length and sound.
