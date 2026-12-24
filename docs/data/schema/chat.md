# Chat schema

Chat persistence keeps five concerns apart: organizational conversation, provider execution, authorization, workspace identity, and derived presentation. A project channel therefore stays stable when a provider session fails or is replaced. Provider-native trust never becomes application authority.

[Chat access control](../access-control.md) owns the authorization rules. This document describes durable ownership and relationships. The baseline migration owns exact tables and columns.

## Organizational layer

Project-owned channels are the organizational layer. Each project has a built-in general channel and can have more navigable or archived channels. Channel identity, name, archive state, ordering, and membership do not depend on any provider. A conversation has exactly one channel.

Projects and working folders replicate, so Chat creates defaults on demand. A device that writes Chat creates the project's general channel and each folder's current-folder execution environment when it first needs them. It never creates an environment for an archived folder.

- The general channel's ids derive from the project id, so devices agree on them.
- Chat never creates an archived general channel again. Its name and default flag are fixed.
- Fresh vaults seed no conversations.
- A device that cannot write Chat shows only stored rows.

An organizational id is a kind prefix and 128 random bits. When devices must agree, the id derives from its inputs, for example a reply thread's id from its root message. The ids of a channel and its conversation also commit to the person who created them, so a shared space can bind either row as the root of a child space.

Ordinary commands archive or end organizational rows instead of deleting them. An agent's channel membership ends with a removal timestamp, and every reader filters it. The exception is an archived channel that a person deletes: the delete removes its conversation and everything posted in it, on every device. The app refuses this delete for two channels:

- The default channel, because its id derives from the project and a deleted id is never used again.
- A channel that roots a shared or private space of its own.

Device-local rows that reference an organizational row cascade when that row is deleted.

A channel note is a replicated fact about how work goes in one channel, up to 1000 characters. Only a person writes a note, and a trigger refuses other editors outside the sync applier. An agent can only propose a note. An accepted note takes an id derived from the proposal, so two devices that accept one proposal write one note.

A conversation membership records the participant, an owner or member role, and its removal. An agent's channel membership records only its presence, and the channel's access level sets what the agent may do. In a shared space, a conversation membership names a person or one of the writing person's published agents. Agent channel access stays personal, so another person's model overrides and access choices never reach the space. Navigation sections and the last selected channel are device-local.

Canonical messages and coordination events keep channel, author, sequence, reply or reference provenance, and delivery state. A provider transcript does not replace this history.

A reaction row names a message, the reacting person, and an emoji. Its sync key derives from all three, so devices converge on one row. A person writes reactions only under their own id, and a message holds at most 20 different values.

A direct message is a `direct_message` conversation with no channel. Its id derives from its project, its creator, and the other person, so each person's opening finds the conversation the other created. Broader groups and cross-project workspaces are future schema work.

## Channel and provider-session links

A channel can link several provider sessions over time, in a stable order. A session replacement or handoff creates or updates a link. It does not rewrite earlier channel history.

Provider thread rows store the continuation and execution timeline as the application understands it. Provider-native IDs are opaque handles. They do not encode membership, folder authority, audience, or ownership. Provider configuration is separate, so a provider change does not change historical messages or sessions.

