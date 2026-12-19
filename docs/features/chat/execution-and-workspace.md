# Chat execution and workspace

Status: Implemented on desktop. Mobile omits local coding execution.

This document owns where agent work runs and the workspace panels around it. [Chat access control](../../data/access-control.md) owns the authorization rules.

## Execution targets

Every organizational run has exactly one execution target:

- An authorized project working folder.
- A private scratch generation that the initiating reply thread owns.
- No target, for conversation-only work.

External folder bindings are device-local and must resolve through the project's authorization. Provider-native working-directory state never authorizes a folder. [Chat access control](../../data/access-control.md#execution-targets) owns target resolution and scratch rules.

Scratch output stays private until the user explicitly promotes it into a project folder. Chat settings rank the scratch generations on this device that are safe to reclaim, by size, without deleting anything. Cleanup stays previewed and confirmed.

## Runs and provider threads

A run links one organizational request to one provider session and its canonical events. A conversation can contain many runs. A run hands off to a new provider session when continuation is unavailable or inappropriate. Hidden handoffs keep the human conversation without pretending that different providers share native thread state.

### Continuation

A later assignment of the same agent, reply thread, and execution target continues the earlier native session only with an unchanged continuation key. The key covers:

- The authorization scope.
- The provider instance.
- The model selection.
- The system-level instructions: the agent framing with its name and role, the context package format, and the agent's own instructions.

New sessions and handoffs follow these rules:

- A changed key, or an authorization that is no longer allowed, starts a new session with the full context package.
- A retry of the same assignment always starts a new session, because a failed run may have left native state half applied.
- Each run records why it started (fresh, continuation, handoff, or retry) and the digests of its key.
- When the provider cannot find the earlier native session, only that run fails. The assignment then hands off at once to a new session with the full context package.
- When a provider silently opens a new session instead, it receives the full package in place of the delta, and the run records that handoff.
- Approvals and questions that a lost session left open close as interrupted.
- If the application stops before the handoff run starts, the assignment retries in a new session after restart.

### Cancellation

Cancellation targets the active run and its owned process tree. It never deletes prior events or cancels unrelated parallel work. Stop settles the turn as interrupted within a few seconds, even when the provider does not confirm it. The provider session restarts for the next turn. Chat settings list the provider and terminal processes that Chat started. The user can stop one after a confirmation and an identity check ([Chat security](../../data/security/chat.md)).

### Linux resource scope

On Linux, provider sessions and local provider servers run inside a user systemd resource scope. It sets low CPU and IO weight, a task ceiling, and memory ceilings that leave the desktop headroom. A runaway provider then slows or stops itself, not the desktop. When the scope stops a provider for memory, the conversation shows a notice before the session failure.

Where user systemd is unavailable, such as inside Flatpak, or a scoped launch fails, providers start directly for the rest of the app run. The scope must never block a provider. Chat terminals and short provider probes are never scoped.

### Runs across devices

A run executes on one device. Its process, interactive requests, terminal, and execution state stay there. The person's other devices see its messages and can complete or cancel its assignment, which stops the run on the executing device. The execution timeline itself never replicates.

