# Android experience

This document describes the Android phone shell: navigation, feature surfaces, onboarding, keyboard handling, Back, and accessibility. It records only Android differences; feature behavior stays in the feature docs. Each rule says what the user can do and what state the shell keeps.

## Adaptive shell

Phones show a bottom bar of icons for Calendar, Projects, Quick notes, Music, [notifications](../../features/notifications.md), and Settings.

- Calendar lives only in the bottom bar, never as a tab in Projects, so it is always one tap away.
- Calendar, Projects, Quick notes, Music, and notifications open at once as pages above the bar. Settings covers the whole screen.
- The bar hides while the keyboard covers it.
- The Pomodoro ring sits in a square above the Calendar create button. Its menu holds only timer actions, because Music is one tap away in the bar.
- Opening a place from anywhere, such as a mention, shows Projects.
- The bars use the content surface color, so a screen reads as one page.

Projects shows its [workspace tabs](../../features/workspace-tabs.md) under one slim top bar, like a mobile browser. The bar holds the project switcher of the open view, an address pill with the active tab name, and the open tab count. The tab switcher is a side drawer at the right edge. A swipe to the left under the top bar or a tap on the tab count opens it. A swipe to the right, a tap on the pushed view, or Android Back closes it.

The shell uses touch-sized controls, visible selection, localized accessible names, system safe areas, and the current theme. It does not repeat the active destination label, because phone width is scarce.

Startup shows one loading indicator until the database, Calendar, Pomodoro recovery, and the Pomodoro and devices controls are ready. After Calendar paints, the shell prepares the other destinations in prioritized background batches, so a later open rarely waits. Heavy detail workflows stay lazy only where desktop also defers them. Bottom bar places stay mounted and hidden after the user leaves them. When Android trims memory while the app is out of sight, the shell releases those places and the tab switcher images, as [frontend architecture](../../architecture/frontend.md) describes. Tab switcher images are JPEG copies that Rust hands to the WebView as bytes, and the WebView keeps them as blobs.

## Hierarchical navigation

Projects, Notes, and Chat share one context model. On phones, the top bar starts with one round switcher that shows the picture of the current project, because a full group, project, and note path is not legible at phone width.

- The switcher opens a full-height selector at the current level: sibling notes in Notes, the project channels in Chat, or the group projects otherwise.
- The selector shows one hierarchy level at a time. Back moves toward the group root before it closes the selector.
- The address pill names the open Chat channel as Chat writes it, such as #general, so the Chat action row does not repeat it.

The action row under the top bar holds only actions for the current view, and it collapses when it has none. Creation lives in the sidebars and views, not in this row. The exception is the Projects view switcher, because Projects has no sidebar list of views. Its bottom sheet lists the project views, ends with an Add view row, and gives each view actions to rename, move, star, or remove it. Back or the sheet title returns from a view's actions to the list. Project settings open from their own button in the row, and task settings from the view configuration button. A project's Notes and Chat views are the phone Notes and Chat workspaces scoped to that project, with the view switcher in their action row.

Notes and Chat keep their sidebar as a side drawer under the current view, as in common phone note apps.

- A swipe to the right on the view or the sidebar button opens the drawer, with search at the top.
- A swipe to the left, a tap on the pushed view, or Android Back closes it.
- A swipe that a horizontal scroller, text field, text selection, or held row can use stays with that element.
- Holding a sidebar row lifts it. Releasing it in place opens its actions in a bottom sheet, and moving it drags the row where the list allows. A nested choice, such as Move to folder, takes over the whole sheet under a back title.
- With no note open, Notes shows the explorer rows in place as its landing level.

Bottom sheets close when the user pulls them down, once their content is scrolled to the top. Opening navigation or switching a channel does not open the keyboard until the user selects Search or the composer.

## Feature surfaces

