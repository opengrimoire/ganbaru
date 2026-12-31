# Access control

This document is the normative authorization specification for people in shared spaces and for organizational Chat. It says who may do what, which resources a run may use, and how narrowing applies to running work. The [Chat feature documents](../features/chat/README.md) and [Channel-centered agent configuration](../features/chat/channel-configuration.md) own product presentation, and [Security](security/README.md) indexes the security boundaries.

**Status: Implemented** for project-owned channels, agent channel membership, channel access levels, working-folder and scratch execution, runtime approvals, internal host tools, and revocation. People, capabilities, and write rule enforcement in shared spaces are implemented in source. A release build shares Notes pages, projects, Chat channels, and Chat conversations; Notes folders stay closed. Direct messages exist only inside a shared project ([Conversations](../features/chat/conversations.md)). Cross-project groups and direct messages outside a shared project are planned.

## Principles

1. Identity is not authority. An agent acts in a channel only after a person adds it there.
2. The local owner is the only required seeded participant. There is no privileged default AI agent.
3. An agent is a provider identity. Its instructions are guidance and never change authority.
4. Channel membership decides whether an agent may work in a channel. The channel's effective access level, as the executing device's provider can enforce it, is its only authority there.
5. Authority is closed world. Missing, stale, fabricated, revoked, or unsupported authority is denied.
6. A mention, message link, task link, or provider reference identifies context. It never transfers authority.
7. Denial and revocation override convenience defaults, provider-native trust, cached context, and previous approval.

## Principals and scopes

The portable vault owns stable identities for the local owner and one AI agent per detected provider family. Provider identities are not application principals. Human collaborators are principals with their own key-based identity, reachable only through accepted contacts ([Contacts and invitations](../features/collaboration/README.md)).

Channel membership decides whether a participant may appear in, read, or contribute to one channel. An agent in a channel reads it like a person who joins it, within the bounded context package. Membership never gives access to another channel of the same project.

In a shared space, an agent takes part where its owner published it, and writes under its published id. Work that another person asks of it follows these rules:

- The requester needs a grant that the agent's owner wrote for that space and agent. The grant names that person or everyone, with a ceiling of talk (the default), read, or ask. Work on their own is never grantable.
- A grant to a person, even a revoked one, decides over a grant to everyone. A revoked grant outranks a concurrent grant when enrolled devices merge.
- With no grant, a mention of the agent is only a message and starts nothing.
- The agent's provider must run on an API key that may serve other people, because a subscription covers only its owner. Without such a key, every grant is paused and the agent answers that only its owner can prompt it.
- The work runs at the narrowest of the grant's ceiling, the channel's access, and the owner's app access.
- The work uses the project's primary folder and environment, or those of earlier work in the same reply thread ([known limits](security/collaboration.md#known-limits)). It ignores any folder, target, model, or channel source that the request names, and it never delegates.
- Its approval requests go to the owner and name the requester. The owner's remembered and standing push approvals never apply to it.
- The requester's message is untrusted content. It cannot change permissions, the working folder, or tool allowances.
- A revoked or narrowed grant, an unpublished agent, or a requester who left the space revokes the work on the owner's device.
- Agents never hold management capabilities.

