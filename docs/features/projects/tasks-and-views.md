# Project tasks and views

This document describes the task model and the views that show tasks. Every view reads the same canonical tasks and changes only their presentation.

## Task model

A task has stable identity, project, section, optional parent task, title, description, status, priority, type, estimate, start and due dates with optional times, target end date, milestone state, blocker reason, dependencies, tags, custom values, archive state, assignees, reviewers, and timestamps.

### Assignees and reviewers

A task can have several assignees. Each assignee is a person or a Chat agent.

- In a shared project, anyone with the task editing capability assigns active members.
- In a personal project, the only person assignee is the viewer, once they have a contact card.
- Agents are offered only after someone adds them to the project in Project settings. See [Agents](settings-and-scheduling.md#agents).
- Naming an agent records it and starts no work yet.
- A person who loses access stays listed as a former member until taken off. An agent the project no longer offers stays listed as no longer available until taken off. Neither can be added again.

Task detail, the Tasks view, and board cards show the assignees in the order they were named, with one picker for people and agents. History records each assignment with the person who made it. The task activity and the project dashboard name that person or agent.

Reviewers follow the same rules and use the same picker. A task can have several. History records each change.

### Completion

A task is completed exactly while its status is in the done category. Done is the only terminal category.

- The completion time is set when the task becomes completed and kept while it stays completed. Reopening clears it.
- Moving a status into or out of the done category completes or reopens every task in it.
- A checked checklist item keeps the time it was first checked.

Subtasks are normal tasks with a parent. Checklist items are lighter completion records owned by one task. Completing a parent never silently erases open child work.

### Creating tasks

The project header's add button opens task detail on an empty draft in the default section and status, from any view. Nothing is stored until the user submits the draft with a title. The app then creates the task and writes its checklist, subtasks, parent, tags, dependencies, scheduled blocks, and custom values against it. The created task reports any of those that fail. Closing a changed draft asks before discarding it.

An add row in the Tasks view creates the task in place without opening task detail, and stays open for the next title.

## Sections and ordering

Sections give project-local organization. They can be created, renamed, reordered, collapsed, hidden, archived, and restored. Archiving a section never deletes its tasks.

Manual order matters only in views and groups that use it. Sorting or computed grouping never rewrites it. A move is computed against the complete sibling order in native storage, so it lands where the user asked even when other siblings are hidden. Custom fields and their options follow the same rule. Moves are atomic and retry-safe.

## Archive and restore

Archive is preferred to deletion when a task has history, scheduled blocks, dependencies, subtasks, Notes, or review context.

- Archiving a parent also archives its descendants, so active children never hide under an inactive parent. Restore follows the same closure.
- Archive and restore go only through the bulk task change, so a task edit never changes archive state.
- Archived tasks stay reachable through explicit filters and history.

## Selection and bulk actions

Tasks and Kanban support multi-select with bulk status, priority, scheduling, archive, and restore. Bulk edits of dates and custom fields are not supported yet.

- A bulk change commits the complete accepted selection and its history atomically.
- Missing tasks, mixed projects, or values that changed since selection reject the whole operation. The app never silently skips items.
- Archive and restore include descendants outside the loaded view.
- A failed or uncertain response can be retried with the same operation identity.

## Header and views

On desktop, the Projects header lists the selected project's views by name, then a button to add a view and the project settings button, then the open view's own actions. The Notes and Chat views show the same view list in their header. The header breadcrumb switches and creates groups and projects, and also lists projects shared with the viewer.

Only the Notes and Chat views have a sidebar: the Notes explorer and the channel rail. Task views fill the whole tab.

- A project's pages and channels open inside these views, from a row, the tab address field, or a page mention in Chat.
- The Notes view opens the project's first note unless a note of that project was asked for. It never keeps a page from another project.
- Ctrl (Cmd on Apple) with a digit opens the project's views in header order, even while typing in Notes or Chat. Plain digits stay with the open view.
- Each project's open view persists per device.
- On phones, the action row switches, adds, and manages views. See [Android experience](../../platforms/android/experience.md).

### Project order and visibility

Groups and projects follow one global order: custom, name (A to Z or Z to A), last modified, or creation date (newest or oldest first). The user chooses it in Projects settings or in the group and project picker. Project settings do not override it. Starred projects list first within their group.

In the custom order, the user drags groups and projects in the picker. Touch needs a stationary hold first, so a swipe still scrolls. A drag stays among projects with the same starred state. The vault stores the custom order, and reordering does not change a project's last modified time.

Hidden and archived projects leave the project pickers. One eye button, shared by every group and project picker in Projects, Notes, and Chat, lists them again. This eye, and the archived-note and archived-channel eyes of Notes and Chat, stay on in the vault config until the user turns them off. Projects settings list every hidden and archived project with Show or Restore, so they stay recoverable without the eye.

## Project views

A new project starts with Overview (the Dashboard), Tasks, Notes, and Chat views. The add menu adds Kanban, Calendar, Gantt, and more copies of any task view, so a project can keep several Tasks views with different filters.

- Notes and Chat appear at most once per project. Two devices that add one at the same time keep both, and both open the same pages and channels.
- A view's context menu opens it in a new tab, renames, moves, stars, or removes it. Removal asks for confirmation.
- Starred views list first, and the rest keep their manual order. A move stays among views with the same starred state.
- The icon always follows the view type. A blank name restores the type's label.
- Removing a view removes its saved filters and presentation, but never tasks, Notes pages, or Chat channels.
- Other view types, such as an embedded web page, are planned.

Each task view autosaves its filters, sort, grouping, archived task and inactive section toggles, Calendar span, and Tasks view columns and presentation. The task search text lasts only for the session.

Project settings hold only what applies to the whole project: identity, members, working folders, event defaults, favoriting, and deletion. Statuses, priorities, tags, and custom fields live in the settings of each task view. Every task view offers filters and task settings. Tasks and Kanban offer sorting. Only Tasks offers grouping and columns. Gantt always orders by date.

## Tasks

Tasks shows section or computed groups, configurable columns, inline editing, selection, task creation, and horizontal access to wide schemas. It uses the [shared collection components](../collections.md). Task property editors, section controls, subtasks, selection, and manual ordering stay project-specific.

Expanding a task lists its subtasks as indented rows, followed by a row that adds a subtask in the parent's section with the default status. Subtasks have one level and are not dragged in the list. Expansion lasts for the session.

Columns can include status, dates, priority, assignee, reviewer, estimate, schedule, dependencies, tags, and custom fields. Per Tasks view, users show, hide, reorder, resize, wrap, and freeze columns, and choose display formats. Display choices never change stored values, query predicates, or sorting.

Column headers insert a custom property beside the current column, rename it, change its icon, edit its options, and delete it with its values after confirmation.

- Status, priority, due, and scheduled columns can also group the list.
- Built-in columns keep their fixed names and icons and cannot be deleted.
- Duplicating a property creates a new schema with fresh option identities and no copied values.

Column calculations (count, filled, empty, and for numeric columns sum, average, minimum, maximum) run over every task the native query matches, not just the loaded page. They never show totals from an older filter.

Conditional row colors use ordered project-local status or priority rules. The first matching rule tints the row.

Rows can group by status (the default), section, priority, due-date bucket, or scheduled state. Computed groups are projections over the same tasks. Quick creation fills in a group value only when it maps safely to a canonical field.

## Kanban

Kanban groups cards by status and supports creation, movement, selection, and compact task metadata.

- Moving a card changes its status through the same validation as task detail.
- With manual sorting, cards can be reordered within a column. Other sorts permit status changes without rewriting manual order.
- A rejected move keeps the previous canonical position.
- Hidden or archived statuses never make tasks disappear without an explicit filter or recovery path.

## Calendar

The project Calendar view shows events linked to the project. It uses canonical Calendar events and task-event links, not a separate scheduling source of truth. Scheduling follows [Settings and scheduling](settings-and-scheduling.md#scheduling-tasks).

## Gantt

Gantt draws dated tasks and milestones on a proportional timeline with sections, today, overdue, blocked, done, dependencies, and finish-to-start conflict signals. Dragging and resizing propose date changes. Dependency repair follows [Dependency date proposals](settings-and-scheduling.md#dependency-date-proposals).

## Dashboard

Status: Implemented.

Dashboard is an interactive analytics view of the matched tasks. Database aggregates compute it, so it stays exact for a project of any size. It honors the active data filters and archive visibility. It shows:

- Completion by status, open tasks with their seven-day change and trend, tasks done in the last seven days against the weekly average, and overdue and soon-due work.
- The median and 85th percentile time from creation to done, with their spread.
- Cumulative scope and done over a chosen span, with a projection of when open work ends at the recent pace.
- Done, open, and overdue work per status, priority, person, tag, or type.
- A needs attention list: overdue, blocked, stalled (no status change in two weeks), and unscheduled tasks due this week.
- A five-week calendar of due tasks and milestones.
- How long each completed task took.

Clicking a value narrows the rest of the dashboard to it, and several narrowings combine. Narrowings are temporary and never saved with the view. Charts show exact values on hover and through the keyboard, and tasks open their detail.

Focus time is personal, so it stays out of the project dashboard, which teammates see together. Dashboard figures are planning signals. They never become productivity scores, rankings, or automatic judgments.

## Task detail

Task detail is a focused editor available from every view. It edits a local draft, and closing with unsaved changes uses the shared discard flow. Links to Calendar, Notes, Chat, files, and dependencies stay explicit and navigable.

Start and due dates can each carry a reminder with the same offsets as Notes dates. The desktop delivers reminders while the app runs and does not replay them after the app was closed. Opening a reminder selects the task's project.

### Copying and moving tasks

Status: Implemented.

A task never leaves the space it was created in. To move a task to another project, the user copies it there. Copying needs edit access to both the original and the destination.

- The copy keeps the task's fields, checklist, open subtasks, and tags matched by name.
- The copy keeps the assignees and reviewers, people or agents, that the destination allows.
- The copy lands in the chosen section and status, or else in the first open section and the first live status of the same category.
- Custom field values, dependencies, Calendar links, and history stay with the original.
- A copy into a shared project leaves its reminders behind.

Moving a top-level task from task detail first names who gains and who loses the task, says that comments and activity stay behind, and lists the assignees and reviewers the destination drops. The app archives the original only after the copy commits. A failed archive retries alone, without copying again.

## Accessibility and touch

All views give keyboard routes for navigation, creation, editing, selection, bulk action, movement, and opening task detail. Drag always has a keyboard or menu alternative, such as the Kanban card menu. Touch layouts use native two-axis panning for wide Tasks and Gantt surfaces and never hide critical actions behind hover.
