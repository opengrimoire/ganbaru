# Chat

Status: Partial. Project channels and messaging are implemented on desktop and Android. Local coding-agent execution is desktop-only. Shared channels and conversations, and private channels and direct conversations inside a shared project, are implemented in source with physical two-person acceptance pending ([Contacts and invitations](../collaboration/README.md)). Direct messages outside a shared project and task discussions are planned.

Chat is Ganbaru's surface for project communication and coding work. It combines durable conversations with bounded provider runs, review, files, terminals, and checkpoints. Provider threads are never the organizational source of truth.

## Current scope

| Capability | Status |
| --- | --- |
| Project `#general`, custom channels, personal sections, navigation, archive, and search | Implemented |
| Messages, reply threads, mentions, drafts, attachments, scheduled sends, and combined timeline | Implemented |
| Anthropic, OpenAI, xAI, Cursor, OpenCode, and generic ACP agent execution | Implemented |
| Interactive requests, cancellation, inspector, file browser and editor, review, terminals, browser previews, and Git checkpoints | Implemented |
| AI agents configured per channel, with access and instructions inherited from the app and project, and frozen context packages | Implemented |
| Private scratch execution with explicit promotion and cleanup | Partial; the native target exists, but no composer surface starts scratch work |
| Structured delegation | Implemented |
| Repeating schedules and quiet periods | Implemented |
| Task-linked assignments | Planned |
| Direct messages and task discussions | Planned; the schema reserves these conversation kinds |
| Human members, invitations, and encrypted sync of shared channels and conversations | Implemented in source, with physical two-person acceptance pending; see [Contacts and invitations](../collaboration/README.md) |

## Product boundary

Chat owns communication: projects, channels, reply threads, participants, memberships, messages, mentions, drafts, scheduled sends, work assignments, review, and organizational history.

Provider runtimes own execution details: provider sessions and continuation, tool calls, reasoning events, interactive requests, process lifecycle, workspace edits, terminals, browser previews, and checkpoints.

A channel can link many sequential or parallel provider runs. It never depends on the continuation model of one provider. Reason: providers differ and change, and the organizational record must outlive all of them.

See [Conversations](conversations.md), [Agents and coordination](agents-and-coordination.md), [Channel-centered agent configuration](channel-configuration.md), and [Execution and workspace](execution-and-workspace.md).

## First use

Opening Chat creates or resolves the durable `#general` channel of the selected project. Without a configured provider, Chat still lets you read, write, organize, search, and schedule messages.

Provider setup is explicit. Ganbaru discovers supported provider families and explains missing or invalid installations. It never claims a provider is ready before its probe succeeds. Discovery never blocks reading local history; see [Provider runtimes](../ai/provider-runtimes.md).

## Data ownership

The active vault owns organizational communication, canonical provider events, projections, drafts, attachment metadata, checkpoints, and authorization records. Managed attachment bytes live under the vault.

Organizational content syncs between your devices, and you can edit it on each of them. Drafts, review history, execution, and provider configuration stay on the device that holds them; see [Sync](../../data/sync.md).

Device-local state owns external paths, executable discovery, provider homes, native credentials, process state, and presentation preferences that should not travel. [Chat access control](../../data/access-control.md) owns the authorization rules.

Archive is reversible. You can delete an archived channel from the archive after a confirmation, except `#general` and a channel shared on its own. Before a permanent deletion, Ganbaru records cleanup work for what one transaction cannot remove: provider sessions, workspaces, terminals, previews, attachments, and credentials.

## Safety and accessibility

Chat never gives the frontend a generic shell or arbitrary filesystem access. Ganbaru validates and bounds untrusted provider events and file content before display.

Approval prompts show what the tool acts on, such as the command and its folder, or the path:

- Claude, Codex, and OpenCode: "Allow for session" lists what it grants for the rest of the session (rules, folders, or accepting edits). Ganbaru withholds the option when it cannot show that grant in full.
- OpenCode: Ganbaru keeps the session grant itself and answers each later matching request once.
- Cursor, Grok, and generic ACP agents: the prompt offers only the options the agent sends, under the agent's own labels.
- Confined Grok agent: under Ask before commands, a command waits for Ganbaru's own "Run once" or "Decline". Under Work on their own, it runs without asking.

All conversation, navigation, composer, request, file, review, and terminal controls are keyboard reachable. Responsive layouts render the same canonical conversation; there is no separate mobile copy.
