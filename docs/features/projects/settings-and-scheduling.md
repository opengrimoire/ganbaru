# Project settings and scheduling

This document describes project defaults, the project schema, agents, scheduling of tasks into Calendar, dependency date proposals, and working folders. Defaults only start new work: they never rewrite existing records.

## Project defaults

Project settings can define:

- Name and picture.
- Optional event name, and timed duration or all-day behavior. Events take the project's color.
- Default Pomodoro mode and custom rhythm.
- Global or project-specific idle behavior.
- Focus, short break, and long break playlists and soundscapes.
- Project-local statuses, priorities, tags, and custom fields.
- Working folders where the platform supports them.

Creating a project or group asks only for its name, and Enter creates it. New projects default to no event name, the balanced Pomodoro preset, global idle behavior, and no playlists. They start with a General section plus the default statuses and priorities. The welcome tour asks for the projects the person works on, optionally grouped and each with its color or picture, and creates them.

### Pictures and colors

A project or group shows its initials, an icon, an emoji, or an image on its color. Its first color is automatic and differs from its neighbors. The [profile picture](../profile.md) panel, with an added icon choice, edits it in Project settings or Settings > Projects. The color stays stored beside any image and is also the color of the project's events.

### Soundtrack

Playlist selectors list real Music playlists. A chosen playlist plays automatically during its phase, and None means silence. On platforms with soundscapes, each phase also chooses None (the default) or a soundscape, independently of its playlist. A missing or deleted playlist or soundscape stays an explicit unavailable assignment with a repair path. Track-level settings stay in Music playlist membership data. See [Music automation](../music/automation.md).

Work-environment and anti-distraction defaults are planned. They must not appear as functional selectors until their storage and runtime behavior exist.

## Default application

Defaults initialize a new event or a schedule created from a task. They do not keep inheriting after creation.

Selecting a project in an event draft can fill an empty title, color, Pomodoro mode, idle behavior, and soundtrack intent. It never replaces authored title text and never resizes an event with deliberate timing. A created event keeps a snapshot of the project's phase soundtrack assignments, so later default changes do not alter it.

## Statuses, priorities, and tags

Statuses and priorities are project-local, ordered, named, and colored with stable palette slots. Each status also has a semantic category: not started, active, blocked, or done.

- Deleting an in-use value requires reassignment, or the app rejects it.
- A status or priority deleted while another device assigns it to a task stays as a marked row. It leaves pickers, settings lists, and new-task defaults, but those tasks keep showing it until they are reassigned.
- Reordering changes presentation, not task identity or history.

Tags are project-local labeled colors with stable identity and order. Deleting a tag removes its task associations and keeps the tasks and their history.

A device refuses a duplicate tag, custom field, or option name. Two devices that add the same name at once keep both, and renaming or deleting one resolves it.

## Custom fields

Projects support text, number, select, multi-select, status, date, person, files, checkbox, URL, phone, and email custom fields.

- Select-like fields own stable options.
- A person field holds several entries: members and Chat agents, picked with the same rules and picker as assignees, and typed outside names for people without access to the project.
- Number values are exact decimals with at most six decimal places. The app rejects input with more precision, exponents, or out-of-range values instead of rounding it.
- Schema changes validate existing values.
- Deleting a field requires confirmation before its values are removed.

## Agents

Status: Implemented.

A project offers only the Chat agents that someone added in Project settings. Those agents are offered to task people, person fields, the People cells of its pages, and its Chat channels.

- In a personal project, the viewer adds their own agents that are not archived.
- In a shared project, a member who can edit tasks adds their own agents. Adding one publishes it into the space with no grants, within the cap per person. Every member sees the agents everyone added.
- In a shared project, each row of one's own agent shows who else may ask it for work.
- The person who added an agent, or its owner, removes it. A member who manages the project removes anyone's.
- Removal asks for confirmation, says how many of the project's channels the agent leaves, and takes it out of them. Tasks and People cells keep naming it, marked unavailable.

Sharing a personal project publishes the sharer's agents on it that are not archived into the new space, with no grants and up to the cap per person. The project keeps offering them, and its tasks and People cells keep naming them. The share takes off any other agent, since no member could name it, and says how many entries it took off.

