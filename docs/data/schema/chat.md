# Chat schema

Chat persistence keeps five concerns apart: organizational conversation, provider execution, authorization, workspace identity, and derived presentation. A project channel therefore stays stable when a provider session fails or is replaced. Provider-native trust never becomes application authority.

[Chat access control](../access-control.md) owns the authorization rules. This document describes durable ownership and relationships.

## Organizational layer

Project-owned channels are the organizational layer. Each project has a built-in general channel and can have more navigable or archived channels. Channel identity, name, archive state, ordering, and membership do not depend on any provider. A conversation has exactly one channel.

Projects and working folders replicate, so Chat creates defaults on demand. A device that writes Chat creates the project's general channel and each folder's current-folder execution environment when it lists channels, environments, or assignment targets, or resolves a run target. It never creates an environment for an archived folder.

- The general channel's ids derive from the project id, so devices agree on them.
- Chat never creates an archived general channel again.
- Its name and default flag are fixed. Its archive state can change.
- Fresh vaults seed no conversations.
- A device that cannot write Chat shows only stored rows.

An organizational id is a kind prefix and 128 random bits. When devices must agree, the id derives from its inputs: a reply thread's id from its root message, and a work assignment input's id from its message. Ids fit the 128-byte bound of a sync row key.

Ordinary commands archive or end organizational rows instead of deleting them. Agents are archived. An agent's channel membership ends with a removal timestamp, and every reader filters it. The exception is an archived channel that a person deletes: the delete removes its conversation and cascades to everything posted in it, on every device. The app refuses this delete for two channels:

- The default channel, because its id derives from the project and a deleted id is never used again.
- A channel that roots a shared or private space of its own.

Device-local rows that reference an organizational row cascade when that row is deleted.

A channel note is a short fact about how work goes in one channel, up to 1000 characters. `chat_channel_notes` stores it as replicated organizational content, and it is deleted with its channel.

Only a person writes a note. Outside the sync applier, a trigger refuses a note whose editor is not the local person or a human participant. An agent can propose a note. A person accepts it into a row whose id derives from the proposal, so two devices that accept one proposal write one note. A dismissal is a deleted row with the same id.

A conversation membership records the participant, an owner or member role, and its removal. An agent's channel membership adds only its presence. The channel's access level sets what the agent may do. In a shared space, a conversation membership names a person or one of the writing person's published agents. Agent channel access stays personal to each person, so another person's model overrides and access choices never reach the space. Personal navigation sections and the last selected channel are device-local presentation state, not shared membership.

Canonical messages and coordination events keep channel identity, author or actor identity, sequence, reply or reference provenance, and delivery state. A provider transcript does not replace this history.

A reaction is a `chat_message_reactions` row with these rules:

- It names a posted message, the reacting person's participant id, and an `emoji:` or `custom-emoji:` value.
- Its sync key derives from all three, so devices converge on one row.
- It replicates with the message's conversation. A writer writes it only under their own person id.
- A message holds at most 20 different values.
- Removing the message row cascades to its reactions. A soft delete removes only the author's own reactions, and reads hide the rest.

The ids of a channel and its conversation commit to the person who created them. A shared space can therefore bind either row as the root of a child space. A channel id that a client requests keeps its unique part and gains the creator's tag.

A direct message is a `direct_message` conversation with no channel. Its id derives from its project, its creator, and the other person, so each person's opening finds the conversation the other created. Broader groups and cross-project workspaces are future schema work and need a later migration and feature specification.

## Channel and provider-session links

A channel can link several provider sessions over time, in a stable order. A link shows which execution continuation served which organizational scope, and when. A provider session replacement or handoff creates or updates a link. It does not rewrite earlier channel history.

Provider thread rows store the continuation and execution timeline as the application understands it. Provider-native IDs are opaque handles. They do not encode membership, folder authority, audience, or ownership.

