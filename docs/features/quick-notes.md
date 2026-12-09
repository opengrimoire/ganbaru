# Quick notes

Quick notes is an app-wide capture surface for temporary thoughts, reminders, and small pieces of information. It is deliberately separate from [Notes](notes/README.md).

A Quick note has no project membership, page hierarchy, blocks, icons, covers, comments, backlinks, file attachments other than images, version history, import/export, or collaboration state.

## Collection

The title-bar control opens a floating collection panel on desktop and mobile. The panel stays within the visible viewport and adapts to narrow windows without becoming a primary destination.

The collection supports All, ordered tags, search, Archive, and Trash. A note has at most one tag. Numeric shortcuts can select All and the first nine tag views when the user is not typing or interacting with a nested modal, and Alt with the same digit, like the workspace tab shortcut, selects them even while typing in the panel, and the workspace tab stepping shortcuts (Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp, Ctrl+PageDown) step through All and the tags, wrapping at the ends. While the panel is open, workspace navigation and view shortcuts behind it stay inactive.

A device can create tags only while fewer than nine exist. Merging changes from your other devices can leave more than nine, and they all stay reachable so the user can rename or delete them. Tag names are unique without regard to case. Each tag has an event-palette color and an optional background design. A new tag starts with a random color that no other tag uses yet, excluding the default note color so an unchanged tag stays distinguishable, and the user can change it and pick a background while typing the name. Tags can be renamed, recolored, given another background, reordered, or, after confirmation, deleted. Deleting a tag keeps its notes and clears the tag from them, and a note saved with a tag that was deleted meanwhile is left untagged instead of failing.

The view row shows All first, then each tag chip in its color, with All in the default note color. Tags that do not fit collapse into a button that opens a list of every tag, so the row never scrolls sideways. Chips and list rows drag to reorder, and their menu also moves a tag one step, renames it, changes its color and background, or deletes it. All always stays first; its menu sets the default color and background for new untagged notes, which affect only notes created later and sync as portable preferences.

The tag picker on a card or in the editor can also create a tag, which is assigned to the note right away. Assigning a tag sets the note's color to the tag's color and, when the tag has a background, the note's background to it, and a note created inside a tag view starts with both. Clearing the tag keeps the note's color and background, and changing a tag does not change existing notes.

Active notes have durable manual order with separate pinned and unpinned groups. Moving a note changes only its own position between its new visible neighbors, so reordering inside a filtered tag view changes only the relative order of visible matching notes. Creating, pinning, unarchiving, and restoring place a note first in its group; content edits never move it. Concurrent reorders on different devices converge to the same order everywhere. Search, Archive, and Trash use relevance or lifecycle order and cannot be manually reordered.

Cards use a responsive masonry layout. Mobile cards are compact, with two columns on phones, and show no actions of their own. Pointer users can drag from a valid card area. Several notes can be selected to act on them together. A touch hold on a card selects it, so swipes keep scrolling; on desktop a circle in the corner of the pointed card selects it. While notes are selected, tapping or clicking a card adds it to the selection or takes it out instead of opening it, and a hold adds it. Selected cards are outlined, and a bar at the bottom of the panel shows how many are selected, a button that selects every note of the current view, including notes not loaded yet, and their actions (pin, color, tag, archive, and Trash, or restore and permanent delete in Trash). A press elsewhere in the panel, Escape, or Android Back ends the selection, while scrolling keeps it. Moving a held card instead reorders it and takes it out of the selection, and a hold still selects where notes cannot be reordered. Cards have no separate drag handle. Keyboard movement and live announcements provide an equivalent reorder path. Cancellation and persistence failure restore canonical order.

Search uses a local rebuildable SQLite projection. Collection reads are bounded. Loading and view changes keep stable controls available and do not expose unpositioned cards as a false final layout.

## Editor

The editor has an optional title and one multiline body with bold, italic, and underline. Paste retains supported text and formatting while flattening or dropping links, lists, media, scripts, styles, and raw HTML.

