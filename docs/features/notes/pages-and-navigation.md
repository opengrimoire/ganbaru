# Notes pages and navigation

This document covers the page model, folders, child pages, navigation surfaces, and working-folder Markdown. Pages are canonical SQLite rows; folders and sidebars only organize them.

## Page model

A page has a stable identity, title, parent, optional project, icon, cover, properties, archive state, Trash state, and timestamps. A parent can be the workspace, a page, or a data source. Database row pages are ordinary pages whose parent is a data source.

An empty title is valid and shows a localized fallback in navigation. Renaming a page never changes its link identity. Title drafts, renames, and moves update the header and sidebar at once.

Opening a page shows its first blocks quickly, and optional panels do not delay editing. Pending edits save before Notes leaves a page. A failed read shows its error with Retry, and navigation stays available.

A new page appears in navigation and the editor at once. If saving it fails, Retry sends it again. Notes never discards it as an unsaved draft.

## Folders

Folders organize workspace-parented pages inside a project. They are navigation containers, not page blocks or Markdown directories. Moving a page into a folder changes only its placement.

A move is rejected when it would create a cycle, or when the destination is inactive or outside the project. Users move rows by dragging them in the sidebar. A drop on the middle of a folder row moves the row into the folder, and a drop on its edge places the row beside it.

## Child pages and previews

A child page has a normal page row and a paired `child_page` block in its parent document, with one shared identity. Creation, rename, move, Trash, restore, and permanent deletion keep the pair synchronized.

- Moving a page under another page creates the paired block at the destination.
- Moving it back to the workspace hides the old block, so no broken reference stays.
- If a restored page's parent is missing, archived, or trashed, the page moves to the project root, and the UI explains the placement.

Notes opened from inside a note, such as sub-notes and links, use the sub-note open mode from Settings or the project. When no note is open, navigation opens the note as a full page.

A preview has its own editor, drafts, save queue, and undo history. The main editor stays open behind it.

- In side view, both panes accept input. A center preview blocks the main pane.
- Closing a preview saves its edits and returns to the main editor at the same scroll position.
- A save failure keeps the preview open.
- Small viewports show the preview full size.

## Breadcrumbs and hierarchy

The workspace header always shows the active note's ancestry: group, project, folders, and the path to the note. Inside a project it also shows the open view after the project. In side view the path follows the focused pane. Opening a database extends the path through its containing note.

The group and project segments open the project navigator. It leads from a group to its projects, from a project to its views, and from a Notes view to its notes. Only the note segment has a search field. Selecting a project opens its first note on desktop, or its project home when it has no notes. On Android, the project switcher opens a [project sidebar](../../platforms/android/experience.md) instead, and selecting a project opens its project home.

Other breadcrumb segments open hierarchy pickers. They list child notes and databases, including databases inside nested blocks.

- Database rows in the pickers show saved views. Selecting one opens the database with that view.
- A toggle can list archived notes after the active ones. Selecting an archived note restores it and opens it.

## Project scope

Pages created from a project home, picker, folder, or top-bar action belong to the selected project. Navigation, search, destination pickers, and flyouts show only content that the current project and access policy permit. Opening a note of another project switches the active project and group to match. On desktop, a project without notes shows an empty state that creates its first note.

The sidebar shows folders and workspace-parented notes. Child notes never become nested sidebar rows, and the containing root note stays highlighted when a child is selected. Database row pages stay out of the sidebar, but they still take part in search, links, history, and direct opens.

## Favorites and recents

Favorites and recents are navigation metadata in the vault config, outside the canonical page graph. Pages and folders can be starred. Starred items list first among their siblings, in the sidebar and in the breadcrumb pickers. Opening or creating a page updates recents. Neither changes parent, project, order, content, or history.

After favorites, the sidebar orders folders and notes by one of these:

- Custom order.
- Name, A to Z or Z to A.
- Last modified.
- Creation date, newest or oldest first.

Notes settings choose the global order. Each project can follow it or override it.

In the custom order, users drag folders and notes among their siblings, and row menus move an item up or down for keyboard users. Folders stay ahead of notes, and favorites ahead of the rest. Each project keeps its custom order in the vault config. Items without a saved place follow by name.

When a page is open, the workspace header holds its last-edited detail with an activity panel, the favorite control, and page actions.

## Archive and Trash

Archive hides a page from active navigation, favorites, recents, search, and parent selection without deleting anything. The Archive view supports search and restore, and restore validates the stored parent.

Trash applies to the page and its subtree, so active children never stay under an inactive parent. [History and recovery](history-and-recovery.md#trash-and-permanent-deletion) owns restore and permanent deletion. Navigation adds these rules:

- Trashed pages leave navigation and Archive at once and stay in Trash for the configured recovery period.
- If the move fails, the page returns with an error and keeps pending edits.
- Archived descendants trashed with a page return to Archive on restore.

## Search and destination reads

Navigation, Archive, Trash, destination, and search lists load page summaries in pages, never full page content. Search can match titles, aliases, blocks, database properties, comments, links, and managed file metadata, by access.

Opening a block or comment result focuses the target when it still exists. A stale or inaccessible target fails safely; Notes never opens a page with a similar title instead.

## Working-folder Markdown

Authorized project working folders that contain Markdown files appear as source-aware roots. The scan is bounded, rejects symbolic links and unsafe paths, skips common generated and dependency folders, and reports truncated results. Unavailable folders and scan errors stay visible.

Opening a file offers raw editing, sanitized preview, explicit Save, Refresh, Open externally, and Copy relative path. Files up to 4 MiB are editable.

File safety rules:

- Save requires the file to be unchanged since it was read, and replaces it atomically. Saves from Notes and Chat run one after the other.
- Reads and saves use the working-folder file rules of Chat and never follow symbolic links, so a swapped folder cannot redirect them outside the working folder.
- Protected repository and credential paths are refused.
- If another tool changed the file while local edits are unsaved, Notes refuses to overwrite it. It offers Reload, Copy local text, or Open externally.
- Notes never creates, renames, moves, or deletes working-folder files.

Android omits working-folder Markdown, because local project folders and desktop path authority are not available there.

## Shared Notes and Chat sidebar design

Notes and Chat sidebars share one visual system: tint, width, row and toolbar sizes, typography, icons, selection treatment, row actions, menus, and the search component. One shared style owner holds the sidebar metrics, so the two features cannot drift. Each feature keeps its own actions, such as Notes sorting and Chat channel sections.

- On desktop, the workspace header shows the selected note or channel only while its sidebar is collapsed. Mobile headers always show it.
- Row actions appear on hover or keyboard focus, and are always visible on touch layouts.
- The expanded or collapsed state survives switching tabs and views.