Threads, turns, and activities stay on the device that executes the work. An enrolled phone reads the newest run of an assignment live from that device through the [Chat live read](../sync.md#exchange). The read serves only an allowlisted projection of that run's turn, with messages cut to their last 64 KiB. The phone stores none of it.

Provider configuration and model mapping are separate from provider sessions. A change to a configured provider does not change historical messages or sessions.

## Canonical events and projections

The app validates, bounds, and normalizes provider events, then appends them as canonical application events. Sequence and projection changes commit before the app emits a lightweight frontend notification. Event, item, and request IDs that a provider numbers per process are scoped to the provider session. Only events of its own thread update a projection row keyed by a provider item ID.

The combined timeline, turn state, message view, command activity, usage summary, and inspector data are projections. The app can persist them for performance, but they stay rebuildable from canonical events and organizational messages. A rebuild keeps channel and authorization scope.

Each provider thread keeps a device-local change clock, which every timeline row or turn write advances, and a bounded record of deleted rows. A live reader rereads only rows written since the clock value it last saw, and reloads in full when the record is too short.

Turn and thread states change only along the transitions that the Chat state module declares. The app ignores a replayed or duplicate turn event that would move a settled turn or a closed thread. A provider thread records archiving only by `archived_at`. Readers report that as the archived state, while the stored state keeps its activity.

The app converts provider-reported changed paths to canonical relative paths only after it verifies that they stay below the authorized workspace. Ingestion removes absolute paths, traversal, malformed paths, duplicates, and diagnostics that carry secrets.

## Assignments and execution targets

An organizational thread or run can stay targetless for discussion and planning. The schema permits targetless Chat assignments. Before native work starts, the application locks the run to exactly one authorized target:

- A managed or externally bound project working folder.
- A private scratch generation.

A run cannot mix both. Target consistency constraints and service validation make sure that a selected folder or scratch environment belongs to the expected project and logical scope.

Working-folder identity is portable. Managed paths are relative to the active vault. External absolute bindings, executable paths, Git identity, and current filesystem fingerprints stay device-local.

Scratch generations have logical identity, ownership, lifecycle, provenance, and cleanup state. Their native paths stay device-local. Promotion into a managed folder is an explicit transfer, not a target change.

### Daily agent usage

Daily agent usage (`chat_agent_usage_daily`, table 399) replicates one row per executing device, agent, and local date. The row key includes the device, so only that device writes it.

- Counted tokens, working seconds, and run count only grow, and they merge by maximum.
- A row follows its agent when the agent is deleted.
- The executing device adds the increase since its last flush every minute and when a run stops working.
- The `summarized_*` columns of `chat_agent_run_usage` record what each run already added, so a flush counts nothing twice.
- Usage lands on the device's local date at flush time.
- Reads sum the devices for each day within the last 90 local days.

### Provider status

Provider status (`chat_provider_device_status`, table 402) replicates one row per desktop and provider family. The row key includes the device, so only that device writes it. A phone never runs agents, so it uses these rows to show what the enrolled desktop that would run an agent offers.

A row holds these parts:

- Whether the family can start on that desktop.
- A compact model catalog: model ids, display names, availability, and the labels of choice and on or off options, bounded in count and length.
- The last plan limits that the provider reported, with their observation time.
- A change time for each of those three parts.

The desktop never writes model descriptions, instance ids, probe output, executables, provider homes, paths, account emails, or raw provider payloads. Plan limits keep only the usage windows that the plan limit display reads.

The desktop rewrites a row only when its content changes, so a probe or catalog refresh that finds nothing new writes nothing. Unchanged plan limits take a newer observation time at most every 30 minutes. Readers that treat hour-old limits as stale therefore keep current ones.

Rows are never deleted, because a deleted sync key cannot be created again. A family that the desktop no longer configures is written as unavailable, with an empty catalog and no limits.

On a device that runs no agents, agent reads attach the row of the device that would run new work of the agent. That is the enrolled desktop that last ran it, else the only enrolled desktop. Only enrolled devices that still write Chat count.

A run that a provider usage limit ends fails its assignment with `state_reason` `provider_usage_limit`. Its `failure` update has a payload with `code` and `resetsAt`.

## Authorization revisions

Portable rows store these records:

- Participants and memberships.
- The agent access levels and instructions of the vault, projects, and channels.
- Assignments.
- Standing push approvals and remembered approvals.
- Authorization revisions and revocations.

Command receipts stay device-local, because a retry happens on the device that sent the command.

A historical run keeps the revision and target that authorized it. A later access or membership change does not change that meaning after the fact. A reduction can revoke active work, but a more permissive revision does not silently upgrade it.

Resource IDs and references are not grants. Every privileged service resolves current effective authority from the stored relationships and device-local target state.

### Agents and policy revisions

Participants, AI agents, and agent policy revisions replicate. An agent records its provider family.

- A line or model agent has an id derived from the family and its line or model.
- A named agent has a random id.
- Each agent names its model through a pointer to one of its policy revisions.

Revision rows are immutable and hold the model selection and provider options. They store no number: the displayed revision counts the agent's rows in `(created_at, id)` order. The pointer is a plain register, so concurrent model edits keep one. New work uses the named revision while it belongs to the agent, else the model that the provider's catalog recommends. An agent holds no role, instructions, safety mode, or home device.

A participant's `archived_at` turns the agent off. `hidden_at` marks a used named agent that a person removed, and Settings lists it only on request. A table constraint keeps a hidden agent off. Both columns share one merge group, so a concurrent archive and turn-on settle as one state. Turning an agent on clears both.

Only a named agent is ever deleted. Its id is `agent:` and 32 lowercase hex digits. Participants, agents, and policy revisions are ordinary deletable tables, but sync limits tombstones:

- Sync admits a participant tombstone only for a named agent key.
- Sync admits an agent or policy revision tombstone only as the cascade of such a delete.
- The local person and derived agents therefore stay undeletable on every replica.
- A policy revision refuses any delete while its agent exists, including a delete that sync applies.
- A person's device refuses to delete any other participant, so it never seals a deletion that its peers would refuse.

A row that names the agent and arrives after its deletion follows the usual late child rules, without a recovery offer:

- Cascading children, such as channel access, work assignments, and scheduled message mentions, stay hidden. A scheduled message that lost its mention then fails when due.
- Messages keep their text with a null author.
- A sent mention keeps naming the absent agent and renders from its label snapshot.

### People and published agents

A person's participant id is `person:` and the 32 characters of the contact id, derived from the person key, so every device names the same person under the same id. Sync admits a `local_user` participant only under such a key.

An agent that a person publishes in a shared space has the id `agent-of:`, the 32 digest characters of its owner's person id, `:`, and 32 lowercase hex digits. Every replica can therefore tell whose agent it is.

- `collaboration_space_agents` lists each published agent per space, with its name, hue, and provider label. Only its owner writes it.
- `collaboration_agent_grants` holds the owner's grants to ask a published agent for work in a space. Only the agent's owner writes it.
- A grant names one person or everyone, never the owner. It has a ceiling of talk, read, or ask.
- A grant's revoked flag outranks a concurrent grant when rows merge.
- The work that a grant allows stays in the owner's personal space.

No participant row is seeded. Chat finds the local person by lookup: the id is `person:` plus the digest of the key in `contacts_local_identity`. Chat creates the row idempotently when it connects and when a project creates its owner membership. A vault without a person identity has no local participant. Chat commands then report a typed identity-missing error (`NotFound` with field `personIdentity`). The id follows the identity row, so a snapshot copy keeps resolving it.

### Access levels and memberships

Conversations, channels, conversation memberships, AI channel memberships, the vault agent settings row, and project agent settings replicate too. The vault row, each project, and each channel hold an agent access level (talk, read, ask, or own) and up to 16384 characters of instructions. A project or channel level left null inherits. The vault defaults to own. Effective access is the channel's level, else the project's, else the vault's. A provider that cannot enforce that level narrows it further, as [Channel-centered agent configuration](../../features/chat/channel-configuration.md) defines.

Concurrent edits merge as follows:

- Concurrent edits of one access level keep the narrower level, and an explicit level outranks inheriting. An edit made after seeing the other edit wins.
- Concurrent instruction edits keep one version and surface a conflict.
- Memberships carry a `sync_key` derived from their key columns, so devices that add the same membership concurrently write one row.
- Concurrent edits of one membership keep the removal first, then the demotion.
- An edit made after seeing a removal replaces it, so a re-add converges to active.
- A concurrent archive of a channel or conversation outranks an unarchive.

The materialize hook runs after sync applies a settings row, a channel, a membership, an archived agent, or a deleted conversation. It bumps the audience of changed memberships. It revokes the active authorizations that the current access and memberships no longer cover. A narrowing at any scope therefore reaches every channel that inherits it, and a widening or a repeated apply revokes nothing. A deleted membership or conversation no longer names its agent, even when a cascade removed it. The hook therefore checks every agent that has an active authorization in the same way.

Deleting a conversation also cascades away the authorizations whose destination it was, and their runs, so no revocation job can name them. The hook, or a local delete after it commits, wakes the revocation drain. On desktop, the drain stops every active run whose host-tool scope names an authorization that no longer exists. It keeps the scope until the provider's shutdown succeeds, so it retries a failed shutdown.

Android never holds an active authorization, because runs execute only on desktop.

### Standing push approvals

Standing push approvals (`chat_push_approvals`) replicate with the memberships. [Chat security](../security/chat.md#push-requests) owns the push rules.

- An approval names a channel, agent, working folder, push URL, and destination branch. Its `sync_key` derives from them.
- It records the approving person and `revoked_at`. Revoking keeps the row.
- Concurrent edits resolve a revocation first, so a concurrent re-approval stays revoked. An approval made after seeing the revocation is active again.
- Local triggers refuse an approval whose approver is not a person.
- Local triggers revoke the matching approvals when the agent is archived or its channel membership is removed or deleted.
- The services revoke the approvals of a channel whose effective access drops below ask. This includes a narrowing that sync applies and the hook reports.
- Sync applies rows without the triggers. The revocations that triggers write replicate like any edit.
- Deleting the channel, agent, or folder deletes its approvals.

Push request claims (`chat_push_request_claims`) are device-local. Each row is a request that this device began pushing. It holds the claiming process token (null once released), the commit being pushed, and whether the commit reached the remote.

### Remembered approvals

Remembered approvals (`chat_remembered_approvals`) replicate the same way. [Chat security](../security/chat.md#remembered-approvals) owns the rules that a request offers.

- An approval names a channel conversation, agent, subject kind (`url_origin`, `command`, or `tool`), and subject key. Its `sync_key` derives from them.
- It records the approving person, the effective channel access it was granted under, and `revoked_at`.
- Revocation, the approver trigger, and the membership and archive triggers work as for push approvals.
- An approval lapses and matches no request while the channel's effective access ranks below the access it was granted under. The services then revoke it, also after sync applies a narrowing.

### Channel timeline

The channel timeline replicates as well: reply threads, conversation items, communication messages, their immutable revisions, message references with their target rows, and conversation and reply thread read cursors.

Items order by `(order_key, id)` within the root timeline or one reply thread, so concurrent posts that take one order key read in the same order on every device. An item's scope and kind never change. Its order key and `created_at` form one register group. Here `created_at` is when the item entered its scope.

The executing device can deliver a person's steer or queued reply, or turn it into a follow-up. It then moves the item after the last item of its thread and sets `created_at`. The message keeps its posting time. Every device reads the same placement. A device that has the item before its input shows it where it was posted until the input arrives.

- Page, unread, history, and channel reference range comparisons use the `(order_key, id)` pair.
- A history granted from a point stores the order key after the channel's last root item.
- A channel reference range stores its lower and upper positions.
- Reads count replies instead of storing a reply count. Revision display numbers count the message's revisions in `(created_at, id)` order.
- Read cursors carry a derived `sync_key` and only move forward. A concurrent earlier read never moves another device's cursor back.

A revision's Markdown is limited to 128 KiB and its rich content to 192 KiB, so one revision fits an operation. The app cuts projected provider output longer than the Markdown limit at a character boundary. Its rich content marks it truncated, and the timeline shows that.

Search rows follow local writes through insert triggers that stay quiet while sync applies, and the materialize hook rebuilds them for synced messages and revisions. A deleted message leaves the index on every path.

Only a message's author edits or deletes it.

- An edit adds a revision and moves `current_revision_id` and `edited_at`, a surfaced register.
- A delete sets `deleted_at` and removes every revision, with their references and attachment references. The item keeps its place and reply thread as a placeholder, and its attachments become collectable.
- Sync accepts a revision or delete only from the author's writer.
- A delete that meets a concurrent edit stays deleted.

Mention targets keep unchecked ids, so a deleted folder leaves its targets to render their label snapshots. A channel reference names a channel of its message's space or of an ancestor space. A message read lists the current name of each channel reference. It lists none when the channel is not on this device, and the link then shows as unavailable under its label snapshot.

## Drafts, attachments, and context

Drafts belong to an exact organizational scope and can reference managed attachments. Imported bytes live in the `chat/attachments` asset class of the active vault, named `{sha256}.{ext}`, so attachments with equal bytes share one file. Source absolute paths are not persisted.

A message revision holds at most 20 attachments, as rows that the revision owns. Each row carries the attachment by value: id, working folder, kind, display name, content type, size, and digest. The attachment therefore travels with the revision, and its file moves as a managed asset. An empty text attachment names no asset.

`chat_attachments` rows are device-local. The materialize hook creates one for each attachment that an applied revision names, when this device holds the attachment's working folder.

A draft save names the stored version it was based on. Rust refuses the save when another window has saved since, and the composer then shows the stored version and says that it replaced recent local edits. A send stores its snapshot unconditionally, because the send already acted on it.

Thread and channel changes carry revision checks. After a draft save or a thread or channel change, the other windows of the vault reread what changed, and they never announce the reread, so windows do not echo each other. A composer reloads its draft only while it has no unsaved edits.

Message, scheduled message, draft, and queued reference rows control attachment retention. Chat never deletes attachment files.

- Deferred cleanup removes a `chat_attachments` row only when no reference names its digest.
- The sync asset sweep removes a file once no replicated reference and no device-local attachment row names it.
- Browser artifact cleanup, unlike attachment cleanup, removes its own files. It rechecks current references first, treats an already missing file as a recoverable result, and records bounded retry state.

### References and context

Context packages, mentions, workspace file references, channel references, and selected Notes or tasks store identity and provenance. Resolving them repeats current authorization.

- A person mention is a participant reference whose target names a `person:` id, which has no participant row. A scheduled message stores it in the `person_id` column of its reference instead of `participant_id`. Scheduling and posting it require that the person reads the destination conversation.
- Task and Notes page links are message references of kinds `task` and `notes_page`. Their target rows name a task or page of the destination conversation's project that is open when posted. The target rows are `chat_task_reference_targets`, `chat_notes_page_reference_targets`, and the `task_id` and `page_id` columns of scheduled message references.
- The `chat_search_reference_items` command lists the task and page candidates.

Materialized provider context records enough scope and revision to support revocation and continuation disposal.

When the app inserts an agent run, the run records these values:

- Why it started: fresh, continuation, handoff with its reason, or retry.
- The instruction and model selection digests that it was launched under.
- Whether it received the full context, or a delta of only the sources that its continued session had not received.
- The bytes sent.

These values are fixed once the run leaves starting. A continuation whose provider opens a new native session records a handoff with the full context before that point. `chat_agent_run_delivered_sources` lists each context source and content digest that a started run received.

A package source is the trigger, a thread root or reply, a channel message, an attachment, a resource, or a channel note. The package counts the channel notes it left out, together with the replies and channel messages it left out. A removal delivery records that a session was told that a note it received was deleted.

## Checkpoints, review, and restore

Git checkpoints, changed-file review, patches, and restoration keep the exact run, thread, working-folder, authorization, and Git storage identity. They never identify a repository only by remote URL, branch name, or a path that can change.

Checkpoint capture and restore run bounded native work around explicit database phases. A failed filesystem or Git operation leaves a recoverable status and a cleanup record. It never commits a false success.

Review artifacts derive from authorized repository state. Persisted patch or preview data is bounded and scoped. Restoring an older checkpoint does not roll back organizational messages, membership, approvals, or unrelated vault data.

## Terminals, previews, and workspace observation

A terminal session belongs to one channel and working folder. Browser previews, internal file tools, and workspace observers keep the exact thread and execution target identity. Native process handles, ports, absolute paths, and watcher state are device-local runtime data.

Saved terminal layouts (`chat_terminal_layouts`) are keyed by channel and working folder and are deleted with either. They stay device-local, because the terminals they describe run only on this device.

Only one mutable provider driver generation owns an active thread at a time. A stopped or mismatched generation cannot append ordinary projection events. Workspace observation coalesces bounded semantic events. On overflow it uses typed invalidation instead of persisting an unbounded path stream.

Preview and terminal metadata in SQLite is organizational evidence or resumable presentation state. It is not ambient process authority. A restart requires fresh target and authorization checks.

Each model preview tool call in a direct session has an app-owned audit row keyed by its turn. The row holds the tool name, an argument hash, the outcome, and the result size. The rows also hold the turn's call and byte budget, and they are deleted with the turn. Organizational host tool calls keep their own audit rows, keyed by the authorization revision.

## Coordination and command receipts

Scheduling, follow-ups, interaction responses, handoffs, and other coordination commands have a stable request or receipt identity where a retry can occur. A replay of an accepted command cannot duplicate a message, assignment, or provider action. This holds even when the duplicate arrives while the first is still being claimed. The app prunes completed and failed command receipts a week after they settle, which is far longer than any client retry.

A queued follow-up keeps its thread for life. Saving it again replaces only that thread's follow-up that is still queued. A sent or cancelled follow-up is never revived.

Canonical organization state commits before process notifications. If process delivery fails, the retry state identifies the intended command without inventing another organizational event.

### Work assignments

Work assignments, their inputs, semantic updates, and scheduled messages with their owned references and recurrences replicate only within the personal space. A shared space holds none, because they carry model selections, resolved instructions, folder ceilings, request payloads, and the executing device. The sync write rules hold invalid one forged into a shared space.

Each assignment and scheduled message records an immutable executing device:

- For an assignment, it is the desktop that posted the trigger, when that desktop can run new work and the agent's provider is ready there. Otherwise it is the enrolled desktop that the posting device chose.
- For a scheduled message, it is the device named on its row. That device can differ from the device that wrote the row.

A scheduled post is attributed to the writer of that executing device. An assignment's id derives from its trigger, its agent, and the assignment it follows, so concurrent Starts of one mention merge.

Active work is stranded when its executing device can no longer write Chat, as after a device removal or a revoked writer. A device that can write Chat takes it over:

- Unstarted work moves to a successor assignment, with its pending inputs.
- Started work fails with a reason that Retry resolves by rerouting it.
- Start reroutes a stranded assignment only while it is still active.
- Every reroute derives its successor id from the stranded assignment, so takeovers on two devices merge.

A delegated assignment carries these immutable fields, and it is deleted with its parent:

- Its parent.
- Its depth below the root: at most 2. A local write sets exactly one more than the parent's depth. A device that delegates from synced work first checks the stored chain.
- Its objective, expected result, and folder ceiling.

A successor of delegated work keeps those fields. A concurrent narrowing of the parent's authority cancels the child before it starts, because the starting device clamps the child against the parent's current authorization.

A delegated assignment that completes, asks for review, fails, or is cancelled reports the outcome in the parent's reply thread. The report is queued as a continuation input while the parent accepts one. Its ids derive from the child, so copies written on two devices merge.

Cancelling a parent cancels its open descendants with the reason `parent_cancelled`. A device can revoke a parent's authority other than by settling or moving it. That device then cancels the descendants with `parent_authority_revoked`, because authorizations stay device-local. The replicated state stops each descendant on its executing device.

A deleted assignment cascades away its runs and authorizations. The hook reports it, so the executing device stops the run.

Only the executing device dispatches, writes active states, delivers inputs, answers approvals, and sends. The posting device may not be able to run the work, as on Android or without the provider. It then names the enrolled desktop that last executed that agent, else the only enrolled desktop. When neither exists, it stores only the mention. A Start command on a desktop then creates the assignment, with that desktop as the executing device.

Any device can settle an assignment or cancel a scheduled message. Concurrent states resolve in this order:

1. Cancelled.
2. Failed.
3. Completed.
4. Ready for review.
5. The rest.

The review outcome, reviewer, and review time ride with the state and exist only on completed work. The reviewer is bounded as a participant id: at most 128 bytes, with no control characters. The executing device stops a run whose assignment settled remotely.

An assignment freezes the model selection it starts with. It also freezes the joined vault, project, and channel instructions, up to 50176 characters. A continuation copies its predecessor's values, unless its trigger switches the model with `/model`.

The executing device records the display name of the model that ran, up to 256 characters. A reply thread names that model even when the device's catalog, or the catalog an enrolled desktop shares, no longer lists it. When the provider chose the model, the device records no name, and each device names it in its own language.

These state rules hold:

- A table constraint holds the review rule: the review outcome, review time, and reviewer are all null, or all set on completed work.
- An assignment carries a settled time exactly when it completed, failed, or was cancelled.
- A failed scheduled message names its error.
- Triggers hold the settled time and error rules for local writes. The Chat sync domain checks them on apply.

#### Inputs

An input is a steer or a queued continuation. A steer is delivered into a working run. No running turn receives a queued continuation.

- An input's id derives from its message, so rerouting it updates the row instead of replacing it.
- A delivered input records the message revision that the run received. For the trigger of an assignment, that is the revision its context package froze.
- Concurrent delivery states resolve delivered, then failed, then ignored, then pending. A cancel that crosses a delivery therefore loses to what the run already read.
- Only the local author edits a pending input, as a new revision of its message. The app refuses to edit or cancel an input that left pending.
- A follow-up input is the trigger of its own assignment. It is never edited or cancelled, because its frozen context already holds its text. Stopping that assignment withdraws it.

Any member can do these actions on waiting inputs:

- Hold a pending steer or continuation. No delivery path takes it until it resumes.
- Steer one now.
- Reorder the waiting inputs.

The hold flag and the ordinal are separate merge groups, so a concurrent hold and reorder both survive. A reorder reuses the ordinals that the waiting inputs already held, so the inputs around them keep their place.

Some follow-ups carry pending replies behind their trigger, as steers of their first turn. This applies to a follow-up of a reviewed assignment, or of completed work that holds queued replies when its turn ends. It applies whatever creates the follow-up: a post, Start, a turn end, a queued reply that sync brings after the turn ended, or restart recovery. Only inputs whose message belongs to the reply thread trigger or follow. Other inputs stay undelivered on the settled assignment.

### Scheduled messages

A scheduled message's request is limited to 256 KiB and 256 references, so it fits one operation. Sending it posts under ids derived from its command id and deletes it in the same transaction, so a retry or a second device cannot post it twice.

A scheduled message names exactly one destination, a channel or a direct message, and a table constraint holds that rule. A scheduled message for a direct message stays in the author's personal space like the rest. The partner sees nothing until it posts through the direct message write path. An occurrence fails visibly when its executing device is not live in that conversation's space.

A repeating scheduled message has one recurrence row, keyed by its message. The row holds two parts:

- The rule: an interval of 1 hour to 30 days, or a local minute on chosen weekdays in a named time zone. The rule also has a quiet period policy.
- The progress: the next occurrence and the count posted.

The executing device advances the progress. An edit of the rule or time moves it and keeps the count. An edit concurrent with an advance resolves to one whole progress value, which can repeat or drop that one occurrence. This is accepted because the edit is an explicit reschedule.

Each occurrence posts under ids derived from its command id and occurrence key. The same transaction advances the progress only while the progress still names that occurrence. The message therefore stays, and no occurrence posts twice.

- A series with the defer policy holds an occurrence while its executing device is in a quiet window or a Focus phase. It posts the occurrence when that ends. It skips the occurrence instead when the following occurrence comes first.
- An occurrence missed by more than 10 minutes is skipped without posting. The 10 minutes count from the end of any quiet hold.
- The skip count, the hold, and quiet period preferences stay device-local.
- A cancel on any device removes the series with its message, over any concurrent progress.

A confirmed schedule proposal becomes a scheduled message whose ids derive from the proposal item, so confirming it on two devices yields one message. Only device-local state records the dismissal of a proposal.

An edit made on another device while the executing device sends is lost. The posted message carries the content that the executing device had. The concurrent edit lands on a deleted row whose content opens no recovery offer. This is accepted for two reasons:

- It needs the editing device to reach the executing device only after the scheduled time.
- Offering the edit would make scheduled content a recovery root, with its own discard flow and a manifest change.

Dispatch claims, attempts, and send receipts stay device-local. A dispatch job holds no acceptance of what it runs. Work that an enrolled device queued dispatches as soon as the agent can run on its executing device. No execution target waits for a later Start.

## Cleanup and retention

Provider sessions, attachments, scratch generations, checkpoints, browser artifacts, and native processes have different retention and cleanup requirements. A cleanup record states the exact logical target, reason, attempt state, and safe retry information. It exposes no secrets and no unnecessary absolute paths.

Deleting a provider continuation does not cascade into the channel. Archiving a channel does not by itself delete provider-native state.

Deleting a conversation, locally or by sync, cascades away its runs. Triggers queue what those runs leave on this device in `chat_deleted_run_cleanup_jobs`: provider threads outside private scratch, and the directories of scratch generations. The revocation drain removes them once the runs stopped. It first checks that nothing uses the target again, and it retries what failed.

Chat foreign keys into projects and project working folders cascade on delete. Deleting a project removes the same Chat rows on every replica, and no row that one device happens to hold can refuse it.

The project of a conversation and its channel is nullable. It replicates as its own group, fixed at creation.

- Deleting the project still deletes the conversation and channel.
- On a device that does not hold the project, the column is null. A guest of a channel share therefore holds the channel and its conversation without the project, and loses them when the owner deletes the project.
- Every replica holds invalid an operation that changes the project after the create. Local writes cannot change it either.
- A channel without a project shows in no project channel list or message search. It gets no working folder, agent run, or terminal, because those join through the project.

An explicit in-use query refuses removal of an external working folder while Chat references it. Audit rows stay immutable while their parents exist, and only that cascade removes them. Audit rows are authorization revisions and their sources, scratch generation sources, and scratch promotions.

Deleting projects removes their browser artifact files after the commit, except a path that a remaining row still names. The asset sweep removes their attachment files.

Revocation cleanup has priority over convenience retention. A continuation that materialized restricted context is stopped, and discarded or quarantined before reuse, as [Chat access control](../access-control.md) specifies.

## Device-local boundary

The active vault database can store provider-native continuation IDs, organizational identities, and portable execution history. It does not store secret values, provider homes, executable paths, probe process state, external absolute folder bindings, native terminal handles, or ephemeral loopback credentials.

These records are device-local and never replicate:

- Agent run attempt columns and `chat_agent_run_delivered_sources`. They are execution evidence of what this device sent to its native sessions.
- `chat_agent_run_usage`. It holds one row per run with the tokens, cost, and working time that the executing device counted from provider usage reports. Its thread totals let a later run on the same provider thread count only the increase of a cumulative report. Working time counts only while the run is working, never while it waits for an answer or approval.
- Secret requests (`chat_secret_requests`). Each row has a label, purpose, state, and expiry. It never holds the value.
- Provider readiness, model catalogs, and plan limits, in the app config directory. Only the reduced provider status above leaves the device.

The platform app config directory stores device-local bindings and nonsecret runtime bootstrap data. The `chat` entry of the device preference file there holds provider configuration, credential references, remembered composer selections, working folder provider preferences, and panel sizes.

Chat behavior is portable `chat.behavior.*` vault preferences that replicate. It covers send key, reasoning summaries, folding, timeline density, terminal scrollback, idle timeout, and thread restore. The notification switches for waiting work, review-ready work, failures, and background announcements replicate too, because what deserves attention is personal policy.

The multiline terminal paste confirmation and notification content inclusion share that path, but they are device preferences. A safety prompt must not follow a peer, and what a lock screen can show depends on the device.

The app resolves secrets from the operating-system credential store only at the native boundary that needs them.

LAN sync replicates the Chat rows that the sections above mark as replicated: identity and policy, conversation access, the channel timeline, coordination, daily agent usage, and provider status. Replicating the rest of the portable organization and authorization records is later work. Device-local bindings, process state, and credentials never replicate.
