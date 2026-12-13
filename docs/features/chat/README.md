# Chat

Status: Partial. Project channels and messaging are implemented on desktop and Android; local coding-agent execution is desktop-only. Shared channels and conversations, and private channels and direct conversations inside a shared project, are implemented in source with physical two-person acceptance pending ([Contacts and invitations](../collaboration/README.md)); direct messages outside a shared project and task discussions are planned.

Chat is Ganbaru's project communication and coding-work surface. It combines durable human-readable conversations with bounded provider runs, review, files, terminals, and checkpoints without making provider threads the organizational source of truth.

## Current scope

| Capability | Status |
| --- | --- |
| Project `#general`, custom channels, personal sections, navigation, archive, and search | Implemented |
| Messages, reply threads, mentions, drafts, attachments, scheduled sends, and combined timeline | Implemented |
| Codex, Claude, Cursor, Grok, OpenCode, and generic ACP agent execution | Implemented |
| Interactive requests, cancellation, inspector, file browser and editor, review, terminals, browser previews, and Git checkpoints | Implemented |
| AI agents configured per channel, with access and instructions inherited from the app and project, and frozen context packages | Implemented |
| Private scratch execution with explicit promotion and cleanup | Partial; the native target exists, but no composer surface starts scratch work |
| Structured delegation | Implemented |
| Repeating schedules and quiet periods | Implemented |
| Task-linked assignments | Planned |
| Direct messages and task discussions | Planned; the schema reserves these conversation kinds |
| Human members, invitations, and encrypted sync | Planned; the experience is designed in [Contacts and invitations](../collaboration/README.md) |

## Product boundary

Chat owns communication: projects, channels, reply threads, participants, memberships, messages, mentions, drafts, scheduled sends, work assignments, review, and organizational history.

Provider runtimes own execution details: provider sessions and continuation, tool calls, reasoning events, interactive requests, process lifecycle, workspace edits, terminals, browser previews, and checkpoints.

A channel can link many sequential or parallel provider runs and never depends on one provider's continuation model. Rationale: providers differ and change; the organizational record must outlive any of them.

See [Conversations](conversations.md), [Agents and coordination](agents-and-coordination.md), [Channel-centered agent configuration](channel-configuration.md), and [Execution and workspace](execution-and-workspace.md).

## First use

Opening Chat creates or resolves the selected project's durable `#general` channel. Chat is useful without a configured provider for reading, writing, organizing, searching, and scheduling messages.

Provider setup is explicit. Ganbaru discovers supported provider families, explains missing or invalid installations, and never claims a provider is ready before its probe succeeds. Discovery never blocks reading local history; see [Provider runtimes](../ai/provider-runtimes.md).

## Data ownership

The active vault owns organizational communication, canonical provider events, projections, drafts, attachment metadata, checkpoints, and authorization records. Organizational content syncs between your devices and is editable on each of them, while drafts, review history, execution, and provider configuration stay on the device that holds them; see [Sync](../../data/sync.md). Managed attachment bytes live under the vault. Device-local state owns external paths, executable discovery, provider homes, native credentials, process state, and presentation preferences that should not travel. Authorization rules live in [Chat access control](../../data/access-control.md).

Archive is reversible. An archived channel can be deleted from the archive after a confirmation, except `#general` and a channel shared on its own. Permanent deletion first records cleanup work for provider sessions, workspaces, terminals, previews, attachments, and credentials that cannot be removed in the same transaction.

## Safety and accessibility

Chat never grants the frontend a generic shell or arbitrary filesystem access. Untrusted provider events and file content are validated and bounded before display. Approval prompts show what the tool acts on, such as the command and its folder or the path. For Claude, Codex, and OpenCode, "Allow for session" lists what it grants for the rest of the session (rules, folders, or accepting edits) and is withheld when that grant cannot be shown in full. For OpenCode, Ganbaru keeps that grant itself and answers each later matching request once. Cursor, Grok, and generic ACP agents offer only the options the agent sends, under the agent's own labels, except that a confined Grok agent's command waits for Ganbaru's own "Run once" or "Decline" under Ask before commands and runs without asking under Work on their own.

All conversation, navigation, composer, request, file, review, and terminal controls are keyboard reachable. Responsive layouts render the same canonical conversation; there is no divergent mobile copy.
