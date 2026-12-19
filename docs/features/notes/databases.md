# Notes databases

Status: implemented with bounded action limits. Real desktop and Android visual and touch acceptance remains pending.

Local databases are structured views over Notes row pages. They follow useful public Notion concepts but are an independent local SQLite implementation. Hosted permissions, arbitrary automation, and AI autofill need separate product contracts, so no inactive menu action exposes them.

## Design direction

Database controls use progressive disclosure: rows and values are the primary content, and controls stay compact. Menus act on the item that opened them, and colors show status and active query state. Touch layouts get larger targets, and pointer layouts keep their compact spacing. Notion's [views, filters, and sorts](https://www.notion.com/help/views-filters-and-sorts) and [table](https://www.notion.com/help/tables) controls are product references, not features to copy.

Notes and Projects share [collection components and visual rules](../collections.md). Shared components own presentation and interaction. Each domain adapter owns schema, persistence, query semantics, and record mutation.

## Data model

A child database creates four things in one transaction: a database shell, one canonical data source, an initial table view, and a visible `child_database` block. A linked database view creates another shell and view over the same data source. It does not duplicate rows or schema. Each view owns its presentation: filters, sorts, visible properties, grouping, date range, and row-open mode. A view is never a separate source of row data.

A shell can create more owned sources, or attach an existing local source through a new table view. The Source page in view settings lists other local sources with their location (project group, project, folders, and pages), so similarly named sources stay distinct. Attached sources share properties, row pages, and templates with their owner, and keep independent view presentation.

- The active saved view decides which source the layout, New, templates, and property actions use.
- A single owned source follows the shell title. When a shell owns several sources, each keeps its own name.
- Renaming a linked database never renames shared sources.

A schema update contains property definitions only. It reconciles every referencing view in the same transaction:

- Surviving order, visibility, widths, and query priorities stay.
- New properties enter table views.
- Deleted or incompatible properties leave presentation, queries, grouping, and date or cover selections.

So a schema edit cannot restore an older view configuration that was captured when the editor opened.

Imported title-only child databases stay visible as preservation placeholders until the user connects them to local data.

## Views and presentation

A database block renders its current view inline. A new database starts with one table view, an empty title, and a row creation line. Database controls are separate from document block selection. Database links and mentions open a full-width database surface, and its breadcrumb continues through the containing note.

Saved views use six layouts: table, board, gallery, list, calendar, and timeline. Chart, dashboard, map, form, and feed views are not implemented. The view menu opens from the active tab, a right click, or a long press on touch. It offers rename, display as, view settings, source, copy link, open as full page, duplicate, and delete with confirmation. Display as (text and icon, text only, or icon only) is a personal choice kept in folder-local config, not in the shared view.

The last view cannot be removed, and a data source keeps a table view for property editing. The toolbar shows a few tabs and an overflow button. It opens a views panel with search, view menus, New view, and New data source. Users reorder views by drag or with the arrow keys on a row handle. The shell stores the order, and the editing lock blocks reordering.

- **Settings:** a popover shows setting summaries, with detail pages for layout, property visibility, filters, sorts, grouping, templates, and transfer.
- **Property headers:** edit, rename, change icon, change type, insert left or right, duplicate, delete, filter, sort, hide, move, resize, wrap, freeze, format, and calculate. A type change converts existing values in the same transaction. A duplicate has empty values and fresh property and option identities. A duplicated reciprocal relation becomes one-way, so it cannot take over the original's reciprocal. The title property stays first and visible, and it cannot be converted, duplicated, or deleted. A title cell has an Open button that opens the row.
- **Query strip:** every layout shows active filters and ordered sorts below the toolbar. The strip edits the same saved query as view settings.
- **Grouping:** select, status, multi-select, checkbox, people, relation, and date properties. Group order, collapse, and empty-group hiding belong to the saved view. Counts cover the complete filtered source. A multi-valued row appears in each distinct matching group and counts once per group.
- **Formatting:** date and number formats change display only, never canonical values. Date editing offers explicit start, end, and time zone. Changing only the start keeps the existing end and zone.
- **Date reminders:** a date value can remind before its start, with the same offsets as date mentions (see [links and collaboration](links-and-collaboration.md)). The reminder belongs to the row value and follows its start. It stops when the property is deleted or stops being a date. Reminders treat times as floating wall times in the device zone and ignore the stored time zone.
- **Wrap and freeze:** saved per view. Narrow viewports reduce the effective frozen prefix but keep the saved boundary.
- **Calculations:** footers summarize the complete filtered source and each group, independent of the loaded window. Empty means null, blank text, or an empty array. Zero and false are populated. A sum of empty input is zero. Average, minimum, maximum, and percent checked of empty input have no result. Unique counts use canonical identities. Results are derivative and never stored.
- **Conditional colors:** ordered row or property color rules use the same typed predicates as filters. The first matching rule per target wins, and a cell rule overrides a row tint. Colors are presentation only.

