# Project tasks and views

## Task model

A task has stable identity, project, section, optional parent task, title, description, status, priority, type, estimate, start and due dates with optional times, target end date, milestone state, blocker reason, dependencies, tags, custom values, archive state, assignees, reviewers, and timestamps.

A task can have several assignees, each a person or a Chat agent. In a shared project anyone with the task editing capability assigns active members, and in a personal project the only person assignee is the viewer, once they have a contact card. Agents follow the Chat rules for the project: a personal project offers the viewer's agents that are not archived, and a shared project offers only the agents its active members published into the space, so every member sees the same ones; naming an agent records it and starts no work yet. Someone who loses access stays listed as a former member, and an agent the project no longer offers stays listed as no longer available, until taken off, and neither can be added again. The task detail, the List view assignee column, and each board card show the assignees as one avatar stack of people and agents in the order they were named, which opens the same picker, a menu on desktop and a bottom sheet on phones, with agents grouped after the people. History records each assignment with the person who made it, and the task activity and the project dashboard name that person or agent. Reviewers follow the same rules: a task can have several, picked from the same people and agents, shown in the task detail and the List view reviewer column with the same picker, and on a board card once a task has one; history records each change.

A task is completed exactly while its status is in the done category, which is the only terminal category. Its completion time is set when it becomes completed, kept across later edits while it stays completed, and cleared when it reopens; changing a status into or out of the done category completes or reopens every task in it. A checked checklist item likewise keeps the time it was first checked.

Subtasks are normal tasks with a parent. Checklist items are lighter completion records owned by one task. A parent and its descendants keep explicit states; completing a parent does not silently erase open child work.

The project header's add button opens task detail on an empty draft in the default section and status from any view. The draft offers the same sections as an existing task, but nothing is persisted until it is submitted with a title: the task is created first, then its checklist, subtasks, parent, tags, dependencies, scheduled blocks, and custom values are written against it, and any that fail are reported on the created task. Closing a changed draft asks before discarding it. Adding a task from an add row in the List view creates it in place without opening task detail, and keeps the add row open for the next title.

## Sections and ordering

Sections provide project-local organization. They can be created, renamed, reordered, collapsed, hidden, archived, and restored. Archiving a section never deletes its tasks.

Manual order is meaningful only in views and groups that use it; sorting or computed grouping never rewrites it. Moves are computed against the complete sibling order in native storage, not only the loaded view, so a move lands where the user asked even when other siblings are hidden. Custom fields and their options follow the same rule. Moves are atomic and retry-safe.

## Archive and restore

Archive is preferred to deletion when a task has history, scheduled blocks, dependencies, subtasks, Notes, or review context. Archiving a parent also archives its descendants, so active children never hide under an inactive parent, and restore follows the same closure. Archive and restore go only through the bulk task change, so a task edit never changes archive state. Archived tasks remain reachable through explicit filters and history.

## Selection and bulk actions

List and Kanban support multi-select with bulk status, priority, scheduling, archive, and restore from the shared selection toolbar. Bulk edits of dates and custom fields are not supported yet. A bulk change commits the complete accepted selection and its history atomically. Missing tasks, mixed projects, or values that changed since selection reject the whole operation rather than silently skipping items. Archive and restore include descendants outside the loaded view, and a failed or uncertain response can be retried with the same operation identity.

## Header and sidebar