A phone with the reply thread open reads its recent runs from the executing desktop over the LAN, read-only, as the [exchange](../../data/sync.md#exchange) describes:

- A working run streams as it happens.
- A settled run shows its whole turn in place of the replies projected from it, as on the desktop.
- A failure reply keeps its Retry. An approval or question reply stays while the work is active.
- A settled run that the phone read earlier in the session shows again at once when its thread reopens. The phone then confirms it with the desktop.
- Off the LAN, the phone shows the replies alone.

## Interactive requests and approvals

Questions, permission requests, plan confirmations, and provider-native choices appear as validated interactive requests. Each has a stable identity and exactly one terminal resolution. When a provider holds several open at once, each shows its own panel, oldest first, and is answered by its own identity.

The UI states the requested operation and the effective authority. Approval panels show the concrete subject outside the collapsed details: the exact command, path, URL, pattern, query, or tool. "Allow for session" lists every permission it grants. Answering a provider request never bypasses Ganbaru's own access checks. Ganbaru rejects stale or duplicate responses.

Interactive requests stay on the device that executes the assignment. A phone of the same person on the LAN can answer an approval from the reply thread with Allow once, Deny, or Cancel turn. The executing desktop resolves that answer like its own panel. The phone offers Allow only with the whole concrete subject shown. Session grants, edited tool input, and questions are answered on the desktop.

## Workspace panels

The secondary panel and the bottom panel belong to the selected channel, not to a thread:

- Each channel keeps its own open tabs, selected tab, terminals, and terminal layout. Two channels in the same folder stay separate, and switching channels and back restores them.
- Each channel owns whether each panel is open, and starts with both closed. The header toggles and shortcuts act on the selected channel. Switching tabs inside a panel never closes it.
- Open state lasts for the app session only. Panel sizes stay shared across channels, so the conversation column does not jump on a switch.
- A reply thread shown in its own workspace tab keeps panels, terminals, and open state apart from its channel. Folders and authority still come from the channel. Its terminal layout lasts for the app session only.

Files, Source control, and Terminal target one working folder, by default the channel's primary folder. Source control can switch the panel to another folder of the project bound on this device, and new terminals start in the chosen folder. The chat's worktree environment applies only while the panel targets the chat's own folder. Review and the preview browser still follow the selected thread or assignment, because their diffs and grants are per session.

## Files and editor

The Files surface is a bounded view of the authorized execution target. Reads, searches, edits, and saves validate normalized relative paths. They reject path escapes, unsupported files, oversized content, and stale revisions. Saving against a changed file requires reconciliation instead of overwriting newer content. Syntax highlighting and previews never expand the write boundary.

## Review and source control

Review presents file changes, diffs, checkpoints, and source-control status, and commits staged changes with a message of any number of lines. The filesystem and Git stay canonical for workspace content. The vault stores runs, checkpoint metadata, and review links.

Runs can checkpoint before and after risky work. Restore is an explicit authorized action that reports uncommitted or conflicting state before it changes anything. A dialog confirms each restore, with the staged changes it would affect and whether the provider can roll back its own state.

When a checkpoint pair is unavailable, review falls back to the provider-reported turn and then to the working tree. Only a typed not-found reason selects a fallback. Permission and storage errors stay errors.

The commit and change request forms can ask the selected thread's agent to draft the text. The agent must be idle in the same working folder.

- The agent drafts from bounded Git context: changed paths, a size-capped patch, and recent subjects. The prompt states every cut.
- Drafting happens only on request, as a visible turn in that thread.
- The draft fills the field only after the turn completes, and only when the user has not edited the field since asking. Otherwise the form offers the draft.
- The form refuses an empty or oversized draft instead of cutting it.

Review can cover a whole assignment across its runs, which is the default for work ready for review. Files that the assignment did not author, such as files from a merge or pull, are flagged and hidden until shown. The assignment diff reads the working folder on the executing device. On another device, review names that device and lists the changed files instead.

A changed file too large to review shows in the list with a notice instead of a diff. The user can still stage, unstage, or discard it as a whole.

A working folder may be a subdirectory of its repository. Review and source control then list paths from the repository root. Staging, unstaging, discarding, and diffs act on exactly the listed file, as the user's own `git` would from that folder.

## Terminal

Terminals are bound to one channel and one authorized working folder. They start in that folder, not in a thread's worktree. The frontend receives a narrow stream and input boundary, not a generic process API. Closing a terminal view does not necessarily stop its process, and lifecycle and stop controls stay truthful.

[Chat security](../../data/security/chat.md#terminals-and-processes) owns the output and paste rules. Terminals start without the app's inherited multiplexer and development server port variables. Replaying a terminal view resets terminal modes such as the alternate screen and the hidden cursor. Terminal history is never persisted.

Terminals start without a confirmation, like a terminal in any editor. Reason: the user's own shell in a folder they bound is not a privilege escalation over their account.

## Browser preview

Previews use isolated app-owned webviews. [Chat security](../../data/security/chat.md#browser-previews) owns their isolation, data, and capture limits. Each working folder keeps its own preview logins, site storage, and cache on the device. Unbinding the folder deletes them, and Chat permission settings can clear them. A preview cannot browse local files, inherit app capabilities, or become general desktop capture. Screenshots and recordings become managed artifacts under `assets/chat/browser-artifacts/` only through an authorized capture action.

The model can use loopback previews, such as a local development server:

- A thread remembers the local addresses the user opened.
- A move to a different local port asks once in the Browser panel, and the thread remembers the answer.
- If the run's sandbox has no network access, the Browser panel also asks once per session before the model may use preview tools.
- The user allows an external site, such as one they are logged into, once from the Browser panel. The thread remembers it, and the panel or Chat permission settings can revoke it.

The Browser panel names the site and asks when a page wants the camera, microphone, location, notifications, clipboard, or another capability. The thread remembers the answer for that site. Page dialogs (`alert`, `confirm`, `prompt`, and leave-page confirmations) also appear there. Ganbaru dismisses dialogs that a page opens during a model click, typing, or scroll, and reports them to the model.

## Workspace observation

Filesystem observation keeps Files, Review, and source-control views fresh, through debounced, bounded events reconciled with authoritative reads. Observation never replaces revision checks.

## Internal host tools

Runs receive an ephemeral loopback MCP endpoint for narrowly scoped application-owned tools, such as bounded channel reads and workspace operations. It exists only for the authorized run, re-checks authorization on every call, and records invocations. It is never a permanent service, participant, or agent ([Chat access control](../../data/access-control.md#internal-host-tools)).

See [AI provider runtimes](../ai/provider-runtimes.md).
