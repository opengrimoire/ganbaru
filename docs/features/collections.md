# Shared collection views

Status: Implemented for the shared surfaces below.

Notes databases and Projects use one collection component family. A change to shared rows, cells, resize handles, view buttons, floating panels, cards, inline creation, or Kanban interaction applies to both features. Each feature passes its own properties and actions to the shared components. One implementation keeps the interaction and visual rules of the two features from drifting apart.

## Domain boundaries

The shared UI does not import either feature's stores, call native commands, or own persisted data. Notes pages and properties stay Notes data. Projects tasks, statuses, priorities, scheduling, selection, and bulk actions stay Projects data.

- Each feature supplies only the operations it supports. Shared components never infer unsupported property operations or show controls that cannot be saved safely.
- Each feature owns its complete-result calculations and conditional rules. Neither derives totals from a partially loaded row window.
- Projects Calendar renders canonical Calendar events and task scheduling. Notes Calendar renders date properties. Their scheduling semantics stay distinct.
- Timeline and Gantt keep their own domain renderers.

## Tables

Rows share spacing, cell frames, focus treatment, and resize handles. Pointer and keyboard both resize columns. A failed width save restores the canonical width and shows the error. Notes stores widths in its saved database view. Projects keeps its own column sizing, automatic fit, task selection, subtasks, and grouped ordering.

A column without a saved width fits its full header name and icon, up to a cap, so longer words in any language do not truncate it. Beyond that, the two features fit columns differently:

- Projects built-in columns fit every value their cells can show from the project configuration and formats, such as each status and the widest month. Editing tasks never resizes them.
- The Projects Name column keeps one default width whatever the titles.
- Projects custom field columns fit their current values, up to a cap per column.
- Notes columns keep a fixed default, because document tables hold free-form values.

### Rows and selection

Each row starts with a selection checkbox and an expand control, outside the table content. All rows share one row height. Only wrapped columns grow taller.

- Selecting rows shows a floating toolbar above the header, so the rows never shift.
- The toolbar holds the count and one control per property the feature can set on every selected row. A control marks a value that all selected rows share and starts empty when they differ.
- The toolbar also holds the trash or archive action and a menu with more actions and Clear selection.
- Escape clears the selection unless a field or menu owns the key. A press outside the collection also clears it, unless it lands on a menu or a modal dialog is open.

Rows with nested rows start expanded. Every expanded row ends with an add row for a nested row, so expanding a row without nested rows shows only that add row. The name cell's Open button opens the row in detail.

### Columns

Columns other than the leading title or name column reorder by dragging the header with a mouse or pen. Escape cancels the drag, and a failed save restores the saved order with an error. While the table is scrolled, a frozen header reorders only among the frozen columns. Touch and keyboard users move columns with the column menu's move actions.

Column headers show the property's own icon, or else the icon of its value type. Both features share one icon per property kind. Property icons are Lucide icons only. Each feature has a General setting that shows these header icons. It is on by default.

A header opens one shared column menu by click or right click. The menu offers rename and icon change, then the property, query, display, placement, and duplication actions the feature supports. A rejected rename or icon change keeps the menu open and shows the error. Built-in Projects columns cannot be renamed or given an icon.

Properties are created directly on the table, from the trailing "+" control or the column menu's insert actions:

- A draft header appears where the new column will go, with an icon, an optional name, and a searchable type grid.
- A blank name falls back to a unique name derived from the type.
- Choosing a type creates the property. A failed creation keeps the draft and shows the error. Escape or an outside click discards the draft.

The column menu's Edit property row appears only for types with settings, such as options, number or date formats, and relation targets. Every change there saves immediately. Delete property asks for confirmation, because it removes the property's values from every row. In Projects, Edit property covers custom field options and column formats. Project settings stay the place for full custom field configuration, and Projects has no type change.

### Inline creation

Inline creation differs by domain:

- Projects requires a task name before creating a task. A failed write keeps the draft.
- Notes creates a real blank page immediately, because empty Notes titles are valid.
- Pending writes prevent duplicate submissions in both.

## Cards and Kanban

Boards share column widths, cards, inline creation per column, and secondary actions in a menu. Each feature gives menu actions to move cards between groups, so touch and keyboard users never need to drag.

The shared board owns drag state, drop feedback, pending state, and error feedback, and ignores unrelated external drags.

- Projects supplies status writes and manual ordering. Sorted views permit group changes but not reordering within a column.
- Notes supplies its validated grouping-property writes and does not invent manual order.
- A failed write leaves the card in its canonical position.
- Gallery and Notes Calendar use the same card and action components.

## View controls and panels

Both features share view buttons and compact floating settings panels anchored to the toolbar control that opens them. The collection stays visible and interactive while settings are open. Panels fit the viewport, scroll only when content exceeds the available height, and stay inside an owning page preview when there is one.

Settings panels are navigable pages. Each row shows an icon, label, and current value, and selecting a row opens its detail page in the same popover. Back keeps drafts. Escape closes the innermost layer first. Explicit dismissal returns focus to the control that opened the panel. Touch layouts use larger targets than pointer menus.

A floating menu row that leads to more options opens a submenu beside the row instead of replacing the menu. The submenu flips side or opens below the row when there is no room. Only one sibling submenu is open at a time. ArrowRight enters a submenu, and ArrowLeft or Escape returns to the row. Touch opens submenus by tap only.

Panels, column headers, and cell values share one collection text size. It derives from the Notes paragraph size and is slightly smaller, so dense tables stay compact. Secondary captions, such as field labels and counts, stay smaller.
