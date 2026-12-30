# Anti-distraction browser integration

The Chromium extension is the browser companion for Ganbaru focus sessions. It blocks distracting websites, shows the session status, and plays YouTube and Spotify focus music in tabs that it opens. All of this stays in one extension, and every part must be allowed in the Chrome Web Store. A Firefox adapter should later implement the same product behavior.

## Responsibilities

The extension:

- Connects to the local native messaging host.
- Receives rule, phase, and limit state from the host on demand.
- Counts active, focused website time and reports it by host only.
- Redirects blocked top-level navigation to an extension-owned block page.
- Rechecks open tabs when rules, phase, or budget state changes.
- Reports bounded diagnostics and normalized block events.
- Controls one tab for YouTube and one for Spotify, when Music asks for it.

It does not reproduce the settings editor, inspect all traffic, inject UI into arbitrary pages, or contact a remote Ganbaru service. It installs without access to the content of any site. The only access it can ask for is `https://www.youtube.com/*` and `https://open.spotify.com/*`. Each has its own switch in the popup, so blocking alone never asks, and one service never asks for the other. The extension reports that access to the app, which [guides the user to the switch](../music/playback.md#turning-on-a-service). Tab URLs come from the `tabs` permission and navigation events from `webNavigation`, so a compromised extension cannot read or change the content of any other site.

## Native messaging

Messages are typed JSON with a 1 MiB request bound, and the host validates every field before use.

- An unknown message type returns an error reason and applies no state.
- Blocker messages have no protocol version, because the extension and host ship from the same source. The wire schema lives in source (`crates/ganbaru-native-messaging/`).
- The extension treats an error or a missing response as not blocked, so a broken connection fails visibly (disconnected status) and open.
- The host never opens the vault. It writes normalized block events to a bounded device-local spool, and the app validates them and moves them into the vault database when this device may write Distractions.

The desktop app sets up its own side of the connection. When the user opens the setup steps, in the welcome tour or in Settings, the app writes the extension to a stable folder in its local application data. It also registers the native host for every supported browser (Chrome, Chromium, Brave, and Edge) that has run on the computer.

- Loading that folder as an unpacked extension stays manual, because browsers outside an enterprise policy accept nothing else from outside their stores.
- The written copy carries a manifest key that fixes its id, so the host is registered for that id before the extension loads. Registration keeps valid ids that were already allowed.
- After setup, each app start refreshes both, so an update reaches the browser the next time it loads the extension.
- Browsers installed through Snap or Flatpak are not supported. Nothing removes the registration on uninstall yet.

The app can tell only whether the extension has connected, not whether a browser holds it. Setup therefore says it is connected, that it connected before, or shows the steps. It never claims the extension is missing and never blocks the tour. Settings shows the connection only when the extension is not connected or the status cannot be read.

## Connection and stale state

Phase and budget rules each follow their own freshness contract.

- A phase snapshot expires at its accepted validity deadline, or when the running phase reaches its published end, even if its heartbeat is fresh.
- Budget snapshots come from native accounting. The host rejects an exhausted result whose limit configuration changed, whose local day ended, whose timestamp is in the future, or whose arithmetic is inconsistent.

If the host is unavailable, the popup says that it cannot connect, and the extension stops enforcing at once. If the app stops publishing state, the host stops enforcing once the snapshot expires. The extension does not guess whether the browser, registration, app, or vault caused the failure.

- Browser start triggers a fresh state request.
- The extension polls every 30 seconds, so app start and phase changes arrive without a browser restart.
- Opening the popup asks for fresh state. Open tabs are reevaluated when the phase or the rules changed.

## Music tabs

The extension plays the YouTube and Spotify entries of the [Music queue](../music/playback.md#online-playback) in one pinned tab for each service. The native Music session decides what plays, and the extension only follows it.

- The extension puts its script only in the tabs that it opened, and in the short-lived tab that reads names. It never touches a YouTube or Spotify tab that the user opened.
- The scripts run in the isolated world of the browser.
- On YouTube, the script uses the media element for play, pause, position, volume, and speed. It reads the title, the channel, and the error screen, and never presses a button of the page.
- Spotify exposes no media element, so the script uses the buttons and sliders that the page shows. It reads the title, the artist, the cover, and the position from the page.
- During an ad, the scripts only play, pause, and set the volume that the user chose.
- The extension does not disguise itself. The small footprint lowers the risk of a reaction from a service, but nobody can rule it out.
- The blocker allows a music tab only while it shows what the app plays. Any other page in that tab follows the normal rules, and other tabs of the service stay blocked.
- The usage time of a website counts only the focused tab, so music in a background tab uses no limit.

These messages have a protocol version. An older extension gets a clear request to update instead of a silent failure. The connection rules live in [Application security boundaries](../../data/security/application-boundaries.md#music-tab-endpoint).

## Block page

The block page is deliberately quiet. It shows the normalized host, what blocks it, the time left in the current phase, and a close-tab action. The cause is one short line: the blocked websites, whitelist mode, the category, or the usage limit with the time it allows. A limit also says when the site returns: tomorrow, or the weekday after the week ends. The limit of a built-in category and a built-in category have their name in the language of the browser. It checks by itself whether the site is still blocked and returns to the site when it is not. A tab that the user does not see waits and returns only when the user opens it, so a site that plays by itself does not start in the background. While an ended phase waits for the user, the page says so instead of showing a time. It has no feeds, rewards, streaks, statistics, browsing history, or quick bypass. Access changes happen in Ganbaru settings, where their scope is explicit. The page uses only extension-owned assets.

## Popup

The popup answers one question: how the session goes. It is a status surface, not a second settings app. It does not repeat what is blocked, because the user chose those rules and the block page already explains a block.

- A ring shows the phase and its remaining time. A paused session keeps its time, and an open app without a session shows an empty ring.
- The app publishes the instant when a running phase ends, and the popup counts down to it. A published remaining time would age between writes and make the countdown jump.
- When the app is closed or the host does not answer, one message says what to do.
- The session stays visible while website blocking is off.

The popup reads this state through `get_popup_state`. The request carries no page address. The popup follows the browser language (English or Spanish) and the browser light or dark preference.

## Safety allowlist

The extension evaluates only `http` and `https` pages. Its own pages, browser settings and extension management, new-tab pages, and other browser-internal pages are therefore never blocked. The host also never blocks or limits loopback hosts (`localhost`, `*.localhost`, `127.0.0.1`, `::1`), so local setup pages stay reachable. When this rule wins, the host reports `browser safety allowlist` as the matched rule. Provider authentication pages are not exempt: a user rule that matches them applies.

## Privacy

The host receives only the origin and path of a page, because the extension removes query strings, fragments, and credentials first. The host stores only normalized hosts. The extension keeps the original URL of a blocked tab in browser session storage, which never goes to disk, so it can restore the tab when the block ends.

Blocking collects no page content. Any content script runs only on documented domains and returns the minimum local metadata that the feature needs. Private browsing stays off unless the user enables the extension there. Multiple browser profiles connect as separate clients.

## Planned tab actions

Work environments may open or focus configured task resources, and optionally pin or group them. They prefer to reuse an existing matching tab. Closing or replacing user tabs is off by default and requires an explicit environment policy.
