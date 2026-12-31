# Quick notes

Quick notes is an app-wide capture surface for temporary thoughts, reminders, and small pieces of information. It is deliberately separate from [Notes](notes/README.md).

A Quick note has no project membership, page hierarchy, blocks, icons, covers, comments, backlinks, file attachments other than images and voice recordings, version history, import or export, or collaboration state.

## Collection

The title-bar control opens the collection as a centered modal on desktop. The bottom bar opens it as a page on phones. It adapts to narrow windows without becoming a primary destination.

The collection has the views All, one per tag in order, search, Archive, and Trash. Archive and Trash do not filter by tag.

In the collection, a digit selects All or one of the first nine tag views, and the workspace tab stepping shortcuts step through them. Workspace shortcuts behind the open panel stay inactive.

Ctrl+Q opens a new note from anywhere in the app. With the collection closed, only the editor of the new note shows, over the current view. With a note open, the shortcut saves that note and starts another. A future macOS build needs another shortcut, because Cmd+Q quits apps there.

### Tags

A note has at most one tag. Tag names are unique without regard to case. Each tag has an event-palette color and an optional background design.

- A new vault starts with three ordinary tags in the app language: Ideas, Quotes, and Journal. They are created once, so deleting or renaming them sticks. Restored or copied vaults never get them.
- A device can create tags only while fewer than 100 exist. Merges from other devices can leave more, and all stay reachable.
- A new tag starts with a random color that no other tag uses and that is never the default note color.
- Tags can be renamed, recolored, given another background, reordered, or deleted after confirmation.
- Deleting a tag keeps its notes and clears the tag from them.

The view row shows All first, then each tag in its color. On desktop, the row ends in a button that adds a tag. Tags that do not fit the row collapse into a button that lists every tag and also adds new ones. Tags reorder by drag. The All menu sets the default color and background for new untagged notes. These defaults sync as portable preferences.

The tag picker on a card or in the editor can also create a tag and assign it at once. Tag colors apply as follows:

- Assigning a tag sets the note's color to the tag's color, and its background when the tag has one.
- A note created inside a tag view starts with the tag's color and background.
- Clearing the tag keeps the note's color and background.
- Editing a tag does not change existing notes.

### Order

Active notes have a durable manual order, with separate pinned and unpinned groups.

- Moving a note changes only its position between its new visible neighbors. Reordering in a tag view therefore changes only the visible notes.
- Create, pin, unarchive, and restore place a note first in its group.
- Content edits never move a note.
- Concurrent reorders on different devices converge to the same order everywhere.
- Search results keep the order of the view they filter. Search, Archive, and Trash cannot be reordered manually.

### Cards and selection

Cards use a responsive masonry layout, in two compact columns on phones. Pointer users drag a card to reorder it, and Alt with an arrow key gives an equivalent path.

Several notes can be selected to act on them together, with a touch hold on phones. A bar can select every note of the current view. Its actions are pin, color, tag, archive, and Trash, or restore and permanent delete in Trash.

On desktop, the collection works from the keyboard. The first arrow key selects the first note, and later ones move the selection to the note a person sees in that direction. Up and Down keep to the same column, and Left and Right go to the note beside, so cards of different heights do not lose the line of travel. Shift with an arrow key widens the selection to every card between the start and the current note, and moving back gives cards up again. A right click also selects a note, and the arrow keys continue from it. Enter opens the note while only one is selected. Ctrl+A selects every note, Ctrl+D archives, Delete moves to Trash, and Ctrl+C copies the text. Ctrl+P pins, Ctrl+K opens the colors, and Ctrl+T opens the tags. In Archive and Trash, Ctrl+D brings the notes back, and in Trash, Delete asks to delete them permanently. The tooltips of the selection bar name these shortcuts.

### Search

Search uses a local, rebuildable full-text index of titles, bodies, and checklist items. A note matches when every typed word starts a word in it, ignoring case and accents.

On desktop, typing in the open collection starts a search without opening the field first, except for digits, which select views. Ctrl+F also opens the search. While the search field is open, it takes the room of the Archive, Trash, and close buttons, and Escape closes it. Down moves from the search field to the results.

