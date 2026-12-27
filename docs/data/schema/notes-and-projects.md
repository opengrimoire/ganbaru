# Notes and projects schema

Notes and Projects share project identity, navigation, task scheduling, managed working folders, assets, and history, but keep different canonical models. Notes is a document graph. Projects is structured planning data plus a logical working-folder boundary. The baseline migration owns exact tables, columns, and constraints.

## Notes canonical graph

A page has stable identity, metadata, placement, trash and archive state, and an ordered block tree. A block's identity does not depend on its parent or order. Before a mutation commits, Notes validates the graph for cycles, stale parents, invalid project placement, and unsupported content. The schema keeps only row-local checks and foreign keys; Rust checks rules that span rows in the writing transaction. Recursive queries use set semantics and a depth bound, so a corrupt parent cycle ends.

- A block keeps its text content in `text`, at most 256 KiB, and every other attribute in `attrs`, at most 64 KiB. Import splits oversized rich text into continuation blocks.
- Siblings sort by a fractional order key, then id.
- Whether a block is open or locked for editing is device-local view state, not page content.
- A nested page shares its id with the `child_page` block that places it. Deleting that block deletes the page.
- Pages and blocks trashed together with a database carry that trash operation's token, so restore revives only what the operation trashed.
- A trashed page always has a trash time, and a live page has none.
- Archive is a separate register, so a trashed page that is also archived returns to Archive on restore.

Page bodies are not canonical Markdown or HTML. Rich content is validated block data and text runs; rendered output, Markdown export, previews, and search projections are derivative. Page cover descriptors are canonical and follow duplication, templates, and history, while image bytes stay managed assets ([Page covers](../../features/notes/page-covers.md)).

Trash is recoverable. Restore picks a valid destination instead of a stale parent. Permanent deletion applies retention, asset, link, comment, database, and history rules through one domain service.

## Compound editor edits

A compound editor action is one bounded native command over typed block, layout, and database operations on one page. The graph change, reference upkeep, one page-history snapshot, and the `notes_edit_receipts` entry commit or roll back together. Operations stay inside the requested page, except copy sources and an explicit move between two named pages.

