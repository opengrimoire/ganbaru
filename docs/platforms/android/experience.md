# Android experience

This document describes the Android phone shell: navigation, feature surfaces, onboarding, keyboard handling, Back, and accessibility. It records only Android differences; feature behavior stays in the feature docs.

## Adaptive shell

Phones show a bottom bar of icons for Calendar, Projects, Quick notes, Music, [notifications](../../features/notifications.md), and Settings.

- Calendar lives only in the bottom bar, never as a tab in Projects, so it is always one tap away.
- Calendar, Projects, Quick notes, Music, and notifications open at once as pages above the bar. Settings covers the whole screen.
- The bar hides while the keyboard covers it.
- The Pomodoro ring sits above the Calendar create button. Its menu holds only timer actions, because Music is one tap away in the bar.
- Opening a place from anywhere, such as a mention, shows Projects.

Projects shows its [workspace tabs](../../features/workspace-tabs.md) under one slim top bar, like a mobile browser. The bar holds the project switcher, an address pill with the active tab name, and the open tab count. The tab switcher is a side drawer at the right edge. A swipe to the left under the top bar or a tap on the tab count opens it. A swipe to the right, a tap on the pushed view, or Back closes it.

The shell uses touch-sized controls, visible selection, localized accessible names, system safe areas, and the current theme. It does not repeat the active destination label, because phone width is scarce.

Startup shows one loading indicator until the database, Calendar, and Pomodoro recovery are ready. After Calendar paints, the shell prepares the other destinations in the background, so a later open rarely waits. Bottom bar places stay mounted after the user leaves them. When Android trims memory while the app is out of sight, the shell releases those places and the tab switcher images, as [frontend architecture](../../architecture/frontend.md) describes.

## Hierarchical navigation

Projects, Notes, and Chat share one context model. On phones, the top bar starts with one round switcher that shows the picture of the current project, because a full group, project, and note path is not legible at phone width.

- The switcher opens a left sidebar that lists only projects, in groups. Selecting a project shows it in the current view. Pressing a group collapses or expands it.
- Notes, channels, and direct messages are in the sidebar of their own view, not in the project sidebar.
- The address pill names the open Chat channel, such as #general.

The action row under the top bar holds only actions for the current view, and it collapses when it has none. Creation lives in the sidebars and views, not in this row. The exception is the Projects view switcher, because Projects has no sidebar list of views. Its bottom sheet lists the project views, ends with an Add view row, and lets the user rename, move, star, or remove each view. Project settings open from their own button in the row, and task settings from the view configuration button. A project's Notes and Chat views are the phone Notes and Chat workspaces scoped to that project, with the view switcher in their action row.

Notes and Chat keep their sidebar as a side drawer beside the current view. The view and the drawer move together, as if they were one wide surface. The tab switcher moves the same way. The project sidebar moves the same way. In Tasks, Dashboard, Kanban, and Gantt, a swipe or the sidebar button also opens it. In Notes and Chat, only the switcher opens it, because a swipe opens the sidebar of the view. In the project Calendar view, a swipe changes the period, so only the buttons open it. A view that scrolls sideways keeps the swipe until it rests at its left edge.

- A swipe to the right on the view or the sidebar button opens the drawer, with search at the top.
- A swipe to the left, a tap on the pushed view, or Back closes it.
- A swipe that a horizontal scroller, text field, text selection, or held row can use stays with that element.
- Holding a sidebar row lifts it. Releasing it in place opens its actions in a bottom sheet, and moving it drags the row.
- With no note open, Notes shows the explorer rows as its landing level.

Bottom sheets close when the user pulls them down from the top of their content.

## Feature surfaces

