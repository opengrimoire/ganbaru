# Notes pages and navigation

This document covers the page model, folders, child pages, navigation surfaces, and working-folder Markdown. Pages are canonical SQLite rows; folders and sidebars only organize them.

## Page model

A page has a stable identity, title, parent, optional project, icon, cover, properties, archive state, Trash state, timestamps, and optional import provenance. Its ordered block tree is stored separately and loads in bounded ranges. A parent can be the workspace, a page, a data source, or another supported local context. Database row pages are ordinary pages whose parent is a data source.

An empty title is valid and shows a localized fallback in navigation. Renaming a page updates navigation and link presentation without changing its stable link identity. Title drafts, renames, and moves update the header and sidebar at once.

One native read opens a page with its breadcrumbs, initial block range, and outline. Optional panels and descendant loading do not delay editing. Each descendant read takes at most 2,000 parent blocks, so larger levels take several reads. Pending edits flush before Notes leaves a page, and Notes releases previous documents instead of caching them. A failed read shows its error with Retry, and navigation stays available.

A new page appears in navigation and the editor while its creation is still committing. If saving it fails, Retry sends it again. If it was saved but could not be shown, Retry only shows it again. Notes never discards it as an unsaved draft.

## Folders

Folders organize workspace-parented pages inside a project. They are navigation containers, not page blocks or Markdown directories. Moving a page into a folder changes only its placement.

A move of a folder or page is rejected when it would cause self-parenting or a descendant cycle, or when the destination is inactive or outside the effective project scope. Users move rows by dragging them in the sidebar. A drop on the middle of a folder row moves the row into the folder, and a drop on its edge places the row beside it. A drop on the current location changes nothing.

## Child pages and previews

A child page has a normal page row and a paired `child_page` block in its parent document, with one shared stable identity. Creation, rename, move, Trash, restore, and permanent deletion keep the pair synchronized.

- Moving a page under another page creates or restores the paired block at the destination.
- Moving it back to the workspace hides the old block, so no broken reference stays.
- If a restored page's parent is missing, archived, or trashed, the page moves to a safe project root, and the UI explains the placement.

Notes opened from inside a note, such as sub-notes and links, use the sub-note open mode from Settings or the project. When no note is open, navigation opens the note as a full page.

A preview has its own editor session: document, loading, drafts, save queue, and undo history. The main editor stays mounted.

- In side view, both panes accept input. A center preview blocks the main pane.
- Closing a preview saves its edits and returns to the main editor without reloading it or resetting its scroll position.
- A save failure keeps the preview open.
- Promoting a preview to a full page keeps its editor.
- Small viewports show the preview full size.

## Breadcrumbs and hierarchy

The workspace header always shows the active note's ancestry: group, project, folders, and the path to the note. Sibling notes never appear as path segments. In side view the path follows the focused pane. Opening a database extends the path through its containing note, and that segment returns to the kept editor and scroll position.

The group and project segments open the project navigator. Its search finds notes by title across the listed projects, grouped by project, with notes outside any project last. Matches inside note content belong to Notes search. Selecting a project opens its first note in sidebar order on desktop, or its project home when it has no notes. Touch layouts open the project's note list.

Other breadcrumb segments open hierarchy pickers. They list child notes and databases, including databases inside nested blocks.

- Database rows in the pickers show saved views. A view is a presentation choice, not a navigation level. Selecting one opens the database with that view.
- Only the panel opened directly from a segment has a search field.
- A toggle beside its sort button lists archived notes after the active ones at each level, with an archive icon. Subpanels follow the same choice.
- Selecting an archived note restores it and opens it.

Touch navigation uses equivalent drilldown controls.

## Project scope

Pages created from a project home, project-scoped picker, folder, or top-bar action belong to the selected project. Navigation, search, destination pickers, and flyouts show only content that the current project and access policy permit. Opening a note of another project switches the active project and group to match, without reopening the note. On desktop, a project without notes shows an empty state that creates its first note.

The sidebar shows folders and workspace-parented notes. Child notes never become nested sidebar rows, and the containing root note stays highlighted when a child is selected. Database row pages stay out of project roots, because their database view owns their navigation. They still take part in search, links, history, and direct opens.

