# Notes databases

Status: implemented with bounded action limits. Real desktop and Android visual and touch acceptance remains pending.

Local databases are structured views over Notes row pages. They follow useful public Notion concepts but are an independent local SQLite implementation. Hosted permissions, arbitrary automation, and AI autofill need separate product contracts, so no inactive menu action exposes them.

## Design direction

Database controls use progressive disclosure: rows and values are the primary content, and controls stay compact. Menus act on the item that opened them, and colors show status and active query state. Touch layouts get larger targets. Notion's [views, filters, and sorts](https://www.notion.com/help/views-filters-and-sorts) and [table](https://www.notion.com/help/tables) controls are product references, not features to copy.

Notes and Projects share [collection components and visual rules](../collections.md). Shared components own presentation and interaction. Each domain adapter owns schema, persistence, query semantics, and record mutation.

## Data model

A child database creates a database shell, one data source, an initial table view, and a visible `child_database` block in one transaction. A linked database view creates another shell and view over the same data source, without duplicating rows or schema. Each view owns its presentation: filters, sorts, visible properties, grouping, date range, and row-open mode. A view is never a separate source of row data.

A shell can create more owned sources, or attach an existing local source through a new table view. Attached sources share properties, row pages, and templates with their owner, and keep independent view presentation. The active saved view decides which source New, templates, and property actions use. Renaming a linked database never renames shared sources.

A schema edit reconciles every referencing view in the same transaction. Surviving view settings stay, new properties enter table views, and deleted or incompatible properties leave presentation and queries.

Imported title-only child databases stay visible as preservation placeholders until the user connects them to local data.

## Views and presentation

A database block renders its current view inline. A new database starts with one table view, an empty title, and a row creation line. Database links and mentions open a full-width database surface, and its breadcrumb continues through the containing note.

Saved views use six layouts: table, board, gallery, list, calendar, and timeline. Chart, dashboard, map, form, and feed views are not implemented. The view menu offers rename, display as, view settings, source, copy link, open as full page, duplicate, and delete with confirmation. Display as (text and icon, text only, or icon only) is a personal choice, not part of the shared view.

The last view cannot be removed, and a data source keeps a table view for property editing. When tabs overflow, a views panel offers search, view menus, New view, and New data source. Users reorder views by drag or by keyboard.

- **Property headers:** edit, rename, change type, insert, duplicate, delete, filter, sort, hide, move, resize, wrap, freeze, format, and calculate. A type change converts existing values in the same transaction. A duplicate has empty values and new identities. A duplicated reciprocal relation becomes one-way, so it cannot take over the original's reciprocal. The title property stays first and visible, and it cannot be converted, duplicated, or deleted.
- **Query strip:** every layout shows active filters and sorts below the toolbar. The strip edits the same saved query as view settings.
- **Grouping:** select, status, multi-select, checkbox, people, relation, and date properties. Group order, collapse, and empty-group hiding belong to the saved view. Counts cover the complete filtered source. A multi-valued row appears in each matching group.
- **Formatting:** date and number formats change display only, never stored values. Date editing offers explicit start, end, and time zone.
- **Date reminders:** a date value can remind before its start, with the same offsets as date mentions (see [links and collaboration](links-and-collaboration.md)). The reminder follows the value and stops when the property is deleted or stops being a date. Reminders treat times as floating wall times in the device zone and ignore the stored time zone.
- **Wrap and freeze:** saved per view. Narrow viewports reduce the frozen columns but keep the saved setting.
- **Calculations:** footers summarize the complete filtered source and each group, not only the loaded rows. Empty means null, blank text, or an empty array; zero and false count as values. Results are derived and never stored.
- **Conditional colors:** ordered row or property color rules use the same predicates as filters. The first matching rule per target wins, and a cell rule overrides a row tint.

The **editing lock** is a reversible setting per shell, and a linked shell has its own. It blocks view, source, schema, and query changes, but row creation and editing stay available. It protects against accidental layout edits and is not an access-control boundary.

## Loading and session cache

An inline database shows its name, tabs, and first rows together. A background refresh never replaces active typing in a cell. A bounded in-memory cache keeps recent database data while Notes is not on screen, so returning is instant. Notes changes invalidate it, and switching vaults clears it.

## Creation and saving

Selecting `/database` shows the database at once, and a failed creation stays retryable. Converting existing text into a database keeps that text as the title.

New row creation shows a blank row with its title focused at once, and the next New line stays usable while earlier rows save. A failed creation shows Retry on the row, and retries never duplicate rows. Save feedback appears beside the database title, only for slow saves.

## Copy, paste, and removal

Copying an embedded database gives other applications its title and local link. Rich paste in the same vault creates an independent database with new sources, schemas, views, rows, row bodies, and templates. It then offers Dismiss or Paste and sync. Paste and sync replaces the copy with a linked view of the original.

- References inside the copied graph, including self-relations, point to the new identities. References to unrelated data stay external.
- Pasting a database into one of its own rows cannot expand recursively.
- Pasting a local database URL offers an inline mention, a linked view, or a plain URL.

Pasting a cut database moves it with its identities, and refuses destinations inside its own row graph.

Deleting a database, or a selection that contains one, asks for confirmation that names the owned sources whose pages move to Trash. Removing a linked view has a separate confirmation and keeps shared data. Undo and restore recover the owned graph, and items trashed one by one before stay in Trash. Database blocks do not convert into other block types.

## Row pages and sub-items