On desktop, the right side of the Projects header lists the selected project's views by name, like the Calendar day spans, followed by a plus button that adds a view and the project settings button; a divider separates them from the open view's own actions, such as filters, sort, and that view's settings. Hosted Notes and Chat show the same views, plus, and settings on the right of their header, before their own actions. The header breadcrumb switches groups and projects and owns their creation, and its group pane also lists projects shared with the viewer. When the view names no longer fit, the view's own actions give way first. The sidebar holds the open view's own sidebar content: Notes and Chat open the project's pages and channels with their usual Notes tree and channel rail, following the selected project, while task views have no sidebar content and keep only the button that collapses the sidebar to a rail. The full explorers and working-Markdown files stay in the Notes and Chat tabs. Hosted Notes follows the selected project and opens its first note, rather than keeping the Notes tab's last page from another project. The task search opens with its shortcut. Ctrl (Cmd on Apple) with a digit opens the selected project's views in header order from anywhere in the Projects tab, including while typing in a hosted view, so plain digits stay with the open view, such as the Calendar view's day spans. On desktop, the Calendar view shows its navigation and span controls in the header row while they fit there, and in their own row otherwise. The collapsed sidebar and each project's open view persist per device. On phones, the action row switches, adds, and manages views, and Notes and Chat views also open inside the Projects tab; see [Android experience](../../platforms/android/experience.md).

Groups and projects follow one global order, chosen in Projects settings or from the order button of the group and project picker: custom, name (A to Z or Z to A), last modified, or creation date (newest or oldest first). Starred projects list first within their group. The order is a group-wide choice, so project settings do not override it. In the custom order, a mouse or pen drags groups and projects in the picker, and a touch drags them after a stationary hold so a swipe still scrolls; a drag stays among projects with the same starred state. The custom order is stored in the vault and reordering does not change a project's last modified time.

Hidden and archived projects leave the project pickers. One eye button, shared by every group and project picker in Projects, Notes, and Chat, lists them again with a muted hidden or archived icon. This eye, and the archived-note and archived-channel eyes in the Notes and Chat pickers, stay on in the vault config until the user turns them off. Projects settings list every hidden and archived project with Show or Restore, so they stay recoverable without the eye button.

## Project views

Views are the named entries on the right of the Projects header. A new project starts with Overview (the Dashboard), List, Notes, and Chat; Kanban, Calendar, Gantt, and further copies of any task view are added from the plus menu, so a project can keep several Lists with different filters. Notes and Chat appear at most once per project and are unavailable in the menu while present. Two devices that add one at the same time keep both, and both open the same pages and channels. A view's context menu opens it in a new tab, renames it, moves it left or right, stars it, and removes it after confirmation. Starred views list first, and the rest keep their manual order; a move stays among views with the same starred state. The icon always follows the view type, and a blank name restores the type's label. Removing a view removes its saved filters and presentation but never tasks, Notes pages, or Chat channels. Other view types, such as an embedded web page, are planned.

Each task view autosaves its filters, sort, grouping, archived task and inactive section toggles, Calendar span, and List columns and presentation, so returning to the view restores them. The task search text lasts only for the session.

Project settings hold only what applies to the whole project: identity, members, working folders, and event defaults, along with favoriting and deleting the project. Task structure shared by the task views (statuses, priorities, tags, and custom fields) lives in the settings button of each task view. Toolbar actions follow what the view honors: every task view offers filters and task settings, List and Kanban offer sorting, and only List offers grouping and columns. Gantt always orders by date. A configuration panel the new view does not offer closes when the view changes.

## List

List shows section or computed groups, configurable columns, inline editing, selection, task creation, and horizontal access to wide schemas. It uses the [shared collection components](../collections.md); task property editors, section controls, subtasks, selection, and manual ordering stay project-specific.

Expanding a task lists its subtasks as indented rows with the same columns, followed by an add-subtask row that creates a subtask in the parent's section with the default status. Subtasks have one level, so their rows have no chevron, and they are not dragged in the list. Expansion lasts for the session.

Columns can include status, dates, priority, assignee, reviewer, estimate, schedule, dependencies, tags, and custom fields. Per List view, users can show, hide, reorder (by dragging a header or from its menu), resize, wrap, and freeze columns, and choose display formats (date style, time style, number grouping or percent). Display choices never change stored values, query predicates, or sorting.

Column headers can insert a custom property beside the current column, rename it, change its icon, edit its options, and delete it after confirmation together with its values. Status, priority, due, and scheduled columns can also group the list. Built-in columns keep their fixed names and icons and cannot be deleted. Duplicating a property creates a new schema with fresh option identities and no copied values.