## Editor

The editor has an optional title and one multiline body. The body supports two heading sizes, bold, italic, underline, and clear formatting. Headings apply to whole lines. Paste keeps supported text and formatting, and flattens or drops links, lists, media, and raw HTML.

On phones the editor fills the screen in the note color, with a toolbar above the keyboard. On desktop the editor is a dialog with the same actions in its footer. Duplicate saves the note first, then continues editing an unpinned copy. Copy text puts the body and checklist text on the clipboard, without the title. Cards and the selection bar have the same action; several notes are separated by a blank line.

On desktop, the open note has the same shortcuts for pin, color, tag, and archive. Ctrl+R opens the reminders, and Ctrl+Shift+8 shows or hides the checkboxes. Ctrl+Shift+Delete moves the note to Trash, because Delete, Ctrl+A, and Ctrl+C belong to the text. The tag and reminder pickers work with Up, Down, and Enter. A choice in a picker that its shortcut opened closes the picker, and the caret returns to the text.

### Checklists

Showing checkboxes turns each line of the body into a checklist item. Hiding them turns the items back into lines at the end of the body.

- A note holds up to 500 items. Each item holds up to 2,000 characters on one line.
- Unchecked items come first, then a collapsible section of checked items.
- Unchecked items reorder by dragging or from the keyboard.
- Cards list the first eight unchecked items and count the checked ones.

### Limits, color, and background

Titles are limited to 200 characters and bodies to 65,536 characters. Empty new drafts are discarded.

The note color is a theme-aware event-palette slot, so theme changes recolor notes without rewriting them. Text uses black or white, whichever contrasts more.

A note can also have a background design, chosen in the same picker as the color. The designs are patterns (clouds, leaves) and scenes (night sky, mountains, beach, city, cooking, writing, study, science, mind, art, music, celebration). A design uses only tones of the note color and keeps text readable. An unknown design name shows no background.

### Saving and conflicts

Edits autosave after a short delay. Revision checks stop another window or device from silently overwriting newer content.

When the stored note changed meanwhile, the editor merges its unsaved edits with it:

- A field that only one side changed keeps that side's value.
- A field changed on both sides to different values stops autosave. The editor then offers to reload the stored note or to keep local work as a separate copy.
- While the editor has nothing unsaved, it follows remote changes directly.

Checklist items are not part of that check. Saves merge item by item into the stored list, so checks, edits, additions, and moves made elsewhere survive.

## Images

A note holds up to 24 PNG, JPEG, WebP, or GIF images of at most 25 MiB each.

- The user adds images with the Add images button, by paste, or by dropping files on the editor.
- Adding an image the note already has is skipped.
- Files that are too large, unsupported, or unreadable are reported without blocking the rest.

Images sit above the title. Cards show up to six images and count the rest.

Selecting an image opens a viewer with zoom, panning, and previous and next navigation. The viewer can copy the image, save a copy, and remove it from the note with Undo. A save goes to a save dialog on desktop and to shared Downloads on Android. Images of a note in Trash can be viewed, copied, and saved, but not changed.

Image files that no note, conflict version, or recovery entry references are deleted after a one-day grace period.

### Drawings

A drawing is a note image drawn in the editor. It counts toward the image limit and syncs, copies, and shows like any other image. The drawing screen has a page that grows downward, pen, marker, and highlighter brushes, a stroke eraser, a lasso, and undo and redo.

Going back saves the drawing as a PNG that carries its strokes, so selecting it later reopens it for editing. An emptied drawing leaves the note. Images without readable strokes, and every image of a note in Trash, open in the viewer instead.

### Voice recordings

A note holds up to 10 voice recordings. Each lasts at most 30 minutes and holds at most 24 MiB.

- Recording starts when the recorder opens. It uses the microphone chosen last on this device, or else the default one.
- The recorder shows the voice level, the elapsed time, and a warning when no sound arrives.
- Stopping keeps the recording. Cancel or going back discards it.
- The editor lists recordings below the body with playback, seek, and delete with undo.
- Cards show the first recording's length and how many more there are.
- Recordings sync, copy, conflict, and get cleaned up like images.

