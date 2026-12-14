# Project settings and scheduling

## Project defaults

Project settings can define:

- Name and picture.
- Optional event name, and timed duration or all-day behavior. Events take the project's color.
- Default Pomodoro mode and custom rhythm.
- Global or project-specific idle behavior.
- Focus, short break, and long break playlists and soundscapes.
- Project-local statuses, priorities, tags, and custom fields.
- Working folders where the platform supports them.

Creating a project or group asks only for its name; Enter creates it. Like a person, a project or group is shown by the initials of its name on its color, starting with an automatic color that differs from its neighbors, unless it has an image that is set to show. Unlike a person, it can show an icon or emoji instead. After that, both are edited in the same picture panel as the [profile picture](../profile.md), which adds the icon choice for them: a project's in Project settings, a group's in the Projects section of Settings. The color is the background of the icon or the initials, stays stored beside the image, and is also the color of the project's events. The welcome tour asks for the projects the person works on, grouped if they like, where each can already take its color or picture, and creates them when they move on. New projects default to no event name, the balanced Pomodoro preset, global idle behavior, and no playlists, and start with a General section plus the default statuses and priorities.

Playlist selectors list real Music playlists. Choosing a playlist plays it automatically during that phase; choosing None means silence. On platforms with soundscapes, each phase also chooses None (the default) or a soundscape, independently of its playlist. A missing or deleted playlist or soundscape remains an explicit unavailable assignment with a repair path. Track-level settings stay in Music playlist membership data; see [Music automation](../music/automation.md).

Work-environment and anti-distraction defaults are planned and must not appear as functional selectors until their storage and runtime behavior exist.

## Default application

Defaults initialize a new event or task-originated schedule. They do not continuously inherit after creation.

Selecting a project in an event draft can fill an empty title, color, Pomodoro mode, idle behavior, and soundtrack intent. It never replaces authored title text or resizes an event that already has deliberate timing. Created events keep a snapshot of the project's phase soundtrack assignments, so later default changes do not alter them.

## Statuses, priorities, and tags

Statuses and priorities are project-local, ordered, named, and colored with stable palette slots. Statuses also have a semantic category: not started, active, blocked, or done. Deleting an in-use value requires reassignment or is rejected. A status or priority deleted while another device assigns it to a task is kept as a marked row: it disappears from pickers, settings lists, and new-task defaults, but those tasks keep showing it until they are reassigned. Reordering changes presentation, not task identity or history.

Tags are project-local labeled colors with stable identity and order. A device refuses a duplicate tag, custom field, or option name, but two devices that add the same name at once keep both, and renaming or deleting one resolves it. Deleting a tag removes its task associations while preserving tasks and their history.

## Custom fields

Projects support text, number, select, multi-select, status, date, person, files, checkbox, URL, phone, and email custom fields. Select-like fields own stable options. A person field holds several entries: members and Chat agents picked with the same rules and picker as assignees, and outside names typed for people without access to the project. Number values are exact decimals with at most six decimal places; input with more precision, exponents, or out-of-range values is rejected rather than rounded. Schema changes validate existing values, and deleting a field requires confirmation before its values are removed.

## Agents

A project offers Chat agents to its task people, person fields, the People cells of its pages, and its Chat channels only once someone adds them in Project settings, so a project names only the agents chosen for it. In a personal project the viewer adds their own agents that are not archived; in a shared project a member who can edit tasks adds their own agents, which publishes each one into the space with no grants, within the cap per person, and every member sees the agents everyone added. Each row of one's own agent in a shared project carries who else may ask it for work. The person who added an agent or its owner removes it, and a member who manages the project removes anyone's; removal confirms how many of the project's channels the agent leaves and takes it out of them, while tasks and People cells keep naming it, marked unavailable. Sharing a personal project publishes the sharer's agents on it that are not archived into the new space with no grants, up to the cap per person, so it keeps offering them and its tasks and People cells keep naming them; the share takes off any other agent, which no member could name, and says how many entries it took off. Current state: implemented.

