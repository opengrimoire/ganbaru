# Projects

Status: Partial. Local planning, task views, scheduling, settings, dependencies, history, task assignees, and task reviewers are implemented; sharing a whole project with contacts is implemented in source with physical two-person acceptance pending ([Sharing a whole project](../collaboration/README.md#sharing-a-whole-project)); guided planning and reports are planned.

Projects turns intentions into durable tasks, schedules, decisions, and reviewable work. It provides a calm local planning surface without requiring AI and supplies the organizational context used by Calendar, Notes, Chat, and Music.

## Hierarchy

```text
Group
  Project
    Section
      Task
        Subtask
        Checklist item
```

Groups organize projects, and a project may also stand outside every group. Settings > Projects lists the groups with their project counts and renames or deletes them. Deleting a group keeps its projects with everything they own and moves them outside every group. Deleting a project from its project settings, after a confirmation, removes its tasks, structure, views, Notes pages, and Chat history, while its Calendar events stay without a project and its managed folder stays on disk. The confirmation says how many notes go with it. Projects own settings, statuses, priorities, tags, custom fields, views, history, and optional working folders. Sections organize tasks without becoming task parents. Tasks can nest and can link to scheduled Calendar events.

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

A fresh vault holds no groups and no projects. Projects, Notes, and Chat offer to create the first project in place, outside every group, instead of showing an empty workspace, and Calendar and Focus work without one. While a vault has no projects, because none were added yet or all were deleted, the onboarding's projects screen also comes back: on phones it fills the Projects page, and on desktop it opens as a dialog when the person asks for a new tab.

## Project names

A project name is unique within its group, or among the projects outside every group, ignoring case and surrounding whitespace; the same name may appear in different groups. Creating, renaming, or moving a project where the name is taken is refused, and the form says so. Deleting a group can leave two projects outside every group with the same name; both are kept. Two devices that create the same name concurrently keep both projects.

## Source of truth

Projects, tasks, schemas, views, links, and history are SQLite-canonical. Working-folder files and Git repositories remain file-authoritative and can be linked to a project without becoming project rows. Project Notes are canonical Notes pages with project membership.

Every device edits Projects offline, including Android, links or unlinks tasks and Calendar events, deletes projects and groups, and removes external working folders; see [Sync](../../data/sync.md).

When devices edit the same project name, task title or description, or checklist item title, the Projects view that shows it offers the concurrent versions to choose from. A dependency that two devices added and that together closed a cycle is hidden and offered the same way, labelled as removed to break a cycle: keeping it removed is always available, and adding it back is available only while it would not recreate the cycle. Deleted projects, sections, statuses, and tasks with edits the deletion missed appear in the sync settings recovery list with a preview and can be restored or discarded.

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
