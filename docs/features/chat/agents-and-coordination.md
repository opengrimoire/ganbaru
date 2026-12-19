# Chat agents and coordination

Status: Partial. Model line, model, and named agents, channel-centered agent configuration, mention-triggered assignments, frozen context packages, assignment review states, structured delegation, quiet periods, and daily agent usage summaries are implemented. Task-linked assignments are planned.

Ganbaru coordinates work through durable conversations, explicit assignments, and review. An agent is a model line, a model, or a named model, not a persona. The channel configures how it behaves, as [Channel-centered agent configuration](channel-configuration.md) specifies. There is no privileged manager agent or general vault agent, and nothing is seeded.

## Participants and agents

A participant is the local person, an AI agent, or another person of a shared space.

### Person mentions

Besides agents, `@` in a composer offers the people who can read the conversation: a project channel's members, a private channel's people, a direct message's partner, and oneself. A person mention:

- Is checked on every post against who reads the conversation.
- Notifies that person's devices.
- Opens a reply thread in a channel.
- Never starts work or grants anything.

A scheduled message checks a person mention when it is scheduled and again when it posts. It fails visibly when the person can no longer read the conversation.

### Agent identity

Each provider family has one agent per model line and one per catalog model. A device creates them when it first detects that provider. Their IDs derive from the family and the line or model, so your devices converge on the same agents. A person can add named agents with a model of their own, as [Channel-centered agent configuration](channel-configuration.md#agents) describes. Changing an agent's model creates a new policy revision, not a new participant.

An agent's policy holds its model and model options. Without one, the agent uses the model Ganbaru recommends from the provider's catalog. Ganbaru never offers provider defaults, because they follow whatever was last chosen in the provider's own tool. Only a provider with no discovered models runs the model set in its own tool. Each device runs the agent through its own installation of that provider family.

The recommendation prefers the native company's balanced flagship, newest version first:

- Anthropic: Opus, then Mythos, Fable, Sonnet, and Haiku.
- OpenAI: Sol, then Astra, Terra, and Luna.
- Mixed catalogs such as Cursor and OpenCode: Anthropic, then OpenAI, then their first listed model.
- Routing entries such as Auto are never recommended.

### Archive and removal

A line or model agent is archived and restored, never deleted. Reason: a device that detects its provider again would recreate it under the same derived ID.

Removing a named agent deletes it on every device when it was never used. Use means it posted a message, was assigned, mentioned, or asked to review or approve, or ran on a device. Configuration, such as model edits and channel memberships, is not use. A named agent that was used is archived and hidden instead, so its history keeps its author. A person can restore it to the list, still off.

A deletion that races with another device starting to use the agent still wins. That device's channel access and work for the agent leave with it, and messages the agent posted stay without an author.

Archiving waits until the agent's started work and the queued work this device accepted stop. Other queued work, not accepted here or moved to another device, does not block it, so another device cannot prevent the archive. Queued work of an archived agent stays queued, even when another device accepted it. It does not start until a restore.

### Authority and grants

Nothing grants authority by itself. An agent acts in a channel only after a person adds it there. It then works under the channel's effective access: Talk only, Read only, Ask before commands, or Work on their own. The channel inherits access from the project and the app, and [Chat access control](../../data/access-control.md) resolves it against what the device's provider can enforce.

In a shared space, other people ask a person's agent for work only under that person's grants:

- The channel's agent settings, the Share dialog of a shared channel or conversation, and the Agents section of a shared project's settings manage the grants.
- Each of the person's agents lists who may ask it: everyone with access, or one person.
- A grant is Talk only (the default), Read only, or Ask before commands, and never Work on their own.
- The first grant to an agent publishes it into the space, at most eight agents per person.
- A grant to someone whose access ended stays listed until it is revoked.
- A published agent stays in the space after its grants are revoked, since there is no unpublish yet.
- A person who mentions an agent without a grant is told to ask its owner to allow it.

A project channel adds only agents on the project's roster, which Project settings manages (see [Settings and scheduling](../projects/settings-and-scheduling.md#agents)). Removing an agent from the roster takes it out of the project's channels.

## Invocation

Ordinary messages never invoke every visible agent. Work starts through an explicit mention, including one a scheduled message posts; a typed assignment or a documented workflow is planned. An agent may propose a schedule, but a person confirms it first. Naming an agent in prose is a reference, not an invocation. An actionable invocation is visible before execution begins.

### Assignments

An invocation creates a work assignment in a reply thread. The assignment links to its triggering message and any previous assignment. When created, it freezes its model and its composed app, project, and channel instructions. [Model and effort](channel-configuration.md#model-and-effort) owns which model work freezes and which model runs on the executing device.

Assignments move through queued, working, waiting for an answer, waiting for approval, ready for review, completed, failed, or cancelled. A settled run (completed, failed, or cancelled) ignores later provider events, so a late or replayed event cannot reopen it or change how it ended. A failed launch posts one failure message in the thread and leaves the thread's follow-ups pending, so Retry delivers them to the next run.

A reply in an assignment thread continues with that thread's latest agent without a new mention, so review feedback reaches the agent that did the work. This requires the agent to still be in the channel; removing it stops implicit continuation. Only the local owner posts today. When other people can post, a reply will continue an assignment only within its author's own authority (planned).

### Which device runs the work

Assignments sync between your devices, and each one runs on a single device. The posting device names the executing desktop, so two devices never run the same work. Android never runs agent work, and a server runs no agents.

- The desktop where the mention was posted runs it, when that desktop can write Chat and the agent's provider is ready there.
- A mention posted where the agent cannot run, as on a phone, runs on the person's desktop that most recently ran that agent, preferring the same channel.
- When the agent never ran, it runs on the person's only desktop. With several desktops and no history, Ganbaru records only the mention.
- Work sent to a desktop whose provider is not ready waits there, visible and stoppable, until the provider is ready.

On Android an agent's card shows the model, reasoning, fast mode, and plan limits of the desktop that would run it. It says the agent is available when that desktop can run it, or that none of the person's desktops can. Desktops keep showing their own provider.

When the executing device stops writing Chat, as after a device removal or a revoked writer, another device takes over its active work at startup. That device must be able to write Chat and run the agent. Work that had not started moves over. Started work fails with a reason, so Retry can run it again. Start takes over a mention only while its work is still active; finished work never runs again. When the mention arrives on another device first, that device shows it without starting work, and a desktop can start it there instead (the Start action in the timeline is planned).

### Work from your other devices

Work from any device starts by itself on the device that runs it, the same as work posted there. Reason: a vault syncs one person's devices, so a mention, reply, or scheduled message from another of their devices is the user's own. This is like starting a session remotely on one's own computer.

A message scheduled or edited on another device posts on time and acts as a local post: it steers active work, continues reviewed work, and starts new work. Replies waiting after a restart continue when the agent can run on this device. For a lost or compromised device, the mitigation is to remove it from sync, which stops its writes. Before a vault can be shared with other people, the device that runs their work must ask for consent again (planned).

### Cancel, review, and scheduled messages

Any device can cancel an assignment, and cancelling elsewhere stops the run on the executing device. A person can still cancel completed work, which matches the sync merge where cancelled beats completed. A person can retry cancelled work.

Any desktop can review work that is ready for review:

- Accept completes it. Ganbaru refuses Accept while replies still wait on the work.
- Request changes posts a note as a reply that continues the work in the same thread. Ganbaru refuses it while no device can run the agent, so a review never leaves a reply that no run delivers.
- Any other reply to reviewed work counts as Request changes.
- A Request changes note that the review card stops showing before it is sent moves into the thread reply draft.

Scheduled messages sync too. The device each one names sends it, under that device's writer. Other devices can cancel them. An edit made elsewhere while the message is being sent is lost, since the sent message keeps the sending device's text. Each occurrence of a repeating message posts once, under IDs derived from the series and the occurrence. A message whose stored request no longer matches its channel, thread, or mentions fails without posting, and shows the reason until it is cancelled.

## Resolution before work starts

Rust resolves, and records with the assignment:

- Requesting conversation, participant, and project.
- The agent, its frozen model, and its frozen instructions.
- Authorized working folder or private scratch generation.
- A bounded context package.
- Effective access level, folder capability, and runtime approval.
- Provider, interaction mode, and capability.
- Planned: task link.

Provider-native trust, a previous run, shell availability, instructions, or membership in a broad channel cannot widen any resolved value.

## Context packages

A context package is a bounded selection of information frozen for one assignment. It records each source's revision and content hash. It includes the triggering message, its reply thread, channel messages, attachments, referenced resources, and the live notes of the channel that owns the work. Planned sources include approved Notes, task state, and Calendar context.

Ganbaru sends the package as JSON Lines, one record per source with its kind, ID, and text, so message text cannot pose as another source.

### Budget and order

The byte budget goes to sources in this order:

1. The trigger.
2. The thread root.
3. The most recently updated channel notes, up to 8 KiB.
4. The newest replies.
5. The newest channel messages.

The notes open the package. Each `channel_note` record names who saved it and which agent proposed it. The trigger comes last, so it reads as the request. A note that does not fit is left out whole.

An agent reply in the thread longer than 4 KiB travels as a `pointer` record, unless it is the trigger or the thread root. The record carries its size and an opening of at most 480 bytes, marked as shortened. This keeps a long earlier answer from crowding out newer context. Its source entry hashes the whole reply, so a continued session does not receive it again.

A record cut to fit carries its original length in `truncated_from_bytes`, and its source entry hashes the text actually sent. When replies, channel messages, or channel notes are left out, a final `coverage` record counts them. The package records how many visible replies, channel messages, and channel notes it excluded, including those dropped for size. It lists only the sources it actually sent.

### Follow-ups and continued sessions

Messages posted in the thread while the work runs reach the agent as `follow_up` records in the same format.

A run that continues the native session of an earlier run receives a delta instead:

- A `continuation` record first counts the sources it leaves out.
- Then, in package order, come only the sources the session has not received with the same content and that it did not post itself.
- An edited message or note goes again under the same ID and replaces the earlier record.
- A note deleted since the session received it is withdrawn once by a `channel_note_removed` record.
- The trigger is always included, and the package's `coverage` record stays.

Sources count as received only when the run that sent them reached the provider and has not failed or been cancelled. This applies to a package, a steer, or a queued follow-up. The full package stays the audit record.

### Limits on what the package holds

Context assembly follows the channel's access and the execution target. Under Talk only, the package and instructions carry no folder, file name, or path from disk. Assembly never scans the complete vault and never attaches unrelated history because it might be useful. The recorded package makes later review possible without treating provider memory as canonical.

## Results and review

Agents report material outcomes as typed updates (plan, replan, question, approval, failure, result, review). They do not narrate every tool call into a shared channel; detailed execution stays in the run timeline. The final message of a turn is the agent's reply, so agents are told never to repeat it as a result report.

Through host tools, agents:

- Post plan, replan, and result reports. A reported result moves the assignment to review.
- Suggest channel notes for a person to save or dismiss.
- Ask questions of the person who assigned the work. A question offers answer choices.

An agent asks to push through a host tool too. [Push requests](channel-configuration.md#push-requests) owns the push rules and standing push approvals.

Each reviewed assignment that completed records whether it was accepted or changes were requested, who reviewed it, and when. Review focuses on decisions and risk:

- What changed or was proposed.
- What could not be completed, and why.
- Which assumptions or approvals affected the outcome.
- What needs human judgment.
- Which checkpoint or files hold the result.

Approval of one result does not grant standing approval for later work. Rejected or superseded proposals stay understandable in history.

The review queue holds, across every channel of the vault, the assignments waiting for an answer, waiting for an approval, or ready for review, in that order. The [notifications list](../notifications.md) shows it. A continued assignment leaves the queue.

Failures stay out of the queue, because they have no outcome to record. The channel row shows a red dot for a failure the person has not seen, and the reply strip of its thread shows the same dot. Both clear when the person opens the channel or that thread after the failure. In the reply thread, the failure shows in localized text at the end of the agent's failed message. Retry appears on the newest failure while the work is still failed. A copy button copies the stored error code and diagnostic text, which never shows as the message.

Proposals that would change Projects or Calendar stay drafts until a person accepts them through the owning feature's typed command. See [Guided planning and review](../projects/guided-planning.md).

## Delegation

An agent delegates through a host tool to another agent in the channel. The child is a visible assignment in its own reply thread, with its own objective, expected result, and review path. Limits:

- At most two levels below the work a person assigned.
- At most four open children per assignment.

The helper works under the same channel access. Its authority is never broader than the parent's, because the starting device clamps it against the parent's frozen folders. Its outcome is posted back to the parent's reply thread. Cancelling the parent cancels its open descendants.

Parallel work stays visible as separate assignments that a person can cancel one by one, not as hidden provider-native subagents. A failed child never broadens another assignment to compensate.

## Anti-burnout constraints

Coordination should reduce work fragmentation, not create pressure to supervise agents all the time. Defaults favor bounded work, quiet progress, batch review, explicit deadlines, and visible usage. The system must not manufacture urgency, shame inactivity, optimize for message volume, or treat agent activity as proof of human productivity.

Each device sets its own quiet periods in Settings > Notifications, as weekly windows that never sync. A Focus phase also counts as quiet; breaks do not.

Repeating messages wait until the sending device's quiet period or Focus phase ends. One-time messages keep their chosen time.

### Work notifications

Desktop Chat notifications cover only these, each with its own switch:

- Work waiting for the person (a question or an approval).
- Work ready for review.
- Failures.

Progress, queued work, and completed turns stay silent. Rules:

- A change waits five seconds before it notifies, so short-lived states pass silently.
- A change does not notify when its reply thread is open in the focused main window.
- During a Focus phase or a quiet period, notifications are held and delivered when it ends. They are also held while the quiet state or the Chat settings cannot be read yet.
- When several held changes wait, they arrive as one summary, which opens the notifications list.
- The main window reads the quiet state and the Chat settings itself, so notifications do not depend on an open Chat view.
- Only the device that executed the work notifies, so other desktops do not repeat it. Every device still lists waiting work in its notifications list, marks failures on the channel and thread, and announces both.
- Notifications name the agent, channel, and kind. A failure reason appears only when the device allows notification content.

### Message notifications in shared spaces

In a shared space, a desktop also notifies its person of a message that mentions them and of a message in their direct conversations. Rules:

- The verified author names the notification.
- It never notifies for the person's own writing or for a mention of someone else.
- It shares the waiting for you switch and follows the same Focus and quiet period holding.
- It does not notify when the place is open in the focused main window.
- It stays silent for what was already unread at startup.
- It shows the message text only when the device allows notification content.
- Each notification also counts the unread messages of the one before. Where the system allows it (Linux), it replaces the earlier one, so a burst of messages stays one notification.

Messages in the personal space never notify, since its agents reach the person through the notifications list. On Android, a background sync pass posts these mentions and direct messages as system notifications, also while the app is closed. It uses the same switch, holding, and content rules; see the notifications list feature.

### Usage

Work carries no token or working time limit. It runs until it finishes, fails, or a person stops it. When a provider usage limit stops work, every device shows the reset time the provider reported. Nothing retries automatically after it, so no spend happens unseen.

Ganbaru records each agent's counted tokens and working time per day, summed across the devices that ran its work. No view shows them yet. Working time counts only while the agent works, not while it waits for an answer or approval.

## Authority and safety

Destructive, externally visible, credential-related, security-sensitive, or broad-scope actions require typed boundaries and appropriate confirmation. Revocation stops future reads and context assembly without rewriting legitimate historical messages.

## Human collaboration

Status: Implemented in source, with physical two-person acceptance pending.

People join spaces through contacts, invitations, and the roles that [Contacts and invitations](../collaboration/README.md) defines. That document also fixes how the people and agent flows share one picker, one access step, and one member list. Encryption, key distribution, revocation, historical visibility, offline copies, and conflict resolution belong to the [sync](../../data/sync.md) and permission design.