- **Calendar** starts in day view with touch navigation and editing. A horizontal swipe changes the period, and the user can take it back before release. Gestures do not conflict with event drag or resize, and active-event protections match desktop.
- **Calendar event panel** is a bottom sheet over the live grid, not a full screen. It moves between a peek with the title and time, full height, and closed. Close, delete, and save stay in its header at every height, and changing a field never moves the sheet. The edited event moves and resizes at a touch, while other events need a long press. While the user moves or resizes the event, the sheet collapses so the time range stays visible.
- **Calendar drafts:** the grid never closes a new draft or an event that has not started and is not locked. Swiping the sheet down or scrolling the grid only collapses the sheet, and a tap on the collapsed strip or on the event opens it again. A tap on the grid moves the event to the tapped half hour with the same length, and a long press redraws it. An event that started keeps its time, so a tap on the grid closes it.
- **Projects** starts in Tasks and reuses the Tasks, Dashboard, Kanban, Calendar, and Gantt views. Wide views pan in both axes. Selection and task detail controls stay visible on coarse pointers instead of depending on hover. Filters, sorting, columns, grouping, and settings open in touch-sized sheets.
- **Notes** reuses the page, block, database, history, and navigation contracts. Working-folder Markdown controls are absent. Managed images and files use bounded document input flows.
- **Chat** reuses the responsive workspace. Channel navigation replaces the conversation while it is open. Provider setup, terminal, files, Git, local review workspace, and execution diagnostics are absent.
- **Chat messages:** holding a message shows its actions, because touch has no hover. A tap elsewhere, a scroll, or Back hides them. A hold therefore does not start a native text selection, and Copy copies the whole message.
- **Chat reply threads** open in a sheet over the channel, at their newest entries. A swipe down, a tap above the sheet, or Back closes it.
- **Chat sheets:** channel members and channel notes open in bottom sheets. The sort menus of the Notes sidebar and the project, channel, and note selectors also open in bottom sheets.
- **Chat composer** rests as one row with attach, emoji, and Send, and grows to show its other tools when touched. It stays grown while it holds focus, text, an option, an open menu, or a notice.
- **Chat attachments:** Attach opens the system image picker. It imports the images into the primary working folder of the project, where the desktop that runs the work reads them after sync.
- **Chat work on a desktop:** mentioning an agent from the phone starts its work on an enrolled desktop of the person, when one can run it. [Which device runs the work](../../features/chat/agents-and-coordination.md#which-device-runs-the-work) owns the selection rules. The phone never runs agent work. The thread shows the work state with Stop working, and a phone reply reaches the working agent like a desktop reply.
- **Chat live view:** while that thread is open in the foreground on the same LAN, the phone follows the run live and read-only, as [execution and workspace](../../features/chat/execution-and-workspace.md) describes. It shows thinking, tool steps, plans, and streamed text, without secrets, activity detail, changed files, or message actions. A waiting approval offers Deny, Cancel turn, and Allow once beside the whole command, path, or other target, answered on the desktop. Off the LAN the phone shows only the state, and the reply arrives by sync.
- **Pomodoro** opens at the left of its square, within the visible safe viewport.
- **Music:** the player is a page, like Quick notes. The library builder expands to a full-screen workspace.
- **Quick notes** opens as a page above the bottom bar. The bar or Back leaves it.
- **Settings** keeps the desktop categories where a shared preference or an Android equivalent exists. It omits unsupported controls, including keyboard shortcuts. Anti-distraction settings include shared usage limits, Android selected-app rules and access status, and read-only browser and desktop configuration from the vault.
- **Date and time pickers** open from a field as centered dialogs. Calendars use touch-size days and turn pages with a swipe. Times use a clock dial, and a keyboard button swaps the dial for typed hour and minute fields. Nothing changes until OK.

## Adding the phone to a desktop or server

[Sync](../../data/sync.md) owns the pairing protocol, snapshot copies, and data protections. Android adds these interaction rules.

First use runs these screens in order:

1. A localized language screen.
2. The vault choice. Its primary action starts from zero in private storage. Restore a backup and import a folder are text actions under the private storage path.
3. The add-device screen, after the setup screens create or restore the private vault. A phone that joins an existing vault does so before onboarding writes anything to the starter vault.
4. The welcome tour. It shows one screen per feature, each with a short looping scene of the real UI: Calendar and Focus, blocking distractions, daily limits across devices, Music playlists for projects, project event defaults, project tasks, a Notes database, Quick notes with tags, and a Chat question to an agent. It then asks for the display name, which the person must enter to continue, full name, picture, and projects, optionally in groups with a color or picture each. It ends with an about screen with the public source repository, the full AGPL 3.0 text, acknowledgments, and the source link.
5. The Android access review.

Onboarding follows these rules:

- Quitting during the tour starts it again from its first screen at the next launch.
- A snapshot copy that replaces the vault keeps the pending tour. A vault opened any other way skips it.
- Every screen keeps navigation fixed at the bottom, with Back on every screen but the language screen.
- Back shows disabled on the add-device screen and on the first screen of the tour and of the access review, because the earlier screens cannot be chosen again.
- An access review screen whose access is already on says so and only continues.
- Any other access screen holds its system settings action behind a five second countdown the first time it shows, so people read what they allow. Declining stays available.
- A missing or invalid configured vault leads to vault recovery instead.

The add-device screen follows these rules:

- It offers the desktop sources except a phone, because two phones cannot pair directly: **your computer** or **a server**, each as numbered steps.
- In onboarding each source opens its rear-camera scanner, which requests camera access in context. The user can switch to pasting the code. Data settings starts with the code field. A camera that cannot start falls back to the code field.
- The computer source decodes the desktop QR invitation or its pairing code. The code carries the private-LAN endpoint and the pinned coordinator identity, so the user never types an address or configures a server. After a scan, the phone shows a confirmation code and waits until the desktop user approves the matching code.
- The server source joins the vault that an anchor server runs. It reads the QR code or the pasted text code that `ganbaru-server anchor setup` shows, optionally with the recovery kit ([Server](../server/README.md#adding-a-device-through-the-server)). The copy replaces the phone vault. The app backs up the replaced vault first, unless it is the untouched first-run vault.
- A server that runs no vault yet is refused, because a phone cannot found a vault on a server. A desktop adds that server first.
- The initial desktop snapshot replaces an untouched first-run vault directly.
- Skipping the screen moves on with an independent vault and permanently disables that shortcut. Closing the screen without either choice leaves onboarding unfinished.
- Before the phone holds a copy of the synced vault, the flow offers `Copy vault to this device`. It copies the vault from the coordinator after confirmation. After the copy, the phone writes like every other enrolled device.

After onboarding, these surfaces manage sync:

- The sync button at the top right of the notifications page shows whether this device syncs and lists enrolled devices. It opens fresh copy, leave sync, and recovery actions. With no other device, it opens the add-device screen.
- Data settings is the fallback management surface.
- Emergency local-copy recovery appears only in Data settings, for an enrolled device whose coordinator is gone. It keeps the local copy as a standalone writable vault.
- When sync is paused, cannot reach one or more devices, or needs an update, a one-line toast above the bottom bar says so, over every page. It shows once each time the app opens or comes back, after a short settling time, and closes on its own or on a tap. A second toast confirms recovery.
- The same unrecovered problem stays quiet for two minutes after a warning, so a quick switch to another app does not repeat it.

Scheduled Calendar alarms and the last accepted distraction rules keep working while the phone is offline or in the background. Desktop Calendar changes reach Android notification scheduling after the next successful sync exchange.

## Insets, keyboard, and input

A native bridge publishes system-bar and display-cutout insets, with CSS safe-area values as a fallback. Phones stay in portrait, because the phone layout is designed only for portrait. Screens of at least 600dp on their shortest side follow the system orientation. Layout reacts to orientation, navigation mode, cutouts, and window changes without hardcoded device dimensions. Controls stay inside the visible viewport.

The app draws edge to edge, and the WebView keeps its full size under the soft keyboard. The native shell reports the keyboard height on every frame of its slide on Android 11 and later. Earlier versions report it once the keyboard settles. Only the surface that holds the focused field follows the keyboard:

- A field on the page moves the page, so bottom-anchored controls such as the Chat composer sit directly above the keyboard.
- A field in a modal dialog moves the innermost dialog, while the page and dialogs behind it keep their size.
- A dialog that fills the screen, such as a sheet, ends above the keyboard while one of its fields has focus. Its color continues under the keyboard, so a closing keyboard never shows what is behind it.
- A centered dialog or anchored popover keeps its size and position. It moves up only as far as needed when the keyboard would cover it.
- A dialog without a focused field opens at its final place, and the keyboard closes over it.

Onboarding screens are the exception: the keyboard covers their lower part, including Back and the primary action, and nothing moves or resizes. These screens have few fields, and Enter submits them. They only gain room to scroll the focused field above the keyboard.

The focused field and its caret stay visible while the keyboard opens, resizes, or rotates. Dismissing the keyboard does not leave the current feature.

The keyboard opens only when the user asks to type. That means selecting a field, or an action whose purpose is typing, such as creating a page, event, or item, renaming, or Search. Switching destinations, opening a page, note, channel, or task, restoring a previous caret, and loading data never focus a text field on a phone.

Selected text shows the app's own selection handles, the same on every phone rather than the handles of each device maker. The caret shows no insertion handle.

## Android Back

A serialized frontend Back controller intercepts Back only when the UI has consumable state: dialogs, menus, pickers, full-screen builders, navigation levels, editor layers, task details, Notes contextual pages, and utility sheets. The topmost layer closes first. With no layer open, Back in Projects closes a nested route, then returns to the first workspace tab, then shows Calendar. In Calendar the listener yields, so Back follows native Android behavior. Two layers cannot consume the same press, and a stale closed layer cannot trap the app.

The state model must stay compatible with predictive Back without a separate navigation history. [Validation and release](validation-and-release.md#current-validation-state) tracks predictive Back validation.

## Accessibility

Touch controls expose localized names, selected and expanded state, and sufficient target size. Keyboard and switch-access users can reach navigation, overlays, hierarchy selectors, editing, Save, Cancel, and recovery actions. Motion is restrained and respects user preferences. Status is never communicated by color or animation alone.
