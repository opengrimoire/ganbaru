# Chat execution and workspace

Status: Implemented on desktop. Mobile omits local coding execution.

This document owns where agent work runs and the workspace panels around it. [Chat access control](../../data/access-control.md) owns the authorization rules.

## Execution targets

Every organizational run has exactly one execution target:

- An authorized project working folder.
- A private scratch generation that the initiating reply thread owns.
- No target, for conversation-only work.

Folder bindings are device-local and resolve through the project's authorization. Provider-native working-directory state never authorizes a folder. [Chat access control](../../data/access-control.md#execution-targets) owns target resolution and scratch rules.

Scratch output stays private until the user explicitly promotes it into a project folder. Chat settings rank the scratch generations on this device that are safe to reclaim, by size. Cleanup is previewed and confirmed.

## Runs and provider threads

A run links one organizational request to one provider session and its events. A conversation can contain many runs. A run hands off to a new provider session when continuation is unavailable or inappropriate. The human conversation stays whole, and Ganbaru never pretends that different providers share native thread state.

### Continuation

A later assignment of the same agent, reply thread, and execution target continues the earlier native session only when its continuation key is unchanged. The key covers the authorization scope, the provider instance, the model, and the system-level instructions.

- A changed key, or an authorization that no longer holds, starts a new session with the full context package.
- A retry always starts a new session, because a failed run may have left native state half applied.
- When the provider has lost the earlier session, that run fails and the assignment hands off at once to a new session with the full package. A provider that silently opens a new session instead gets the full package too. Approvals and questions that the lost session left open close as interrupted.
- If the application stops before the handoff run starts, the assignment retries in a new session after restart.
- Each run records why it started: fresh, continuation, handoff, or retry.

### Cancellation

Cancellation targets the active run and its own process tree. It never deletes prior events or cancels unrelated parallel work. Stop settles the turn as interrupted within a few seconds, even when the provider does not confirm it. Chat settings list the provider and terminal processes that Chat started, and the user can stop one after a confirmation ([Chat security](../../data/security/chat.md)).

### Linux resource scope

On Linux, provider sessions and local provider servers run inside a user systemd resource scope with low CPU and IO weight, a task ceiling, and memory ceilings. A runaway provider then slows or stops itself, not the desktop. When the scope stops a provider for memory, the conversation shows a notice.

Where user systemd is unavailable, such as inside Flatpak, providers start directly. The scope must never block a provider. Chat terminals and short provider probes are never scoped.

### Runs across devices

A run executes on one device. Its process, interactive requests, terminal, and execution state stay there, and the execution timeline never replicates. The person's other devices see its messages and can complete or cancel its assignment.

A phone with the reply thread open reads its recent runs from the executing desktop over the LAN, read-only, as the [exchange](../../data/sync/exchange.md) describes. A working run streams as it happens, and a settled run shows its whole turn, as on the desktop. Off the LAN, the phone shows the replies alone.

## Interactive requests and approvals

Questions, permission requests, plan confirmations, and provider-native choices appear as validated interactive requests. Each has exactly one resolution. When a provider holds several open at once, each shows its own panel, oldest first.

Approval panels state the requested operation and show the concrete subject: the exact command, path, URL, pattern, query, or tool. "Allow for session" lists every permission it grants. Answering a provider request never bypasses Ganbaru's own access checks, and Ganbaru rejects stale or duplicate responses.

Interactive requests stay on the executing device. A phone of the same person on the LAN can answer an approval from the reply thread with Allow once, Deny, or Cancel turn. The phone offers Allow only with the whole concrete subject shown. Session grants, edited tool input, and questions are answered on the desktop.

## Workspace panels

The secondary panel and the bottom panel belong to the selected channel, not to a thread:

- Each channel keeps its own open tabs, terminals, and terminal layout. Two channels in the same folder stay separate.
- Each channel owns whether each panel is open, and starts with both closed. Open state lasts for the app session only. Panel sizes stay shared across channels, so the conversation column does not jump on a switch.
- A reply thread shown in its own workspace tab keeps its own panels and terminals. Folders and authority still come from the channel.

Files, Source control, and Terminal target one working folder, by default the channel's primary folder. Source control can switch the panel to another folder of the project bound on this device. Review and the preview browser follow the selected thread or assignment, because their diffs and grants are per session.

## Files and editor

The Files surface is a bounded view of the authorized execution target. It refuses paths outside the target, unsupported files, and oversized content. Saving against a changed file requires reconciliation instead of overwriting newer content.

## Review and source control

Review presents file changes, diffs, checkpoints, and source-control status, and commits staged changes with a message. The filesystem and Git stay canonical for workspace content. The vault stores runs, checkpoint metadata, and review links.

Runs can checkpoint before and after risky work. A dialog confirms each restore and reports the uncommitted or conflicting state it would affect, and whether the provider can roll back its own state. When a checkpoint pair is unavailable, review falls back to the provider-reported turn and then to the working tree. Only a missing checkpoint selects a fallback, and permission and storage errors stay errors.

The commit and change request forms can ask the selected thread's agent to draft the text, when the agent is idle in the same working folder:

- The agent drafts from bounded Git context, as a visible turn in that thread.
- The draft fills the field only when the user has not edited the field since asking. Otherwise the form offers the draft.
- The form refuses an empty or oversized draft instead of cutting it.

Review can cover a whole assignment across its runs, which is the default for work ready for review. Files that the assignment did not author, such as files from a merge or pull, are flagged and hidden until shown. The assignment diff reads the working folder on the executing device. On another device, review names that device and lists the changed files.

A changed file too large to review shows a notice instead of a diff, and the user can still stage, unstage, or discard it. When a working folder is a subdirectory of its repository, Git actions act on exactly the listed file, as the user's own `git` would from that folder.

## Terminal

Terminals are bound to one channel and one authorized working folder, and start in that folder. The frontend receives a narrow stream and input boundary, not a generic process API. Closing a terminal view does not necessarily stop its process. Terminal history is never persisted. [Chat security](../../data/security/chat.md#terminals-and-processes) owns the environment, output, and paste rules.

Terminals start without a confirmation, like a terminal in any editor. Reason: the user's own shell in a folder they bound is not a privilege escalation over their account.

## Browser preview

Previews use isolated app-owned webviews. [Chat security](../../data/security/chat.md#browser-previews) owns their isolation, data, and capture limits. Each working folder keeps its own preview logins, site storage, and cache on the device. Unbinding the folder deletes them, and Chat permission settings can clear them. Screenshots and recordings become managed artifacts under `assets/chat/browser-artifacts/` only through an authorized capture action.

The model can use loopback previews, such as a local development server:

- A thread remembers the local addresses the user opened. A move to a different local port asks once in the Browser panel.
- If the run's sandbox has no network access, the Browser panel also asks once per session before the model may use preview tools.
- The user allows an external site, such as one they are logged into, once from the Browser panel. The panel or Chat permission settings can revoke it.

The Browser panel names the site and asks when a page wants the camera, microphone, location, notifications, clipboard, or another capability. The thread remembers the answer for that site. Page dialogs also appear there. Ganbaru dismisses dialogs that a page opens during a model action, and reports them to the model.

## Workspace observation

Filesystem observation keeps Files, Review, and source-control views fresh. Observation never replaces revision checks.

## Internal host tools

Runs receive an ephemeral loopback MCP endpoint for narrowly scoped application-owned tools, such as bounded channel reads and workspace operations. It exists only for the authorized run and re-checks authorization on every call. It is never a permanent service, participant, or agent ([Chat access control](../../data/access-control.md#internal-host-tools)).

See [AI provider runtimes](../ai/provider-runtimes.md).
