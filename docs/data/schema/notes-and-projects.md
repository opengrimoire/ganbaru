# Notes and projects schema

Notes and Projects share project identity, navigation, task scheduling, managed working folders, assets, and history, but keep different canonical models. Notes is a document graph. Projects is structured planning data plus a logical working-folder boundary.

## Notes canonical graph

A page has stable identity, metadata, placement, trash and archive state, and an ordered block tree. A block's identity does not depend on its parent or order. Before a mutation commits, Notes validates the graph for cycles, stale parents, invalid project placement, and unsupported content. The schema keeps only row-local checks and foreign keys. Rust checks rules that span rows in the writing transaction: folder cycles, folder placement and project, and row hierarchy detachment. Recursive queries over pages, blocks, and folders use set semantics and a depth bound, so a corrupt parent cycle ends.

- A block stores its text content (rich text, table cells, captions) in `text`, at most 256 KiB, and every other attribute in `attrs`, at most 64 KiB. Import splits oversized rich text into continuation blocks.
- Siblings sort by a fractional `order_key`, then id.
- Whether a block is open or its editing lock is set is device-local view state, not page content.
- A nested page shares its id with the `child_page` block that places it (`child_block_id`). Deleting that block deletes the page.
- Pages and blocks trashed together with a database carry that trash operation's token in `trash_owner`, so restore revives only what the operation trashed.
- A live page has no `trashed_time` or `trash_owner`, and a trashed page always has a `trashed_time`. A table check and the Notes sync adapter enforce this.
- Archive is a separate register, so a trashed page that is also archived returns to Archive on restore.

Page bodies are not canonical Markdown or HTML. Rich content is validated block data and text runs; rendered output, Markdown export, previews, and search projections are derivative. Page cover descriptors (a designed pattern with a palette slot, or an image reference with an optional focal point) are canonical and follow duplication, templates, and history. Image bytes stay managed assets. See [Page covers](../../features/notes/page-covers.md).

Trash is recoverable. Restore validates the current graph and picks a valid destination instead of a stale parent. Permanent deletion applies retention, asset, link, comment, database, and history rules through one domain service.

## Compound editor edits

A compound editor action is one bounded native command over typed block, layout, and database operations on one page. Rust checks block preconditions while it holds the SQLite writer. The graph change, mention and asset-reference upkeep, one page-history snapshot, and the `notes_edit_receipts` entry commit or roll back together. Operations stay inside the requested page, except copy sources and an explicit move between named source and destination pages.