The microphone is used only while the recorder is open. Android asks for its permission at the first recording, and Windows shows its own prompt. Linux records natively through GStreamer, because WebKitGTK writes empty recordings on common distributions. Every platform removes low rumble and steady background noise.

Each recording gets a transcription on the device, and the user can dictate into a note. See [Dictation](dictation.md).

## Reminders

A note can have up to 32 reminders. The bell in the editor, and on a pointed card on desktop, opens a panel with these choices:

- Later today at 6:00 PM.
- Tomorrow at 8:00 AM.
- Next Monday at 8:00 AM.
- A custom date and time.

Each choice adds or removes that time at once. A panel that the bell opened stays open, so a person can set several times. On desktop, the custom choice shows the times beside the calendar. There, Enter on a day moves to the times, and Enter on a time adds the reminder. Cards show the next upcoming reminder and how many more there are. Times that have passed cannot be added. A fired reminder stays on the note until it is removed.

A reminder shows a notification with the note's title and the start of its text. Selecting the notification opens the note.

- The desktop app delivers reminders while it runs. A reminder that came due while the app was closed does not fire later.
- Android schedules reminders as exact alarms that survive restarts. It asks for notification permission at the first reminder.
- Notes in Archive keep firing. Notes in Trash do not fire, and restoring a note brings its future reminders back.
- A copy of a note starts without reminders.
- Reminders sync like the rest of the note, and adding or removing them never conflicts.

## Lifecycle

Active notes can be pinned, archived, or moved to Trash. Archive and Trash clear pin state. Restore returns a note to active or Archive, wherever it came from. While a message offers Undo, the undo shortcut (Ctrl+Z) does the same from anywhere in the app. In a text field, text typed after the message appeared is undone first.

Trashed notes are read-only and are permanently deleted after seven days. Manual permanent deletion and Empty Trash require confirmation.

## Multiple devices

Status: Implemented in source; physical multi-device acceptance is pending.

Quick notes and their tags are editable on every device, online or offline. Changes reach other devices on the same LAN and converge to identical state everywhere. [Sync](../data/sync.md) owns the protocol and delivery. The [sync algorithm](../algorithms/sync/README.md) owns the merge rules.

- **Silent merges:** concurrent changes to color, background, tag, lifecycle, and order resolve without asking the user. Checklist items merge item by item, and concurrent edits of one item's text keep the latest. Two devices that create a tag with the same name end with one tag that keeps every assignment.
- **Conflicts:** concurrent edits of the same note's title, body, or image list become a conflict with a badge on the card. The editor lists each version with its device and time and offers keep this, use this, and keep both. Keep both creates a new note from the other version. Resolving on one device clears the conflict everywhere, and unsaved edits to other fields survive.
- **Recovery:** a note deleted on one device, including by the Trash purge, while another device edited it is not lost silently. The edit becomes a recovery entry in the Settings sync section, with Restore and Discard, and either choice applies on every device. Checklist items are not recoverable, and edits to items alone create no recovery entry.
- **Images:** a note can appear on another device before its images, with placeholders until the files arrive.

## Data ownership

All Quick notes data is SQLite-canonical, apart from image and recording bytes. Those bytes are content-addressed files under the vault's `assets/quick-notes/images/` and `assets/quick-notes/recordings/`. Every read verifies a file against its name. Transcriptions of recordings are derived from the audio, so each device keeps its own and they do not sync.

Quick notes creates no Markdown files and does not take part in Notes search, history, backlinks, exports, or collaboration.

## Accessibility

The panel and editor manage focus, close with Escape or Android Back, and restore prior focus. DOM order stays canonical even when masonry changes visual placement. Note reorder, tags, lifecycle, formatting, color, and close actions are keyboard reachable and have touch equivalents. Tag reorder is drag only. Reduced motion disables displacement animation. At recovery-size windows, close, restore, and delete actions stay reachable.
