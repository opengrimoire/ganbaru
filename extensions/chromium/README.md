# Ganbaru Chromium extension

This is the Ganbaru extension for Chrome, Chromium, Brave, and Edge. It is the browser companion for focus sessions: it blocks distracting websites, and it plays YouTube focus music in a browser tab. The app contains these files and installs them, so no terminal command is necessary.

## How it plays YouTube

The app cannot show a YouTube page itself, so the extension opens one pinned YouTube tab and controls it for the app.

- `youtube-player.js` runs in the worker. It connects to the app, opens the tab, and reads playlists.
- `youtube-tab.js` runs in the tab. It uses only the media element of the page: play, pause, position, volume, and speed.
- `youtube-page.js` reads YouTube addresses and page data.
- `popup.html` has the YouTube music switch, which asks for access to YouTube. The browser wants a click in the extension for it, so the app shows where the switch is.

These rules are part of the design:

- The extension never skips, mutes, or speeds up an ad. A new position or speed waits until the ad ends.
- The extension does not imitate a person, and it does not hide itself from the page.
- The extension reaches page content only on `www.youtube.com`, only in its own tab and in the short-lived tab that reads a playlist.
- The blocker allows the tab only while it shows the song that the app plays.

A browser loads no media in a hidden tab that never played any. For this reason, the tab comes to the front when it opens and stays there until its first video plays. Some browser profiles also want one click on the page before they let a video start.

## How the app installs it

The welcome tour and Settings > Distractions show the install steps. When the steps open, the app does this work:

- It writes the extension to a folder in its local data folder. The steps have a button that opens it in the file manager.
- It registers the native messaging host with each supported browser that has run on the device. The host is a small local program that tells the browser if Ganbaru blocks a page.

The written manifest has a fixed public key, so the extension id is always the same. The person only turns on Developer mode and drags the folder onto the extensions page.

The installed app and `pnpm tauri dev` use different folders, extension ids, and hosts. The development extension has the name "Ganbaru Dev". The two extensions can stay in the same browser.

The app does not find browsers from Flatpak or Snap on Linux, because they keep their profiles in other folders.

## Change the extension

Do not load `extensions/chromium` in the browser. It has no fixed id, so no app accepts its connection. Use the development app:

1. Run `pnpm tauri dev` from `apps/client`.
2. Follow the install steps in the welcome tour or in Settings > Distractions. You do this only once.
3. Edit the files in `extensions/chromium`.
4. Stop `pnpm tauri dev` and start it again. The app then updates the folder that the browser loads.
5. Click the reload button on the Ganbaru Dev card in the extensions page of the browser.

If you add a file that the browser loads, add it to `EXTENSION_FILES` in `apps/client/src-tauri/app/src/distractions/extension_install.rs`. A test fails if a file is missing there.

`pnpm tauri dev` also builds the native host. To build only the host while the app runs, use `pnpm -w run build:native-host`.

## Smoke test checklist

1. Start the app, click the extension, and confirm that the popup shows "No session".
2. Open Settings > Distractions. Keep Blacklist mode selected, enable browser blocking, and keep Block during focus enabled.
3. Add `reddit.com` to the blocked websites.
4. Start a Pomodoro focus phase and open `https://reddit.com`.
5. Confirm that the browser shows the Ganbaru block page.
6. Click the extension on the block page. Confirm that the popup counts the phase down.
7. Add another blocked website while focus is active. After the next state poll, confirm that an open tab for that website redirects.
8. Stop the Pomodoro session and confirm that the site is allowed again.
9. Click the extension, turn on **YouTube music**, and accept the access. Add a YouTube video in the Music library of the app and play it. Confirm that one pinned tab opens and that the app controls it.
10. Block `youtube.com`, start a focus phase, and confirm that only the music tab stays open.

The extension fails open. It does not block pages in these conditions:

- The native host is not registered.
- The distraction blocker or the toggle for the current phase is off.
- No protected Pomodoro phase is active.
- The app has not written a fresh runtime state.

## Troubleshooting

**The popup says that it cannot connect to Ganbaru.**

Open the install steps again in Settings > Distractions, which repeats the registration. Confirm that the browser loaded the folder that the steps open.

**The extension is loaded but never blocks.**

Confirm that Ganbaru is running and that a focus phase is active. Confirm that the blocked website is saved without `https://`.

**Usage limits stay at zero.**

Reload the extension card and keep Ganbaru running while you browse. The extension records the time of the focused `http` or `https` tab, and sends it about every 30 seconds.

**A changed extension file does not show up.**

Restart `pnpm tauri dev`, then reload the extension card.
