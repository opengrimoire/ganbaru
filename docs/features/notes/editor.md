# Notes editor

Status: implemented. Highlight painting and vertical caret movement depend on the platform webview and still need desktop and Android acceptance (see [Notes editor testing](../../testing/notes-editor.md)).

The editor shows one continuous document over the canonical page block tree. It saves through one ordered queue, and resolves edits from other panes and devices on the page.

## Editing model

Blocks carry content and structure but do not impose text selection boundaries. Lightweight outlines and bounded rendering windows load the document incrementally, and the rendered window is never treated as the complete document. Operations that need hidden content (move, duplicate, Trash, copy, indentation) read it canonically, so it cannot be lost.

App-wide shortcuts stay available while editing, and the shell handles them before the editor. These include tab navigation, settings, music, theme, zoom, diagnostics, and shortcut help. Plain Tab, Shift+Tab, text formatting, undo, and IME composition belong to the editor.

## Rich text and context menu

Text-capable blocks store structured rich text with plain-text caches for search and summaries. Formatting includes emphasis, underline, strike, code, colors, links, mentions, equations, and comments, where the block type permits them.

The editor has no add or drag handles on blocks. Right-clicking text opens a menu with formatting, block type, insert, link, comment, suggestion, and clipboard actions. Block surfaces have their own block action menu. Pasting a single URL over selected prose links the existing words (see [Inline links](links-and-collaboration.md#inline-links)).

## Block creation

- **Headings:** six levels, matching Markdown structure. Create them from slash commands, the context menu, or one to six `#` characters followed by Space. Heading sizes derive from the body font-scale setting, and the page title stays larger than heading 1.
- **Slash commands:** typing `/` in an empty text block opens a searchable, grouped command menu. It filters by localized names and English aliases. Dismissing the menu keeps the literal slash text, and code blocks keep `/` literal. Filtering waits for IME composition to commit. Opening the menu in the middle of existing prose is not part of the current contract. The command set comes from the local catalog, and Notion's [slash-command guide](https://www.notion.com/en-gb/help/guides/using-slash-commands) is the interaction reference.
- **Note rows:** `/Note` reserves the row as a child note at once, and opens it in a preview when its page exists. Creation joins the same ordered write queue as typing, so late editor events cannot turn the reserved row back into a paragraph. An unselected note row is one atomic document item: arrows move past it, Enter and Shift+Enter insert a paragraph below or above, and Space or click opens it. The user edits its title in the child page.

## Keyboard structure

Structural keys change only the current row, keep other rows where they are, and never create artificial empty parent blocks.

- **Enter** splits the block at the selection. Paragraphs, list items, and to-dos continue their type. Headings and quotes continue as a paragraph. On an empty list item, to-do, or quote, Enter converts it to a paragraph. An empty indented row first reduces its indentation. In a toggle or callout label, Enter moves into the body. At the start of a nonempty label, Enter inserts a sibling before it. Shift+Enter inserts a soft line break. Code blocks keep Enter as a newline.
- **Backspace** at the start of a list item, to-do, toggle, quote, callout, or heading first converts it to a paragraph, and keeps text and children, as one undo step. At the start of indented text it removes one indentation level first. Otherwise it merges into the previous compatible block or removes an empty block. At least one editable block always remains.
- **Tab and Shift+Tab** change the current row's indentation by one level, and do not move its neighbours or children. For example, indenting ABC in `ABC: 0, DEF: 1, GHI: 0` gives `ABC: 1, DEF: 1, GHI: 0`. The block payload stores indentation as a relative `ganbaru_indent` level, so it needs no previous sibling or parent block. A multi-row selection indents each explicitly selected row once, as one undo step. Nesting into a collapsed toggle opens it, so the edited block stays visible. Page roots, databases, table internals, columns, and tab labels are structural boundaries. Code blocks use Tab to edit whitespace.

Numbered list ordinals derive from the complete ordered outline, including unloaded rows. Each parent has its own sequence, and a different sibling type ends it.

## Document selection

Ctrl/Cmd+A in the page body selects the whole body, including offscreen blocks. Shift+Arrow, Shift-click, Ctrl/Cmd+Shift+Home/End, and pointer dragging extend text ranges across blocks.

- A range stores only its anchor, focus, direction, and UTF-16 offsets.
- Selecting does not load the unmounted span. Editing and clipboard operations load what they need in bounded reads.
- Partial text selections are never rounded to whole blocks.
- The end of a range is exclusive. A range that ends at the start of a row includes the line break, but none of that row's text or formatting.

Cross-block ranges support copy, cut, deletion, replacement typing, paste, and basic formatting. Replacement keeps the unselected prefix and suffix. Unselected descendants survive removal of a selected parent. Each operation is one undo step. Note rows are selected as whole items. Deleting one removes its paired page through the note lifecycle, and undo restores the original page identity.

Selection shows no action bar or counter, and right-click opens selection actions. A click on row padding, indentation, or a list marker places the caret and does not select the block. Non-text block surfaces offer whole-block selection, with duplicate, move, clipboard, and delete actions in its menu and as keyboard shortcuts. Embedded database fields, table cells, and form controls keep their own editing domains.

## Clipboard

Copy and cut write readable Markdown in `text/plain` and semantic HTML in `text/html`. Both come from the canonical model, not from editor CSS. Paste accepts sanitized HTML and Markdown within the supported block catalog. It never inserts executable markup or unsafe URL schemes. Paste as plain text and paste inside code stay literal. Copying a fully selected collapsed toggle includes its hidden descendants.

Within the same vault, rich paste of a note row duplicates the note graph with new identities. Rich paste of an embedded database creates an independent copy and offers Paste and sync. [Databases](databases.md#copy-paste-and-removal) owns the details. In plain text, notes and databases appear as local `#notes?page=UUID` references. These identify objects in the current vault and are not public or operating-system links.

The [Notes clipboard interoperability contract](../../interop/notes-clipboard.md) owns the supported semantics, approximations, and size limits.

## Undo and redo

Undo and redo record page-local snapshots before and after each change, at the same semantic boundaries as normal commands.

- Text bursts and consecutive Enter presses can group. Formatting, links, paste, template use, and structural edits stay discrete.
- Snapshots restore focus and the complete selection, including document ranges.
- The stack is bounded by count and size. It is derived state, not a second content source.
- Saved stacks survive a restart with no age limit. Past a vault-wide byte budget far above normal use, the least recently edited pages lose their stacks first.

Undo replays only changed payloads and placements. For content the editor did not load, it uses canonical evidence from native receipts. These cases reject an undo instead of overwriting:

- A later external change to an affected row.
- An undo or redo of text from before a merge.

An undo failure never prevents the page from loading. Converting a block into a child page starts a new undo boundary. Replaying the old paragraph over the new page identity would break the paired page and block lifecycle.

## Persistence

Edits update local content immediately. Typing saves, structural edits, and undo and redo share one ordered persistence queue. An acknowledgement replaces local state only when no newer local revision exists. A failed write pauses dependent writes, keeps the local draft, and shows a save error with Retry. Unsaved drafts stay in memory only, so the window must stay open until saving succeeds.

The same page can be open in several panes or windows:

- Each typing save carries the content revision it is based on. Rust refuses it when another pane or window has since replaced or trashed that block. Moves and edits to other blocks never refuse it.
- A refused typing save is replayed on the saved content, as for sync below.
- Structural edits check the full rows they are based on. A refused structural edit is dropped, the page reloads from the database, and a notice says the note changed elsewhere. If that reload fails, the notice offers Retry, which reloads the page.
- After every committed write, other panes and windows that show the page reload it when typing pauses. They keep any block with unsaved local typing.

Compound actions commit as one Rust-owned SQLite transaction. They are split, merge, range replacement and formatting, mixed paste, conversions, table and layout edits, selection indentation and deletion, template and button insertion, and undo and redo. Each request carries a stable operation identity and canonical block preconditions. A stale precondition rejects the whole action, and a retry returns the committed receipt without applying it twice. Selection, composition, clipboard parsing, and rendering stay in the frontend. [Notes persistence](../../data/schema/notes-and-projects.md#compound-editor-edits) owns the details.

### Edits from other devices

Every device writes Notes. A page open in the editor reloads after each sync apply and keeps the caret, selection, and unsaved typing. Nothing captured before a merge is written over the merged text: not a queued save, a structural edit, or an undo snapshot.

A held edit to a block that another device changed since the edit began is rebased, and each side keeps what it changed. When both sides changed the block text, edits to separate words merge and save as an ordinary edit. The block instead shows both texts and asks for a choice when any of these is true:

- Both sides touch the same or adjoining words.
- The texts cannot merge safely.
- The saved content keeps changing during the replay.
- A queued structural edit or an open input composition still carries the text from before the merge.

The choices are:

- **Use your text** or **Use saved text**.
- **Keep both:** the saved text stays in the block, and the held text becomes a new block after it.
- **Restore with my text** or **Discard my text**, when the block was deleted.

Page history first records the text that a choice replaces or discards. While an edit is held:

- Leaving the page, trashing it, moving its tab to another window, and closing the window are refused, and the choice is called for.
- When Notes is not on screen, a notice opens the waiting page.
- Typing in the held block becomes its held text and is not saved until the choice.
- A failed choice keeps the edit held and does not pause other writes.

When another pane or device removes the page, its held text stays in a notice, where the user can copy it until dismissed. Restore with my text fails when the block was purged. The held text then stays shown until discarded. When history is enabled, page history keeps the block as last saved, because each local save and each sync apply records a page snapshot.

Held edits live in memory only, so Android loses them when it reclaims a hidden app. This is a known gap. Persisting them on the device is a follow-up for the Android shell.

### Conflict cards

Concurrent edits to titles, block text, property values, discussion status, and comment bodies are listed above the page. Each version shows its author, device, and time. Choosing a version writes it everywhere. Template and property configuration conflicts keep the version shown now.

A block text card shows each version with its formatting. It also offers keeping every version: the version shown now stays in the block, and the others become blocks of the same kind after it.

- The user can undo a block text choice from its card until the card is hidden or the window closes.
- An undo is refused when the block, or a block the choice added, changed since.
- Page history keeps every version that a choice sets aside as a snapshot attributed to its author.
- After a keep, the card shows the kept version's author, a one-line preview, and the number of added blocks, and opens the block when selected.
- A card that cannot keep every version offers to copy each version instead.

Each block's text replicates as one value, separate from its kind and placement. So edits to different blocks, or to a block's kind and its words, merge. Two devices that save different text in the same block surface a conflict. **Deferred:** character-level merging of concurrent typing in one block, between devices and between people alike. See [Sync](../../data/sync.md).

## Comments and suggestions

Page discussions, block comments, inline anchored comments, and text suggestions are collaboration metadata, not block content. They are written in the same transaction as the related canonical change. The page title area offers Add icon, Add cover, and Add comment. They appear on hover or focus on desktop and stay visible on touch. Mobile also offers them in Note actions. Add comment opens a composer below the title and any row page properties, in full pages and previews alike. Accepting or rejecting a suggestion validates its stored base context, so a stale anchor produces a conflict and does not edit the wrong text. See [Links and collaboration](links-and-collaboration.md).

## Media and assets

Local media and files become managed Notes assets after path, size, type, and digest validation. Blocks store managed identities, never raw absolute paths. External media is an explicit HTTPS reference, and the app does not fetch it automatically. A missing managed file shows a recoverable unavailable state. Replacing a reference never bypasses deduplication, history pins, or ownership cleanup.

## Focus, scrolling, and empty pages

One page viewport owns scrolling. Clicking or moving the caret never recenters the page, and programmatic focus scrolls only as far as needed. Loading placeholders keep the approximate document position and are not editable rows.

A page always has a writable body:

- Opening an empty page creates one paragraph and does not take focus from the title.
- Deleting every block leaves one focused empty paragraph in the same undo step.
- When the deleted block is structural, such as a database, it goes to Trash and a separate paragraph is inserted, so undo restores the original identity.
- Enter in the title moves to the start of the body.

## Accessibility

Insert and conversion menus, formatting, comments, movement, media controls, database actions, and page navigation are reachable by keyboard. Selection and drag actions have non-pointer equivalents. Focus stays visible and returns to a stable nearby target after deletion, movement, dialogs, or layout changes.
