# Quick notes

Quick notes is an app-wide capture surface for temporary thoughts, reminders, and small pieces of information. It is deliberately separate from [Notes](notes/README.md).

A Quick note has no project membership, page hierarchy, blocks, icons, covers, comments, backlinks, file attachments other than images and voice recordings, version history, import or export, or collaboration state.

## Collection

The title-bar control opens the collection as a centered modal on desktop. The bottom bar opens it as a page on phones. It stays within the visible viewport and adapts to narrow windows without becoming a primary destination.

The collection has the views All, one per tag in order, search, Archive, and Trash. Archive and Trash do not filter by tag. Pressing either again returns to the view it was opened from.

Keyboard shortcuts in the collection:

- A digit selects All or one of the first nine tag views, when the user is not typing or in a nested modal.
- Alt with a digit does the same even while typing in the panel, like the workspace tab shortcut.
- The workspace tab stepping shortcuts (Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp, Ctrl+PageDown) step through All and the tags, wrapping at the ends.
- The new item shortcut (Ctrl+N, Cmd+N on macOS) opens a new note. While the collection is open, the same shortcut with Shift does too, because that slip would otherwise open notifications.
- While the panel is open, workspace navigation and view shortcuts behind it stay inactive.

### Tags

A note has at most one tag. Tag names are unique without regard to case. Each tag has an event-palette color and an optional background design.

- A new vault starts with three ordinary tags: Ideas, Quotes, and Journal (with the mind background). They are named in the app language at vault creation. They are created once, so deleting or renaming them sticks. Vaults restored or copied from another device never get them.
- A device can create tags only while fewer than nine exist. Merging changes from other devices can leave more than nine. They all stay reachable, so the user can rename or delete them.
- A new tag starts with a random color that no other tag uses. That color is never the default note color, so an unchanged tag stays distinguishable.
- Tags can be renamed, recolored, given another background, reordered, or deleted after confirmation.
- Deleting a tag keeps its notes and clears the tag from them. A note saved with a tag that was deleted meanwhile is left untagged instead of failing.

The view row shows All first, in the default note color, then each tag in its color. Tags reorder by drag or from their menu. All always stays first. Its menu sets the default color and background for new untagged notes. These defaults affect only notes created later and sync as portable preferences.

The tag picker on a card or in the editor can also create a tag and assign it to the note right away. Tag colors apply as follows:

- Assigning a tag sets the note's color to the tag's color. When the tag has a background, it also sets the note's background.
- A note created inside a tag view starts with the tag's color and background.
- Clearing the tag keeps the note's color and background.
- Editing a tag does not change existing notes.

### Order

Active notes have a durable manual order, with separate pinned and unpinned groups.

- Moving a note changes only its own position between its new visible neighbors. So reordering in a filtered tag view changes only the relative order of the visible notes.
- Create, pin, unarchive, and restore place a note first in its group.
- Content edits never move a note.
- Concurrent reorders on different devices converge to the same order everywhere.
- Search results keep the order of the view they filter. Archive and Trash use lifecycle order. None of them can be reordered manually.

### Cards and selection

Cards use a responsive masonry layout. On phones, cards are compact, in two columns, and show no actions of their own. Pointer users drag a card to reorder it. Keyboard movement with live announcements gives an equivalent reorder path. Cancellation and save failure restore the canonical order.

Several notes can be selected to act on them together. A touch hold selects a card, so swipes keep scrolling. While notes are selected, a tap or click adds or removes a card instead of opening it. A bar offers to select every note of the current view, including notes not loaded yet. Its actions are pin, color, tag, archive, and Trash, or restore and permanent delete in Trash. A press elsewhere in the panel, Escape, or Android Back ends the selection. Scrolling keeps it.

### Search

Search uses a local, rebuildable SQLite full-text projection of titles, bodies, and checklist items. A note matches when every typed word starts a word in it, ignoring case and accents. Collection reads are bounded. While loading, the collection never shows unpositioned cards as a final layout.

## Editor

The editor has an optional title and one multiline body. The body supports two heading sizes, bold, italic, underline, and clear formatting. A heading applies to whole lines, and a line break at the end of a heading continues in normal text. Typing `#` never makes a heading. Paste keeps supported text and formatting, and flattens or drops links, lists, media, scripts, styles, and raw HTML.

