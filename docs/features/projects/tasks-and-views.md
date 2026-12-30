# Project tasks and views

This document describes the task model and the views that show tasks. Every view reads the same canonical tasks and changes only their presentation.

## Task model

A task has a project, section, optional parent task, title, description, status, priority, type, estimate, dates, milestone state, blocker reason, dependencies, tags, custom values, archive state, assignees, and reviewers.

### Assignees and reviewers

A task can have several assignees. Each assignee is a person or a Chat agent.

- In a shared project, anyone with the task editing capability assigns active members.
- In a personal project, the only person assignee is the viewer, once they have a contact card.
- Agents are offered only after someone adds them to the project in Project settings. See [Agents](settings-and-scheduling.md#agents).
- Naming an agent records it and starts no work yet.
- A person who loses access, or an agent the project no longer offers, stays listed as unavailable until taken off. Neither can be added again.

One picker serves people and agents. History records each assignment with the person who made it.

Reviewers follow the same rules and use the same picker. A task can have several.

### Completion

A task is completed exactly while its status is in the done category. Done is the only terminal category.

- The completion time is set when the task becomes completed. Reopening clears it.
- Moving a status into or out of the done category completes or reopens every task in it.

Subtasks are normal tasks with a parent. Checklist items are lighter completion records owned by one task. Completing a parent never silently erases open child work.

### Creating tasks

The project header's add button opens task detail on an empty draft, from any view. Nothing is stored until the user submits the draft with a title. The created task then reports any of its parts that failed, such as a subtask or a tag. Closing a changed draft asks before discarding it.

An add row in the Tasks view creates the task in place and stays open for the next title.

## Sections and ordering

Sections give project-local organization. They can be created, renamed, reordered, collapsed, hidden, archived, and restored. Archiving a section never deletes its tasks.

Manual order matters only in views and groups that use it. Sorting or computed grouping never rewrites it. A move lands where the user asked even when other siblings are hidden. Custom fields and their options follow the same rule.

## Archive and restore

Archive is preferred to deletion when a task has history, scheduled blocks, dependencies, subtasks, Notes, or review context.

- Archiving a parent also archives its descendants, so active children never hide under an inactive parent. Restore does the same.
- Archived tasks stay reachable through explicit filters and history.

## Selection and bulk actions

Tasks and Kanban support multi-select with bulk status, priority, scheduling, archive, and restore. Bulk edits of dates and custom fields are not supported yet.

- A bulk change commits the whole selection at once, or nothing.
- Missing tasks or values that changed since selection reject the whole operation. The app never silently skips items.
- Archive and restore include descendants outside the loaded view.

## Header and views

On desktop, the header breadcrumb names the group, project, and open view. It switches and creates groups, projects, and views, manages groups and projects, and also lists projects shared with the viewer. In its project list, hovering a project shows the views of that project. In a view list, hovering a Notes or Chat view shows the pages and folders or the channels of that view, which open there. The open view's actions come next, and the project settings button ends the header in every view. Project settings rename, order, star, and remove views.

Only the Notes and Chat views have a sidebar: the Notes explorer and the channel rail. A project's pages and channels open inside these views. Closing a sidebar applies to that project only, until the window closes. Ctrl (Cmd on Apple) with a digit opens the project's views in the order of the breadcrumb's view list, which shows each shortcut. Each project's open view persists per device. On phones, the action row manages views. See [Android experience](../../platforms/android/experience.md).

### Project order and visibility

Groups and projects follow one global order: custom, name, last modified, or creation date. The user chooses it in Projects settings or in the group and project picker. Starred projects list first within their group.

In the custom order, the user drags groups and projects in the picker. Reordering does not change a project's last modified time.

Hidden and archived projects leave the project pickers. One eye button, shared by every project picker, lists them again. Projects settings list every hidden and archived project with Show or Restore.

## Project views

A new project starts with Overview (the Dashboard), Tasks, Notes, and Chat views. The add menu adds Kanban, Calendar, Gantt, and more copies of any task view, so a project can keep several Tasks views with different filters.

- Notes and Chat appear at most once per project. Two devices that add one at the same time keep both, and both open the same pages and channels.
- A view's context menu opens it in a new tab, renames, moves, stars, or removes it. Removal asks for confirmation.
- Starred views list first, and the rest keep their manual order.
- Removing a view removes its saved filters and presentation, but never tasks, Notes pages, or Chat channels.
- Other view types, such as an embedded web page, are planned.

Each task view autosaves its filters, sort, grouping, toggles, and columns. The task search text lasts only for the session.

Project settings hold only what applies to the whole project. Statuses, priorities, tags, and custom fields live in the settings of each task view. Tasks and Kanban offer sorting, only Tasks offers grouping and columns, and Gantt always orders by date.

## Tasks

Tasks shows grouped rows, configurable columns, inline editing, selection, and task creation. It uses the [shared collection components](../collections.md). Expanding a task lists its subtasks as indented rows. Subtasks have one level.

Columns can include status, dates, priority, assignee, reviewer, estimate, schedule, dependencies, and custom fields. Per Tasks view, users show, hide, reorder, resize, wrap, and freeze columns, and choose display formats. Display choices never change stored values, filters, or sorting.

Column headers insert, rename, and edit custom properties, and delete them with their values after confirmation. Built-in columns cannot be deleted.

Column calculations (count, filled, empty, and for numeric columns sum, average, minimum, maximum) run over every matching task, not just the loaded page.

Conditional row colors use ordered status or priority rules. The first matching rule tints the row.

Rows can group by status (the default), section, priority, due-date bucket, or scheduled state. Quick creation in a group fills in the group value only when it maps safely to a task field.

## Kanban

Kanban groups cards by status and supports creation, movement, selection, and compact task metadata.

- Moving a card changes its status through the same validation as task detail.
- With manual sorting, cards can be reordered within a column. Other sorts allow status changes without rewriting manual order.
- Hidden or archived statuses never make tasks disappear without an explicit filter or recovery path.

## Calendar

The project Calendar view shows events linked to the project. It uses canonical Calendar events and task-event links, not a separate scheduling source of truth. Scheduling follows [Settings and scheduling](settings-and-scheduling.md#scheduling-tasks).

## Gantt

Gantt draws dated tasks and milestones on a proportional timeline with sections, today, overdue, blocked, done, dependencies, and finish-to-start conflict signals. Dragging and resizing propose date changes. Dependency repair follows [Dependency date proposals](settings-and-scheduling.md#dependency-date-proposals).

## Dashboard

Status: Implemented.

Dashboard is an interactive analytics view of the matched tasks. Database aggregates compute it, so it stays exact for a project of any size. It honors the active filters and archive visibility. It shows:

- Completion by status, open tasks with their seven-day trend, tasks done in the last seven days against the weekly average, and overdue and soon-due work.
- The median and 85th percentile time from creation to done.
- Cumulative scope and done over a chosen span, with a projection of when open work ends at the recent pace.
- Done, open, and overdue work per status, priority, person, tag, or type.
- A needs attention list: overdue, blocked, stalled (no status change in two weeks), and unscheduled tasks due this week.
- A five-week calendar of due tasks and milestones.
- How long each completed task took.

Clicking a value narrows the rest of the dashboard to it. Narrowings are temporary and never saved with the view.

Focus time is personal, so it stays out of the project dashboard, which teammates see together. Dashboard figures are planning signals. They never become productivity scores, rankings, or automatic judgments.

## Task detail

Task detail is a focused editor available from every view. It edits a local draft, and closing with unsaved changes asks before discarding. Links to Calendar, Notes, Chat, files, and dependencies stay explicit and navigable.

Start and due dates can each carry a reminder with the same offsets as Notes dates. The desktop delivers reminders while the app runs and does not replay them after the app was closed.

### Copying and moving tasks

Status: Implemented.

A task never leaves the space it was created in. To move a task to another project, the user copies it there. Copying needs edit access to both the original and the destination.

- The copy keeps the task's fields, checklist, open subtasks, and tags matched by name.
- The copy keeps the assignees and reviewers that the destination allows.
- The copy lands in the chosen section and status, or else in the first open section and a status of the same category.
- Custom field values, dependencies, Calendar links, and history stay with the original.
- A copy into a shared project leaves its reminders behind.

Moving a top-level task from task detail first names who gains and who loses the task. It says that comments and activity stay behind. The app archives the original only after the copy commits, and a failed archive retries without copying again.

## Accessibility and touch

All views give keyboard routes for navigation, creation, editing, selection, bulk action, movement, and opening task detail. Drag always has a keyboard or menu alternative, such as the Kanban card menu. Touch layouts pan wide Tasks and Gantt surfaces in two axes and never hide critical actions behind hover.