Threads, turns, and activities stay on the device that executes the work. An enrolled phone reads the newest run of an assignment live through the [Chat live read](../sync/exchange.md#chat-live-reads-and-approvals). The read serves only an allowlisted projection, and the phone stores none of it.

## Canonical events and projections

The app validates, bounds, and normalizes provider events, then appends them as canonical application events. Sequence and projection changes commit before the app notifies the frontend. Event, item, and request IDs that a provider numbers per process are scoped to the provider session.

The timeline, turn state, message view, command activity, usage summary, and inspector data are projections. The app can persist them, but they stay rebuildable from canonical events and organizational messages. A rebuild keeps channel and authorization scope.

Turn and thread states change only along the transitions that the Chat state module declares. The app ignores a replayed event that would move a settled turn or a closed thread.

The app keeps provider-reported changed paths only as relative paths that stay below the authorized workspace. Ingestion drops absolute paths, traversal, malformed paths, and diagnostics that carry secrets.

## Assignments and execution targets

An organizational thread or run can stay targetless for discussion and planning. Before native work starts, the application locks the run to exactly one authorized target:

- A managed or externally bound project working folder.
- A private scratch generation.

A run cannot mix both. Constraints and service validation make sure the target belongs to the expected project and scope.

Working-folder identity is portable. Managed paths are relative to the active vault. External absolute bindings, executable paths, Git identity, and filesystem fingerprints stay device-local.

Scratch generations have logical identity, ownership, lifecycle, provenance, and cleanup state. Their native paths stay device-local. Promotion into a managed folder is an explicit transfer, not a target change.

### Daily agent usage

Daily agent usage replicates one row per executing device, agent, and local date. The row key includes the device, so only that device writes it.

- Counted tokens, working seconds, and run count only grow, and they merge by maximum.
- Reads sum the devices for each day within the last 90 local days.

### Provider status

Provider status replicates one row per desktop and provider family, and only that desktop writes it. A phone never runs agents, so it uses these rows to show what the desktop that would run an agent offers. A row holds whether the family can start, a bounded model catalog, and the last plan limits. A catalog that leaves models out to stay within its bound says so, so a phone never reads a missing model as withdrawn.

The desktop never writes model descriptions, probe output, executables, provider homes, paths, account emails, or raw provider payloads. It rewrites a row only when its content changes.

Rows are never deleted, because a deleted sync key cannot be created again. A family that the desktop no longer configures is written as unavailable.

On a device that runs no agents, agent reads attach the row of the desktop that would run new work. That is the enrolled desktop that last ran the agent, else the only enrolled desktop.

## Authorization revisions

Portable rows store participants, memberships, agent access levels and instructions, assignments, standing and remembered approvals, and authorization revisions and revocations. Command receipts stay device-local, because a retry happens on the device that sent the command.

A historical run keeps the revision and target that authorized it. A later access or membership change does not change that meaning after the fact. A reduction can revoke active work, but a more permissive revision does not silently upgrade it.

Resource IDs and references are not grants. Every privileged service resolves current effective authority from the stored relationships and device-local target state.

### Agents and policy revisions

Participants, AI agents, and agent policy revisions replicate. An agent records its provider family. A line or model agent has an id derived from the family and its line or model, and a named agent has a random id.

Policy revision rows are immutable and hold the model selection and provider options. An agent points to one revision, and concurrent model edits keep one pointer. New work uses that revision while it belongs to the agent, else the model that the provider's catalog recommends. An agent holds no role, instructions, safety mode, or home device.

A participant's `archived_at` turns the agent off. `hidden_at` marks a used named agent that a person removed. A hidden agent is always off, and turning an agent on clears both.

Only a named agent is ever deleted. Sync enforces this:

- Sync admits a participant tombstone only for a named agent key, and agent or revision tombstones only as its cascade.
- The local person and derived agents therefore stay undeletable on every replica.
- A policy revision refuses any delete while its agent exists.
- A device never seals a deletion of another participant that its peers would refuse.

A row that names the agent and arrives after its deletion follows the usual late child rules. Cascading children stay hidden. Messages keep their text with a null author, and a sent mention renders from its label snapshot.

### People and published agents

A person's participant id is `person:` plus a digest of the person key, so every device names the same person under the same id. Sync admits a `local_user` participant only under such a key.

No participant row is seeded. Chat finds the local person from `contacts_local_identity` and creates the row idempotently when it needs it. A vault without a person identity has no local participant, and Chat commands report a typed identity-missing error.

An agent that a person publishes in a shared space has an `agent-of:` id that embeds its owner's person digest, so every replica can tell whose agent it is.

- `collaboration_space_agents` lists each published agent per space. Only its owner writes it.
- `collaboration_agent_grants` holds the owner's grants to ask a published agent for work. Only the owner writes them.
- A grant names one person or everyone, never the owner, with a ceiling of talk, read, or ask.
- A revoked grant outranks a concurrent grant.
- The work that a grant allows stays in the owner's personal space.

### Access levels and memberships

Conversations, channels, memberships, and the vault and project agent settings replicate too. The vault, each project, and each channel hold an agent access level (talk, read, ask, or own) and instructions. Effective access is the channel's level, else the project's, else the vault's, which defaults to own. A channel or project level that another person set applies only when it is not wider than this person's own project or vault level. A provider that cannot enforce that level narrows it further, as [Channel-centered agent configuration](../../features/chat/channel-configuration.md) defines.

Concurrent edits merge toward less access:

- Concurrent edits of one access level keep the narrower level. An edit made after seeing the other edit wins.
- Concurrent instruction edits keep one version and surface a conflict.
- Memberships carry a derived `sync_key`, so devices that add the same membership write one row.
- Concurrent membership edits keep the removal first, then the demotion. An edit made after seeing a removal replaces it.
- A concurrent archive of a channel or conversation outranks an unarchive.

After sync applies a settings row, channel, membership, archived agent, or deleted conversation, the materialize hook revokes the active authorizations that current access and memberships no longer cover. A narrowing at any scope therefore reaches every channel that inherits it. A widening or a repeated apply revokes nothing. On desktop, the revocation drain then stops every active run whose authorization no longer exists, and it retries a failed shutdown. Android never holds an active authorization, because runs execute only on desktop.

### Standing push approvals

Standing push approvals replicate with the memberships. [Chat security](../security/chat.md#push-requests) owns the push rules.

- An approval names a channel, agent, working folder, push URL, and destination branch, and records the approving person.
- Only a person can approve. Revoking keeps the row.
- A revocation outranks a concurrent re-approval. An approval made after seeing the revocation is active again.
- Archiving the agent or ending its channel membership revokes the matching approvals.
- The services revoke the approvals of a channel whose effective access drops below ask, also after a synced narrowing.
- Deleting the channel, agent, or folder deletes its approvals.

Push request claims are device-local. Each records a push this device began and whether the commit reached the remote.

### Remembered approvals

Remembered approvals replicate the same way. [Chat security](../security/chat.md#remembered-approvals) owns the rules that a request offers. An approval names a channel conversation, agent, subject kind (URL origin, command, or tool), and subject key. It records the approver and the effective channel access it was granted under. Revocation works as for push approvals. An approval matches no request while the channel's effective access ranks below that access, and the services then revoke it.

### Channel timeline

The channel timeline replicates as well: reply threads, conversation items, messages, their immutable revisions, message references, and read cursors.

Items order by `(order_key, id)` within the root timeline or one reply thread, so concurrent posts read in the same order on every device. Every range comparison uses that pair. An item's scope and kind never change. The executing device can move a delivered steer or queued reply after the last item of its thread, and every device then reads the same placement. Read cursors only move forward.

A revision's Markdown is limited to 128 KiB and its rich content to 192 KiB, so one revision fits an operation. Longer provider output is cut and marked truncated.

Only a message's author edits or deletes it, and sync accepts a revision or delete only from the author's writer.

- An edit adds a revision.
- A delete removes every revision with its references. The item keeps its place as a placeholder.
- A delete that meets a concurrent edit stays deleted.

Search rows follow local writes and synced messages. A deleted message leaves the index on every path.

Mention targets keep unchecked ids, so a deleted target renders from its label snapshot. A channel reference names a channel of its message's space or an ancestor space. It shows as unavailable when the channel is not on this device.

## Drafts, attachments, and context

Drafts belong to an exact organizational scope and can reference managed attachments. Imported bytes live in the `chat/attachments` asset class as `{sha256}.{ext}`, so equal bytes share one file. Source absolute paths are not persisted.

A message revision holds at most 20 attachments, as rows that carry the attachment by value. The attachment therefore travels with the revision, and its file moves as a managed asset. `chat_attachments` rows are device-local, and the materialize hook creates them for attachments in folders this device holds.

A draft save names the stored version it was based on. Rust refuses the save when another window has saved since. A send stores its snapshot unconditionally, because the send already acted on it.

Message, scheduled message, draft, and queued reference rows control attachment retention. Chat never deletes attachment files itself. The sync asset sweep removes a file once no reference and no device-local attachment row names it. Browser artifact cleanup removes its own files after it rechecks current references.

### References and context

Context packages, mentions, workspace file references, channel references, and selected Notes or tasks store identity and provenance. Resolving them repeats current authorization.

- A person mention names a `person:` id. Scheduling and posting it require that the person reads the destination conversation.
- Task and Notes page links name a task or page of the destination conversation's project that is open when posted.

Materialized provider context records enough scope and revision to support revocation and continuation disposal.

A run records why it started, the instruction and model digests it launched under, and whether it got the full context or a delta. These values are fixed once the run leaves starting. A device-local list records each context source and content digest that a started run received.

## Checkpoints, review, and restore

Git checkpoints, changed-file review, patches, and restoration keep the exact run, thread, working-folder, authorization, and Git storage identity. They never identify a repository only by remote URL, branch name, or a path that can change.

Checkpoint capture and restore run bounded native work around explicit database phases. A failed filesystem or Git operation leaves a recoverable status and a cleanup record. It never commits a false success.

Review artifacts derive from authorized repository state. Persisted patch or preview data is bounded and scoped. Restoring an older checkpoint does not roll back organizational messages, membership, approvals, or unrelated vault data.

## Terminals, previews, and workspace observation

A terminal session belongs to one channel and working folder. Browser previews, internal file tools, and workspace observers keep the exact thread and execution target identity. Native process handles, ports, absolute paths, watcher state, and saved terminal layouts are device-local.

Only one provider driver generation owns an active thread at a time. A stopped or mismatched generation cannot append projection events. Workspace observation stores bounded events and falls back to typed invalidation on overflow.

Preview and terminal metadata in SQLite is evidence or resumable presentation state. It is not ambient process authority. A restart requires fresh target and authorization checks.

Model preview tool calls and organizational host tool calls keep app-owned audit rows, with the tool, an argument hash, the outcome, and the result size.

## Coordination and command receipts

Scheduling, follow-ups, interaction responses, handoffs, and other coordination commands have a stable request or receipt identity where a retry can occur. A replay of an accepted command cannot duplicate a message, assignment, or provider action, even while the first is still being claimed. The app prunes settled command receipts after a week.

A queued follow-up keeps its thread for life. A sent or cancelled follow-up is never revived.

Canonical organization state commits before process notifications. A failed delivery retries the intended command without inventing another organizational event.

### Work assignments

Work assignments, their inputs, semantic updates, and scheduled messages replicate only within the personal space. A shared space holds none, because they carry model selections, resolved instructions, folder ceilings, and the executing device. The sync write rules hold invalid one forged into a shared space.

Each assignment and scheduled message records an immutable executing device. Only that device dispatches, writes active states, delivers inputs, answers approvals, and sends.

- An assignment runs on the desktop that posted the trigger, when the agent's provider is ready there.
- Otherwise the posting device names the enrolled desktop that last ran that agent, else the only enrolled desktop. With neither, it stores only the mention, and a later Start on a desktop creates the assignment.
- A scheduled message runs on the device named on its row, and posts as that device's writer.

An assignment's id derives from its trigger, its agent, and the assignment it follows, so concurrent Starts of one mention merge.

Active work is stranded when its executing device can no longer write Chat. A device that can write Chat takes it over. Unstarted work moves to a successor with its pending inputs. Started work fails with a reason that Retry resolves by rerouting it. Successor ids derive from the stranded assignment, so takeovers on two devices merge.

A delegated assignment carries its parent, its depth, its objective, and its folder ceiling, all immutable. Depth is at most 2 below the root. [Delegation](../../features/chat/agents-and-coordination.md#delegation) owns the user rules. The starting device clamps a child against the parent's current authorization, so a concurrent narrowing cancels the child before it starts. Outcome reports to the parent take ids derived from the child, so copies from two devices merge. A device that revokes a parent's authority cancels the descendants, because authorizations stay device-local.

Any device can settle an assignment or cancel a scheduled message. Concurrent states resolve in this order:

1. Cancelled.
2. Failed.
3. Completed.
4. Ready for review.
5. The rest.

The review outcome, reviewer, and review time exist only on completed work, and a table constraint holds that rule. The executing device stops a run whose assignment settled or was deleted on another device. A run that a provider usage limit ends fails its assignment, and the replicated failure carries the reported reset time.

An assignment freezes the model selection and the joined vault, project, and channel instructions that it starts with. A continuation copies them unless its trigger switches the model with `/model`. The executing device records the display name of the model that ran, so a reply thread can name it after the catalog drops it.

#### Inputs

An input is a steer into a working run or a queued continuation. [Replies to active work](../../features/chat/conversations.md#replies-to-active-work) owns the user behavior.

- An input's id derives from its message, so rerouting it updates the row instead of replacing it.
- A delivered input records the message revision that the run received.
- Concurrent delivery states resolve delivered, then failed, then ignored, then pending. A cancel that crosses a delivery therefore loses to what the run already read.
- Only the author edits a pending input. The app refuses to edit or cancel an input that left pending.
- The hold flag and the order are separate merge groups, so a concurrent hold and reorder both survive.

### Scheduled messages

A scheduled message's request is limited to 256 KiB and 256 references, so it fits one operation. It names exactly one destination: a channel or a direct message. The partner of a direct message sees nothing until it posts.

Sending posts under ids derived from the command id and deletes the scheduled row in the same transaction, so a retry or a second device cannot post it twice. A repeating message posts each occurrence under ids derived from the occurrence too, and advances its progress only while the progress still names that occurrence.

A repeating message has one recurrence row with its rule and its progress. The executing device advances the progress. An edit concurrent with an advance can repeat or drop one occurrence. This is accepted because the edit is an explicit reschedule. An occurrence missed by more than 10 minutes is skipped, and quiet period state stays device-local. A cancel on any device removes the series over any concurrent progress.

A confirmed schedule proposal takes ids derived from the proposal item, so confirming it on two devices yields one message.

An edit made on another device while the executing device sends is lost, and the post carries the content the executing device had. This is accepted because the race is narrow, and recovering the edit would make scheduled content a recovery root.

Dispatch claims, attempts, and send receipts stay device-local.

## Cleanup and retention

Provider sessions, attachments, scratch generations, checkpoints, browser artifacts, and native processes have different retention needs. A cleanup record states the exact logical target, reason, attempt state, and safe retry information. It exposes no secrets and no unnecessary absolute paths.

Deleting a provider continuation does not cascade into the channel. Archiving a channel does not by itself delete provider-native state. Deleting a conversation, locally or by sync, cascades away its runs and authorizations. Triggers then queue the provider threads and scratch directories that those runs leave on this device, and the revocation drain removes them after the runs stop.

Chat foreign keys into projects and working folders cascade on delete. Deleting a project therefore removes the same Chat rows on every replica, and no device can refuse it.

The project of a conversation and its channel is fixed at creation and nullable. A guest of a channel share holds the channel without the project. Such a channel shows in no project list or search, and it gets no working folder, agent run, or terminal.

The app refuses to remove an external working folder while Chat references it. Audit rows stay immutable while their parents exist. Audit rows are authorization revisions and their sources, scratch generation sources, and scratch promotions.

Revocation cleanup has priority over convenience retention. A continuation that materialized restricted context is stopped, and discarded or quarantined before reuse, as [Chat access control](../access-control.md) specifies.

## Device-local boundary

The active vault database can store provider-native continuation IDs, organizational identities, and portable execution history. It never stores secret values, provider homes, executable paths, probe process state, external absolute folder bindings, native terminal handles, or loopback credentials. The app resolves secrets from the operating-system credential store only at the native boundary that needs them.

These records are device-local and never replicate:

- Run attempt details and the context sources each run received.
- Per-run usage: tokens, cost, and working time. Working time counts only while the run works, never while it waits for an answer or approval.
- Secret requests, which never hold the value.
- Provider readiness, model catalogs, and plan limits. Only the reduced provider status leaves the device.
- Provider configuration, credential references, composer selections, and panel sizes, in the device preference file.

Chat behavior is portable `chat.behavior.*` preferences that replicate, including the notification switches, because what deserves attention is personal policy. The multiline terminal paste confirmation and notification content inclusion are device preferences. A safety prompt must not follow a peer, and what a lock screen can show depends on the device.

LAN sync replicates the Chat rows that the sections above mark as replicated. Replicating the rest of the portable organization and authorization records is later work. Device-local bindings, process state, and credentials never replicate.