## Favorites and recents

Favorites and recents are navigation metadata in the vault config, outside the canonical page graph. Pages and folders can be starred. Starred items list first among their siblings, in the sidebar and in the breadcrumb pickers. The pickers follow the sidebar order and mark favorites with a star. Opening or creating a page updates recents. Neither changes parent, project, order, content, or history.

After favorites, the sidebar orders folders and notes by one of these:

- Custom order.
- Name, A to Z or Z to A.
- Last modified.
- Creation date, newest or oldest first.

Notes settings choose the global order. Each project can follow it or override it from its Notes settings or the sidebar sort menu.

In the custom order, users drag folders and notes among their siblings in the sidebar and the breadcrumb pickers. Folders stay ahead of notes, and favorites ahead of the rest. Row menus move an item up or down for keyboard users. Reordering is off while searching. Each project keeps its custom order in the vault config. Items without a saved place follow by name.

When a page is open, the workspace header holds its last-edited detail with an activity panel, the favorite control, and page actions. The editor has no separate page header. Previews keep their close and view-mode controls as compact overlays.

## Archive and Trash

Archive hides a page from active navigation, favorites, recents, search, and parent selection without deleting anything. The Archive view supports search and restore, and restore validates the stored parent.

Trash applies to the reachable page subtree, so active children never stay under an inactive parent. [History and recovery](history-and-recovery.md#trash-and-permanent-deletion) owns restore and permanent deletion. Navigation adds these rules:

- Trashed pages leave navigation and Archive at once and stay in Trash for the configured recovery period.
- If the move fails while the page is still active, the page returns with an error and keeps pending edits.
- Archived descendants trashed with a page return to Archive on restore.

## Search and destination reads

Navigation, Archive, Trash, destination, and search surfaces use page summaries and bounded pagination, never full page content. Search can match titles, aliases, blocks, database properties, comments, links, and managed file metadata, by access.

Opening a block or comment result focuses the target when it still exists. On a phone it scrolls to the target without opening the keyboard. A stale or inaccessible target fails safely; Notes never opens a page with a similar title instead.

## Working-folder Markdown

Authorized project working folders that contain Markdown files appear as source-aware roots. The scan is recursive and bounded. It rejects symbolic links and unsafe paths, skips common generated and dependency folders, and reports truncated results. Unavailable folders and scan errors stay visible.

Opening a file offers raw editing, sanitized preview, dirty state, explicit Save, Refresh, Open externally, and Copy relative path. Files up to 4 MiB are editable.

File safety rules:

- Each read includes a revision digest. Save requires the expected digest and replaces the file atomically.
- Reads and saves use the working-folder file rules of Chat. Each path component opens relative to its parent folder handle without following symbolic links, so a folder swapped during the operation cannot redirect it outside the working folder.
- Protected repository and credential paths are refused.
- Save writes an exclusively created temporary file from the same folder handle and exchanges it into place.
- Concurrent saves from Notes and Chat run one after the other.
- If another tool changed the file while local edits are dirty, Notes refuses to overwrite it. It offers Reload, Copy local text, or Open externally.
- Notes never creates, renames, moves, or deletes working-folder files.

Android omits working-folder Markdown, because local project folders and desktop path authority are not available there.

## Shared Notes and Chat sidebar design

Notes and Chat sidebars share one visual system: tint, width, row and toolbar sizes, typography, icons, hover and selection treatment, row actions, action menus, and the search component. One shared CSS owner holds the sidebar metrics, so the two features cannot drift. Each feature keeps its own actions, such as Notes sorting and hierarchy controls, and Chat channel sections and archive.

- On desktop, the workspace header shows the selected note or channel only while its sidebar is collapsed. Mobile headers always show it, because navigation is a separate surface.
- Row actions appear on hover or keyboard focus, and are always visible on touch layouts. Truncated names show the full name in a tooltip.
- List content width stays stable as the list grows. The expanded or collapsed state survives switching tabs and views.
- Notes search opens below the toolbar and takes focus. Chat search stays in the toolbar without taking focus.