On phones the editor fills the screen in the note color, including behind the system bars. A back arrow at the top closes it, beside pin, tag, and archive. A bottom toolbar above the keyboard holds an add button, whose sheet adds images, a drawing, or a voice recording or shows checkboxes, color and background, text formatting, undo, redo, and more actions; text formatting is available while the body has focus and swaps the toolbar for bold, italic, and underline until it is closed or the body loses focus. On desktop the editor is a dialog whose footer holds the formatting, color, tag, image, drawing, recording, checkbox, archive, and more actions buttons, undo and redo, and Close, with pin beside the title. More actions shows when the note was last edited and offers making a copy, which saves the note and then continues editing an unpinned copy of it, and moving the note to Trash. A note in Trash offers only restore and permanent deletion.

Showing checkboxes turns each line of the body into a checklist item, and hiding them turns the items back into lines at the end of the body. A note holds up to 500 items of up to 2,000 characters on one line each. Unchecked items come first, then a collapsible section of checked ones. Unchecked items reorder by dragging or from the keyboard. Cards list the first eight unchecked items and count the checked ones. Search covers item text.

Titles are limited to 200 characters and bodies to 65,536 characters. Empty new drafts are discarded.

The note color is a theme-aware event-palette slot. Notes store the slot identity, so theme changes recolor them without rewriting content. Text chooses the stronger black or white contrast against the resolved color.

A note can also have a background design, chosen in the same picker as the color, which stays open so both can change. The designs are patterns (clouds, leaves) and scenes (night sky, mountains, beach, city, food, groceries, study, science, mind, art, music, celebration). A design is drawn in tones between the note color and one shade of it, deeper on most colors and lighter on very dark ones, so it follows the color and theme instead of bringing colors of its own. It sits at the bottom right corner, covers at most the lower half of the note unless the note is short, and leaves the place where text starts flat, and the shade is chosen so that text stays readable where the design is densest. Notes store the design name, and a name this version does not know shows no background.

Edits autosave after a short debounce, and pending writes flush at relevant lifecycle boundaries. Revision checks prevent another window or device from silently overwriting newer content. When the canonical note changed meanwhile, the editor merges its unsaved edits with it: fields only the editor changed keep the local value and fields only the other side changed take the canonical value. Only a field changed on both sides to different values stops autosave and offers to reload the canonical note or preserve local work as a separate copy. Checklist items are not part of that check: a save sends the items the editor last read along with the items it shows, and the native side merges that change item by item into the stored list, so checks, edits, additions, removals, and moves made elsewhere survive. Item saves leave the note's revision as it is. While the editor has nothing unsaved, it follows remote changes directly.

Revision-sensitive native writes return a stable `revision_conflict` code for stale revisions and `failed` for other failures. Recovery decisions use that code, never words in the diagnostic message.

## Images

A note holds up to 24 PNG, JPEG, WebP, or GIF images of at most 25 MiB each. Images are added with the editor's Add images button (the native file picker on desktop, the system picker on Android), by pasting copied images, or by dropping files on the editor (on desktop, anywhere on the window while the editor is open). A paste that carries copied text along with a picture of it, as office suites produce, inserts the text instead. Adding an image the note already has is skipped, and files that are too large, unsupported, or unreadable are reported without blocking the rest.

Images sit above the title, flush with the top of the card and editor, as justified rows that keep each image's shape: only extreme panoramas and tall strips are cropped. Rows have a bounded height, so a row of tall images that would be taller is shown narrower and centered, cropping at most a tenth of its height when that is enough to fill the width. Cards show up to six images and count the rest on the last tile. A note with only images shows just the mosaic.

Selecting an image in the editor opens a viewer over the dimmed app: the image grows out of its tile, starts fitted to the window with its zoom shown as 100%, and returns to its tile on close. The viewer has zoom (wheel, pinch, double tap, click, and keys), panning, previous and next navigation with wrapping, swipe to change image, and swipe down or Escape to close. The viewer can copy the image to the clipboard, save a copy (a save dialog on desktop, shared Downloads on Android), and remove it from the note. Removal offers Undo in the editor. Read-only notes in Trash can view, copy, and save images but not change them.

