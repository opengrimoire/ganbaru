# Projects

Status: Partial. Local planning, task views, scheduling, settings, dependencies, history, task assignees, and task reviewers are implemented. Sharing a whole project with contacts is implemented in source, with physical two-person acceptance pending ([Sharing a whole project](../collaboration/README.md#sharing-a-whole-project)). Guided planning and reports are planned.

Projects turns intentions into durable tasks, schedules, decisions, and reviewable work. It is a calm local planning surface that works without AI. It also gives Calendar, Notes, Chat, and Music their organizational context.

## Hierarchy

```text
Group
  Project
    Section
      Task
        Subtask
        Checklist item
```

- Groups organize projects. A project may also stand outside every group.
- Projects own settings, statuses, priorities, tags, custom fields, views, history, and optional working folders.
- Sections organize tasks without becoming task parents.
- Tasks can nest and can link to scheduled Calendar events.

Settings > Projects lists the groups with their project counts and renames or deletes them. Deleting a group keeps its projects with everything they own and moves them outside every group. Calendar events assigned to the group itself stay without a project.

Deleting a project from its project settings asks for confirmation, and the confirmation says how many notes go with it. The deletion removes the project's tasks, structure, views, Notes pages, and Chat history. Its Calendar events stay without a project, and its managed folder stays on disk.

## Current scope

| Capability | Status |
| --- | --- |
| Groups, projects, sections, tasks, subtasks, checklists, archive, and restore | Implemented |
| Dashboard, Tasks, Kanban, Calendar, and Gantt views | Implemented |
| Project views that can be added, renamed, reordered, and removed, with autosaved filters per view | Implemented |
| Embedded web page views | Planned |
| Filters, sorting, grouping, selection, bulk actions, and custom columns | Implemented |
| Project defaults, statuses, priorities, tags, custom fields, and pictures | Implemented |
| User-defined project templates | Planned |
| Task scheduling and task-event links | Implemented |
| Focus and break playlist defaults | Implemented |
| Task dependencies, milestones, dependency date proposals, and history | Implemented |
| Explicit task date locks and cascade protection overrides | Planned |
| Task assignees | Implemented; a shared project's tasks are assigned to its active members, and a personal project's tasks to the viewer only |
| Task reviewers | Implemented; picked from the same people as assignees |
| Task-linked Chat work | Planned |
| Project and group members with roles | Planned; see [Contacts and invitations](../collaboration/README.md) |
| Guided planning and generated reports | Planned |
| Work-environment and anti-distraction defaults | Planned |

## First project

A fresh vault holds no groups and no projects. Projects, Notes, and Chat offer to create the first project in place, outside every group, instead of an empty workspace. Calendar and Focus work without a project.

While a vault has no projects, the onboarding's projects screen comes back. This applies when no project was added yet and when all were deleted. On phones the screen fills the Projects page. On desktop it opens as a dialog when the person asks for a new tab.

## Project names

A project name is unique within its group, or among the projects outside every group. The check ignores case and surrounding whitespace. The same name may appear in different groups.

- Creating, renaming, or moving a project to a taken name is refused, and the form says so.
- Deleting a group can leave two projects with the same name outside every group. Both are kept.
- Two devices that create the same name concurrently keep both projects.

## Source of truth

Projects, tasks, schemas, views, links, and history are SQLite-canonical. Working-folder files and Git repositories stay file-authoritative. They link to a project without becoming project rows. Project Notes are canonical Notes pages with project membership.

Every device edits Projects offline, Android included. Every device links or unlinks tasks and Calendar events, deletes projects and groups, and removes external working folders. See [Sync](../../data/sync.md).

Concurrent edits surface as follows:

- A project name, task title or description, or checklist item title edited on two devices: the Projects view that shows it offers the concurrent versions to choose from.
- A dependency that two devices added and that together closed a cycle: the view hides it and offers it the same way, labelled as removed to break a cycle. Keeping it removed is always available. Adding it back is available only while it would not recreate the cycle.
- A deleted project, section, status, or task with edits the deletion missed: the sync settings recovery list shows it with a preview, and the user restores or discards it.

## Principles

- Planning can remain exploratory until an explicit commitment creates or updates canonical work.
- Archive, not deletion, is the normal way to retire projects and tasks, so history and links survive.
- Automatic scheduling and dependency repair present proposals before mutation.
- Project defaults initialize new work but never silently rewrite active or authored records.
- AI assignments use the same project, access, and review boundaries as human-created work.
- Capacity and progress are planning signals, not measures of personal worth.

## Documentation map

- [Tasks and views](tasks-and-views.md)
- [Settings and scheduling](settings-and-scheduling.md)
- [Guided planning and review](guided-planning.md)
- [Shared collection views](../collections.md)
- [Chat agents and coordination](../chat/agents-and-coordination.md)
- [Calendar](../calendar/README.md)
- [Notes](../notes/README.md)