Each receipt binds the operation identity to a digest of the complete request. A retry after an uncertain response or a restart returns the original result, and reuse of an identity with different intent fails. A receipt goes with its page or at the end of the command receipt retention in [Canonical, derived, and device-local state](README.md#canonical-derived-and-device-local-state), whichever comes first.

Undo is selective. It restores only changed payloads and placements from bounded preimages, so unrelated later edits and unloaded content survive. An action over a limit is rejected whole. In-memory drafts and pending editor requests never become a second canonical store.

## Placement and projects

A page is workspace-rooted, nested below one valid page, or placed through one valid project location (invariant 8 in [Data invariants](../invariants.md)). A move updates project and ancestry in one transaction.

- Only a workspace page stores its project. A nested page belongs to the project of its nearest workspace ancestor, so a move never rewrites its descendants. Rust enforces this rule, not a schema check.
- Deleting a project deletes its pages, trashed ones included, with everything nested in them.
- A workspace page has no project only when this device does not hold the project (for example, a guest of a shared page), or when the page was recovered without it.

Project working-folder Markdown stays file-authoritative and is not copied into the Notes graph. The project tree may show pages and files together, but each keeps its own source-of-truth rules.

## Notes databases

Databases define stable property identities, types, options, views, filters, sorts, groups, and row values. A page can be a database row without losing its page identity. Properties, options, and row values are rows, not JSON columns. A row with a composite identity carries a `sync_key` derived from it.

- **Shells.** A database shell owns its data sources. A linked shell has its own views over another shell's sources. Its editing lock is a local preference, not authorization.
- **Copies.** Copying a database gives new identities to every owned object in one transaction and keeps external references intact.
- **Trash.** Trash follows owned sources and rows, never a linked shell's shared source. Restore does not revive objects trashed separately.
- **Relations.** Relations point to stable identities. Notes stores an edge once, and reads show it in both directions. Unlinking deletes both orientations.
- **Derived values.** Rollups and formulas derive from canonical values. A cached result needs an explicit dependency revision and rebuild path.
- **Type changes.** A property type change keeps incompatible values. Filters and sorts treat such a value as empty, and the next edit of that cell replaces it.
- **Schema changes.** Deleting or changing a property reconciles every referencing view, linked shells included, in the same transaction.
- **Templates.** A default template must belong to its own data source. A template's content is bounded at 256 KiB and 1,024 blocks.
- **Duplicate names.** Writes keep property names unique per data source. When two devices create the same name, reads show each extra one as `name (property_id)`.
- **Sub-items.** A row has at most one parent row, from the same source, with no cycle, at most 32 levels deep. Trash and archive keep the link, so restored parents get their children back.

Row windows use stable ordering and keyset boundaries ([Query plans](query-plans.md)). Group counts and calculation footers cover the complete filtered source and are read projections, not canonical values.

Text predicates are one contract shared by SQLite queries, Rust export evaluation, and frontend conditional colors. `contains`, `equals`, and `not_equals` fold only ASCII `A-Z`, the same as SQLite's default, and wildcard characters are literal. Text is empty when it is null or made only of Unicode White_Space characters; U+200B and U+FEFF count as content.

## Links, aliases, mentions, and comments

A resolved internal link stores the stable target identity plus the source block identity. Titles are presentation snapshots, not identity. Aliases and unresolved-link state let renamed or missing targets reconcile without a text rewrite. Backlink and unresolved-link indexes are rebuildable. Mentions store id and kind only.

Authors are person ids. Comments, reactions, suggestions, and history snapshots record the vault's `person:` id, so one person is the same author on every device. Notes refuses writes until that identity exists. Only the author can edit or delete a comment. In a shared space, comment, thread, and suggestion keys commit to their creating person, and the sync write rules refuse a write in another person's name ([Collaboration security](../security/collaboration.md)).

A mention notifies only when it names the local person. Comments by the local author store no name and show the current profile display name; imported authors keep their stored name. Discussion mutes and page notification levels are per-person preferences, and delivery is a projection. Deleting or restoring content never creates a new comment or collaboration identity.

## Assets

Managed Notes assets use feature-owned relative identities below the vault. An asset id is its managed class and content hash (`notes/page-icons:<sha256>`), so identical bytes in one class share one row. Asset classes stay distinct, so cleanup applies the correct references and retention. Rust validates type, size, content signature, and destination before it imports bytes, through the staged workflow in [Data architecture](../architecture.md#transactions-and-filesystem-work). Exported paths never become canonical managed paths.

## Import, export, and working Markdown

Import is an explicit conversion into validated canonical rows; an arbitrary Markdown edit is never an implicit mutation. Transfers stage, validate, and report conflicts before they replace content.

Working Markdown is a controlled bridge for selected Notes and project context, with provenance and revision checks. Applying changes back needs an explicit command and conflict handling. It is not a second live source of truth.

## History

Page history stores bounded compressed snapshots with digests. Global retention is 0 (indefinite), 7, 30, 90, 180, or 365 days, and a project may inherit or override it. History reads treat stored data as untrusted and validate it before use.

Restore records the current state first, then applies the version as a diff in one transaction. Surviving rows update in place and are never deleted and reinserted. Later rows that the version lacks move to the trash, except folders and leaf rows, which are deleted. Rows that are gone or moved elsewhere return with new identities. Restore sends no historical notifications.

## Sync

Notes content replicates as described in [Sync](../sync.md): structure, databases, templates, and discussions. History, undo, view state, read state, mutes, and notification tables stay on the device. [Sync merge rules](../../algorithms/sync/README.md) owns the general merge kinds.

### Placement and keys

- Placement replicates once per row: a nested page through its `child_page` block, a block through its parent, and a database through its block. Each device rebuilds the other parent columns after each apply.
- Removing a data source removes its rows and their content on every device.
- Properties, options, values, and edges use derived keys, so concurrent edits to different cells merge and a removed row can be added again.
- A template is one snapshot. Concurrent template edits keep one whole snapshot and surface the other.

### Remote history

Remote changes queue page history snapshots on the device, and the next history maintenance records them. A snapshot credits the person whose device wrote the newest replicated version. The space's authorization chain names that person; without a chain, the person is unknown. This credit is approximate: several changes before maintenance credit only the newest.

### Discussions

- Discussions follow the block or page they name, so moving or deleting a block carries them, and recovery brings them back.
- A comment body, its deleted flag, and a thread status merge separately, so concurrent edits, resolves, and deletes all apply.
- A concurrent accept outranks a reject of the same suggestion.
- A mention or reminder already due when its remote comment arrives settles without a notification.

### People values

A Notes People value lists people and Chat agents by id, people outside the vault by a typed name of at most 200 characters, and imported entries by their imported name. Names show from the current contact, member, or agent label. A value holds at most 100 entries with no repeats. Notes writes and sync admission check the same shape, so every replica accepts a value that one replica seals. [Notes databases](../../features/notes/databases.md#properties) owns which people a value may offer.

### Asset rows

Asset rows replicate, keyed by their asset id, and are never deleted. The bytes fix the row's path, type, size, and digest, so references resolve a row by class and digest. A row whose id does not match its class and digest is ignored. Storage state stays on the device. A reference shows as missing until its bytes arrive.

Asset rows stay in the personal space. When a shared space names a file with no row, the receiving device derives a local row from the reference, but only after the class, type, size, digest, and path pass the managed asset checks. A derived row never replicates and goes once no reference or project history pin names it. History pins have no foreign key, so a pinned asset outlives its last block reference.

File cleanup keeps every file whose digest a replicated row, a project history pin, a page history snapshot, or page undo state names.

### Structure repair

Block nesting is not an engine tree, so each device repairs merged Notes structure after each apply. The repair runs in one local transaction that replicates like any edit.

- A page that names a block other than its own `child_page` block becomes a root page of its project, and that block moves to the trash.
- A block cycle or a block deeper than the nesting bound becomes a root block of its page.
- The smallest page of a nesting cycle becomes a root page of its project.
- A row whose row parent left its data source loses that parent.

Applies queue changed keys on the device. A key that keeps failing stays pending without blocking the others. Repair leaves edit times unchanged. Two devices can repair one conflict differently; both repairs replicate and merge like any edit. Folders and database row parents use the engine tree repair.

Page aliases are unique within each space, not across the vault. A link that names an alias held in two spaces resolves to the earliest created one.

## Search and derived indexes

Full-text search, backlinks, unresolved links, sidebar summaries, computed database values, and previews are rebuildable, each with an explicit source revision and invalidation rule. Rust applies authorization and project scope before results leave it. A rebuild never changes canonical identities. Triggers queue every changed Notes source in the transaction that changes it, sync apply included, and search updates only queued entries.

## Project planning

A project owns shared metadata, shared lifecycle state (active or archived), views, statuses, tasks, dependencies, custom fields, templates, history, and scheduling links. Presentation order is explicit and deterministic.

### Personal placement

Where a person puts a project (group, order, hidden, pinned) is personal. It lives in that person's own `collaboration_placements` row, so arranging a shared project never reaches another person.

- A project with no placement row sits outside every group, visible, unpinned, and after every placed sibling.
- Deleting a group clears the placements that named it, so its projects keep everything they own. It also takes the group off its Calendar events, and removes its event defaults and their music.
- Project names are unique per group and among projects with no group, read through each person's own placement.
- Hidden is personal and archived is shared. Hiding never changes the shared status.

### Event defaults

A project keeps what its new Calendar events copy in its own row. `event_defaults` holds the same fields for each group, and one row under a fixed id for events without a project or group.

- A missing row means that nothing is saved, so new events start as if the feature did not exist.
- A project never inherits the defaults of its group.
- Default music belongs to the `project-default` or `event-default` owner kind.

### Lifecycle

The shared lifecycle moves only through a guarded transition that names the state the caller read; it is refused when the project left that state. A field edit never changes the lifecycle. Sections follow the same lifecycle and are never hidden and archived at once. Groups have no lifecycle.

### Pictures

A project or group keeps a color, an optional image, and an optional icon. Removing or hiding the image never changes the color. Showing the image or the icon turns the other off without removing it; when concurrent edits leave both on, the image shows.

### Order and identity

Ordered project rows carry a fractional order key. A task carries one key within its section or parent and another within its status.

- Rows sort by plain code-unit comparison of the key, then by id, never by name or locale, so all devices agree.
- Clients request a placement relative to a sibling, and Rust allocates the key.
- Deleted statuses and priorities keep their row with `deleted_at`, so tasks that still name them stay valid after a concurrent edit.
- A row with a composite identity carries a derived `sync_key`, so a logical row has one identity on every device.
- Number custom field values are exact decimals, so values compare and merge exactly.

### Views and tasks

Project views are ordered rows with a type and an optional name. A new project gets Overview, Tasks, Notes, and Chat views ([Tasks and views](../../features/projects/tasks-and-views.md)). A view owns its preferences. Deleting a view never deletes tasks, Notes pages, or Chat channels.

Tasks have stable identity independent of status, view, schedule, or parent. Dependencies validate both endpoints, reject self-dependencies and forbidden cycles, and survive reordering. Calendar links distinguish scheduled work from looser references.

### Task people and agents

Task assignees and reviewers are rows keyed by task, role, and participant id, so concurrent adds of different people merge. A participant is a person or a Chat agent, and the id form tells them apart. Person custom field values hold up to 100 ordered entries: members, agents, or outside names. The agents a project offers are `project_agents` rows that replicate with the project.

Task change events record the acting person. Their keys commit to that person ([Sync](../sync.md)). Conflict recovery restores a history row only when this vault's person recorded it.

Commands refuse to add a person or agent that the project does not offer:

- A personal project offers only the viewer and the viewer's active roster agents.
- A shared project offers active members and the agents that active members published into the space.
- An entry already stored stays when the value is saved again, until someone removes it.

When a personal project is shared, its references to the sharer's roster agents become their published ids. Entries that name another unpublished agent are removed, and task history records each removal.

### Project replication

Projects replicate as described in [Sync](../sync.md). [Sync merge rules](../../algorithms/sync/README.md#project-subtask-depth-and-dependency-cycles) shows the tree and cycle cases. Project-specific merge rules:

- A task move wins whole.
- A merge that nests a subtask two levels deep moves the deepest task to the root.
- Concurrent dependencies that close a cycle hide the newest edge as a conflict.
- Duplicate tag, field, and option names from concurrent edits are kept, and a selection of a deleted option is dropped.
- A recovered row returns with new ids for itself and its descendants. A restored project gets its own managed working folder and takes back its old directory when no other project claimed it.

### Shared projects

In a shared project, writes need these permissions:

- `manage_space`: the project row, its structure, custom field definitions, shared views, and working folder rows.
- `edit_tasks`: tasks, tags, checklist items, assignees, dependencies, field values, and history. A member adds only a project agent that they published, and only that member or a `manage_space` writer removes it.

A shared project keeps task date reminders, its Focus playlist, work environment, and blocker rule references empty, because they name personal rows or drive one person's notifications. Sharing clears them, and replicas refuse a non-empty value. The primary folder choice and external working folders stay personal; commands refuse to add an external folder to a shared project.

### Fields, templates, and history

Custom-field definitions and values are separate, and a definition change validates existing values. Custom-field and Notes property icons are optional and limited to Lucide icons.

Templates create ordinary rows with new identities and never become privileges or shared mutable state. Project history records meaningful user changes, not derived counts. Restore goes through domain commands, so task links, Notes placement, and working folders stay consistent.

### Native project mutations

Dependency date cascades, bulk status, priority, archive, and restore, and reordering are native commands with the same shape:

- Rust holds the SQLite writer while it reads the canonical state it needs, unloaded tasks included.
- Only the intended field comes from the client. Rust keeps unrelated newer fields.
- Rows, per-field history, and an immutable receipt commit together. A retry returns the committed result, and reuse of an operation ID with different intent is rejected.
- Receipts follow the same retention as [compound editor edits](#compound-editor-edits).
- Oversized work is rejected instead of truncated.

A dependency cascade previews deterministic finish-to-start shifts and reports cycles explicitly. Apply rejects a stale preview. Restoring a child below an archived parent is rejected unless the same operation restores the parent.

Task, custom-field, and option rows carry a revision. A task edit names the revision it was based on, and Rust refuses the write when the row has moved on. The client then reapplies only the changed fields, so an edit never overwrites a newer change. Absence from a paginated view is not deletion evidence.

## Working folders

Every project has a durable managed working-folder row and a managed directory `projects/{folder name}` below the vault.

### Folder names and locations

- The folder name is the project name made portable across Windows, macOS, Linux, and Android, with a number appended when the name is taken.
- The name is kept on project rename, because worktrees, provider sessions, and environments store absolute paths.
- The replicated row stores the creating device's folder name as a hint. A hint that is not one portable name below `projects/` is refused. `project_managed_folder_locations` holds the folder this vault actually uses; it never replicates but travels with snapshots and backups.
- A vault claims a folder name once, case-insensitively. When another project or a leftover directory holds a hint, the device claims the next free name.
- Creation never claims a folder that does not exist.
- A managed row that cannot be bound on this device shows as unavailable, and the project's other folders keep working.

### Folder keys

A managed folder is keyed `working-folder:{project id}`, and a folder the user adds is keyed `working-folder:external:{uuid}`. Folder ids stay within 64 bytes because they become sync row keys. A replicated create whose key names another project or kind is refused, so a forged create cannot take over an honest managed folder.

### Primary folder

Creating a project or a working folder creates no Chat rows; Chat creates its defaults on demand ([Chat schema](chat.md#organizational-layer)). The stored primary folder is a preference that may name a folder not present yet.

- The effective primary is the stored folder when it exists, belongs to the project, and is not archived. Otherwise it is the managed folder.
- An unreadable folder row counts as missing, so one bad row never blocks the project's Chat.
- The stored primary folder cannot be archived or removed until another folder is promoted.

### Managed folder protection

A managed folder cannot be archived or removed while its project lives, also under replication. Every replica keeps the row live even when a replicated archive or tombstone names it ([Sync](../sync.md)). The row, its grants, and its edits go with the project.

### Folder timestamps

Working folder timestamps follow a strict UTC form, stricter than the shared timestamp rule, because every folder list parses every row. A replicated write with another form is refused, and a list leaves out a stored row it cannot read.

### External folders

External folders use the same logical identity but resolve through a device-local binding. Absolute paths and filesystem fingerprints never enter the database. Chat authority over a project does not imply access to its folders; [Chat access control](../access-control.md) governs grants.

### Project deletion

Deleting a project must account for managed files, linked Notes, tasks, Calendar events, Chat history, and external bindings.

- The command runs the same access check as a permanent page delete. Then it removes the project's Notes pages, databases, and folders in the same transaction.
- A guest of a shared page keeps it until the owner's deletion arrives.
- The project's Calendar events stay, with no project.
- Filesystem removal is never an automatic foreign-key cascade. The managed working folder stays on disk.
- Deleting a section or status row removes its tasks on every replica. Commands refuse to delete a status or priority that a task uses, and soft delete it otherwise.