A drawing is a note image drawn in the editor (Drawing in the phone's add sheet, a footer button on desktop), so it counts toward the image limit and syncs, copies, and shows like any other image. The drawing screen fills the window with a white page of fixed width that grows downward, and has pen, marker, and highlighter brushes with sizes and colors, an eraser that removes whole strokes and can clear the page, a lasso that selects strokes to move or delete, and undo and redo. Two fingers scroll the page on touch screens. Going back saves the drawing as a PNG whose text chunk carries the strokes, so selecting it later reopens it for editing; an emptied or deleted drawing leaves the note. Images without readable strokes, and every image of a note in Trash, open in the viewer instead.

A note holds up to 10 voice recordings, each at most 30 minutes and 24 MiB. Recording starts when the recorder opens, with the microphone chosen last on this device or else the default one. Its title names that microphone, and choosing another from it starts the recording over with that microphone. The recorder shows a microphone circle that pulses with the voice, a warning when no sound has arrived for a few seconds, and the elapsed time; tapping the circle stops and keeps the recording, and Cancel or going back discards it. The recording is stored as a file in the vault when it stops and becomes part of the note when the note saves. The editor lists recordings below the body as rows with play and pause, a seek bar, the time, and delete with undo, and only one recording plays at a time. Cards show the first recording's length and how many more there are. Recordings sync, copy, and conflict like images. There is no transcription, since it would need a network service or a large local model. The microphone is used only while the recorder is open: Android asks for its permission at the first recording, Windows shows its own prompt, and Linux records natively through GStreamer as Ogg Opus, because WebKitGTK writes empty recordings with the GStreamer versions common distributions ship. Like the webview recorders, the Linux recorder cleans the voice before encoding: it removes rumble below 80 Hz and suppresses steady background noise such as fans and heaters.

Mosaics read scaled copies of large images and the viewer reads the original, both lazily and with bounded concurrency. Image files that no note, conflict version, or recovery entry references are deleted after a one-day grace period.

## Lifecycle

Active notes can be pinned, archived, or moved to Trash. Archive and Trash clear pin state. Trash remembers whether the note came from active or Archive so restore returns it appropriately.

Trashed notes are read-only and are permanently deleted after seven days. Expired notes are hidden at once and purged by a background job. Manual permanent deletion and Empty Trash require confirmation.

## Multiple devices

**Implemented in source; physical multi-device acceptance is pending.** Quick notes and their tags are editable on every device, online or offline. Changes reach other devices on the same LAN through the coordinator desktop and converge to identical state everywhere. Protocol, writers, and delivery are owned by [Sync](../data/sync.md); merge rules are in the [sync algorithm](../algorithms/sync/README.md).

- **Silent merges:** concurrent changes to color, background, tag, lifecycle, and order resolve deterministically without asking the user. Checklist items merge item by item: checking an item on one device and editing its text on another keeps both, concurrent edits of one item's text keep the latest, and items added on either device all stay. Two devices that create a tag with the same name end with one tag that keeps every assignment.
- **Conflicts:** concurrent edits of the same note's title, body, or image list to different values become a conflict. The card shows a conflict badge, and the editor shows a banner listing each version with its device and time: keep this keeps the displayed version, use this picks another version, and keep both keeps the displayed version and creates a new note from the other. Resolving on one device clears the conflict everywhere, and unsaved edits to other fields survive the resolution.
- **Recovery:** a note deleted on one device, including by the Trash purge, while another device edited it is not lost silently. The edit becomes a recovery entry in the Settings sync section, where Restore creates an active note from the retained values and Discard drops them. Checklist items are not recoverable: a restored note comes back without them, and edits to items alone create no recovery entry. Either choice applies on every device.
- **Images:** image files follow the notes that reference them through the coordinator. A note can appear on another device before its images do; its tiles show a placeholder and load once the file arrives. Images added on a device that is offline upload on its next exchange.

## Data ownership

Quick notes, tags, formatted text runs, checklist items, image references, lifecycle, order, color, background design, revision, and derived search text are SQLite-canonical. Image bytes are content-addressed files under the vault's `assets/quick-notes/images/`, verified against their names on every read. Reordering is transactional and does not pretend content changed.

Quick notes creates no Markdown files and does not participate in Notes search, history, backlinks, exports, or collaboration.

## Accessibility

The panel and editor manage focus, close with Escape or Android Back as appropriate, and restore prior focus. DOM order remains canonical even when masonry changes visual placement. Reorder, tags, lifecycle, formatting, color, and close actions are keyboard reachable and have touch equivalents.

Reduced motion disables displacement animation. At recovery-size windows, close, save state, restore, and delete actions remain reachable.
