# Desktop window permissions acceptance

**Status: Partial.** Runtime tests keep the app command permission equal to the registered handlers and reject window creation grants. A frontend test keeps the Focus overlay command set equal to what overlay code reaches. The cases below confirm that real windows still work under the per-window capabilities in [Application security boundaries](../data/security/application-boundaries.md).

Run the desktop app with a development vault. Record the operating system, the display server or compositor, and the result.

- Detach a Calendar tab into its own window, by menu and by dragging it out. Do the same for a project's task, Notes, and Chat views. Each window opens at the drop point or centered and uses the theme background. Each loads its view, edits, and saves normally.
- Detach a tab from a detached window. Reattach tabs, close windows, and reopen a saved tab window. Focus moves to an already open window instead of creating a duplicate.
- Change zoom, minimize, maximize, drag, and resize a detached window.
- Start a Focus run that shows the overlay, and one that shows the blocker on every monitor. Both render and react to pause, resume, skip, idle, and dismiss. Both close when the phase ends.
- Open a Chat preview. Confirm that the previewed page cannot call application commands. The developer console reports an ACL error.
- On Windows, preview a local page that contains `<iframe src="http://tauri.localhost/">`. The frame shows a blocked-content error instead of the app. Open `http://tauri.localhost/` directly in the preview: the preview refuses it.
- On Linux and Windows, in a thread of working folder A, preview a local page that sets a cookie, a `localStorage` key, and a service worker. Log in to an external site there.
  - In a thread of working folder B on the same port, none of them is present.
  - Restart the app. All of them are still present for A.
  - The login does not appear in the main window, a detached window, or the Music YouTube embed.
- Unbind folder A and bind it again, or use Clear preview data in Chat permission settings.
  - A's preview starts logged out, with no storage and no service worker.
  - An open preview tab keeps working.
  - The folder's old directory under `chat-previews` in the app config directory is gone. On Windows it can remain until the next app start, which removes it.
