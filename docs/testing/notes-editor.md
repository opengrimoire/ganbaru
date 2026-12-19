# Notes editor testing

**Status: Reference.** Manual acceptance for Notes in the real desktop and Android app. Behavior contracts live in [Notes](../features/notes/README.md) and the [editor specification](../features/notes/editor.md).

## Automated coverage

Rust tests cover SQLite atomicity: rollback of failed compound edits, stale precondition refusal, retry receipts, and reopen. Frontend tests cover typing during pending saves, undo and redo queues, selections across unloaded content, clipboard parsing, and the slash menu, with delayed storage.

These tests do not measure real WebView input, clipboard output, layout, or software keyboards. The cases below cover that gap.

## How to run

Run each group on desktop (Linux and Windows) and Android, in light and dark themes. Use at least one long note that is partly unloaded. When a case mentions delay or failure, repeat it with slow storage and after an injected save failure. Every edit must meet these rules:

- Text, caret, and selection stay in place while saves are pending.
- Reopening the note shows exactly the completed operation, with no duplicates or lost blocks.
- A failed save is visible, the draft stays editable, and Retry saves it without overwriting newer edits.
- Late responses from an earlier note, view, or vault never replace current state.
- Undo and redo restore text, structure, and selection in one step per user action.

## Loading and navigation

- Slow page, cover, and database reads show an aligned skeleton after the reveal delay; fast reads show content at once. Skeletons never shift layout or block input, and respect reduced motion.
- A database placeholder covers the whole load without an early title or tabs. A cached database shows rows at once.
- A failed page read offers Retry, and the sidebar stays usable. Switching notes saves pending edits first.
- Side and center child previews keep the correct breadcrumb, undo target, and parent. Closing a preview restores the main editor and scroll without reloading.
- The group, project, and note selector moves header, sidebar, creation location, and settings to the destination, also from side previews. Hierarchy hover panels list child databases and saved views.
- Rename and move pages from the editor and the sidebar. Both update without switching pages. Self, descendant, cross-project, and inactive destinations are refused.
- Favorite, archive, Trash, restore, and permanently delete pages and subtrees. A restore with an invalid parent lands at the root with an explanation.

## Rich text and blocks

- Typing, inline formatting, colors, links, mentions, and equations persist after reload.
- Enter, Shift+Enter, and Backspace behave per block type:
  - A split keeps annotations.
  - Soft breaks stay soft.
  - Empty list and quote items return to paragraphs.
  - Backspace at offset zero turns a styled block into a paragraph before it merges.
  - The final block is protected.
- Toggles and callouts:
  - Enter at the start of a label inserts a block before it. Enter elsewhere creates a child.
  - Enter on an empty child leaves the container.
  - Collapsed toggles hide children completely and reopen intact.
- Tab and Shift+Tab indent and outdent once per selected row, keep relative depths, and open collapsed parents. Check on Linux WebKitGTK. Code blocks receive whitespace instead.
- Numbered lists count correctly past 9 and 99, across unmounted regions, and restart after nesting or a paragraph.
- Create H1 to H6 by slash, conversion, and Markdown shortcut. They appear in the table of contents and round-trip through Markdown and HTML.
- Insert, convert, duplicate, move, nest, Trash, restore, and delete each block family. Table rows, columns, and tab labels never appear as document rows. Removing a column or tab moves its content.
- Template and button blocks insert ordinary children, explain disabled child-page cases, and keep identities on retry.
- Unsupported imported blocks stay visible, searchable, and convertible.
- `/Note` creates exactly one child page, even when repeated during a delayed save. Undo does not replay the old paragraph over it.
- Deleting every block leaves one focused paragraph that undo covers. Unloaded content is never treated as an empty page.

## Selection

- Ctrl/Cmd+A in the body selects the whole document on the first press, including unloaded blocks, without rendering it all. In the title, fields, cells, and dialogs it stays in that control.
- Shift+Arrow, Shift+Home/End, Shift-click, and dragging extend precisely across wrapped lines and block edges. They keep the anchor when reversing and stay responsive over long spans.
- A click on row padding, markers, or blank space after text places a caret on that line without scrolling.
- Typing, Enter, and plain or rich paste over a cross-block selection keep prefix and suffix text and unselected descendants, and undo as one step.
- Undoing a range replacement reselects the original range with its direction.
- IME composition, emoji, and soft breaks work at selection boundaries on each supported WebView.

## Links, menus, and slash commands