Every row is a normal Notes page with its data source as parent. It has property values that match the schema and an ordinary page body. Rows open as full pages or previews, with the same editor, history, comments, links, assets, and Trash behavior as other pages. They stay out of the project root because the database view owns their navigation, but search, links, and history include them.

A row page lists its properties under the title, and the user edits each value in place. Values save immediately.

- Typing a new select or multi-select name creates that option. Status options are created in the property menu, because each belongs to a group.
- Each property has a row page visibility (Always show, Hide when empty, Always hide) and order. The source stores both, so every row page of the source looks the same. Hidden properties fold under "N more properties".
- A property name opens the same property menu as a table header.
- The editing lock protects property names, types, visibility, order, and new properties. Values, relations, and sub-items stay editable.
- Relation values use a "Link or create a page" picker that searches the target source and can create a page there.

The Relations section shows the row's parent item and sub-items. Add sub-items links existing rows of the same source or creates new ones, and Set parent item chooses the parent. The pickers leave out choices that would create a cycle.

Table rows support sub-items within one source:

- A parent must be an active row in the same source, with no cycles and at most 32 levels.
- Filtered or unloaded parents do not hide matching children, and child counts cover the complete source.
- Collapsed rows are saved per view, up to 500.
- Trashing or archiving a parent shows its active children at the top level and keeps the relationship.

The selection toolbar acts on selected rows:

- It sets one editable property on up to 1000 selected rows in one all-or-nothing request. The title, files, people, and computed values are excluded. List values such as multi-select and relations replace each row's value.
- It trashes, duplicates, or moves rows to the top level. For a single row, it opens the row or moves it under another row.
- Duplicating a row copies its sub-items, so a selected descendant of a selected row is not copied twice.

## Properties

Supported types are title, rich text, text, number, select, multi-select, status, date, checkbox, URL, email, phone, files, people, place, created and edited metadata, unique ID, relation, rollup, formula, and button.

- Select-like properties own stable option identities, labels, colors, and status groups.
- System metadata and computed values are read-only.

A People value lists people and agents by id, and people outside the vault by a typed name. Every layout and the row page edit it with the same people picker as task assignees. The candidates depend on where the page lives:

- A personal page offers the viewer and their agents.
- A shared page offers its active members and the agents published to its space.
- A page inside a project offers that project's candidates.

Former members and agents that are no longer offered stay listed as unavailable until the user removes them. Names come from the current contact, member, or agent label wherever a value shows, sorts, filters, groups, or exports. Imported entries keep their imported name.

Between your devices, each property, option, and cell value merges separately. Edits to different properties or cells survive, and so do options added to one property on two devices. When two devices give properties the same name, both stay, and the later one by id shows as `Name (id)` until renamed.

A cell can be written on one device while another device changes the property type. The cell keeps its written value and shows a mismatch until it is edited. Filters, sorts, and reminders treat a mismatched cell as empty. The mismatch offers two actions:

- **Convert** converts the value to the current type, or to its empty value when the type cannot represent it. It warns first when the value would be lost.
- **Discard** clears the value after a confirmation.

## Layouts

- **Table:** inline cell editing, keyboard navigation, column order and width, hidden columns, sub-items, and full-page or preview opening.
- **Board:** groups by a compatible property and shares Kanban columns, cards, and inline creation with Projects. Card menus give keyboard and touch move actions. Drag writes only when the grouping property has a safe local representation.
- **Gallery:** cards with a page cover, a preview from a files property, or no image. Missing media shows as such on the card.
- **List:** compact rows with optional grouping. Grouping never changes page hierarchy.
- **Calendar:** month view over a date property. Ranges appear on every covered day, and creating from a day prefills the date. It does not create Ganbaru Calendar events.
- **Timeline:** a bounded range over a date property. Resizing an item writes the same date as table cells.

## Relations, rollups, and formulas

A relation targets one data source, and targets outside it are rejected. An inverse relation synchronizes only when its schema is valid. Relation text uses the target title, or the row ID when there is no title.

Rollups compute from current related rows and are never stored as row values. Unsupported combinations and computed-property cycles are rejected.

Formulas are bounded expressions that a checked Rust engine evaluates, never JavaScript. They support literals, property reads, arithmetic, comparison, boolean logic, conditionals, and text and numeric helpers. Unknown properties, cycles, type errors, and runtime failures produce typed errors, and results are read-only. Expressions nested more than 64 levels deep are refused, so hostile formulas cannot exhaust the stack.

## Templates and buttons

Database item templates belong to one data source. A template starts from an existing row and snapshots its editable properties and body. Applying a template creates a new row and maps properties against the current schema. One template can be the default, and blank creation stays available. Editing or deleting templates never changes existing rows.

Button properties are typed local row actions, not automation blobs. The implemented action updates a configured property on the current row, optionally with confirmation. Broad edits, deletion, webhooks, mail, and third-party actions stay unavailable until they have explicit schemas and authority boundaries.

## Queries

All views apply filters and sorts in the query and load rows in bounded pages. A query allows ten predicates, eight nested AND/OR groups, three group levels, and five sorts with one sort per property. Conditions follow the property type. ISO dates compare days, and RFC 3339 values compare instants. Empty stays distinct from zero and unchecked.

Text matching ignores ASCII letter case only, and `%` and `_` are literal. Queries, exports, and conditional colors share the text rules in the [schema contract](../../data/schema/notes-and-projects.md#notes-databases).

Formula, rollup, and button values load after the row query. So they cannot take part in filtering, counts, or pagination, and they are rejected as predicates. The [data documentation](../../data/README.md) owns exact layout, query plans, and cache schema.
