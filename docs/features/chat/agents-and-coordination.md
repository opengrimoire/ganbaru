# Chat agents and coordination

Status: Partial. Model line, model, and named agents, channel-centered agent configuration, mention-triggered assignments, frozen context packages, assignment review states, structured delegation, quiet periods, and daily agent usage summaries are implemented. Task-linked assignments are planned.

Ganbaru coordinates work through durable conversations, explicit assignments, and review. An agent is a model line, a model, or a named model, not a persona. The channel configures how it behaves, as [Channel-centered agent configuration](channel-configuration.md) specifies. There is no privileged manager agent or general vault agent, and nothing is seeded.

## Participants and agents

A participant is the local person, an AI agent, or another person of a shared space.

### Person mentions

Besides agents, `@` in a composer offers the people who can read the conversation, oneself included. A person mention:

- Is checked on every post against who reads the conversation.
- Notifies that person's devices.
- Opens a reply thread in a channel.
- Never starts work or grants anything.

A scheduled message checks a person mention again when it posts, and fails visibly when the person can no longer read the conversation.

### Agent identity

Each provider family has one agent per model line and one per catalog model. A device creates them when it first detects that provider. Their IDs derive from the family and the line or model, so your devices converge on the same agents. A person can add named agents with a model of their own, as [Channel-centered agent configuration](channel-configuration.md#agents) describes. Changing an agent's model creates a new policy revision, not a new participant.

An agent's policy holds its model and model options. Without one, the agent uses the model Ganbaru recommends from the provider's catalog. Ganbaru never offers provider defaults, because they follow whatever was last chosen in the provider's own tool. Only a provider with no discovered models runs the model set in its own tool. Each device runs the agent through its own installation of that provider family.

The recommendation prefers the native company's balanced flagship, newest version first:

- Anthropic: Opus, then Mythos, Fable, Sonnet, and Haiku.
- OpenAI: Sol, then Astra, Terra, and Luna.
- Google: Neon, then Carbon and Helium.
- Meta: Spark, then Wonder and Ember.
- xAI: the newest numbered Grok.
- Mixed catalogs such as OpenCode: Anthropic, OpenAI, Google, xAI, Meta, then their first listed model.
- Routing entries such as Auto are never recommended.

### Archive and removal

A line or model agent is archived and restored, never deleted. Reason: a device that detects its provider again would recreate it under the same derived ID.

Removing a named agent deletes it on every device when it was never used. Use means it posted, was assigned, mentioned, asked to review or approve, or ran. Configuration is not use. A used named agent is archived instead, so its history keeps its author. A person can restore it, still off.

Archiving waits until the agent's started work, and the queued work this device accepted, stop. Other devices cannot prevent the archive. Queued work of an archived agent does not start until a restore.

### Authority and grants

Nothing grants authority by itself. An agent acts in a channel only after a person adds it there. It then works under the channel's effective access: Talk only, Read only, Ask before commands, or Work on their own. The channel inherits access from the project and the app, and [Chat access control](../../data/access-control.md) resolves it against what the device's provider can enforce.

In a shared space, other people ask a person's agent for work only under that person's grants:

- The channel's agent settings and a shared project's Agents settings manage the grants.
- Each of the person's agents lists who may ask it: everyone with access, or one person. A channel lists the person's agents that are in it, and any other agent that already has a grant.
- An agent without a grant shows as "Only you". Nothing shows where the person cannot grant anything.
- A grant is Talk only (the default), Read only, or Ask before commands, and never Work on their own.
- The first grant to an agent publishes it into the space, at most eight agents per person.
- A grant to someone whose access ended stays listed until it is revoked.
- A published agent stays in the space after its grants are revoked, since there is no unpublish yet.
- A person who mentions an agent without a grant is told to ask its owner to allow it.
- Grants work only while the agent runs on an API key from Anthropic, OpenAI, Google, xAI, or Meta. On a subscription they show as paused, the control says why, and a person who mentions the agent is told that only its owner can prompt it. What other people wrote still reaches the agent as context when its owner prompts it.
- A message from another person never enters a running turn. It waits for the next prompt. [Chat security](../../data/security/chat.md#work-another-person-asks-for) owns the account rule.

A project channel adds only agents on the project's roster, which Project settings manages (see [Settings and scheduling](../projects/settings-and-scheduling.md#agents)). Removing an agent from the roster takes it out of the project's channels.

## Invocation

Ordinary messages never invoke every visible agent. Work starts through an explicit mention, including one a scheduled message posts; a typed assignment or a documented workflow is planned. An agent may propose a schedule, but a person confirms it first. Naming an agent in prose is a reference, not an invocation. An actionable invocation is visible before execution begins.

### Assignments

An invocation creates a work assignment in a reply thread. The assignment links to its triggering message and any previous assignment. When created, it freezes its model and its composed app, project, and channel instructions. [Model and effort](channel-configuration.md#model-and-effort) owns which model work freezes and which model runs on the executing device.

Assignments move through queued, working, waiting for an answer, waiting for approval, ready for review, completed, failed, or cancelled. A settled run ignores later provider events, so a late event cannot reopen it. A failed launch posts one failure message in the thread and keeps the thread's follow-ups pending for Retry.

A reply in an assignment thread continues with that thread's latest agent without a new mention, so review feedback reaches the agent that did the work. This requires the agent to still be in the channel. Planned: when other people can post, a reply continues an assignment only within its author's own authority.

### Which device runs the work

Assignments sync between your devices, and each one runs on a single device. The posting device names the executing desktop, so two devices never run the same work. Android never runs agent work, and a server runs no agents.

- The desktop where the mention was posted runs it, when that desktop can write Chat and the agent's provider is ready there.
- A mention posted where the agent cannot run, as on a phone, runs on the person's desktop that most recently ran that agent, preferring the same channel.
- When the agent never ran, it runs on the person's only desktop. With several desktops and no history, Ganbaru records only the mention.
- Work sent to a desktop whose provider is not ready waits there, visible and stoppable, until the provider is ready.

On Android, an agent's card shows the model and plan limits of the desktop that would run it, or says that no desktop can.

When the executing device stops writing Chat, as after a device removal, another device that can run the agent takes over its active work. Unstarted work moves over. Started work fails with a reason, so Retry can run it again. Finished work never runs again. Planned: a Start action in the timeline for a mention that no desktop started.

### Work from your other devices

Work from any device starts by itself on the device that runs it, the same as work posted there. Reason: a vault syncs one person's devices, so a mention, reply, or scheduled message from another of their devices is the user's own. Replies waiting after a restart continue when the agent can run on this device. For a lost or compromised device, the mitigation is to remove it from sync, which stops its writes. Planned: before a vault is shared with other people, the device that runs their work asks for consent again.

### Cancel, review, and scheduled messages

Any device can cancel an assignment, and cancelling elsewhere stops the run on the executing device. Cancelled beats completed, so a person can still cancel completed work. A person can retry cancelled work.

Any desktop can review work that is ready for review:

- Accept completes it. Ganbaru refuses Accept while replies still wait on the work.
- Request changes posts a note as a reply that continues the work in the same thread. Ganbaru refuses it while no device can run the agent, so a review never leaves a reply that no run delivers.
- Any other reply to reviewed work counts as Request changes.

[Scheduled sends](conversations.md#scheduled-sends) owns which device sends a scheduled message and when.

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

Each source travels as its own record with its kind and ID, so message text cannot pose as another source.

### Budget and order

The budget goes first to the trigger and the thread root, then to the newest channel notes, replies, and channel messages. The trigger comes last in the package, so it reads as the request. Long earlier agent replies travel shortened, and replies of people enter before replies of agents, so agents never crowd out what people wrote. The package counts the sources it left out and lists only the sources it sent.

### Follow-ups and continued sessions

Messages posted in the thread while the work runs reach the agent as follow-up records in the same format.

A run that continues the native session of an earlier run receives a delta. The delta holds the trigger and the sources the session has not received in their current form. Deleted notes are withdrawn. Sources count as received only when their run reached the provider and did not fail or get cancelled. The full package stays the audit record.

### Limits on what the package holds

Context assembly follows the channel's access and the execution target. Under Talk only, the package and instructions carry no folder, file name, or path from disk. Assembly never scans the complete vault and never attaches unrelated history because it might be useful. The recorded package makes later review possible without treating provider memory as canonical.

## Results and review

Agents report material outcomes as typed updates (plan, replan, question, approval, failure, result, review). They do not narrate every tool call into a shared channel; detailed execution stays in the run timeline.

Through host tools, agents post plan, replan, and result reports, and suggest channel notes. They ask questions, with answer choices, of the person who assigned the work. A reported result moves the assignment to review. Agents also ask to push through a host tool, and [Push requests](channel-configuration.md#push-requests) owns the push rules.

Each reviewed assignment records whether it was accepted or changes were requested, who reviewed it, and when. Review focuses on decisions and risk:

- What changed or was proposed.
- What could not be completed, and why.
- Which assumptions or approvals affected the outcome.
- What needs human judgment.
- Which checkpoint or files hold the result.

Approval of one result does not grant standing approval for later work. Rejected or superseded proposals stay understandable in history.

The review queue holds, across every channel of the vault, the assignments waiting for an answer, waiting for an approval, or ready for review, in that order. The [notifications list](../notifications.md) shows it.

Failures stay out of the queue, because they have no outcome to record. They show as a failure dot, as [Attention and unread state](conversations.md#attention-and-unread-state) describes. The agent's failed message ends with the failure text, and the newest failure offers Retry. A copy button copies the stored error code and diagnostic text.

Proposals that would change Projects or Calendar stay drafts until a person accepts them through the owning feature's typed command. See [Guided planning and review](../projects/guided-planning.md).

## Delegation

An agent delegates through a host tool to another agent in the channel. The child is a visible assignment in its own reply thread, with its own objective, expected result, and review path. Limits:

- At most two levels below the work a person assigned.
- At most four open children per assignment.

The helper works under the same channel access. Its authority is never broader than the parent's, because the starting device clamps it against the parent's frozen folders. Its outcome is posted back to the parent's reply thread. Cancelling the parent cancels its open descendants.

Parallel work stays visible as separate assignments that a person can cancel one by one, not as hidden provider-native subagents. A failed child never broadens another assignment to compensate.

## Anti-burnout constraints

Coordination should reduce work fragmentation, not create pressure to supervise agents all the time. Defaults favor bounded work, quiet progress, batch review, explicit deadlines, and visible usage. The system must not manufacture urgency, shame inactivity, optimize for message volume, or treat agent activity as proof of human productivity.

Each device sets its own quiet periods in Settings > Notifications, as weekly windows that never sync. A Focus phase also counts as quiet; breaks do not. [Scheduled sends](conversations.md#scheduled-sends) owns how repeating messages wait for them.

### Work notifications

Desktop Chat notifications cover only these, each with its own switch:

- Work waiting for the person (a question or an approval).
- Work ready for review.
- Failures.

Progress, queued work, and completed turns stay silent. Rules:

- A short-lived state passes silently.
- A change does not notify when its reply thread is open in the focused main window.
- During a Focus phase or a quiet period, notifications are held and delivered when it ends. They are also held while the quiet state cannot be read yet. Several held changes arrive as one summary.
- Notifications do not depend on an open Chat view.
- Only the device that executed the work notifies. Every device still lists waiting work in its notifications list and marks failures.
- Notifications name the agent, channel, and kind. A failure reason appears only when the device allows notification content.

### Message notifications in shared spaces

In a shared space, a desktop also notifies its person of a message that mentions them and of a message in their direct conversations. Rules:

- The verified author names the notification.
- It never notifies for the person's own writing or for a mention of someone else.
- It shares the waiting for you switch and follows the same Focus and quiet period holding.
- It does not notify when the place is open in the focused main window, or for what was already unread at startup.
- It shows the message text only when the device allows notification content.
- A burst of messages stays one notification where the system allows it (Linux).

Messages in the personal space never notify, since its agents reach the person through the notifications list. On Android, a background sync pass posts these mentions and direct messages as system notifications, also while the app is closed, under the same rules.

### Usage

Work carries no token or working time limit. It runs until it finishes, fails, or a person stops it. When a provider usage limit stops work, every device shows the reset time the provider reported. Nothing retries automatically after it, so no spend happens unseen.

Ganbaru records each agent's counted tokens and working time per day, summed across devices. No view shows them yet. Working time counts only while the agent works, not while it waits for an answer or approval.

## Authority and safety

Destructive, externally visible, credential-related, security-sensitive, or broad-scope actions require typed boundaries and appropriate confirmation. Revocation stops future reads and context assembly without rewriting legitimate historical messages.

## Human collaboration

Status: Implemented in source, with physical two-person acceptance pending.

People join spaces through contacts, invitations, and the roles that [Contacts and invitations](../collaboration/README.md) defines. That document also fixes how the people and agent flows share one picker, one access step, and one member list. Encryption, key distribution, revocation, historical visibility, offline copies, and conflict resolution belong to the [sync](../../data/sync.md) and permission design.