## Project templates

Planned: user-defined templates that carry sections, settings, tags, custom fields, and planning defaults. Applying a template produces independent canonical rows; there is no ongoing inheritance. There are no built-in templates, because differing only in starting sections did not justify a choice at creation.

## Scheduling tasks

Scheduling creates a Calendar event from the task title and the project's color, duration, Pomodoro, idle, and soundtrack defaults, and connects task and event through an explicit link. An all-day project default creates an all-day event without Focus configuration. Bulk scheduling creates one independent, linked event per selected task.

The duration chosen in the scheduling form overrides the project default. Timed events in a batch run consecutively, and the task start and target end dates follow the scheduled day. Due dates, completion, status, and unrelated fields stay intact.

In a shared project, scheduling is the person's own planning: the event and its link to the task stay personal, and the task's dates and activity do not change, so other members never see the event or its details. Linking or unlinking an event leaves no activity entry there either, and a dependency cascade does not treat a personally scheduled task as protected. This applies to a project that was ever shared, even after sharing stops, because a later share would admit people to the space history.

A batch is one native transaction: it rejects entirely if any task is archived, missing, from another project, or changed since review, and a changed project default requires a new review. An uncertain response can be retried without creating duplicate events.

Existing project events can also be linked from task detail; a link is valid only when task and event belong to the same project. Unlinking preserves both records, and archiving either side preserves the relationship as history.

## Dependency date proposals

When dated tasks conflict with finish-to-start dependencies, the native service reads the complete canonical project graph and proposes downstream shifts. Gantt filters, collapsed sections, and paging do not limit the proposal. The preview lists every affected task with original and proposed dates and the dependencies that require each change. Durations and the set of populated date fields are preserved, and a milestone remains a single date.

Completed tasks, archived tasks, and, in a personal project, tasks with scheduled Calendar links are protected. Cycles, missing or foreign endpoints, undated dependencies, and invalid dates produce explicit conflicts, and a proposal with a conflict cannot be partially applied.

Applying is explicit and transactional. If any task, dependency, completion state, or scheduling commitment changed after review, the apply is rejected and a new preview is required; an accepted cascade never silently expands. Only task date fields change, together with their history, and retrying after an uncertain response returns the original result.

Planned: explicit date locks and per-proposal protection overrides. The task schema has no date-lock field yet.

## Working folders

A project can own a managed working folder (created inside the vault) and device-local bindings to external folders where supported. The managed folder is `projects/<name>` in the vault, named after the project when it is created and kept when the project is renamed, because Git worktrees, provider sessions, and tool environments store its absolute path. Organizational Chat runs resolve their execution target through the authorized binding; see [Chat execution and workspace](../chat/execution-and-workspace.md).

Each folder shows whether this device trusts its repository programs, hooks, and provider settings, and its menu grants or revokes that trust immediately. Binding a folder through the picker asks once; see [Chat security](../../data/security/chat.md#git-and-hosted-clis).

Working-folder files remain filesystem-canonical. Project settings store identity, provider preference, and primary selection, not file contents. When the selected primary folder is missing or archived, the managed folder acts as primary. Mobile omits local coding execution and desktop path selection.

Each folder can name a preferred Chat provider instance or Automatic. Unconfigured providers are visible with their setup status but cannot be saved, and a removed provider stays visibly unavailable until replaced. Missing bindings and repository mismatches are shown on the folder row.

Folder changes are part of the settings draft. Choosing a path previews it without creating an association or changing a binding; Save applies it only to the authorized project and active vault after checking that the folder was not replaced. Removing an external folder requires confirmation and never deletes its files.

## Settings lifecycle

All settings changes, including deletions and reordering, are staged until Save settings; Discard restores the last saved state, and closing with unsaved changes prompts. Save validates the draft first and applies mutations sequentially. If a step fails, completed steps stay saved, the remaining changes stay in the draft for retry, and retry does not duplicate completed creations.

Settings remain usable on narrow layouts without requiring hover or drag.