The **editing lock** is a reversible setting per shell, and a linked shell has its own. It blocks view, source, schema, and query changes. Row creation and editing stay available. The lock protects against accidental layout edits and is not an access-control boundary. Native commands enforce it.

## Loading and session cache

An inline database shows one placeholder until its view metadata and first row window are ready, so its name, tabs, and rows appear together. Previously loaded rows stay visible during background refreshes.

A process-local session keeps recent row windows, view lists, templates, selected views, and scroll positions while Notes is not on screen. When the data is current, returning renders without another SQLite read.

- The session holds at most 32 resources within a 4 MiB budget of serialized data, and evicts the least recently used entries.
- It keeps no inactive DOM.
- Successful Notes mutations, imports, and history restores invalidate it conservatively across the vault. Other desktop windows publish invalidations.
- A stale response cannot become current, and switching vaults clears the session.
- Tables defer automatic refresh while a text cell has focus, so a refresh cannot replace active typing.

## Creation and saving

Selecting `/database` reserves the inline surface immediately. A failed creation stays in the editor's retryable write queue with the same identities. The slash query never becomes the title. Converting existing text into a database keeps that text as the title.

New row creation reserves a blank row and focuses its title without waiting for a name. The next New line stays usable while earlier rows save. A failed creation shows Retry on the row and reuses the reserved page ID. Before it reports a failure, it checks for an already committed page, so retries never duplicate rows. Templates accept a reserved page ID for the same reason. Save feedback appears beside the database title, and only for slow saves.

## Copy, paste, and removal

Copying an embedded database gives other applications its title and local link. Rich paste in the same vault creates an independent database with new sources, schemas, views, rows, row bodies, nested content, and templates. It then offers Dismiss or Paste and sync. Paste and sync replaces the copy with a linked view of the original.

- References inside the copied graph, including self-relations, point to the new identities. References to unrelated data stay external.
- Pasting a database into one of its own rows cannot expand recursively.
- Pasting a local database URL offers an inline mention, a linked view, or a plain URL.
- None of these choices load source rows until a copy or display needs them.

Copying a cut block includes only objects that were live before the cut. Identity-preserving paste moves the cut graph to the destination with its identities, and rejects destinations inside its own row graph.

Deleting a database, or a selection that contains one, asks for confirmation. The confirmation names the owned sources whose pages move to Trash. Removing a linked view has a separate confirmation and keeps shared data. Undo and restore recover the owned graph, and keep items that were already trashed one by one in Trash. Database blocks do not convert into unrelated block types.

## Row pages and sub-items

Every row is a normal Notes page with its data source as parent. Its property values match the schema, and it has an ordinary page body. Rows open as full pages or previews and use the same editor, history, comments, links, assets, and Trash behavior as other pages. They stay out of the ordinary project root because the database view owns their navigation, but search, links, and history include them.

A row page lists its properties under the title, and the user edits each value in place. Values save immediately.

- Date values open the shared date picker, with start, optional end, time, and time zone.
- Typing a new select or multi-select name in the option list creates that option. Status options are created in the property menu, because each belongs to a group.
- Each property has a row page visibility (Always show, Hide when empty, Always hide) and a row page order. The source stores both, so every row page of the source has the same arrangement. Hidden properties fold under "N more properties".
- A property name opens the same property menu as a table header, plus visibility and order actions. Properties also reorder by drag or by the arrow keys on their grip.
- The editing lock protects names, types, visibility, order, and new properties. Values, relations, and sub-items stay editable under the lock.
- Relation values use a "Link or create a page" picker. It searches the target source and can create a page there with the typed title.

The Relations section shows the row's parent item and its sub-items when they exist, and uses the same picker. Without them, it shows only Add sub-items.

- Add sub-items links existing rows of the same source or creates new ones. Its picker leaves out the row, its ancestors, and its current sub-items. It is disabled when the row is at the depth limit.
- Set parent item chooses the parent with the same picker. That picker leaves out the row, its current parent, and its current sub-items. The native save rejects a deeper descendant as a cycle.
- On pointer devices, Set parent item appears while the section is hovered or focused. On touch it stays visible.

Table rows support sub-items within one source:

- A parent must be an active row in the same source. Native commands reject self-parenting, cycles, and depths over 32.
- Filtered or unloaded parents do not hide matching children, and child counts cover the complete source.
- Rows use the shared collection checkbox, expand chevron, and add row from [Collections](../collections.md).
- Collapsing a row with sub-items is saved per view, up to 500 collapsed rows. Opening a row without sub-items, or opening a collapsed row in a locked view, lasts only for the session.
- Trashing or archiving a parent shows its active children at the top level and keeps the relationship.
- Copies, duplication, graph export, and project history remap and validate these relationships before commit.

The selection toolbar acts on selected rows:

