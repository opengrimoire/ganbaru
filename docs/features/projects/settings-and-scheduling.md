# Project settings and scheduling

This document describes project defaults, the project schema, agents, scheduling of tasks into Calendar, dependency date proposals, and working folders. Defaults only start new work: they never rewrite existing records.

## Project defaults

Project settings can define:

- Name and picture.
- The views: adding, removing, ordering, and naming them, and marking favorites. These changes apply at once.
- Project-local statuses, priorities, tags, and custom fields.
- Working folders where the platform supports them.

Creating a project or group asks only for its name. New projects use the balanced Pomodoro preset and global idle behavior, with no playlists. They start with a General section and the default statuses and priorities.

### Event defaults

The [Calendar options](../calendar/views-and-navigation.md#calendar-options) open the event defaults of a project, a group, or events without a project, because they only affect Calendar events. They define:

- Event name, and timed duration or all-day behavior. An empty event name means the name of the project or group. Events without a project then start unnamed.
- Event color. It follows the color of the project or group until the person chooses another color. The chosen color is personal and other people of a shared project do not get it.
- Default Pomodoro mode and custom rhythm.
- Global or own idle behavior.
- Focus, short break, and long break playlists and soundscapes.

The defaults of a group apply to events assigned to the group itself. Its projects keep their own defaults and never inherit those of the group, except for the music. A project in a group can use the default music of the group instead of its own. This choice is personal. Until the person chooses, a project follows its group while it has no music of its own.

The defaults for events without a project apply when a new event opens. A time range that the user draws on the grid stays as drawn, so only the name, color, Focus, and music defaults apply to it.

### Pictures and colors

A project or group shows its initials, an icon, an emoji, or an image on its color. Its first color is automatic and differs from its neighbors. The [profile picture](../profile.md) panel edits it, including while a new project or group is being named. The color is also the color of the project's events.

### Soundtrack

Playlist selectors list real Music playlists. A chosen playlist plays automatically during its phase, and None means silence. On platforms with soundscapes, each phase also chooses None (the default) or a soundscape, apart from its playlist. A deleted playlist or soundscape stays visible as unavailable with a repair path. See [Music automation](../music/automation.md).

Work-environment and anti-distraction defaults are planned. They must not appear as functional selectors until their storage and runtime behavior exist.

## Default application

Defaults initialize a new event or a schedule created from a task. They do not keep inheriting after creation.

Selecting a project in an event draft can fill an empty title, color, Pomodoro mode, idle behavior, and soundtrack. It never replaces typed title text and never resizes an event with deliberate timing. A created event keeps its own copy of the soundtrack, so later default changes do not alter it.

## Statuses, priorities, and tags

Statuses and priorities are project-local, ordered, named, and colored. Each status also has a category: not started, active, blocked, or done.

- Deleting an in-use value requires reassignment.
- A status or priority deleted while another device assigns it stays on those tasks, marked, until they are reassigned. It leaves pickers and new-task defaults.
- Reordering changes presentation, not task identity or history.

Tags are project-local labeled colors with an order. Deleting a tag removes it from tasks and keeps the tasks and their history.

A device refuses a duplicate tag, custom field, or option name. Two devices that add the same name at once keep both, and renaming or deleting one resolves it.

## Custom fields

Projects support text, number, select, multi-select, status, date, person, files, checkbox, URL, phone, and email custom fields.

- A person field holds several entries: members and Chat agents, picked like assignees, and typed names for people without access to the project.
- Number values are exact decimals with at most six decimal places. The app rejects input with more precision instead of rounding it.
- Schema changes validate existing values.
- Deleting a field requires confirmation before its values are removed.

## Agents

Status: Implemented.

A project offers only the Chat agents that someone added in Project settings. Those agents are offered to task people, person fields, the People cells of its pages, and its Chat channels.

- In a personal project, the viewer adds their own active agents.
- In a shared project, a member who can edit tasks adds their own agents. Each one enters the space with no grants, within a cap per person, and every member sees it.
- The person who added an agent, or its owner, removes it. A member who manages the project removes anyone's.
- Removal asks for confirmation and takes the agent out of the project's channels. Tasks and People cells keep naming it, marked unavailable.

Sharing a personal project carries the sharer's active agents into the new space in the same way. The share takes off any other agent, since no member could name it.

## Project templates

Planned: user-defined templates that carry sections, settings, tags, custom fields, and planning defaults. Applying a template produces independent rows, with no ongoing inheritance. There are no built-in templates, because differing only in starting sections did not justify a choice at creation.

## Scheduling tasks

Scheduling creates a Calendar event from the task title and the event color, duration, Pomodoro, idle, and soundtrack defaults of the project. An explicit link connects the task and the event.

- An all-day project default creates an all-day event without Focus configuration.
- Bulk scheduling creates one independent, linked event per selected task. Timed events in a batch run one after another.
- The duration chosen in the scheduling form overrides the project default.
- The task start and target end dates follow the scheduled day. Due dates, completion, status, and other fields stay intact.

A batch applies entirely or not at all. It rejects when any task is archived, missing, or changed since review.

In a shared project, scheduling is the person's own planning:

- Other members never see the event or its link to the task.
- The task's dates and activity do not change, and linking or unlinking an event leaves no activity entry.
- Dependency proposals do not protect a personally scheduled task.

These rules apply to any project that was ever shared, even after sharing stops, because a later share would admit people to the space history.

Task detail can also link existing project events. A link is valid only when the task and the event belong to the same project. Unlinking keeps both records.

## Dependency date proposals

When dated tasks conflict with finish-to-start dependencies, the app proposes downstream shifts over the whole project, whatever the view filters hide. The preview lists every affected task with its original and proposed dates and the reason. Proposals keep durations.

Protected tasks never shift: completed tasks, archived tasks, and, in a personal project, tasks with scheduled Calendar links. Cycles, undated dependencies, and invalid dates produce explicit conflicts. A proposal with a conflict cannot be partially applied.

Applying is explicit and transactional.

- If any task, dependency, or schedule changed after review, the apply is rejected and a new preview is required. An accepted cascade never silently expands.
- Only task date fields change, together with their history.

Planned: explicit date locks and per-proposal protection overrides.

## Working folders

A project owns a managed working folder at `projects/<name>` in the vault. Where supported, it can also have device-local bindings to external folders. The managed folder keeps its creation name when the project is renamed, because Git worktrees and provider sessions store its absolute path. See [Chat execution and workspace](../chat/execution-and-workspace.md).

Working-folder files stay filesystem-canonical, and settings never store file contents. When the primary folder is missing or archived, the managed folder acts as primary. Mobile has no local coding execution or desktop path selection.

Each folder row shows:

- Whether this device trusts the folder's repository programs, hooks, and provider settings, with a menu to grant or revoke it. Binding a folder through the picker asks once. See [Chat security](../../data/security/chat.md#git-and-hosted-clis).
- A preferred Chat provider, or Automatic.
- Missing bindings and repository mismatches.

Save applies folder changes only after a check that the folder was not replaced. Removing an external folder requires confirmation and never deletes its files.

## Settings lifecycle

All settings changes, including deletions and reordering, stay staged until Save settings. Discard restores the last saved state, and closing with unsaved changes prompts.

Save validates the draft first and then applies the changes in order. If a step fails, completed steps stay saved and the rest stay in the draft for retry.

Settings stay usable on narrow layouts without hover or drag.