Each receipt binds the operation identity to a digest of the complete request. A retry after an uncertain response or a restart returns the original result. Reuse of an identity with different intent fails. A receipt goes with its page or at the end of the command receipt retention in [Canonical, derived, and device-local state](README.md#canonical-derived-and-device-local-state), whichever comes first. Block fingerprints are opaque equality tokens over payload, placement, lifecycle, and metadata, not clocks.

Undo is selective. It restores only changed payloads and placements from bounded preimages and never rewrites a whole page, so unrelated later edits and unloaded content survive. Limits bound operation counts, references, traversal, request and result bytes, and one copy budget across all copied sources. An action over a limit is rejected whole. In-memory drafts and pending editor requests never become a second canonical store.

## Placement and projects

A page is workspace-rooted, nested below one valid page, or placed through one valid project location (invariant 8 in [Data invariants](../invariants.md)). A move updates project and ancestry in one transaction.

- Only a workspace page stores its project in `project_id`. A nested page belongs to the project of its nearest workspace ancestor, so a move never rewrites its descendants.
- Reads derive that project with a bounded ancestor walk. Rust enforces this rule, not a schema check.
- Deleting a project deletes its pages, trashed ones included, with everything nested in them.
- A workspace page has no project only in two cases. This device does not hold the project (for example, a guest of a shared page), or the page was recovered without it.

Project working-folder Markdown stays file-authoritative and is not copied into the Notes graph. The project tree may show pages and files together, but each keeps its own source-of-truth rules.

## Notes databases

Databases define stable property identities, types, options, views, filters, sorts, groups, and row values. A page can be a database row without losing its page identity.

A database shell owns its data sources. A linked shell has its own views and editing lock over another shell's sources; the lock is a local editing preference, not authorization. Copying a database gives new identities to every owned object in one transaction, remaps internal references, and leaves external ones intact. Trash follows owned sources and rows, never a linked shell's shared source. It records which objects each deletion changed, so restore does not revive objects trashed separately.

Properties, select and status options, and row values are rows, not JSON columns. They live in these tables:

- `notes_data_source_properties`, ordered by order key, with type-specific settings in a config object.
- `notes_data_source_property_options`.
- `notes_page_property_values`, one row per page and property, typed by its own `value_type`.

Reads compose the schema and page properties objects from these rows. A row with a composite identity carries a `sync_key` derived from it.

Relations point to stable identities. Notes stores a relation edge once in `notes_relation_edges`, under its canonical side, and `notes_relation_links` reads both directions. For a two-way pair, the reverse edge shows under the peer property. `notes_relation_pairs` finds pairs from mutual dual configurations first, then from a one-sided configuration that names an unpaired peer.

Rollups and formulas derive from canonical values; a cached result needs an explicit dependency revision and rebuild path. A property type change needs a conversion policy and keeps incompatible values. Such a value reads with its own `value_type`, filters and sorts treat it as empty, and the next edit of that cell replaces it. Deleting a property resolves relation, formula, rollup, view, and row dependencies explicitly.

A data source names its default template in `default_template_id`, which must be one of its own templates. Template blocks are keyed by `(template_id, ordinal)`, a preorder position. Notes checks that their ids are unique and their parents are inside the template. A template's whole content is bounded at 256 KiB and 1,024 blocks. Views order by an order key within their database.

Notes writes keep property names unique per data source, but two devices can give two properties one name. Reads then show each of them as `name (property_id)`, except the one with the smallest id, and the next schema write stores that name. Relation pairing comes from property configs, which merge independently. Links stored in either orientation under a paired property read on both sides, and unlinking deletes both orientations.

A schema change reconciles every referencing view, linked shells included, in the same transaction. It removes deleted property references, clears incompatible grouping and calculations, and keeps surviving presentation. Saved views own grouping, wrapping, freezing, display formats, calculations, and conditional colors by stable property identity.

Row sub-items live in `notes_pages.parent_row_page_id` on the child row. A row has at most one parent, from the same source, with no cycle, at most 32 levels deep. Writers clear the column when either page leaves the source, and deleting the parent clears it. Trash and archive keep it, so restored parents get their children back. Copies, graph export, and project history include the relationship.

Row windows use stable ordering and keyset boundaries (see [Query plans](query-plans.md)). Group counts and calculation footers cover the complete filtered source, unloaded rows included. They are read projections, not canonical values.

Text predicates are one contract shared by SQLite queries, Rust export evaluation, and frontend conditional colors. `contains`, `equals`, and `not_equals` fold only ASCII `A-Z`, the same as SQLite's default. There is no Unicode normalization, and wildcard characters are literal. Text is empty when it is null, empty, or made only of Unicode White_Space characters. These are the 25 characters (U+0009 to U+000D, U+0020, U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029, U+202F, U+205F, U+3000). U+200B and U+FEFF count as content.

## Links, aliases, mentions, and comments

A resolved internal link stores the stable target identity plus the source block identity. Titles are presentation snapshots, not identity. Aliases and unresolved-link state let renamed or missing targets reconcile without a text rewrite. Backlink and unresolved-link indexes are rebuildable. Mentions store id and kind only.

Authors are person ids. Comments, reactions, suggestions, and history snapshots record the `person:` id of the vault's person identity, so one person is the same author on every device. Notes refuses writes until that identity exists. The local comment commands let only the author edit or delete a comment. In a shared space, the sync write rules refuse a comment written or edited in another person's name by any operation that saw the comment's creation. An operation that leaves the creation out is judged as a create. Comment thread, comment, and suggestion keys commit to their creating person, so a shared space accepts that create only from a writer of that person ([Collaboration security](../security/collaboration.md)).

A mention notifies only when it names the local person. Mentions, comments, suggestions, and mention notifications keep author, target, thread, resolution, and delivery state as separate concepts. Comments and reactions by the local author store no name and show the current profile display name, so a rename on any device shows on every comment. Imported authors keep their stored name.

Discussion mutes and page notification levels are per-person preferences. A page without a stored level notifies at the broadest level. Notification delivery is a projection. Deleting or restoring content never creates a new comment or collaboration identity.

## Assets

Managed Notes assets use feature-owned relative identities below the vault. An asset id is its managed class and content hash (`notes/page-icons:<sha256>`), so identical bytes in one class share one row. Page icons, covers, block files, property files, comment attachments, and imported files stay distinguishable, so cleanup applies the correct references and retention. Rust validates type, size, content signature, and destination before it imports bytes, through the staged workflow in [Data architecture](../architecture.md#transactions-and-filesystem-work). Exported paths never become canonical managed paths.

## Import, export, and working Markdown

Import is an explicit conversion into validated canonical rows; an arbitrary Markdown edit is never an implicit mutation. Transfer workflows stage, validate, and report conflicts before they replace content.

Working Markdown is a controlled bridge for selected Notes and related project context, with provenance and revision checks. Applying changes back needs an explicit command and conflict handling. It is not a second live source of truth.

## History

Page history stores bounded compressed snapshots with digests and retention metadata. Global retention is 0 (indefinite), 7, 30, 90, 180, or 365 days, and a project may inherit or override it.

History reads treat stored data as untrusted and validate encoding, declared size, decompression bound, digest, and JSON shape before use. Restore records the current state first, then applies the version as a diff in one transaction:

- Rows still present are updated in place.
- Later rows that the version lacks move to the trash. Folders and leaf rows are deleted.
- Only rows that are gone or moved elsewhere return, with new identities.

Restore never deletes and reinserts a surviving row. It suppresses historical notification delivery and rebuilds derived indexes.

## Sync

Notes tables replicate as described in [Sync](../sync.md). They are folders, pages, page aliases, blocks, databases, data sources, properties, options, property values, relation edges, and views. Page and data source templates, comment threads with their anchors, comments, comment reactions, and suggestions also replicate. Every history, undo, view state, read state, mute, and notification table stays on the device.

### Placement and keys

- A nested page replicates only its `child_block_id`, a block only its parent page or block, and a database only its `block_id`. A page's parent columns, a block's `page_id` and `plain_text`, and a database's parent columns are hook columns rebuilt from that placement after each apply.
- A row page's `parent_data_source_id` cascades from its data source, so removing a data source removes its rows and their content on every device.
- Properties, options, values, and edges are keyed by the derived key of their identity. Concurrent edits to different properties, options, or cells merge, and a removed row can be added again.
- An option names its property by the property's `sync_key` and goes with it.
- A template's properties, appearance, and blocks are one snapshot. Concurrent template edits keep one whole snapshot and surface the other.
- A page moved out of its parent keeps its trashed `child_page` block. Before a local delete of the page that holds it, the block moves under its own page, still trashed. Its replicated row stays live, so nesting the page again rewrites it in place.

### Remote history

Remote changes queue page history snapshots in the device-local `notes_page_history_pending`. The next history maintenance takes them with a remote change reason. A snapshot credits the person whose device wrote the newest replicated version of the page, its blocks, or its values when maintenance runs. The space's authorization chain names that person; without a chain, the person is unknown. This is approximate: several changes before maintenance credit only the newest, and removed rows do not count.

### Discussions

- The `page_id` of a comment thread, anchor, or suggestion is a hook column rebuilt from the block or page it names. Moving a block carries its discussions.
- A comment body, its deleted flag, and a thread status are separate groups, so concurrent edits, resolves, and deletes all apply.
- A concurrent accept outranks a reject of the same suggestion.
- Reactions are keyed by the derived key of comment, person, and emoji.
- Comments on a block deleted on another device go with the block and return when the block is recovered.
- Remote comments refresh mention candidates and reminders. A mention or reminder already due on arrival settles as delivered without a notification; a later reminder stays pending.
- A removed or deleted remote comment clears its candidates and attachment references.

### People values

A Notes People value is a JSON list of entries:

- A person by contact id, or a Chat agent by participant id. Each is stored by id alone, so the shown name always comes from the current contact, member, or agent label.
- Someone outside the vault, by a trimmed typed name of at most 200 characters without control characters.
- An imported entry, whose id is neither form. It keeps its imported name.

A value holds at most 100 entries and no id or typed name twice. Notes writes and sync admission check the same shape, so every replica accepts a value that one replica seals. The edit command also refuses a new person or agent that the database's home does not offer (see [Notes databases](../../features/notes/databases.md#properties)), but keeps an entry already stored. Sort, filter, group, and CSV export resolve names at read time. Groups key a reference or imported entry by its id, and a typed name as `name:{name}`.

### Asset rows

Asset rows replicate too, keyed by their asset id, and are never deleted.

- The bytes fix path, kind, content type, size, and digest. A file is named by its digest and the extension of its content type.
- The same bytes under two content types (for example, plain text and CSV) share one row and one stored path. References thus resolve a row by class and digest, not by path.
- A row whose id is not its own class and digest is ignored.
- Storage state and the update time stay on the device.
- The bytes travel as the page icon, page cover, and Notes file asset classes, which every replicated reference names, database icons and covers and template content included.
- Each device derives reference rows after an apply. An asset row that arrives after the rows that name it refreshes those owners. A reference shows as missing until its bytes arrive.

Asset rows stay in the personal space, so another person's row never arrives. A replicated owner of a shared space can name a file with no row. The receiving device then derives an imported row from the reference after the apply, and the bytes travel by the space's reach. It does so only when two checks pass:

- The class, content type, size, and digest pass the managed asset checks.
- The path is the digest and content type extension that the bytes are stored under.

A derived row is never captured and starts missing until verified bytes are read. A local write of the same digest with another path, content type, or size replaces it. The device deletes it after any apply once no reference or project history pin names it. History pins have no foreign key, so a pinned asset outlives its last block reference.

File cleanup keeps every file whose digest is named by a replicated row, a project history pin, a page history snapshot, or page undo state. The extension does not matter. A file under an older extension stays, but only its canonical name travels to other devices.

### Structure repair

Block nesting is not an engine tree, so each device that applies Notes operations repairs merged structure after each apply. The repair runs in one local transaction that replicates like any edit.

- A page that names a block other than its own `child_page` block becomes a root page of its project. Its block moves to the trash.
- A page that names no block, while its own block is outside the trash, nests under that block again.
- The smallest block id of a cycle becomes the last root block of its page.
- A block deeper than the nesting bound becomes a root block of the page its ancestry reaches.
- The smallest page of a nesting cycle becomes a root page of its project, with its block trashed.
- A row whose row parent is no longer a row of the same data source loses that parent.

Applies queue changed page and block keys in the device-local `notes_sync_repair_pending`, and the repair clears them in its transaction. Keys whose row is gone are dropped. When a joint repair fails, each key is repaired alone, so a key that keeps failing stays pending without blocking the others.

Repair leaves `last_edited_time` unchanged, because a clock reading would differ between devices. Repaired order keys follow the current last sibling, so two devices that repair at once can pick different keys; an ordinary placement conflict settles them. The page of a block in a cycle is the page it held before the cycle formed. Devices that received operations in a different order can disagree on it and repair one cycle differently; both repairs replicate and merge like any edit. Folders and database row parents use the engine tree repair.

Page aliases are unique within each space, not across the vault. The schema keeps a plain index. Adding a name refuses only a duplicate in the page's own space, and duplicates within one space settle on the lowest row key. A link that names an alias held in two spaces resolves to the earliest created one.

## Search and derived indexes

Full-text search, backlinks, unresolved links, sidebar summaries, computed database values, and previews are rebuildable, each with an explicit source revision and invalidation rule. Rust applies authorization and project scope before results leave it. A rebuild never changes canonical identities. Triggers queue every changed Notes source in `notes_search_dirty` in the transaction that changes it, sync apply included, and the next search derives only queued entries. The full build runs only for a new index or a new entry format.

## Project planning

A project owns shared metadata, shared lifecycle state (active or archived), views, statuses, tasks, dependencies, custom fields, templates, history, and scheduling links. Presentation order is explicit and deterministic.

### Personal placement

Where a person puts a project (group, order, hidden, pinned) is personal. It lives in that person's own `collaboration_placements` row, keyed by the project id, so arranging a shared project never reaches another person.

- A project with no placement row sits outside every group, visible, unpinned, and after every placed sibling. The project row that the interface reads carries a `placed` flag, so every client sorts it last and never picks it as the default. The first arrangement writes the row.
- A null `group_id` places a project outside every group. Deleting a group clears the placements that named it, so its projects keep everything they own.
- Project names are unique per group and, separately, among projects with no group, read through each person's own placement.
- Hidden is personal and archived is shared. The interface shows one status, archived before hidden before active, and hiding never changes the shared status.
- Deleting a project leaves its placement row, because reads join from projects and recovery reads the group from it. Restore copies the group to the new project and removes the old row; a project never restored leaves an unread orphan row.

### Lifecycle

The shared lifecycle moves only through a guarded transition that names the state the caller read; it is refused when the project left that state. A field edit never changes the lifecycle. Sections follow the same active, hidden, or archived lifecycle and guarded transition, and are never hidden and archived at once. Groups have no lifecycle, and deleting a group keeps its projects.

### Pictures

A project or group keeps its picture as a color (a palette slot, or none) and, separately, an optional image. The image has a managed `project-icons` path and file size, both set or both null. It also has a crop center and zoom in ten thousandths, and whether it shows. Removing or hiding the image never changes the color. The row also keeps an optional icon (a Lucide slug, or `emoji:` followed by an emoji) and whether it shows. Showing the image or the icon turns the other off without removing it; when concurrent edits leave both on, the image shows. Saving a row whose image has not arrived from another device yet keeps the stored size, and naming a new image requires its file.

### Order and identity

Groups, projects, sections, statuses, priorities, tags, checklist items, custom fields, options, views, and custom emojis carry a fractional order key. A task carries one key within its section or parent and another within its status.

- Rows sort by plain code-unit comparison of the key, then by id, never by name or locale, so two devices that insert at the same spot agree.
- Clients request a placement before or after a sibling, or at the end, and Rust allocates the key. Group, project, and view reorders send the full id list.
- Deleted statuses and priorities keep their row with `deleted_at`, so tasks that still name them stay valid after a concurrent edit. Pickers, settings, and new-task defaults hide them.
- A row whose identity is a composite key carries a `sync_key` derived from that key. Dependency ids derive from their endpoints. A logical row thus has one identity on every device.
- Number custom field values are stored as signed 64-bit millionths and cross the command boundary as canonical decimal strings, so values compare and merge exactly.

### Views and tasks

Project views are ordered rows with a type and an optional name. Task view types may repeat. Commands add Notes and Chat views at most once per project, but two devices that add one concurrently keep both. A new project gets the view types `dashboard`, `list`, `notes`, and `chat`, which the interface names Overview, Tasks, Notes, and Chat ([Tasks and views](../../features/projects/tasks-and-views.md)). A view owns its preferences (saved query, `list` columns, and presentation), which go with it; deleting a view never deletes tasks, Notes pages, or Chat channels. A reorder must list every view of the project once.

Tasks have stable identity independent of status, view, schedule, or parent. Dependencies validate both endpoints, reject self-dependencies and forbidden cycles, and survive reordering. Calendar links distinguish scheduled work from looser references.

### Task people and agents

Task assignees and reviewers are rows of `project_task_people`, one per task, role (`assignee` or `reviewer`), and participant id. A row is keyed by the derived key of that triple and removed with its task. Concurrent adds of different people merge, one person can hold both roles, and a removal of a re-added person is a separate delete. A participant id is a person id or a Chat agent participant id (a named, line, catalog, or published agent). The id's form tells the kinds apart, so rows store no kind, and the schema checks that the id has one of those forms.

Task change events record the acting person in `actor_person_id`, resolved from the local `contacts_local_identity` row. The event key commits to that person (`task-change:{tag}:{unique}`, see [Synchronization](../sync.md)).

- An event written before that identity exists has no actor and a plain random key.
- Sharing the project adopts events without an actor and the sharer's events under a key that does not commit to the sharer. Each gets the sharer as actor and a key of the sharer derived from the old key. Every device of the sharer thus adopts the row to the same key and keeps its values and time.
- Conflict recovery restores a history row only when this vault's person recorded it, under a fresh key of that person.

A person custom field value holds an ordered list of entries in `project_custom_field_person_values`, owned by the value row and replicated with it. An entry is a member (`person:` id), an agent (an agent participant id in `agent_id`), or an outside name (bounded free text for someone without access). A value has at most 100 entries and no repeats. The domain and replication validate person and agent ids by shape, and a shared project accepts replicated agent ids only of published agents.

The agents a project offers are rows of `project_agents`, one per project and agent participant id, keyed by the derived key of that pair. A row records the person who added it, replicates with the project, and goes with it. In a shared project a row names a published agent. The write rules let a member who can edit tasks add or remove one. Removal of someone else's agent is left to the commands, which require manage access.

The commands that add a task person, or a member or agent entry, refuse one the project does not allow:

- A personal project allows only the viewer's own person id and the viewer's roster agents that are not archived.
- A shared project allows only an active member and the roster agents that active members published into the space within their cap.
- An entry already stored stays when the value is saved again, so former members and agents no longer offered stay until someone removes them.

Before the space is founded, sharing a personal project rewrites references to the sharer's roster agents to their published ids. This covers roster rows, task people, and person value entries. The founding publishes those agents into the space, within the cap, before its baseline is sealed. Sharing removes the entries that name any other unpublished agent and records each removal in task history.

### Project replication

Projects replicate as described in [Sync](../sync.md). Concurrent edits merge by these rules:

- A task move (section place or status place) wins whole.
- A merge that nests a subtask two levels deep moves the deepest task to the root.
- Concurrent dependencies that close a cycle hide the newest edge as a conflict.
- Duplicate tag, field, and option names from concurrent edits are kept, and a selection of a deleted option is dropped.
- A primary folder that another device archived stays stored, and reads fall back to the managed folder.
- A recovered row returns with new ids for itself and its descendants, so references follow the restored rows. A restored project gets its own managed working folder and takes back the directory left under its name when no other project claimed it.

### Shared projects

In a shared project, writes need these permissions:

- `manage_space`: the project row, its structure (sections, statuses, priorities), custom field definitions and options, shared views, and working folder rows.
- `edit_tasks`: tasks, tags, checklist items, assignees, dependencies, tag links, field values, and history. A history row names its writer as `actor_person_id`.

In a shared project, task date reminders stay empty, and so do the project's Focus playlist, work environment, and blocker rule references. They name personal rows or drive one person's notifications. The replicas refuse a non-empty value and the seal empties them, so sharing clears values set before the share. Commands refuse to set a new one.

The primary folder choice is personal. An external working folder stays personal, because its path exists on one device only. Commands refuse to add one to a shared project.

### Fields, templates, and history

Custom-field definitions and values are separate, and a definition change validates existing values. Custom-field and Notes data source property icons are optional and limited to Lucide icons: a `lucide:` value in Projects, the native icon object in Notes. No icon means the type icon; emoji or uploaded icons are rejected.

Templates create ordinary rows with new identities. Template IDs never become privileges or shared mutable state. Project history records meaningful user changes, not derived counts. Restore goes through domain commands, so task links, Notes placement, and working folders stay consistent.

### Native project mutations

Dependency date cascades, bulk status, priority, archive, and restore, and reordering are native commands with the same shape:

- Rust holds the SQLite writer while it reads the canonical state it needs, unloaded tasks included. Archive and restore compute the full descendant closure.
- Only the intended field comes from the client. Rust checks its displayed value against storage and keeps unrelated newer fields.
- Rows, per-field history, and an immutable receipt commit together. A retry returns the committed result, also after a restart; reuse of an operation ID with different intent is rejected.
- Receipts go with their project or at the end of the command receipt retention in [Canonical, derived, and device-local state](README.md#canonical-derived-and-device-local-state).
- Limits on tasks, edges, siblings, and receipt bytes reject oversized work instead of truncating its meaning.

A dependency cascade previews deterministic finish-to-start shifts over one consistent project graph and reports cycles explicitly. Apply recomputes the reviewed digest and rejects a stale preview. Restoring a child below an archived parent is rejected unless the same operation restores the parent. Reordering keeps section order and status order separate.

Task, custom-field, and option rows carry a revision that increases on every update. A recovered receipt cannot overwrite newer state or bring back removed schema. Absence from a paginated view is not deletion evidence. A task edit names the revision it was based on, and Rust refuses the write when the row has moved on. The client then reapplies only the fields the user changed to the reloaded task, so the edit never overwrites a newer change from another window or command.

## Working folders

Every project has a durable managed working-folder row and a managed directory `projects/{folder name}` below the vault.

### Folder names and locations

- The folder name is the project name made portable across Windows, macOS, Linux, and Android. Refused characters become spaces, leading and trailing dots are dropped, and reserved device names are avoided. A number is appended when the name is taken.
- The name is chosen at creation and kept on rename, because worktrees, provider sessions, and environments store absolute paths.
- The replicated row stores the creating device's `projects/{folder name}` as a hint. A replicated row whose path is not one portable name below `projects/` is held invalid.
- `project_managed_folder_locations` holds the folder each vault actually uses. It does not replicate, and it travels with snapshots and backups beside the folders it names.
- A vault claims a folder name once, case-insensitively. A row that arrives through sync claims its hint the first time it is bound. When another project or a leftover directory holds the hint, it claims the next free name.
- Creation uses staged compensation, so a project never claims a folder that does not exist.
- A stored managed row that cannot be bound on this device stays listed as unavailable, and the project's other folders keep working.

### Folder keys

Folder ids stay within 64 bytes because they become sync row keys, so a project id too long for its managed folder id is refused. A managed row is keyed `working-folder:{project id}`, and a folder the user adds is keyed `working-folder:external:{uuid}`. A replicated create whose key names another project or kind is held invalid. Otherwise a forged create with an earlier clock would win the immutable creation fields of an honest managed folder.

### Primary folder

Creating a project or a working folder creates no Chat rows; Chat creates its defaults on demand (see [Chat schema](chat.md#organizational-layer)). The stored primary folder is a preference that may name a folder not present yet.

- The effective primary is the stored folder when it exists, belongs to the project, and is not archived, and the managed folder otherwise.
- A folder row this replica cannot read counts as missing and folder lists leave it out, so one unreadable row never blocks the project's Chat.
- A project without a stored row reads the managed folder at revision 0.
- A project with no usable folder on this replica reads no primary folder, and settings can still choose one.
- The stored primary folder cannot be archived or removed until another folder is promoted.

### Managed folder protection

A managed folder cannot be archived or removed while its project lives, also under replication. The protecting triggers are off during apply, so a replicated archive of a managed row stays in the operation log. Every replica materializes the row with `archived_at` null and seals no repair. A replicated tombstone of a managed row is retained the same way (see [sync](../sync.md)). The row, its grants, and its edits stay while the project lives and go with it. A managed row that still stores a timestamp can be restored locally, which seals a null write.

### Folder timestamps

Working folder `created_at`, `updated_at`, and `archived_at` follow the `UtcTimestamp` form. It is `YYYY-MM-DDTHH:MM:SS`, an optional fraction, and `Z`, `+00:00`, or `-00:00`, with an uppercase `T` and `Z` and seconds at most 59. This is stricter than the shared timestamp rule, because the native read and the frontend parse every folder row, and one bad row would fail the whole list. A replicated write with other text is held invalid. A folder list leaves out a stored row it cannot read instead of failing for every project.

### External folders

External folders use the same logical identity but resolve through a device-local binding. Absolute paths and filesystem fingerprints never enter the database. Chat authority over a project does not imply access to its folders; [Chat access control](../access-control.md) governs grants.

### Project deletion

Deleting a project must account for managed files, linked Notes, tasks, Calendar events, Chat history, and external bindings.

- The deleting command runs the same access check as a permanent page delete. Then it removes the project's Notes pages with their subtrees, databases, and folders in the same transaction.
- The cascading page project reference removes a page that a replica still files in a deleted project. A page whose project a device does not hold stores null instead, so a guest of a shared page keeps it until the owner's deletion arrives.
- The project's Calendar events stay, with a null project.
- Filesystem removal is never an automatic foreign-key cascade. After the delete commits, the deleting device removes the managed browser artifact files of the project's Chat. The sync asset sweep handles attachment files, and the managed working folder stays on disk.
- A task's section and status are cascading foreign keys, so deleting either row removes its tasks on every replica. Commands still refuse to delete a status or priority that a task uses, and soft delete it otherwise.