- **Calendar** starts in day view with touch navigation and editing. A horizontal swipe changes the period. Gestures do not conflict with event drag or resize, and active-event protections match desktop.
- **Calendar event panel** is a bottom sheet over the live grid. It moves between a peek with the title and time, full height, and closed. Close, delete, and save stay in its header at every height. The edited event moves and resizes at a touch, while other events need a long press. While the user moves or resizes the event, the sheet collapses so the time range stays visible.
- **Calendar drafts:** the grid never closes a new draft or an event that has not started and is not locked. Swiping the sheet down or scrolling the grid only collapses the sheet. A tap on the grid moves the event to the tapped half hour, and a long press redraws it. An event that started keeps its time, so a tap on the grid closes it.
- **Projects** starts in Tasks and reuses the Tasks, Dashboard, Kanban, Calendar, and Gantt views. Wide views pan in both axes. Controls that depend on hover on desktop stay visible on touch. Filters, sorting, columns, grouping, and settings open in touch-sized sheets.
- **Notes** reuses the page, block, database, history, and navigation contracts. Working-folder Markdown controls are absent.
- **Chat** reuses the responsive workspace. Provider setup, terminal, files, Git, local review workspace, and execution diagnostics are absent.
- **Chat messages:** holding a message shows its actions, because touch has no hover. A hold does not start text selection, so Copy copies the whole message. Reply threads, channel members, and channel notes open in bottom sheets.
- **Chat composer** rests as one row with attach, emoji, and Send, and grows to show its other tools when touched.
- **Chat attachments:** Attach opens the system image picker. It imports the images into the primary working folder of the project, where the desktop that runs the work reads them after sync.
- **Chat work on a desktop:** mentioning an agent from the phone starts its work on an enrolled desktop of the person, when one can run it. [Which device runs the work](../../features/chat/agents-and-coordination.md#which-device-runs-the-work) owns the selection rules. The phone never runs agent work. The thread shows the work state with Stop working, and a phone reply reaches the working agent like a desktop reply.
- **Chat live view:** while that thread is open in the foreground on the same LAN, the phone follows the run live and read-only, as [execution and workspace](../../features/chat/execution-and-workspace.md) describes. It shows thinking, tool steps, plans, and streamed text, but no secrets, activity detail, changed files, or message actions. A waiting approval offers Deny, Cancel turn, and Allow once beside the whole target, and the desktop applies the answer. Off the LAN the phone shows only the state, and the reply arrives by sync.
- **Music:** the player is a page, like Quick notes. The library builder expands to a full-screen workspace.
- **Settings** keeps the desktop categories where a shared preference or an Android equivalent exists. It omits unsupported controls, including keyboard shortcuts. Anti-distraction settings include shared usage limits, Android selected-app rules and access status, and read-only browser and desktop configuration from the vault.
- **Date and time pickers** open as centered dialogs with touch-size days and a clock dial. A keyboard button swaps the dial for typed fields. Nothing changes until OK.

## Adding the phone to a desktop or server

[Sync](../../data/sync.md) owns the pairing protocol, snapshot copies, and data protections. Android adds these interaction rules.

First use runs these screens in order:

1. A localized language screen.
2. The vault choice. Its primary action starts from zero in private storage. Restore a backup and import a folder are secondary actions.
3. The add-device screen. A phone that joins an existing vault does so before onboarding writes anything to the starter vault.
4. The welcome tour. It shows one screen per feature with a short scene of the real UI. It then asks for the display name, which is required, and optional full name, picture, and projects. Next it asks which app categories and apps to block, and how much time each category gets in a day. It ends with an about screen with the source repository, the full AGPL 3.0 text, and acknowledgments.
5. The Android access review.

Onboarding follows these rules:

- Quitting during the tour starts it again from its first screen at the next launch.
- A snapshot copy that replaces the vault keeps the pending tour. A vault opened any other way skips it.
- Back is disabled on the add-device screen and on the first screen of the tour and of the access review, because the earlier screens cannot be chosen again.
- An access review screen whose access is already on says so and only continues.
- Any other access screen holds its system settings action behind a five second countdown the first time it shows, so people read what they allow. Declining stays available.
- A missing or invalid configured vault leads to vault recovery instead.

The add-device screen follows these rules:

- It offers **your computer** or **a server**, because two phones cannot pair directly.
- In onboarding each source opens the rear-camera scanner, which requests camera access in context. The user can switch to pasting the code. A camera that cannot start falls back to the code field.
- The computer source reads the desktop QR invitation or its pairing code. The code carries the LAN endpoint and the pinned coordinator identity, so the user never types an address. The phone then shows a confirmation code and waits until the desktop user approves it.
- The server source joins the vault that an anchor server runs, optionally with the recovery kit ([Server](../server/README.md#adding-a-device-through-the-server)). A server that runs no vault yet is refused, because a phone cannot found a vault on a server.
- A copy replaces the phone vault. The app backs up the replaced vault first, unless it is the untouched first-run vault.
- Skipping the screen moves on with an independent vault and does not show the screen again. Closing the screen without either choice leaves onboarding unfinished.
- Before the phone holds a copy of the synced vault, the flow offers `Copy vault to this device`. After the copy, the phone writes like every other enrolled device.

After onboarding, these surfaces manage sync:

- The sync button on the notifications page shows whether this device syncs and lists enrolled devices. It opens fresh copy, leave sync, and recovery actions. With no other device, it opens the add-device screen.
- Data settings is the fallback management surface. Only Data settings offers emergency local-copy recovery, for an enrolled device whose coordinator is gone. It keeps the local copy as a standalone writable vault.
- When sync is paused, cannot reach a device, or needs an update, a one-line toast above the bottom bar says so. It shows once each time the app opens or comes back. A second toast confirms recovery.

Scheduled Calendar alarms and the last accepted distraction rules keep working while the phone is offline or in the background. Desktop Calendar changes reach Android notification scheduling after the next successful sync exchange.

## Insets, keyboard, and input

Layout follows the system-bar and display-cutout insets and keeps controls inside the visible viewport. Phones stay in portrait, because the phone layout is designed only for portrait. Screens of at least 600dp on their shortest side follow the system orientation.

The app draws edge to edge. Only the surface that holds the focused field follows the keyboard:

- A field on the page moves the page, so bottom-anchored controls such as the Chat composer sit directly above the keyboard.
- The search field in the top bar moves nothing. The keyboard covers the bottom bar and the lower part of its results page, and the last results scroll above the keyboard.
- A field in a modal dialog moves the innermost dialog. The page and dialogs behind it keep their size.
- A full-screen dialog, such as a sheet, ends above the keyboard while one of its fields has focus.
- A centered dialog or popover moves up only as far as needed to stay above the keyboard.

On Android 11 and later, that surface follows every frame of the keyboard. Android 10 reports only the final height, so the page takes its place in one step just before the keyboard appears. The Chat composer opens at the same moment, so it rises and grows in one movement. An empty composer rests as a single row again when the user hides the keyboard.

Onboarding screens are the exception: the keyboard covers their lower part, and nothing moves. These screens have few fields, and Enter submits them.

The focused field and its caret stay visible while the keyboard opens, resizes, or rotates. Dismissing the keyboard does not leave the current feature.

The keyboard opens only when the user asks to type. That means selecting a field, or an action whose purpose is typing, such as creating an item, renaming, or Search. Navigation, opening content, and loading data never focus a text field on a phone.

Selected text shows the app's own selection handles, the same on every phone.

## Android Back

The frontend intercepts Back only when the UI has state to close: dialogs, menus, pickers, full-screen builders, navigation levels, editor layers, task details, and sheets. The topmost layer closes first. With no layer open, Back in Projects closes a nested route, then returns to the first workspace tab, then shows Calendar. In Calendar, Back follows native Android behavior. Two layers cannot consume the same press. The [break screen](../../features/pomodoro/break-screen.md#android) consumes Back and stays open.

The state model must stay compatible with predictive Back without a separate navigation history. [Validation and release](validation-and-release.md#current-validation-state) tracks predictive Back validation.

## Accessibility

Touch controls expose localized names, selected and expanded state, and sufficient target size. Keyboard and switch-access users can reach navigation, overlays, hierarchy selectors, editing, Save, Cancel, and recovery actions. Motion is restrained and respects user preferences. Status is never communicated by color or animation alone.