## Project templates

Planned: user-defined templates that carry sections, settings, tags, custom fields, and planning defaults. Applying a template produces independent canonical rows, with no ongoing inheritance. There are no built-in templates, because differing only in starting sections did not justify a choice at creation.

## Scheduling tasks

Scheduling creates a Calendar event from the task title and the project's color, duration, Pomodoro, idle, and soundtrack defaults. An explicit link connects the task and the event.

- An all-day project default creates an all-day event without Focus configuration.
- Bulk scheduling creates one independent, linked event per selected task.
- The duration chosen in the scheduling form overrides the project default.
- Timed events in a batch run one after another.
- The task start and target end dates follow the scheduled day. Due dates, completion, status, and unrelated fields stay intact.

A batch is one native transaction. It rejects entirely if any task is archived, missing, from another project, or changed since review. A changed project default requires a new review. An uncertain response can be retried without creating duplicate events.

In a shared project, scheduling is the person's own planning:

- The event and its link to the task stay personal, so other members never see the event or its details.
- The task's dates and activity do not change.
- Linking or unlinking an event leaves no activity entry.
- A dependency cascade does not treat a personally scheduled task as protected.

These rules apply to any project that was ever shared, even after sharing stops, because a later share would admit people to the space history.

Task detail can also link existing project events. A link is valid only when the task and the event belong to the same project. Unlinking keeps both records. Archiving either side keeps the relationship as history.

## Dependency date proposals

When dated tasks conflict with finish-to-start dependencies, the native service reads the complete canonical project graph and proposes downstream shifts. Gantt filters, collapsed sections, and paging do not limit the proposal. The preview lists every affected task with its original and proposed dates and the dependencies that require each change. Proposals keep durations and the set of filled date fields, and a milestone stays a single date.

Protected tasks never shift: completed tasks, archived tasks, and, in a personal project, tasks with scheduled Calendar links. Cycles, missing or foreign endpoints, undated dependencies, and invalid dates produce explicit conflicts. A proposal with a conflict cannot be partially applied.

Applying is explicit and transactional.

- If any task, dependency, completion state, or scheduling commitment changed after review, the apply is rejected and a new preview is required. An accepted cascade never silently expands.
- Only task date fields change, together with their history.
- A retry after an uncertain response returns the original result.

Planned: explicit date locks and per-proposal protection overrides. The task schema has no date-lock field yet.

## Working folders

A project can own a managed working folder inside the vault. Where supported, it can also have device-local bindings to external folders. The managed folder is `projects/<name>` in the vault. It is named after the project at creation and keeps that name when the project is renamed, because Git worktrees, provider sessions, and tool environments store its absolute path. Organizational Chat runs resolve their execution target through the authorized binding. See [Chat execution and workspace](../chat/execution-and-workspace.md).

Working-folder files stay filesystem-canonical. Project settings store identity, provider preference, and primary selection, not file contents. When the selected primary folder is missing or archived, the managed folder acts as primary. Mobile omits local coding execution and desktop path selection.

Each folder row shows:

- Whether this device trusts the folder's repository programs, hooks, and provider settings. Its menu grants or revokes that trust immediately. Binding a folder through the picker asks once. See [Chat security](../../data/security/chat.md#git-and-hosted-clis).
- A preferred Chat provider instance, or Automatic. Unconfigured providers show their setup status but cannot be saved. A removed provider stays visibly unavailable until replaced.
- Missing bindings and repository mismatches.

Folder changes are part of the settings draft. Choosing a path previews it without creating an association or changing a binding. Save applies it only to the authorized project and active vault, after a check that the folder was not replaced. Removing an external folder requires confirmation and never deletes its files.

## Settings lifecycle

All settings changes, including deletions and reordering, stay staged until Save settings. Discard restores the last saved state, and closing with unsaved changes prompts.

Save validates the draft first and then applies the changes in order. If a step fails, completed steps stay saved and the remaining changes stay in the draft for retry. A retry does not duplicate completed creations.

Settings stay usable on narrow layouts without hover or drag.