- Pasting a URL over selected text links the words without changing them. Code and plain-text paste stay literal.
- Link hover actions open without moving the caret, stay in the viewport, and do not open on touch or text drag. Click opens the destination.
- Right-click on text opens the text menu with the range still visible. Right-click on a non-text block opens block actions.
- `/` opens the slash menu at once on shifted and unshifted layouts, software keyboards, and after IME commit. Filtering accepts localized labels, and the active item stays in view. Escape or an outside click keeps the literal text. Code blocks keep `/` literal.
- Floating panels and menus near edges, in narrow previews, and with the software keyboard stay fully visible and return focus on Escape.
- App shortcuts (Alt+number, Ctrl+Tab, settings, theme, zoom) never type, indent, or format text.

## Page chrome, covers, and comments

- Add icon, Add cover, and Add comment open aligned panels that stay visible on scroll and resize, toggle on a second click, and return focus on Escape.
- Every cover design renders in light, dark, and custom themes, on wide banners and narrow phones, with a recognizable subject.
- Cover selections apply at once. Repositioning persists only after Save position; Cancel, Escape, or navigation discards it.
- Closing the picker or switching pages during a selection never updates another page.
- Show resolved toggles comment threads once per click. Switching pages never reuses another page's threads.

## Media and assets

- Attach supported images, video, audio, PDF, and generic files. Oversized, mismatched, unsafe, missing, and unmanaged paths are refused.
- Removing or replacing a reference never deletes an asset still used elsewhere. A missing managed file shows a recoverable unavailable state.
- External references never auto-fetch where content policy forbids it.

## Databases

Run for table, board, gallery, list, calendar, and timeline layouts.

- `/database` shows an empty-titled table at once, before creation completes. A click inside the table never selects the whole block.
- Add, switch, rename, duplicate, and delete views. Duplicates have their own settings over shared rows. The last view and last table view are protected.
- View settings, filters (up to ten), sorts (up to five), grouping, collapse, and calculations persist and match the full filtered source. After schema changes, they keep every setting that still applies.
- New page shows an editable row at once, keeps typed titles through delayed creation, and reuses the same page ID on retry.
- Resize, reorder, hide, wrap, and freeze columns. Widths stay during delayed saves and revert on cancel. Board cards move by drag and menu.
- Linked views share rows and schema but keep their own view settings and title.
- Copying a database creates an independent copy. Paste and sync makes a linked view instead. Pasting a database URL offers mention, linked view, or URL.
- Deleting an owned database, a linked view, or a mixed selection asks with owned-source counts. Undo or Trash restore recovers the owned graph.
- Relations validate targets and keep inverse links. Rollups and formulas recompute after source, schema, Trash, and restore changes.
- Templates, typed buttons, multiple sources, locked shells, and nested sub-items work after reopening. A typed button refuses a stale schema.
- Edits from previews, another window, imports, or history restore refresh affected databases without blanking rows. Switching vaults during a read restores nothing from the old vault.
- A write slower than the threshold shows one indicator beside that database's title.

## Working-folder Markdown

- Open, edit, save atomically, refresh, and open externally an authorized Markdown file.
- An external change during a dirty edit makes Save refuse the stale revision.
- Unsafe paths, symbolic links, oversized files, generated directories, and unsupported encodings are excluded or diagnosed.

## History and transfer

- Page history restores text-only versions and refuses snapshots with local database graphs.
- Project history restores the whole graph, including pages since moved to another project.
- A safety version exists before every destructive restore or import.
- Markdown, HTML, Notion, export-folder, CSV, graph, and agent-bridge transfers handle supported and unsupported data. Diagnostics name approximations and never expose tokens or inaccessible content.

## Clipboard export interoperability

[Notes clipboard interoperability](../interop/notes-clipboard.md) owns the portable contract. Record the application and OS versions, the WebView, and both clipboard representations. Synthetic fixtures do not count as external-app acceptance.

- Copy and cut single ranges, partial cross-block ranges, whole blocks, and a whole long page. Paste into Notion, Obsidian, and a plain-text editor. Headings, inline marks, links, nested mixed lists, quotes, tasks, tables, and code whitespace survive where the receiver supports them. No editor chrome or unselected text appears.
- Plain text uses Markdown heading markers and list indentation. Toggles become nested bullets, and callouts use an `<aside>` wrapper.
- Paste from Obsidian, Notion, and plain Markdown into Notes. List hierarchy, heading levels, tables, toggles, and callouts return. Paste into a table cell stays in that cell.
- Page and database mentions keep local identities through in-app paste. Databases copy through the source-copy flow, not plain text.
- Stale internal clipboard content never pastes after a copy in another app. A denied clipboard write keeps cut text in place.

## Accessibility and responsive behavior

- Editing, navigation, comments, movement, block insertion, databases, history, and recovery work with the keyboard only.
- Focus returns predictably after menus, dialogs, deletion, movement, and layout changes.
- Narrow layouts keep Archive, Trash, restore, and permanent-delete reachable, and scaled text does not clip controls.