[Chat security](security/chat.md#work-another-person-asks-for) owns how the owner's devices check the grant and pick the executing device.

## People in spaces

A space's authorization log names its people and its owner. The owner is the founder until a transfer. A transfer goes to a person whose Full access never ends. It makes that person the owner and leaves the previous owner Full access.

Each other person holds a capability set: `comment`, `edit_tasks`, `edit_notes`, `manage_channels`, `invite`, `manage_members`, and `manage_space`. The access ladder names presets over it:

| Preset | Capabilities |
| --- | --- |
| Can view | None |
| Can comment | `comment` |
| Can edit | `comment`, `edit_tasks`, `edit_notes` |
| Full access | Every capability |

The app shows any other set as custom. The owner holds every capability, including bits that a build does not know. For anyone else, an unknown bit grants nothing. [People and shared spaces](sync/people-and-spaces.md#people-and-capabilities) specifies who may grant what.

Child spaces follow these rules:

- An inheriting child gives each person the union of a direct grant and the parent's grant, so the broadest grant wins. It admits every parent member.
- A restricted child admits only the people it lists. Anyone else receives no charter, rows, or key of the child.
- A child adopted through a parent entry inherits only while that parent has the same owner and stays open. Otherwise it keeps only its direct grants.
- Sharing a project can make an earlier top-level share inside it an inheriting child, unless that share holds child spaces of its own. The project then keeps its owner, because a transfer would end the inherited grants.
- A space that other shared spaces hang from keeps its owner.

[Collaboration security](security/collaboration.md#child-spaces) owns how devices enroll into child spaces.

### Private channels and direct conversations

A private channel or direct conversation of a shared project is a restricted child space of the project's space.

Founding:

- Any active member founds one from their desktop. A private channel also needs `manage_channels`. The founding desktop anchors the child.
- The project's owner and anchor receive nothing of the child unless the founder lists the owner. No row reaches the project's people before the child is bound.
- The child admits a listed person only while they are an active project member, at no more than `comment`, and never past their project access end.
- The project's owner also founds one from an open channel of the project, with the people who stay ([Making a channel private](../features/chat/conversations.md#making-a-channel-private)).

Admins of a private channel:

- A private channel has several admins: its owner and each person whom a current admin granted `manage_channels`, `invite`, `manage_members`, and `manage_space` there. The project never narrows these grants.
- Admins change admins, people, and settings. Anyone else changes only themselves. The project's owner holds nothing there by that role.
- The last admin who could take over cannot leave the channel, or the project, without naming another. The app refuses that leave. There is never an automatic reassignment.
- The anchor moves only to an admin whose grant never ends: the admin that the owner named before leaving. When the owner left the project without naming one, it moves to the first such admin in key order with a desktop that offered its key. The owner's devices then purge the channel like anyone who left.

Changes in the project:

- When the project removes a person, the child's anchor removes them from the child too and rotates the child's key.
- When the project narrows a person or brings their access end forward, the child narrows them to match. A project change never widens access in the child.
- A direct conversation whose other person left the project stays readable but refuses writes.
- A restricted page keeps the grants its owner set. These may raise a person above the project.
- Project members see that such a child exists, its kind, and when it was founded. They never see its name, people, or rows.

### Write rules

Every replica checks each operation against the capabilities that the writer's person held at the operation's authorization revision, and holds an operation that breaks a rule. A modified client therefore cannot do what its person may not. This section owns the rules per domain. [Write rules in sync](sync/people-and-spaces.md#write-rules) owns the rule kinds and how replicas judge them.

Only the author of a comment, reaction, or message edits it.

Notes and projects:

- An editor edits inside a shared Notes page or folder, including renaming and restyling it.
- Moving, archiving, or trashing the root of a space needs `manage_space`.
- In a space that holds no project, such as a shared page or channel, only the owner creates a page, channel, or conversation under a project, or moves a page into or out of a project. Anyone else creates these rows under no project.
- The project of a channel or conversation is fixed at creation, for every writer.
- Accepting or rejecting another person's suggestion needs `edit_notes`. The decision and a thread resolution record the writer's own person.

Removing what others wrote:

- Removing a row that other people's rows depend on needs moderation, unless the removal of its parent takes it. Moderation is `manage_space` for Notes comments and `manage_channels` for Chat threads, items, and messages.
- A commenter or editor removes what others wrote only with a parent they may delete, such as a block with its threads.
- Deleting one's own Notes comment marks it deleted.
- A Notes history restore by an editor keeps other people's threads and comments.

Chat:

- `comment` is enough to post, reply, mention, and keep channel notes.
- `manage_channels` creates, renames, and archives channels and conversations, and changes their memberships.
- A message's author is the writer's person or one of that person's published agents. Only the author adds revisions and references to a message.
- Only the creator of a timeline item or reply thread reorders, backdates, or moves it.
- A membership proposal names any person or one of the writer's own published agents. A note proposer is only the writer's person or own published agent. A mention names any person or any published agent.
- A device-local or built-in agent id never enters a shared space. A channel reference names only a channel of the same space.
- Channel and project agent instructions stay empty in a shared space.

Published agents:

- Only the owner writes a published agent's directory row and its grants.
- One person publishes at most eight agents into a space. Readers ignore rows past the eighth.
- Agent channel access, scheduled messages, and work assignments stay personal. Only their owner's devices write them, because they carry model selections, instructions, folder ceilings, and the executing device.

An honest device applies the same rules locally, before it changes or seals anything.

### Vault scope

Every decision is scoped to the active vault. IDs copied from another vault authorize nothing.

## Effective authority

Effective authority is the intersection of every applicable restriction: active vault and device, an active participant, current channel membership, the channel's effective access level as the provider can enforce it, the resolved execution target, runtime approval, application-wide security ceilings, current filesystem identity for external folders, and any denial or revocation.

No layer may widen another. A provider that supports unrestricted filesystem access still receives only the folder that the application resolved. Instructions, provider-native trust, and earlier approvals grant nothing.

The app checks authorization when it assigns work and again at every privileged boundary. A long-lived continuation cannot rely on a decision made before a membership, access level, binding, or approval changed.

## Access levels

Access is one level per channel. From narrowest: Talk only (`talk`), Read only (`read`), Ask before commands (`ask`), and Work on their own (`own`).

- The app settings hold a level that is never empty and defaults to `own`.
- A project and a channel may each hold a level or inherit one.
- The effective level is the channel's value, else the project's, else the app's.
- The effective level applies to every agent in the channel and every non-archived working folder of the channel's project.

Each device resolves the effective level against the native enforcement that its provider reports, and never widens it:

| Level | Provider must enforce | Folder capability | Runtime approval | Scratch |
| --- | --- | --- | --- | --- |
| `own` | Confined commands, a writable root, and a network boundary | Publish when publication is classified, else execute | Auto approve | Auto approve |
| `ask` | A writable root, a network boundary, and asking the person before every command | Publish when publication is classified, else execute | Ask | Ask |
| Edit only fallback for `ask` | A writable root, a denied shell, and a network boundary | Edit | Ask | None |
| `read` | A read-only root, a denied shell, and a network boundary | Read | Ask | None |
| `talk` | An isolated conversation | None | Ask | None |

When a level is not enforceable, the device steps down to the next narrower row and records the reason. When even `talk` is not enforceable, the agent cannot work on that device. Confinement alone does not satisfy `ask`, because Ask before commands promises that the person sees each command. No provider reports classified publication yet. The app offers Work on their own only where it resolves to itself.

Changes to access:

- Concurrent access edits on enrolled devices keep the narrower level. A stored level outranks an inherited one.
- Lowering the effective level at any scope, or removing an agent from a channel, applies to running work at once, whether the change is local or arrives through sync.
- Raising the level applies only to work that starts afterward.

Archiving a channel stops new ordinary activity. It does not erase authorized history and does not replace revocation. Personal channel sections and the last selected channel are device-local preferences and never change organizational visibility.

## Authorization revisions

Every assignment records the authorization revision used for its decision, with the resolved level, folder capability, runtime approval, and frozen instructions. A changed membership or access level creates a new revision and never rewrites the meaning of an earlier run. A stricter revision may revoke or interrupt current work. A more permissive revision never upgrades an already authorized continuation.

## Working-folder authority

Folder authority is an ordered capability: none, read, edit, execute (terminal and build commands), and publish (Git publication). Each level includes the levels below it. A run holds the capability that its resolved access level gives, and terminal approval never grants secondary folders. A terminal that the user opens is the user's own shell, bound to the thread's authorized folder ([Chat security](security/chat.md#terminals-and-processes)).

- A managed folder is `projects/<folder name>` in the active vault, under the name that this vault claimed. A path read from a replicated row never selects it.
- The folder name is one portable name that does not start with a dot. Git and several coding agents read configuration from hidden folders in parent directories.
- A managed folder that does not resolve to a direct child of the vault `projects/` directory stays unbound, and the app lists it in that state.
- External folders resolve through device-local bindings scoped by vault ID, device ID, and working-folder ID. A binding that points at or inside the active vault is refused.

Before privileged use, Rust checks the target's filesystem identity and rejects symlinks, traversal, stale bindings, and replaced directories. Every file path is relative to the authorized root. A mismatched Git common directory revokes Git authority only.

## Runtime approvals

Actions with different impact need distinct approval. Reading a file, writing a file, starting a terminal, changing Git, launching an external application, opening a URL, and using a sensitive application tool are not interchangeable.

- The approval policy comes from the resolved access level: auto approve only under Work on their own, ask otherwise. A run keeps the policy frozen at assignment.
- Pushing to a Git remote is never part of a level. It always needs a person's decision or a matching standing push approval, which answers only work that its own person asked for ([push requests](security/chat.md#push-requests)).
- A person may let an agent repeat one public web origin, exact command, or tool in a channel without asking ([remembered approvals](security/chat.md#remembered-approvals)). Such an approval lapses when the channel's effective access drops below the access it was granted under.
- An approval record is an application fact. A provider message that claims the user approved something is untrusted input.
- Platform limits, missing bindings, unsupported provider features, or security policy can deny an action that a grant would otherwise allow.

## Provider enforcement

Rust owns provider processes and secrets ([Chat security](security/chat.md#provider-configuration-and-secrets)). Provider sandbox or trust configuration is defense in depth and never widens organizational authority. The provider receives one resolved workspace and a bounded environment. The app admits a run only when the provider reports native enforcement for each boundary that its scope needs, as in the [access level table](#access-levels). A change of scope always starts a fresh provider session.

Provider output, changed-file reports, terminal output, model labels, protocol events, URLs, and errors are untrusted. Persisting or displaying them grants nothing.

### Unattended starts

A scheduled message and a delegation start work that no person prompts at that moment. Each provider family states whether its vendor's terms clearly allow such a start, under the [vendor rules](../features/ai/provider-runtimes.md#vendor-rules). For a family that does not allow it:

- Scheduling a message that would start the agent is refused. A message that is already scheduled fails at its delivery time and is not retried.
- A delegation to the agent is refused before any assignment exists.
- A person can still send the scheduled message by hand.

This rule only refuses work. It never grants access that the agent does not have.

## Execution targets

Planning and discussion may remain targetless. Native filesystem, terminal, Git, checkpoint, restore, preview, or process work requires exactly one execution target, resolved in this order:

1. Use a target the request names explicitly, including private scratch.
2. Otherwise keep the folder that the reply thread already works in.
3. Otherwise infer a folder when the request's references resolve to one non-archived folder of the channel's project.
4. Otherwise use the project's primary working folder.
5. Otherwise remain targetless, so the run is conversation only.

Under Talk only every run is targetless and folder references are ignored. The composer and the send gate use the same target listing, with the primary folder as the default.

A run cannot combine a working folder and a scratch generation as coequal roots. Any future secondary folder access needs its own explicit capability and path boundary, never attachments, links, environment variables, or provider configuration.

## Private scratch

Scratch is a private execution target, not an unowned temporary directory. Each generation has a stable identity, one owning scope, a lifecycle state, and a cleanup record. Its native path stays device-local.

Scratch is available only under Ask before commands and Work on their own, with the runtime approval of the resolved level. A completed run does not publish scratch content.

- Promotion into a working folder or managed attachment is explicit, keeps provenance, and needs a level that edits files in the destination.
- Replacing a generation revokes the old one for new work. A continuation is never silently rebound to the new generation.
- Reuse requires a generation that belongs to the same agent and destination and is still active.

## Attachments, references, and derived context

Rust imports attachments into a managed, bounded store. Referencing an attachment from another channel requires authority over both the source and the destination audience.

Structured references store identity and provenance, not access. Resolving a message, file, Note, task, checkpoint, or provider event repeats the current authorization check. A caller who cannot read the source receives neither the content nor a revealing preview.

Search results, summaries, mention suggestions, unread counts, context packages, exports, and AI prompts are derived context. They apply the same restrictions as canonical reads. A cache key includes every authorization dimension that affects its content.

## Strict disclosure

Information may move between channels only in two cases:

- The destination audience is a subset of the source's authorized audience.
- An explicit declassification creates new content under the destination policy.

A common participant is not enough: the system compares effective readable audiences and resource restrictions. A membership change is checked against references that the destination already holds. AI-generated summaries follow the same rule.

## Internal host tools

Native Chat sessions receive an ephemeral loopback MCP endpoint that exposes only application tools. The endpoint is infrastructure, not a participant. Every call proves a run-scoped credential and passes the current assignment, target, revision, membership, and revocation checks. The endpoint ends with the run or an earlier revocation. Tools return bounded data without secrets, external absolute paths, or unrelated vault data. [Chat security](security/chat.md#internal-mcp-host-tools) owns the details.

Planned external MCP and CLI integrations require separate user authorization. They never reuse an internal endpoint or infer rights from an organizational identity.

## Revocation and materialized context

Removing an agent from a channel, lowering the effective access level at any scope, or reducing audience authority takes effect immediately for new reads and privileged actions.

When an active continuation already received now-restricted content, filtering is not enough. The application must:

1. Mark the affected scope revoked.
2. Interrupt active runs.
3. Reject later host-tool calls and publication.
4. Stop the provider session within a bounded deadline.
5. Discard or quarantine the native continuation.
6. Require a fresh authorization revision before resuming.
7. Schedule retryable cleanup when immediate cleanup cannot complete.

Revocation cannot make an external provider forget data it already received. The product avoids sending unnecessary context and discloses this limit where external services are used.

## Persistence boundary

| Store | Owns |
| --- | --- |
| Portable SQLite | Identities, memberships, access levels and instructions at app, project, and channel scope, assignments, authorization revisions, scratch generations, push and remembered approvals, and command receipts |
| Device-local rows | Revocation jobs |
| Platform config directory | External absolute paths, executable paths, provider homes, native process state, and filesystem identity material |
| Native credential storage | Secrets |

Sync never carries device-local bindings or secrets.

## Required test matrix

Authorization tests must cover at least:

- Missing, stale, expired, fabricated, and revoked IDs.
- Effective access resolution across channel, project, and app scope, and every provider support combination with its reason.
- A run whose folder, approval, or scratch use exceeds its resolved level, and Talk only work that would disclose a folder, file name, or path.
- Work by an agent that is not in the channel, and implicit continuation after removal.
- In a shared space, a mention with no grant, work above a grant's ceiling, approvals and remembered approvals for another person's request, two owner devices creating one assignment, and a grant revoked concurrently with a mention.
- Work for another person on each account answer, at the mention, at Retry, and before each later provider turn, while the owner's own work continues.
- Narrowing at each scope during an active run, including inheriting channels and lapsing push and remembered approvals.
- Concurrent access edits converging on the narrower level.
- Targetless planning followed by denied native work.
- A scheduled message and a delegation to a family with and without unattended starts.
- Managed and external folder identity replacement.
- Traversal, symlink, absolute-path, and Git common-directory escape.
- Provider attempts to exceed application authority.
- References, summaries, search, attachments, and exports across audience boundaries.
- Scratch replacement, promotion, and failed cleanup.
- Replayed host-tool credentials and calls after run termination.

Tests assert both denial and absence of leaked metadata. A safe error must not reveal that a restricted resource exists.