On phones the editor fills the screen in the note color. A toolbar above the keyboard holds adding images, a drawing, or a voice recording, checkboxes, color and background, text formatting, undo, redo, and more actions. On desktop the editor is a dialog with the same actions in its footer and pin beside the title.

More actions shows when the note was last edited. It also offers a copy and moving the note to Trash. A copy saves the note first, then continues editing an unpinned copy. A note in Trash offers only restore and permanent deletion.

### Checklists

Showing checkboxes turns each line of the body into a checklist item. Hiding them turns the items back into lines at the end of the body.

- A note holds up to 500 items. Each item holds up to 2,000 characters on one line.
- Unchecked items come first, then a collapsible section of checked items.
- Unchecked items reorder by dragging or from the keyboard.
- Cards list the first eight unchecked items and count the checked ones.
- Search covers item text.

### Limits, color, and background

Titles are limited to 200 characters and bodies to 65,536 characters. Empty new drafts are discarded.

The note color is a theme-aware event-palette slot. Notes store the slot identity, so theme changes recolor them without rewriting content. Text uses black or white, whichever contrasts more with the resolved color.

A note can also have a background design, chosen in the same picker as the color. The designs are patterns (clouds, leaves) and scenes (night sky, mountains, beach, city, food, groceries, study, science, mind, art, music, celebration). A design uses only tones of the note color, so it follows the color and theme. It sits in the lower part of the note, away from where text starts, and keeps text readable. Notes store the design name. A name this version does not know shows no background.

### Saving and conflicts

Edits autosave after a short debounce, and pending writes flush at lifecycle boundaries. Revision checks stop another window or device from silently overwriting newer content.

When the canonical note changed meanwhile, the editor merges its unsaved edits with it:

- A field that only the editor changed keeps the local value.
- A field that only the other side changed takes the canonical value.
- A field changed on both sides to different values stops autosave. The editor then offers to reload the canonical note or to keep local work as a separate copy.
- While the editor has nothing unsaved, it follows remote changes directly.

Checklist items are not part of that check. A save sends the items the editor last read along with the items it shows. The native side merges that change item by item into the stored list, so checks, edits, additions, removals, and moves made elsewhere survive. Item saves leave the note's revision unchanged.

Revision-sensitive native writes return a stable `revision_conflict` code for stale revisions and `failed` for other failures. Recovery decisions use that code, never words in the diagnostic message.

## Images

A note holds up to 24 PNG, JPEG, WebP, or GIF images of at most 25 MiB each.

- The user adds images with the Add images button, by paste, or by dropping files on the editor. On desktop, a drop anywhere on the window counts while the editor is open.
- A paste that carries copied text with a picture of it, as office suites produce, inserts the text instead.
- Adding an image the note already has is skipped.
- Files that are too large, unsupported, or unreadable are reported without blocking the rest.

Images sit above the title as justified rows that keep each image's shape. Only extreme panoramas and tall strips are cropped. Cards show up to six images and count the rest. A note with only images shows just the images.

Selecting an image in the editor opens a viewer with zoom, panning, and previous and next navigation. The viewer can copy the image to the clipboard, save a copy, and remove it from the note. A save goes to a save dialog on desktop and to shared Downloads on Android. Removal offers Undo in the editor. A note in Trash is read-only: its images can be viewed, copied, and saved, but not changed.

Card images use scaled copies of large images, and the viewer reads the original. Both load lazily with bounded concurrency. Image files that no note, conflict version, or recovery entry references are deleted after a one-day grace period.

### Drawings

A drawing is a note image drawn in the editor. It counts toward the image limit and syncs, copies, and shows like any other image. The drawing screen has a page of fixed width that grows downward, with pen, marker, and highlighter brushes, a stroke eraser, a lasso to move or delete strokes, and undo and redo.

Going back saves the drawing as a PNG whose text chunk carries the strokes, so selecting it later reopens it for editing. An emptied or deleted drawing leaves the note. Images without readable strokes, and every image of a note in Trash, open in the viewer instead.

### Voice recordings

A note holds up to 10 voice recordings. Each lasts at most 30 minutes and holds at most 24 MiB.

- Recording starts when the recorder opens. It uses the microphone chosen last on this device, or else the default one. Choosing another microphone starts the recording over with it.
- The recorder shows the voice level, the elapsed time, and a warning when no sound has arrived for a few seconds.
- Stopping keeps the recording. Cancel or going back discards it.
- The recording is stored as a file in the vault when it stops and becomes part of the note when the note saves.
- The editor lists recordings below the body with playback, seek, and delete with undo. Only one recording plays at a time.
- Cards show the first recording's length and how many more there are.
- Recordings sync, copy, conflict, and get cleaned up like images.

