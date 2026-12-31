# Notes editor

Status: implemented. Highlight painting and vertical caret movement depend on the platform webview and still need desktop and Android acceptance (see [Notes editor testing](../../testing/notes-editor.md)).

The editor shows one continuous document over the canonical page block tree. It saves through one ordered queue, and resolves edits from other panes and devices on the page.

## Editing model

Blocks carry content and structure but do not impose text selection boundaries. The editor loads the document incrementally, and the rendered part is never treated as the complete document. Operations that need hidden content (move, duplicate, Trash, copy, indentation) read it from the database, so it cannot be lost.

App-wide shortcuts stay available while editing, such as tab navigation, settings, zoom, and shortcut help. Plain Tab, Shift+Tab, text formatting, undo, and IME composition belong to the editor.

The user can also speak into a page. See [Dictation](../dictation.md).

## Rich text and context menu

Text-capable blocks store structured rich text. Formatting includes emphasis, underline, strike, code, colors, links, mentions, equations, and comments, where the block type permits them.

The editor has no add or drag handles on blocks. Right-clicking text opens a menu with formatting, block type, insert, link, comment, suggestion, and clipboard actions. Block surfaces have their own block action menu. Pasting a single URL over selected prose links the existing words (see [Inline links](links-and-collaboration.md#inline-links)).

## Block creation

- **Headings:** six levels, matching Markdown structure. Create them from slash commands, the context menu, or one to six `#` characters followed by Space. The page title stays larger than heading 1.
- **Slash commands:** typing `/` in an empty text block opens a searchable, grouped command menu. It filters by localized names and English aliases. Dismissing the menu keeps the literal slash text, and code blocks keep `/` literal. Opening the menu in the middle of existing prose is not part of the current contract. Notion's [slash-command guide](https://www.notion.com/en-gb/help/guides/using-slash-commands) is the interaction reference.
- **Note rows:** `/Note` creates a child note at once and opens it in a preview. An unselected note row is one atomic document item: arrows move past it, and Space or click opens it. The user edits its title in the child page.

## Keyboard structure

Structural keys change only the current row, keep other rows where they are, and never create artificial empty parent blocks.

- **Enter** splits the block at the selection. Paragraphs, list items, and to-dos continue their type, and headings and quotes continue as a paragraph. On an empty list item, to-do, or quote, Enter converts it to a paragraph. An empty indented row first reduces its indentation. Shift+Enter inserts a soft line break, and code blocks keep Enter as a newline.
- **Backspace** at the start of a list item, to-do, toggle, quote, callout, or heading first converts it to a paragraph, and keeps text and children. At the start of indented text it removes one indentation level first. Otherwise it merges into the previous block or removes an empty block. At least one editable block always remains.
- **Tab and Shift+Tab** change the current row's indentation by one level, and do not move its neighbours or children. For example, indenting ABC in `ABC: 0, DEF: 1, GHI: 0` gives `ABC: 1, DEF: 1, GHI: 0`. Indentation is a relative level on the block, so it needs no parent block. A multi-row selection indents each selected row once, as one undo step. Page roots, databases, table internals, columns, and tab labels are structural boundaries. Code blocks use Tab to edit whitespace.

Numbered list ordinals come from the complete outline, including unloaded rows. Each parent has its own sequence, and a different sibling type ends it.

## Document selection

Ctrl/Cmd+A in the page body selects the whole body, including offscreen blocks. Shift+Arrow, Shift-click, and pointer dragging extend text ranges across blocks. Selecting does not load offscreen content, and partial text selections are never rounded to whole blocks.

Cross-block ranges support copy, cut, deletion, replacement typing, paste, and basic formatting. Replacement keeps the unselected prefix and suffix. Unselected descendants survive removal of a selected parent. Each operation is one undo step. Note rows are selected as whole items. Deleting one trashes its page, and undo restores the original page.

Selection shows no action bar, and right-click opens selection actions. Non-text blocks offer whole-block selection, with duplicate, move, clipboard, and delete actions in a menu and as keyboard shortcuts. Embedded database fields, table cells, and form controls keep their own editing.

## Clipboard

Copy and cut write readable Markdown as plain text and semantic HTML. Both come from the document model, not from editor CSS. Paste accepts sanitized HTML and Markdown within the supported block catalog. It never inserts executable markup or unsafe URL schemes. Paste as plain text and paste inside code stay literal.

Within the same vault, rich paste of a note row duplicates the note with new identities. Rich paste of an embedded database creates an independent copy and offers Paste and sync ([Databases](databases.md#copy-paste-and-removal)). In plain text, notes and databases appear as local `#notes?page=UUID` references. These identify objects in the current vault and are not public links.

The [Notes clipboard interoperability contract](../../interop/notes-clipboard.md) owns the supported semantics, approximations, and size limits.

## Undo and redo

Undo and redo work per page, at the same boundaries as normal commands.

- Text bursts can group. Formatting, links, paste, template use, and structural edits stay separate steps.
- Undo restores focus and the complete selection.
- The history is bounded and derived, not a second content source.
- Undo history survives a restart. Past a vault-wide size budget far above normal use, the least recently edited pages lose theirs first.

Undo changes only what the step changed, so later edits elsewhere survive. It is refused instead of overwriting when an affected row changed externally since, or when it would undo text from before a merge. An undo failure never prevents the page from loading. Converting a block into a child page starts a new undo boundary.

## Persistence

Edits update local content immediately. Typing, structural edits, and undo and redo share one ordered save queue. A failed write pauses dependent writes, keeps the local draft, and shows a save error with Retry. Unsaved drafts stay in memory only, so the window must stay open until saving succeeds.

The same page can be open in several panes or windows:

- A typing save is refused when another pane or window has since replaced or trashed that block. The editor then replays it on the saved content, as for sync below.
- A refused structural edit is dropped, and the page reloads with a notice that the note changed elsewhere.
- After every committed write, other panes and windows that show the page reload it when typing pauses. They keep any block with unsaved local typing.

Compound actions, such as split, merge, paste, conversions, and selection edits, commit as one transaction. A stale base rejects the whole action, and a retry never applies it twice. [Notes persistence](../../data/schema/notes-and-projects.md#compound-editor-edits) owns the details.

### Edits from other devices

Every device writes Notes. A page open in the editor reloads after each sync apply and keeps the caret, selection, and unsaved typing. Nothing captured before a merge is written over the merged text: not a queued save, a structural edit, or an undo step.

A held edit to a block that another device changed since the edit began is rebased, and each side keeps what it changed. When both sides changed the block text, edits to separate words merge and save as an ordinary edit. The block instead shows both texts and asks for a choice when both sides touch the same or adjoining words, or when the texts cannot merge safely.

The choices are:

- **Use your text** or **Use saved text**.
- **Keep both:** the saved text stays in the block, and the held text becomes a new block after it.
- **Restore with my text** or **Discard my text**, when the block was deleted.

Page history first records the text that a choice replaces or discards. While an edit is held:

- Leaving the page, trashing it, and closing the window are refused until the choice.
- When Notes is not on screen, a notice opens the waiting page.
- Typing in the held block is not saved until the choice.
- A failed choice keeps the edit held.

When another pane or device removes the page, its held text stays in a notice, where the user can copy it until dismissed. When history is enabled, page history keeps the block as last saved.

Held edits live in memory only, so Android loses them when it reclaims a hidden app. This is a known gap. Persisting them on the device is a follow-up for the Android shell.

### Conflict cards

Concurrent edits to titles, block text, property values, discussion status, and comment bodies are listed above the page. Each version shows its author, device, and time. Choosing a version writes it everywhere. Template and property configuration conflicts keep the version shown now.

A block text card shows each version with its formatting. It also offers keeping every version: the version shown now stays in the block, and the others become blocks of the same kind after it.

- The user can undo a block text choice from its card until the card is hidden or the window closes, unless the block changed since.
- Page history keeps every version that a choice sets aside, attributed to its author.
- A card that cannot keep every version offers to copy each version instead.

Each block's text replicates as one value, separate from its kind and placement. So edits to different blocks, or to a block's kind and its words, merge. Two devices that save different text in the same block surface a conflict. **Deferred:** character-level merging of concurrent typing in one block, between devices and between people alike. See [Sync](../../data/sync.md).

## Comments and suggestions

Page discussions, block comments, inline anchored comments, and text suggestions are collaboration metadata, not block content. They are written in the same transaction as the related change. The page title area offers Add icon, Add cover, and Add comment, and mobile also offers them in Note actions. Accepting or rejecting a suggestion checks its stored context, so a stale anchor produces a conflict and does not edit the wrong text. See [Links and collaboration](links-and-collaboration.md).

## Media and assets

Local media and files become managed Notes assets after path, size, type, and digest validation. Blocks never store raw absolute paths. External media is an explicit HTTPS reference, and the app does not fetch it automatically. A missing managed file shows a recoverable unavailable state.

## Focus, scrolling, and empty pages

One page viewport owns scrolling. Clicking or moving the caret never recenters the page. Loading placeholders keep the approximate document position and are not editable rows.

A page always has a writable body:

- Opening an empty page creates one paragraph and does not take focus from the title.
- Deleting every block leaves one empty paragraph in the same undo step.
- Enter in the title moves to the start of the body.

## Accessibility

Insert and conversion menus, formatting, comments, movement, media controls, database actions, and page navigation are reachable by keyboard. Selection and drag actions have non-pointer equivalents. Focus stays visible and returns to a stable nearby target after deletion, movement, dialogs, or layout changes.