Column calculations (count, filled, empty, and for numeric columns sum, average, minimum, maximum) run over every task matched by the native query, not just the loaded page. Calculations never show totals from an older filter.

Conditional row colors use ordered project-local status or priority rules; the first matching rule tints the row.

Rows can group by status (the default), section, priority, due-date bucket, or scheduled state. Computed groups are projections over the same tasks, and quick creation pre-fills a group value only when it maps safely to a canonical field.

## Kanban

Kanban groups cards by status and supports creation, movement, selection, and compact task metadata. Moving a card changes its status through the same validation as task detail. With manual sorting, cards can be reordered within a column; other sorts permit status changes without rewriting manual order. Card menus offer movement so drag is never required. A rejected move keeps the previous canonical position.

Hidden or archived statuses never make tasks disappear without an explicit filter or recovery path.

## Calendar

The project Calendar view shows events linked to the project. It reuses canonical Calendar events and task-event links rather than keeping a separate scheduling source of truth. Scheduling follows [Settings and scheduling](settings-and-scheduling.md#scheduling-tasks).

## Gantt

Gantt renders dated tasks and milestones on a proportional timeline with sections, today, overdue, blocked, done, dependencies, and finish-to-start conflict signals. Dragging and resizing propose date changes, and dependency repair follows [Dependency date proposals](settings-and-scheduling.md#dependency-date-proposals).

## Dashboard

Dashboard is an interactive analytics view of the matched tasks, computed by database aggregates so it stays exact for a project of any size and honors the active data filters and archive visibility. A row of indicators shows completion by status, open tasks with their seven-day change and trend, tasks done in the last seven days against the weekly average, overdue and soon-due work, and the median and 85th percentile time from creation to done with their spread. Focus time is personal and stays out of the project dashboard, which teammates see together. A progress chart shows cumulative scope and done over a chosen span, projecting when open work ends when the recent pace would finish it. A breakdown by status, priority, person, tag, or type shows done, open, and overdue work per value; clicking a value there or in the status bar narrows every other part of the dashboard to it, several dimensions combine, and these narrowings are temporary and never saved with the view. A needs attention list groups overdue, blocked, stalled (no status change in two weeks), and unscheduled tasks due this week; a five-week due calendar marks due tasks and milestones per day and lists the chosen day's tasks; and a scatter of completed tasks shows how long each took. Charts show exact values on hover and through the keyboard, and tasks open their detail. On desktop the dashboard fits the pane without page scrolling when there is room; narrow or short panes stack into one scrolling column. These are planning signals; they never become productivity scores, rankings, or automatic judgments. Current state: implemented.

## Task detail

Task detail is a focused editor available from every view. It edits a local draft, shows content (description, checklists, subtasks, dependencies, scheduled blocks, activity) beside an always-visible property column, and stacks them on narrow layouts. Unsaved closure uses the shared discard flow. Links to Calendar, Notes, Chat, files, and dependencies remain explicit and navigable. Start and due dates can each carry a reminder with the same offsets as Notes dates; reminders are delivered on desktop while the app runs, are not replayed after the app was closed, and opening one selects the task's project.

A task can be copied into another project, which is how a task moves between projects, since it never leaves the space it was created in. The copy keeps the task's fields, checklist, tags matched by name, the assignees and reviewers, people or agents, the destination allows, and its open subtasks, and lands in the chosen section and status or in the first open section and the first live status of the same category; custom field values, dependencies, Calendar links, and history stay with the original, and a copy into a shared project leaves its reminders behind. Copying needs edit access to both the original and the destination. Moving a top-level task from task detail names who gains and who loses the task, that comments and activity stay behind, and which assignees and reviewers the destination drops, then archives the original only after the copy commits; a failed archive retries alone without copying again. Current state: implemented.

## Accessibility and touch

All views provide keyboard routes for navigation, creation, editing, selection, bulk action, movement, and opening task detail. Drag always has a keyboard or menu alternative. Touch layouts use native two-axis panning for wide List and Gantt surfaces and never hide critical actions behind hover.