The microphone is used only while the recorder is open. Android asks for its permission at the first recording, and Windows shows its own prompt. Linux records natively through GStreamer as Ogg Opus, because WebKitGTK writes empty recordings with the GStreamer versions common distributions ship. Like the webview recorders, the Linux recorder removes rumble below 80 Hz and suppresses steady background noise before encoding.

There is no transcription, because it would need a network service or a large local model.

## Reminders

A note can have up to 32 reminders. The bell in the editor, and on a pointed card on desktop, opens a panel with these choices:

- Later today at 6:00 PM.
- Tomorrow at 8:00 AM.
- Next Monday at 8:00 AM.
- A custom date and time.

Each choice adds or removes that time at once, and the panel stays open, so several can be set. Cards show the next upcoming reminder and how many more there are. Times that have passed cannot be added. A reminder that has fired stays on the note until it is removed.

A reminder shows a notification with the note's title and the start of its text. Selecting the notification opens the note.

- The desktop app delivers reminders while it runs. A reminder that came due while the app was closed does not fire later.
- Android schedules reminders as exact alarms that survive restarts. It asks for notification permission when the first reminder is added.
- Notes in Archive keep firing. Notes in Trash do not fire, and restoring a note brings its future reminders back.
- A copy of a note starts without reminders.
- Reminders sync like the rest of the note, and adding or removing them never conflicts.

## Lifecycle

Active notes can be pinned, archived, or moved to Trash. Archive and Trash clear pin state. Trash remembers whether the note came from active or Archive, so restore returns it there.

Trashed notes are read-only. They are permanently deleted after seven days. Expired notes are hidden at once and purged by a background job. Manual permanent deletion and Empty Trash require confirmation.

## Multiple devices

Status: Implemented in source; physical multi-device acceptance is pending.

Quick notes and their tags are editable on every device, online or offline. Changes reach other devices on the same LAN through the coordinator desktop and converge to identical state everywhere. [Sync](../data/sync.md) owns the protocol, writers, and delivery. The [sync algorithm](../algorithms/sync/README.md) owns the merge rules.

- **Silent merges:** concurrent changes to color, background, tag, lifecycle, and order resolve deterministically without asking the user. Checklist items merge item by item: a check on one device and a text edit on another both stay, concurrent edits of one item's text keep the latest, and items added on either device all stay. Two devices that create a tag with the same name end with one tag that keeps every assignment.
- **Conflicts:** concurrent edits of the same note's title, body, or image list to different values become a conflict. The card shows a conflict badge. The editor lists each version with its device and time and offers keep this, use this, and keep both. Keep both keeps the displayed version and creates a new note from the other. Resolving on one device clears the conflict everywhere, and unsaved edits to other fields survive.
- **Recovery:** a note deleted on one device, including by the Trash purge, while another device edited it is not lost silently. The edit becomes a recovery entry in the Settings sync section. Restore creates an active note from the kept values, and Discard drops them. Either choice applies on every device. Checklist items are not recoverable: a restored note comes back without them, and edits to items alone create no recovery entry.
- **Images:** image files follow the notes that reference them through the coordinator. A note can appear on another device before its images. Its tiles show a placeholder until the file arrives. Images added on an offline device upload on its next exchange.

## Data ownership

Quick notes, tags, formatted text runs, checklist items, reminders, image and recording references, lifecycle, order, color, background design, revision, and derived search text are SQLite-canonical. Image bytes are content-addressed files under the vault's `assets/quick-notes/images/`, and recording bytes under `assets/quick-notes/recordings/`. Every read verifies a file against its name. Reordering is transactional and does not pretend content changed.

Quick notes creates no Markdown files and does not take part in Notes search, history, backlinks, exports, or collaboration.

## Accessibility

The panel and editor manage focus, close with Escape or Android Back, and restore prior focus. DOM order stays canonical even when masonry changes visual placement. Reorder, tags, lifecycle, formatting, color, and close actions are keyboard reachable and have touch equivalents. Reduced motion disables displacement animation. At recovery-size windows, close, save state, restore, and delete actions stay reachable.
