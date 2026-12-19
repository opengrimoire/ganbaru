# Notes history and recovery

Status: implemented.

Notes recovers canonical data through page history, project versions, page templates, Archive, Trash, and safety versions. A history snapshot never becomes a second live graph.

## Retention

- History retention is off or a supported day window. The default is 30 days.
- Projects can override the shared value.
- A long retention choice warns about local storage use.
- Shortening retention or turning it off first previews the number of versions and the reclaimable bytes, then asks for confirmation.
- Turning history off stops new page snapshots and project checkpoints for that scope, and prunes by the confirmed policy.

Page and project versions saved in another Notes storage format stay listed until retention removes them. They cannot be opened or restored.

## Page history

When history is on, a change to page details, placement, lifecycle, child links, or blocks records a deduplicated snapshot of the state before the change. Rapid editor writes coalesce into one editing checkpoint, not one version per debounced save.

Version history shows the selected snapshot read-only, with its localized time and author. Users can copy blocks from a version or restore it. Copy creates fresh block IDs, and valid paired child pages where needed.

Restore first saves the current page when history is on. Then one transaction rewrites page details and body:

- Blocks still on the page keep their identity and update in place.
- Blocks that the version lacks move to Trash.
- Only blocks that no longer exist return, with fresh IDs.

Restore never moves the page to an old parent, so it never changes current navigation or access. A child page link in the version brings back its page only when that page still belongs to the restored page, including from Trash. Otherwise the page stays where it is, and the link restores as a new child page with the recorded title.

A page snapshot holds no historical database sources or rows. Copying a database block from page history copies the database graph as it is now. Page-history restore refuses pages or snapshots with local database content and points to project versions. Block replacement thus never deletes canonical database data.

## Project versions

A project version captures the complete Notes closure of a project:

- Folders and placement.
- Active, archived, trashed, and nested pages, with their blocks.
- Databases, data sources, row properties, views, and database templates.
- Comments, suggestions, notifications, aliases, and managed asset references.

It excludes project identity, global preferences, undo stacks, page history, and rebuildable projections.

Versions are content-addressed immutable bundles, so unchanged data is shared between versions. Managed assets that retained versions reference stay pinned. Dirty scheduling survives restarts. Opening Notes alone never creates a version.

Continuous editing creates bounded periodic and idle checkpoints. Destructive changes and imports create a complete safety version, then checkpoint the resulting state. An unchanged manifest does not create a duplicate version.

## Project restore

Restore preview lists the pages that will move to Trash, be recreated, change, or be copied. Confirmation creates a safety version, then applies the selected version as a diff in one transaction. Rows still in the project keep their identity and update in place; nothing is deleted and recreated under the same ID. Derived indexes rebuild only after that commit succeeds.

- Pages and blocks created after the selected version move to Trash.
- If a historical page now belongs to another project or no longer exists, the current page stays untouched. The historical graph returns with fresh identities.
- Historical pending notifications do not become deliverable again.

History stays on each device. When history is on, each sync apply records a snapshot of the pages another device changed. A restore writes ordinary edits against the current page, which replicate like any other edit. It never rewinds what other devices hold.

Settings > Sync can restore or discard a page, block, discussion, comment, data source, or template that a deletion on another device made unseen. Restore brings it back with a new id, out of the trash. Notes deleted with their project are offered as part of the project. Restoring the project brings them back, and those in the trash stay there. [Sync](../../data/sync.md) owns these recovery rules.

## Page templates

Page templates are global reusable Notes templates, separate from database item templates. A template snapshots page properties, icon, cover, and the root block tree.

- Applying a template creates ordinary pages and blocks with fresh identities.
- Rename, update, duplicate, and delete change only template records. They never change pages that used the template.
- A child-page template block creates a valid paired local child page with a safe default body. Deeper reusable child-page content needs explicit identity-aware support, not copied broken links.

## Archive

Archive is reversible organization. Archived pages keep canonical content and history, but leave active navigation, favorites, recents, and active search. Restore validates placement and safely promotes a page when its old parent is unavailable.

## Trash and permanent deletion

Trash is the recovery surface for deleted pages. A page subtree moves together, paired child blocks hide or restore consistently, and retained history and asset pins stay valid.

Trashing a database block also trashes its owned database shells, sources, row pages, and nested row content in the same transaction. The same holds for a block subtree or note that contains the database block. Trashing a linked shell leaves the shared source graph intact.

The deletion records which active objects it changed, and restore recovers only objects that it still owns. Rows and blocks trashed on their own before it stay in Trash. So do objects restored and deleted again afterward. Restoring one row or nested note uses the same ownership boundary and validates its placement.

Permanent deletion needs confirmation or retention expiry. It removes the canonical page closure in one transaction. Asset bytes are collected only when no live record, history version, import record, comment, property, or other owner references them.

## Undo and history distinction

| Surface | Recovers |
| --- | --- |
| Editor undo | Short-lived local operations |
| Page history | One page across sessions |
| Project versions | A project graph |
| Archive and Trash | Lifecycle state |

Each surface explains its scope and never implies that it can restore data another layer owns.