- It sets any visible editable property on every selected row in one all-or-nothing request of up to 1000 rows. The title, files, people, and computed values are excluded. List values such as multi-select and relations replace each row's value.
- Its trash button or the Delete key trashes the selected rows.
- Its menu duplicates rows and moves them to the top level. For a single selected row, it opens the row or moves it under another row.
- Duplicating a row copies its sub-items, so a selected descendant of a selected row is not copied twice.

## Properties

Supported types are title, rich text, text, number, select, multi-select, status, date, checkbox, URL, email, phone, files, people, place, created and edited metadata, unique ID, relation, rollup, formula, and button.

- The title cannot be hidden, deleted, or converted.
- Select-like properties own stable option identities, labels, colors, and status groups.
- System metadata and computed values are read-only.

A People value lists people and agents by id, and people outside the vault by a typed name. Every layout and the row page edit it with the same people picker as task assignees. The candidates depend on where the page lives:

- A personal page offers the viewer and their agents.
- A shared page offers its active members and the agents published to its space.
- A page inside a project offers that project's candidates.

Former members and agents that are no longer offered stay listed as unavailable until the user removes them. Names come from the current contact, member, or agent label wherever a value shows, sorts, filters, groups, or exports. Imported entries keep their imported name. Bulk edits do not set People values.

Between your devices, each property, option, and cell value merges separately. Edits to different properties or cells survive, and so do options added to one property on two devices. When two devices give properties the same name, both stay, and the later one by id shows as `Name (id)` until renamed.

A cell can be written on one device while another device changes the property type. The cell keeps its written value and shows a mismatch until it is edited. Filters, sorts, and reminders treat a mismatched cell as empty. The mismatch shows in table cells and on the row page, which board, list, and gallery views open. It offers two actions:

- **Convert** converts the value to the current type, or to its empty value when the type cannot represent it. It warns first when the value would be lost.
- **Discard** clears the value after a confirmation.

The next edit also stores the current type.

## Layouts

- **Table:** inline cell editing, keyboard navigation, column order and width (one saved update per resize gesture), visible and hidden columns, sub-items, and full-page or preview opening.
- **Board:** groups by a compatible property and shares Kanban columns, cards, and inline creation with Projects. Card menus give keyboard and touch move actions. Dragging writes only when the grouping property has a safe local representation. Read-only or ambiguous types disable drag writes. Column counts come from the backend.
- **Gallery:** responsive cards with a page cover, a preview from a files property, or no image. Missing media is an explicit card state.
- **List:** compact rows with optional grouping. Grouping never changes page hierarchy.
- **Calendar:** month view over a date property. Ranges appear on every covered day, and creating from a day prefills the date. It does not create Ganbaru Calendar events.
- **Timeline:** a bounded range over a date property. Its resize controls write the same canonical date as table cells.

## Relations, rollups, and formulas

A relation targets one data source. Its link rows for validation, backlinks, and reads are rebuildable projections. Targets outside the configured source are rejected. An inverse relation synchronizes only when its schema is valid. Relation text uses the target title, or the row ID when there is no title.

Rollups compute from current related rows and may use a rebuildable cache. They are never stored as row values. Unsupported combinations and computed-property cycles are rejected.

Formulas are bounded expressions that a checked Rust engine evaluates. They support literals, property reads, arithmetic, comparison, boolean logic, conditionals, and text and numeric helpers. They never use JavaScript evaluation. Unknown properties, cycles, type errors, and runtime failures produce typed errors, and results are read-only. Parsing refuses expressions nested more than 64 levels deep in parentheses, unary operators, or call arguments, so hostile formulas cannot exhaust the stack.

## Templates and buttons

Database item templates belong to one data source. Creating a template starts from an existing row and snapshots its editable properties and body. Applying a template creates a new row with fresh block IDs and maps properties against the current schema. One template can be the default, and blank creation stays available. Editing or deleting templates never changes existing rows.

Button properties are typed local row actions, not automation blobs. The implemented action updates a configured property on the current row, optionally with confirmation. It reloads the current schema and row state first. Broad edits, deletion, webhooks, mail, and third-party actions stay unavailable until they have explicit schemas and authority boundaries.

## Queries

All views apply filters and sorts before bounded row hydration, and page with stable cursors. A query allows ten predicates, eight nested AND/OR groups, three group levels, and five sorts with one sort per property. Conditions follow the property type: text matching, checkbox state, numeric comparison, and calendar-day or timestamp comparison. ISO dates compare days, and RFC 3339 values compare instants. Empty stays distinct from zero and unchecked.

Text matching ignores ASCII letter case only and applies no Unicode normalization. `%` and `_` are literal. Text made entirely of Unicode White_Space is empty (see the [schema contract](../../data/schema/notes-and-projects.md)). Queries, exports, and conditional colors share these rules.

Formula, rollup, and button values hydrate after the row query. So they cannot take part in filtering, counts, or pagination, and they are rejected as predicates. Relation titles, computed values, covers, and previews hydrate only for returned rows. The [data documentation](../../data/README.md) owns exact layout, query plans, and cache schema.
