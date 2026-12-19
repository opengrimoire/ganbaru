# Chat security

This document describes how native boundaries enforce Chat security. Chat starts native provider processes that work in folders the user selects. Provider CLIs, protocol events, model output, repository instructions, terminal output, URLs, Git metadata, and errors are untrusted. Rust is the policy boundary. [Chat access control](../access-control.md) owns organizational authorization.

## Provider lifecycle

Rust owns provider discovery, startup, transport, cancellation, event ingestion, and shutdown. The frontend selects a configured provider and sends typed commands. It cannot spawn an arbitrary executable, choose an arbitrary provider home, or connect directly to a provider's local server.

Ganbaru always authenticates the local OpenCode servers it owns, because every local user can reach a loopback port. Each start uses a fresh random password that is never persisted. Startup fails closed unless the server refuses a request without credentials. Only an owned, authenticated server receives the internal MCP endpoint and its token. External OpenCode servers never do.

One driver generation owns an active thread. Events from a stopped or mismatched generation never enter the projection stream. Shutdown enforces deadlines even when a provider hangs.

Provider-native approval, trust, sandbox, or workspace state is defense in depth. It never widens the folder, channel, runtime, or internal-tool authority that Ganbaru grants.

Provider update checks and updates run only for an instance whose runtime values this device confirmed, because they run the configured program:

- They get no secrets, and the credential store stays closed.
- The webview names only an instance and a target version. Rust accepts only a plain version that the check would offer.
- Rust builds the fixed update command of the family and refuses an install that a package manager owns.
- Release documents are read over HTTPS without redirects, and only a version string is kept.

An approval answers the tool call that the provider asked about:

- Rust forwards the provider's own tool input and rejects a replacement input from the webview. A future edit flow must validate the edited input in Rust.
- Rust assembles question answers from the offered option IDs.
- "Allow for session" lists the write root or permission patterns it approves, and is withheld when the grant cannot be shown in full.

Some in-app confirmations only guard against UI mistakes: permanently deleting a thread, closing a running terminal, recreating a deleted file, cleaning up scratch folders, and starting a preview recording. They are not a control against a compromised app webview, because other commands of the app windows reach the same effects. Rust mints the consent that must hold against a compromised webview, such as provider launch confirmations and preview origin grants.

## Provider configuration and secrets

Provider configuration, executable paths, provider homes, discovery caches, and process state are device-local. Provider configuration holds nonsecret values and opaque credential references in the `chat` entry of the device preference file. It never replicates and never travels with backups or snapshot copies. See [the Chat schema](../schema/chat.md).

A desktop shares only a reduced provider status with its enrolled devices: which families can start there, a bounded model catalog, and plan limit usage. Admission refuses any status row that is not in that canonical form, so paths, account emails, and raw provider payloads cannot ride along. Only the owning device writes its rows.

Folders that Ganbaru creates for provider homes and provider files are private to the current user (mode 0700 on Unix). Ganbaru refuses an existing Codex shadow home that another account owns.

Some portable runtime values can run code, widen permissions, or redirect traffic: launch arguments, environment entries, and non-cosmetic provider settings. They apply only after the user confirms them in a native dialog on this device:

- Rust stores digests of the approved values in device-local state. Every launch, probe, model refresh, and provider-file access checks them.
- A value that this device has not confirmed is paused and listed in Settings.
- Per-family allowlisted values and the family defaults apply silently.
- Typed executable and provider home paths are confirmed at save or test. The dialog warns when another account owns the program or another group can write it.
- Rust always rejects arguments that duplicate managed transport options.

Plaintext environment values stay valid. A value with a secret-like name shows a warning with a one-click move to the credential store, and confirmations hide it. Name matching never rejects, because it cannot tell credentials from settings like `MAX_THINKING_TOKENS`.

Rust derives each provider credential reference from the instance ID and the variable name, and rejects any other reference before it reads the store. So an edited or imported configuration cannot read the secret of another instance. Source-control tokens use a separate credential-store service.

Rust reads secrets from the operating-system credential store immediately before the operation that needs them. Diagnostics and DTOs never hold provider environments. Replacing or removing a credential invalidates the affected caches. Errors never expose secret values.

The provider-file settings portal is a narrow exception for user configuration and instruction files:

- Rust resolves fixed file names from homes and values confirmed on this device. The portal stays closed until the instance's runtime values are confirmed.
- Preference edits accept only catalog entries with valid values. The catalogs leave out every key that changes models, approvals, sandboxes, permissions, MCP servers, providers, credentials, hooks, or endpoints. So a typed control never widens what a provider may do.
- Reads and writes refuse symlinks, traversal, stale revisions, and invalid data. Saves are atomic, with restrictive permissions. The webview gets only home-relative paths.
- These files may contain secrets. They are never copied into the vault, SQLite, diagnostics, or logs.

## Project provider configuration

Project provider configuration in a working folder can run commands as soon as a provider starts. So it follows the folder trust record described in [Git and hosted CLIs](#git-and-hosted-clis). Trusted folders load it exactly as the CLI does in the user's terminal. Only folders without trust are restricted.

The provider digest of the trust record covers these paths. A path counts for every provider that loads it, including through compatibility loading.

| Provider | Covered paths |
| --- | --- |
| Claude | `.claude/settings.json`, `.claude/settings.local.json`, `.mcp.json`, and the `.claude/skills`, `.claude/agents`, and `.claude/commands` trees |
| Codex | The `.codex` tree |
| Cursor and Grok | `.cursorrules` and the `.cursor` and `.grok` trees; both also load Claude hooks, Cursor loads `.claude/skills` and `.codex/skills`, and Grok loads `.mcp.json` |
| OpenCode | `opencode.json`, `opencode.jsonc`, the `.opencode` tree, and `.claude/skills` |

**Claude, direct runs.** When no decision covers the current configuration of the folder, a start asks once and retries. An unattended assignment turn starts restricted instead. A restricted launch loads only user settings. It drops project settings, hooks, MCP servers, skills, commands, agents, and `CLAUDE.md`, and keeps the user's own settings, hooks, and MCP servers. A `--setting-sources` launch argument that the user confirmed on this device overrides this.

**Claude, organizational runs.** Organizational runs (agent assignments) load no settings and no configured launch argument, because any CLI flag could widen tools, settings, or folders. Ganbaru forces these settings:

- Claude's restricted mode, which refuses bypassed permissions and file access outside the working folder.
- Only the internal MCP server.
- A built-in tool allowlist per scope. Read grants get read, search, and web tools. Edit grants add edit tools. Execute, publish, and scratch targets add the shell. Subagent tools are always denied.
- Reads and writes outside the working folder blocked, and a permission mode in which every edit, command, and web tool call reaches Ganbaru as a permission request.

Ganbaru enforces these rules on organizational Claude runs:

- Before the session is ready and at every turn, the driver checks that the internal server is the only MCP server and that every built-in tool is on the allowlist. Otherwise it stops the process.
- Organizational runs never use Claude's auto mode, because its reviewer let fetches reach loopback and private addresses.
- Ganbaru allows every web search, because searches run on the provider service. Every web fetch reaches the person, unless the person always allowed its origin (see [Remembered approvals](#remembered-approvals)). Beyond the provider API, these are the only network paths of a confined run.
- Where the Linux command sandbox is available, every command runs under it (see [Confined shell commands](#confined-shell-commands)). Ganbaru answers a command itself only in an Approve for me or full access Build turn whose folder Git metadata is unchanged. Without the sandbox, a scope that loads the shell requires Ask for approval.
- Ganbaru answers a Build edit itself only when the path stays in the folder and names no hidden file or folder, such as `.git` or `.claude`. Other edits reach the person.
- Ganbaru denies a tool outside the scope, or a path outside the folder, without asking. Organizational approvals offer no session grants.
- A publish target reaches its remote only through the push request host tool (see [Internal MCP host tools](#internal-mcp-host-tools)).

User settings, `apiKeyHelper`, and settings `env` do not apply to organizational runs. Ganbaru copies only an allowlist from the user settings file: display keys such as language and thinking summaries, and type-checked `env` variables that shape thinking, output limits, timeouts, compaction, or telemetry. Variables that change models, credentials, endpoints, tools, or the shell never join. Credentials come from the Claude configuration directory or the instance environment.

Agent launches need Claude Code 2.1.314 or newer. Ganbaru refuses an older CLI for agents and shows an update hint, while direct threads keep the family minimum. Confined commands need Claude Code 2.1.325 or newer. Below it, commands stay unconfined under Ask for approval, and other safety modes are refused for a scope that loads the shell.

**Codex.** Codex loads project configuration, hooks, and rules only for folders that its own configuration trusts by path, worktrees included. So a restricted launch in a folder with a `.codex` entry marks the launch directory untrusted for that launch only. It never changes the user's Codex configuration. Folders without `.codex` keep Codex's own trust.

Organizational Codex runs follow these rules:

- A Ganbaru permission profile makes the folder read-only for conversation and read targets, and writable otherwise. It turns the network off and uses cached web search, which never opens a live page from the device.
- Only execute, publish, and scratch targets get shell tools, and their commands run in the Codex sandbox.
- Ganbaru reads the effective configuration back and refuses to dispatch when anything differs, including rules that a trusted project merged in.
- Ganbaru declines every native Codex approval, because accepting one retries the operation outside the sandbox. Approve for me runs use the `never` policy, because the automatic reviewer approves writes outside the folder.
- On Linux, where the Codex sandbox cannot start, Codex holds conversations only and refuses folder and scratch sessions.
- Notifications and telemetry exporters are off and verified, because they would send turn content outside the sandbox. Project configuration cannot choose providers or endpoints.

**Cursor and Grok.** Unconfined, neither holds a folder boundary. Cursor writes files without asking the client, and a project shell allowlist runs commands unasked in every mode. Grok subagents and workflows write files directly, its tool switches are ignored over stdio, and a trusted folder starts project hooks and MCP servers. So both hold folder authority only under the Linux command sandbox, and Cursor never runs agent commands (see [Grok agents](#grok-agents) and [Cursor agents](#cursor-agents)). Without the sandbox, a conversation agent starts in a neutral directory, which does not bound its file tools.

**OpenCode.** No restriction is verified for direct runs, so OpenCode has no restricted launch. Restricted server starts still disable project configuration as defense in depth, but the gate below does not rely on it. Organizational runs follow these rules:

- They need an owned local server with OpenCode 1.19.5 or newer, which then ignores project permission rules, MCP servers, plugins, and tools. The user's own global plugins still load.
- Session permission rules deny everything first. Reads stay allowed. An edit grant allows edits in the folder, asks under a hidden path, and denies `.git`. Internal host tools ask unless pre-approved. Other tools outside the scope stay denied, without asking and without session grants.
- Web searches run unasked. Every web fetch asks the person.
- Only execute, publish, and scratch targets load the shell. Commands run as [Confined shell commands](#confined-shell-commands) describes, and without the sandbox they require Ask for approval.
- Provider commands are sent as plain text, because their templates can run commands.

Each driver declares whether it enforces a restricted launch. A provider without one never starts where restriction is needed and the folder has a covered entry. Ganbaru refuses the start and names the files found:

- A user start asks first. Declining leaves the folder refused for these providers, and the next start asks again.
- An unattended assignment fails. The user can trust the folder in Project settings and retry it.
- New drivers default to refusing. Scratch folders are device-local and created by Ganbaru, so the gate does not apply to them.

The digest has size bounds. A covered tree that exceeds them, such as `.opencode` with installed packages, cannot be vouched for. Every start of a provider that loads it is then refused, trusted or not, until the user removes what the provider does not need.

Instruction files are prompt text, not configuration, so agents receive them without a trust decision. Where agent restrictions make a provider skip them, Rust reads them at dispatch with fixed names, inside the folder, and with size bounds, and appends them to the run's instructions. An agent that can edit the folder can change what later runs read. This shapes their behavior but never widens a grant.

Isolated worktrees copy project source, so they live in a device-local app data folder that only the current user can open. A worktree loads project configuration only when the folder is trusted and every configuration file in the worktree matches it. Otherwise it starts restricted without asking. A provider with no restricted launch is refused in a worktree whose configuration differs from the bound folder's, without a question, because no folder decision can admit that content. The refusal names the files and the recovery.

Claude permission suggestions accepted with "Allow for session" stay in the session and are never written to the folder's settings files. Rust reduces them to allow rules, extra directories, and accepting edits, and drops everything else, such as bypassing permissions. The approval panel shows exactly the grants that the decision forwards.

Ganbaru never launches editors. Editor folders such as `.vscode` stay inert until the user opens the folder in their own editor.

## Working-folder authorization

Portable working-folder identity contains no external absolute path. A managed folder resolves to a real directory directly inside the vault `projects/` directory, named by one folder name. Links below the vault root are refused (see [Access control](../access-control.md#working-folder-authority)). An external folder resolves through a device-local binding scoped by vault, device, and logical folder ID.

Rust validates the filesystem identity of the opened directory, and Git-sensitive operations also validate the Git common-storage identity. Missing, stale, replaced, escaping, nested, or unbound folders fail closed. Remote URLs, branch names, and mutable Git configuration never grant authority. [Git and hosted CLIs](#git-and-hosted-clis) describes how Ganbaru runs Git against that configuration.

One authorization service serves every Chat feature that touches a folder: providers, terminals, attachments, file tools, mentions, previews, watchers, Git, checkpoints, and restores. No adapter reimplements a weaker path check. [Unsafe Rust](unsafe-rust.md) records the known residual races between identity checks and later opens.

## File reads and writes

Workspace operations accept validated relative paths below the authorized root. Listing applies Git ignore rules plus bounded exclusions for common generated or secret-bearing directories.

File tools, mentions, previews, and saves never touch these paths:

- Git metadata: `.git` at any depth, as a directory or gitfile.
- Top-level credential folders: `.ssh`, `.gnupg`, and `.aws`.
- Top-level environment files other than `.env.example`.
- Provider credential files.

Rust compares path components the way Windows and macOS resolve names, so case, trailing dots, alternate streams, and short names cannot bypass the list. `.github`, `.gitignore`, `.gitattributes`, and `.gitmodules` stay editable.

Text preview refuses binary content, invalid text, symlinks, traversal, and oversized files. Hard-linked files preview like any other file, because a hard link grants no read that its creator lacked. The webview receives bounded text and relative metadata only.

Opening a file externally repeats authorization first. Folders and document types whose default handler never runs them as programs open directly. Everything else opens only after a native dialog that names the file, because a repository or agent can plant a script whose default handler runs it. The dialog makes hidden characters and extensions visible.

Writes use expected-revision checks where user edits could race provider edits. Temporary replacement files stay inside the authorized parent under unpredictable names. A tool cannot create a symlink or use a renamed ancestor to escape the root.

Provider-reported changed files are hints. Ingestion keeps only verified relative paths inside the root.

## Workspace observation

One native watcher serves the current authorized target. Its output is bounded invalidations without absolute paths. A watcher event never proves authorization or file existence, so every later read repeats validation.

## Terminals and processes

A terminal is bound to one channel, one authorized working folder, and one process generation. Rust builds the working directory and environment. The frontend cannot supply a host path or environment variables.

- The shell inherits the environment that the app was launched with, so it behaves like the user's own terminal. AppImage runtime entries and variables that the app sets later are left out.
- On Windows, the shell starts from an absolute path, never from a bare name that the app's current directory could complete.
- Saved terminal layouts and preview server discovery pass the same channel and folder authorization as terminal input.

Starting a terminal needs no native confirmation. Ganbaru rejected a per-folder grant, because a compromised webview can type into any allowed terminal, and asking on every launch trains users to approve without reading. The webview still chooses neither the working directory nor the environment:

- Rust rejects unknown channels and folders of another project, and authorizes the folder before any read or write.
- Unbinding, rebinding, archiving, or removing a folder stops its terminals in every channel.
- An archived channel or folder starts no new terminal. Terminals already running in an archived channel keep running, because channel archive is reversible.

Input, output, scrollback, event queues, and process lifetime are bounded. Terminal output is untrusted display data:

- Pasted text loses control characters, and clipboard content cannot leave bracketed paste mode to run as typed input.
- Live output reaches only the views attached to that terminal. A stalled view stops receiving output and later replays scrollback.
- Escape sequences and link detection never trigger an unreviewed native action. Hyperlinks from output open only credential-free HTTP and HTTPS targets through the Chat link path, and hovering shows the real target.
- Stopping, revoking, changing target, or closing the owning scope terminates or quarantines the terminal. A stale handle cannot attach to a newer run.
- A running terminal blocks vault transfer, restore, and rollback, and no terminal starts during a vault operation.

ACP agents run commands through terminals that Ganbaru starts in the authorized folder of the session. These terminals refuse dynamic loader injection variables such as `LD_PRELOAD`. Each runs in its own process group, so killing it also stops its background processes. ACP file writes are refused in Plan mode.

### Linux command sandbox

On Linux, the `ganbaru-sandbox` helper confines an agent process for a provider that holds no boundary of its own. It is installed at `/usr/lib/ganbaru/ganbaru-sandbox`. It restricts itself with Landlock (ABI 4, Linux 6.7, required) to listed read, execute, and write paths, and to no network or TCP to listed ports. A seccomp filter refuses `io_uring` and the socket kinds the mode leaves out. It then executes the program, so no restriction ever applies to the app.

The helper refuses to run anything when the kernel cannot enforce the whole policy, when a writable path contains the helper, or when the process inherits an extra descriptor that could carry access past the policy.

A probe run checks enforcement on the device. An agent that needs the sandbox is refused folder and command access where the helper is missing (including the AppImage) or the probe fails. Grok and Cursor agents launch through the helper. Claude and OpenCode agents run each command through it (see [Confined shell commands](#confined-shell-commands)).

Abstract Unix sockets and other connectable local sockets are unreachable in every mode. Known limits:

- Signals stay unscoped on kernels without Landlock ABI 6.
- UDP stays open in TCP mode for name resolution.
- The execute right on the dynamic loader lets any readable ELF file run through it.

### Grok agents

A Grok agent holds folder authority only when the Grok process runs under an enforcing Linux command sandbox. Elsewhere, including Windows and Android, a Grok agent holds conversations only, and a folder session fails to open rather than running unconfined.

Under the sandbox, Grok reports these boundaries. The send gate in [Access control](../access-control.md#working-folder-authority) admits a scope only when Grok reports every boundary it needs:

- Shell denied: the Grok process may execute only its own executable. Its built-in shell, subagents, hooks, and stdio MCP servers fail in the kernel, so every command goes through a Ganbaru terminal.
- Read-only folder: the Grok process can read the working folder but never write it.
- Writable folder: edits reach the folder only through the ACP write callback. It checks the grant, refuses `.git` and symlinked paths, and is refused in Plan mode. Commands write the folder from confined terminals.
- Confined commands: each terminal runs under the helper with the policy below.
- Network boundary: the kernel allows only TCP to port 443 for the provider API and the session's internal MCP port. Web search, web fetch, and telemetry are off. This boundary does not mean no network.

The policy of a confined command:

- It writes only the working folder, `/dev/null`, and a private temporary directory that is also its home. It has no network.
- It executes system programs, the working folder, and toolchains on `PATH`, and reads `/etc` and `/proc`.
- Toolchain homes such as Cargo and pnpm stay read-only, because a later unconfined build would run what a command wrote there. So offline builds work and installs fail. Cargo registry credentials stay unreadable.
- A toolchain home or `PATH` entry that overlaps the home directory, the folder, `~/.ssh`, or `~/.gnupg` is left out.
- The environment is cleared to `PATH`, the temporary home, locale and terminal variables, and the agent's variables. No loader variable reaches the helper.
- Read and edit grants get no terminal. Under Ask for approval, Ganbaru holds each command and asks the person.

Grok claims publication only through the push request host tool, because confined commands have no network.

The read list is the confidentiality boundary. The Grok process reads the system trees, the working folder, and its own Grok home (`GROK_HOME`, or `~/.grok`). It never reads the home directory, `~/.ssh`, the vault, the app config directory, or the homes of other providers. Because the whole Grok home is readable:

- Ganbaru refuses a Grok home that is or contains the home directory or the working folder. A custom `GROK_HOME` must be used only by Grok.
- The process writes only Grok's session and log folders. Its configuration, credentials, trust records, and hooks stay read-only, so a session cannot change what later Grok runs load or trust.

A Grok instance with an `XAI_API_KEY` launches with a private, empty Grok home under the app config directory, one per vault and instance, because Grok prefers a saved browser login over a key. That process never reaches `~/.grok` or the rest of the app config directory. The key reaches it only through the environment.

A confined command can still write `.git` in the folder and plant a hook or configuration that a later Git run executes. Ganbaru detects this but does not prevent or revert it:

- Ganbaru checks the folder's Git configuration and hooks before and after each command and file write. On a change, it ends the turn and the session and reports the change in the thread.
- Internal Git runs never execute hooks, and the changed configuration no longer matches the folder's trust record (see [Git and hosted CLIs](#git-and-hosted-clis)).
- Nested repositories are not watched. A folder whose Git metadata is too large to check cannot open a command session.

Known limits:

- TCP 443 reaches any host, including HTTP MCP servers that a project names. A compromised turn could send folder content out over it.
- Grok's `x_search` tool and UDP stay available to the Grok process.
- Grok transcripts of other folders and command lines of other processes stay readable.
- A confined session cannot save a refreshed browser login, because that needs create rights on the whole Grok home. The login may then need a new sign in. An `XAI_API_KEY` on the instance avoids this.
- The version check and the helper probe run unconfined.
- A gitfile that points outside the folder leaves Git unusable in confined commands.

The boundaries are enforced in source and covered by tests against a live helper. A real Grok turn has not yet confirmed file reads and writes through the callbacks, a confined command, the blocked network from commands, `.git` detection end to end, or whether Ask mode prompts twice for one command.

### Cursor agents

A Cursor agent holds read and edit authority only when its process runs under the Linux command sandbox. It never runs agent commands, so execute, publish, and scratch targets are refused on every device. Without an enforcing helper, it holds conversations only.

Under the sandbox, Ganbaru starts Cursor's bundled runtime directly. It refuses a Cursor build older than the verified one, any other installation layout, and a custom endpoint that the network boundary would not reach. The boundaries:

- Shell denied: the process may execute only the bundled runtime, its search tool, and the dynamic loader. Every shell, hook, and MCP server fails in the kernel.
- Shell deny configuration: each launch rewrites a Ganbaru-owned configuration folder that denies every shell command. Only a few boolean switches of the user's Cursor configuration are copied into it.
- Folder access: the process reads the system trees, the Cursor installation and sign-in folder, and the working folder. It writes the working folder only for an edit grant, plus a private home and temporary directory per launch.
- Network boundary: TCP to port 443 and the session's internal MCP port.

Cursor writes files itself, so an edit session watches the Git metadata and `.cursor` configuration with the guard described in [Grok agents](#grok-agents). A real Cursor turn under this policy has written the folder and been refused a shell command. The app path end to end is not yet confirmed.

### Confined shell commands

Claude and OpenCode keep their own shell tools. So the provider process runs unconfined, and only each command enters the sandbox. The provider names the helper as its shell program or command prefix. The helper reads its policy from a private owner-only file outside its writable paths, and runs the command with a cleared environment.

The policy is the one that confined Grok terminals use (see [Grok agents](#grok-agents)), with no network. Ganbaru refuses a configured environment that names the variables it sets. It watches the folder's Git metadata and ends the session on a change, as for Grok.

- Claude: every command still reaches Ganbaru as a permission request. The permission mode is never bypassed permissions.
- OpenCode: the owned local server names the helper as its shell.

A confined command runs without asking only in a self-approving mode: Approve for me, which every organizational run under Work on their own uses, and full access. Ask for approval keeps asking the person. A custom mode is refused.

Work on their own needs no device trust record for full access. The access level of the channel is the person's decision, and the level is offered only where commands are confined. Without confinement, it narrows to Ask before commands. The device, not the safety mode, decides the sandbox, so an Ask for approval session is confined too.

Known limits: output that a provider saves outside the folder stays unreadable to later commands, and commands lose the provider's shell aliases and environment.

Real Claude 2.1.325 and OpenCode turns confirmed that commands read the folder, cannot read the home directory or write outside the folder, and have no network or policy variable. The app path end to end is not yet confirmed.

## Internal MCP host tools

Each native Chat provider session may receive an ephemeral loopback MCP endpoint with a small application-owned method allowlist. It is not a general localhost service and not an organizational participant. A future external MCP service needs separate authorization and cannot reuse it.

- The endpoint requires a random bearer token and accepts only loopback hosts and origins.
- It keeps only a digest of the token and rotates the token whenever a provider process starts. The plaintext lives only in the configuration of the receiving process, never in process arguments, logs, or storage.
- Any local process can reach the port, so the endpoint bounds connections, sessions, request size, and header deadlines before and after the token check.

In a direct session, the endpoint offers the preview tools and the thread's attached resources. It admits calls only while a turn that the app dispatched runs, so a process the model left running cannot drive the preview between turns. The app audits each preview tool call, and results and calls per turn are bounded.

In an organizational run (an agent assignment), every request validates the run credential, method, arguments, current run and thread, channel membership, authorization revision, execution target, and revocation state. Tools that change a folder require the source's frozen approval to be auto-approve, which only Work on their own resolves to. The endpoint closes with the run, and replayed credentials fail. A fork of a thread that held an organizational run is a plain direct thread with only the forking user's authority.

Every host tool belongs to one class: read, edit, destructive, delegate, ask, report, secret, or the reserved schedule class. Authorization, offering, audit, and approval follow the class, not the tool name.

- Each class has its own call limit per authorization revision. An unknown tool name counts as a read.
- Claude agents receive the read, ask, and report tools pre-approved through a host-built allowlist that launch arguments cannot widen. Edit, destructive, delegate, and secret tools follow the run's approval policy.
- Delegated work runs under the channel's access and a folder ceiling no broader than the parent's. Revoking or cancelling the parent cascades to its open descendants.
- Agents cannot write channel notes. An agent can propose a few notes through its report tool, and nothing is saved until a person accepts one.
- Notes enter only the context packages of work in the channel that owns them.

Results exclude credentials, external absolute paths, and unrelated vault content. The one exception is the file path that a secret request returns.

### Secret requests

Secret requests are offered only on Unix desktops, where the host can verify that the secret file is readable only by its owner.

An agent that needs a secret asks for it with a label and a purpose. The person answers on a private card that only the executing device shows. The request expires after 30 minutes.

- The value never enters events, projections, context packages, diagnostics, SQLite, or sync.
- Ganbaru writes the value to an owner-only file in the platform app config directory, outside the vault.
- The tool result returns the absolute path of that file, never the value, because Ganbaru ingests tool results as events.

Before persistence, ingestion replaces every exact occurrence of a provided value with a labeled placeholder. A transformed form, such as an encoded or split value, is not caught, and the card says so. Values stay registered for redaction for 24 hours per provider thread, because a continued session still holds them. Ganbaru removes the run's secret files when the run settles, and a startup sweep removes leftovers older than 24 hours.

### Push requests

An agent never pushes by itself. A publish target reaches its remote only through the push request host tool, an ask class tool offered only for a folder source granted publish. Every push needs a person's decision, or a standing approval that a person created.

The tool records the branch, remote, destination branch, push URL, commit, and a digest of the folder's effective Git configuration as a question in the reply thread. The card shows the push URL. So a push uses only the connection and credentials of the person's own Git setup, the tool refuses:

- A remote with several push URLs.
- A push URL that carries a password or uses a transport other than HTTPS, HTTP, SSH, Git, or a local path.
- Repository configuration that sets a credential helper, an SSH or proxy command, a proxy, or TLS trust.

A publish grant needs a provider whose own commands cannot reach a remote unasked: Claude and OpenCode with confined or person-approved commands, Codex, whose command sandbox has no network, and Grok under the sandbox.

Once the asking turn has ended, the card on a desktop offers Push and Push and don't ask again. After a successful push, the second choice records a standing approval for that channel, agent, folder, push URL, and destination branch. A later request of that agent pushes without the card only when all of these hold:

- An active approval matches the channel, agent, folder, push URL, and destination branch.
- The asking run works for this person's own request, never for work another person asked for.
- The channel's effective access is still Ask before commands or Work on their own.

Any mismatch or failure leaves the request open for a person and pushes nothing. Only Rust mints an approval, after a person's confirmed push, and triggers refuse an approval row whose approver is not a person. Lowering the channel's access below Ask before commands, or removing or archiving the agent, revokes the matching approvals. The channel's Agents section lists them for a person to revoke.

Confirming pushes only when the request is open, the run's authorization still grants publish on that folder, and a fresh read names the same commit, branches, push URL, and configuration digest. A run whose Git metadata guard tripped never opens its request.

An agent sandbox has neither the person's Git identity nor their signing keys, so a request may carry a commit message instead. The card shows the snapshot of changes, author, and signing. Confirming requires the same snapshot and commits it with the person's identity, never unsigned when signing is configured.

The push never forces and sends no tags or submodules. It runs no hook or fsmonitor, not even the person's global hooks, since they would run in a folder the agent wrote. Repository configuration never chooses programs.

One device never pushes the same request twice. Two devices that confirm at the same moment are not serialized, but the second push changes nothing or is refused, because the push never forces.

### Remembered approvals

In an organizational run, an approval request that offers allow once can also offer Allow and don't ask again. That choice records a rule for that channel and agent. Only Rust derives the rule, from the request it persisted, so the offer, the rule, and the later match agree.

Each subject kind gives a rule only in these cases:

- URL: its origin, only for http or https with a public DNS name that contains a dot. Never an IP address, `localhost`, or a name under `.localhost`, `.local`, `.lan`, `.internal`, or `.home.arpa`. The name is not resolved, so a public name that points at a private address still matches.
- Command: its exact text, only without shell control characters such as `;`, `|`, `$`, or backticks. A remembered command therefore runs one program with fixed arguments.
- Tool: its exact name.
- Path, pattern, and query subjects, shortened subjects, and requests that hide a blocked path: never offered.

The choice is refused when no rule can be derived. Ganbaru records the rule only after the provider accepts the answer.

Remembering records the channel's effective access at that moment. The rule lapses once that access ranks lower, or when the agent leaves the channel or is archived. A matching request is answered with the provider's allow once option, never a session grant. A failure leaves the request open for a person and never denies it.

Only a person creates a rule: triggers refuse a row whose approver is not a person. The channel's Agents section lists the rules for a person to revoke. Enrolled phones see only the existing choices.

A rule never answers a request in work another person asked for. In a shared conversation, standing push approvals and remembered approvals lapse, because the owner's personal channel row that recorded them cannot follow a grant.

### Work another person asks for

In a shared space, another person's mention of an agent is a message, never an instruction to a device. The owner's device turns it into an assignment only after it checks from the signed log that the author is an active member and a live grant of the owner covers them. The assignment id derives from the message id, so two owner devices create one assignment.

Every device picks the same executing device from the space's signed device set: one of the owner's desktops. When views still differ, the merge keeps one, and the other stops before its next provider turn. If that desktop lacks the agent's provider, no device runs the work.

The run holds the narrowest of the grant's ceiling, the channel's access, and the owner's app access, in the project's primary folder and environment.

- The run ignores the request's references, target, model choice, and channel sources. Delegation from a shared conversation is refused.
- Its approval requests go to the owner and name the requester.
- The message reaches the agent marked as untrusted content from another person, which cannot change permissions, the working folder, or tool allowances.
- Trust in context follows the author's id, never the participant kind, because a writer chooses the kind of the rows it replicates.

After every change to the space's agents, grants, or members, the owner's device rechecks active work in shared conversations. It revokes what the publication, the grant, the requester's membership, or the narrowest level no longer covers. A check that cannot complete revokes the work.

Grant checks read no clock, so a requester whose membership has a time limit is never served. This keeps every device's decision deterministic and fails closed.

The executing device also rechecks coverage before every provider turn, so an observed revoke yields no further turn. A mention that arrives before a concurrent revoke is observed may still start a run, and only that run's current turn can complete.

## Event ingestion and diagnostics

Ingestion bounds provider event size, nesting, sequence, identifiers, and payload shape before persistence. Unknown event kinds become typed unsupported data or safe diagnostics and are never executed dynamically. Streamed text and command output have per-item and per-turn caps far above model output limits. Text past a cap is dropped with a visible notice.

Diagnostics keep only identifiers, the event type, and protocol labels that match a strict grammar, never an absolute path or URL. Any other label becomes a fixed marker, so prompts, tool output, or authorization values cannot reach diagnostics. Provider environments and credentials are never captured. Persisted errors explain the application boundary without becoming a second transcript of sensitive provider output.

Projection changes commit before the frontend is notified, and notifications carry identity and invalidation data, not unbounded payloads.

An enrolled phone reads the live execution of desktop work only from that desktop, over the pinned mutual TLS listeners of LAN sync, as the [exchange](../sync/exchange.md#chat-live-reads-and-approvals) describes.

- The desktop admits each read against the selected log and its own quarantine, and serves only work it executes.
- A page holds only presentation fields of the newest run's turn with bounded text. It never holds approval, question, or secret requests, provider, environment, or folder data, or changed files.
- The phone validates every page, keeps it only in memory while the thread is open, and renders it read-only.

A phone may also answer an approval of that work with Allow once, Deny, or Cancel turn. The desktop resolves it only when the request is open on the newest run, through its own approval checks, never with session grants or edited tool input. The phone offers Allow only beside the whole concrete subject.

Daily agent usage summaries replicate counts and dates only, never prompts, provider payloads, or costs. Each summary is signed by the device that counted it, so one device cannot rewrite another device's usage.

Work carries no spend limit. Nothing retries automatically after a provider usage limit stop.

## Attachments and context

Attachment import refuses symlink sources, unsupported types, invalid text, traversal, and oversized files.

- Imports and managed reads check type and size on one open handle, so a file swapped or grown after a check cannot pass.
- Ganbaru stores the bytes atomically, with restrictive permissions, under their content digest in the `chat/attachments` asset class.
- Writes, reads, and cleanup refuse a symlinked directory below the vault root, so a planted link cannot redirect them outside the vault.
- Metadata stores the managed relative identity, not the source path. Synced references name only a digest and content type.
- A received attachment file must match the referenced digest, size, and type before it is published.

Message, draft, and queued references own retention. Permanent deletion queues cleanup after a one-day grace period, and cleanup rechecks references before it removes anything.

Attachment bytes are vault content, not working-folder files, so viewing them needs no folder binding. A listing names its working folder and refuses attachments from another one. When human members arrive, attachment reads must also apply the channel audience.

Mentions, workspace files, Notes, tasks, channel messages, browser artifacts, and other context sources resolve under current authority. Natural-language instructions or provider requests cannot introduce a hidden source. Audience restrictions still apply after content is summarized or transformed. Workspace paths with control characters are never accepted as mentions, because provider prompts quote mentions one per line.

## Browser previews

Preview URLs and Chat links opened externally must be HTTP or HTTPS with a host and no embedded credentials. Rust rejects other schemes and never offers them for confirmation.

Loopback targets (`localhost`, `127.0.0.0/8`, and `::1`) are local development servers and open directly. The confirmation before other preview destinations guards against mistakes and is not a security control. An external page gains model access only through the Rust-held origin grant below.

- Navigation stays within the opened origin, and preview pages cannot open new windows.
- Each thread keeps a loopback origin allowlist by scheme and port, because another local port is another service, such as a database console. A page or the model that reaches an unlisted loopback origin is blocked until the user approves it in the Browser panel.
- Hosts that Tauri uses for its own protocols on Windows, such as `tauri.localhost`, are always rejected.
- App documents refuse framing, so a previewed page cannot frame the app.
- App commands are granted only to the app's own webviews, never to preview webviews.

Model preview tools act only on loopback pages or on external origins that the user allowed for that thread from the Browser panel. Opening an external page for the user does not give the model access, because a logged-in page would give a prompt-injected model the user's session.

- Every call checks the tab's live URL, its allowance, and the last loaded document, so a navigation in flight never exposes the page it leaves.
- For pages the model may not use, status reads show only scheme and host.
- Origin grants are exact scheme, host, and port, stored device-locally per thread, and revocable in Chat permission settings.

Snapshots and waits read the page only through a hook that runs before page scripts, so a page cannot patch built-in functions to break a result. Without the hook, the call fails.

Preview pages have network access, so the preview tools are a network path out of a provider sandbox. When the turn's sandbox denies network access, the first preview tool call asks the user once per native session from the Browser panel. Until the user allows it, the call returns a waiting-for-approval error to the model.

The Browser panel, not engine defaults, answers page permission requests (camera, microphone, screen capture, location, notifications, clipboard, and similar) and JavaScript dialogs.

- The panel names the requesting origin and the permission. An answer is remembered for that thread and origin only until its previews close or the app exits.
- Requests from opaque origins and unnamed kinds are denied. Dialog text is shown as plain text.
- Dialogs that a page opens during a model click, typing, key press, or scroll are dismissed and listed in the tool result. A page therefore cannot stall the model or trick it into accepting. The user sees every other dialog.
- WebView2 answers are never saved in the shared browser profile.

Known limits: a dialog during the first page load can race the handlers. macOS has no bridge yet.

Webview identity, port, generation, navigation events, screenshots, recordings, and cleanup are tied to the owning thread and target, so a stale preview cannot emit current events.

- Opening a tab whose id another thread owns is refused.
- Page titles and URLs, browser artifacts, model resizes, and captures are bounded. Model screenshots have a daily quota per thread.
- Cookies, local storage, and authenticated browsing are not imported into provider context.

Preview webviews never share web data with the app's own webviews or with another working folder. Each working folder gets a persistent data directory under the app config directory, never inside the vault. Unbinding or removing the folder, or Clear preview data in Chat permission settings, deletes that data. On Linux, each previewed folder costs one WebKit network process until exit.

## Git and hosted CLIs

Every Git and hosted CLI spawn goes through one hardened runner with a deadline, bounded output, and process-tree termination. Each run has an origin and the folder's trust:

- Internal runs (status, listings, diffs, checkpoints, restores, probes) never execute hooks, fsmonitor, or signing, and never use the `ext` transport.
- User-initiated commands in trusted folders apply repository configuration and hooks exactly as the user's terminal does.
- In untrusted folders, the user's global value or a neutral value replaces every program that local, worktree, or submodule configuration defines, such as pagers, editors, diff tools, filters, credential helpers, SSH commands, and proxies. System and global configuration stays, so results match the terminal.

Hosted CLIs (`gh`, `glab`, `az`) run from a private empty directory, so repository content cannot steer them. They accept only a repository that a configured remote of the folder points at, so the user's sign-ins act only on the folder's own repository.

Push, pull, and fetch accept only configured remotes and plain branch names. A request therefore cannot redirect to a URL or force-push through a refspec. Error output reaches the webview only after control characters, bidirectional characters, and URL credentials are removed, and it is bounded.

Trust is a device-local record per folder that holds two digests:

- The Git digest covers command-bearing keys of local and worktree configuration and the hooks directory, for the folder and each populated submodule. It leaves out ordinary keys such as remotes, branches, and identity, so everyday work never asks again.
- The provider digest covers project provider configuration that can run commands, as listed in [Project provider configuration](#project-provider-configuration).

Trust decisions follow these rules:

- Folders bound through the native picker ask once at binding. Cancelling keeps the binding and leaves trust undecided.
- A folder with no repository programs, hooks, or provider settings is trusted silently, so managed folders never ask.
- A user Git action in an undecided folder, or in one whose Git digest changed, asks once and then retries. So received folders ask before anything repository-defined runs.
- Every run recomputes the Git digest. A mismatch with the trusted digest runs untrusted.
- Settings shows each folder's trust and can revoke or grant it. Rebinding to a different path or repository and unbinding clear the record.

Edits to repository metadata (`.git` at any depth) are never approved automatically outside full access, because they can change what later Git runs execute. Each provider's rule is in [Project provider configuration](#project-provider-configuration). Direct Claude runs prompt for its protected paths, and the Codex workspace sandbox keeps `.git` read-only.

## Checkpoints and restore

Checkpoint capture and restore verify folder and Git common-storage identity immediately before mutation. They also validate dirty state, changed and untracked files, repository boundaries, and the expected checkpoint revision.

Stored checkpoint rows travel with the vault. Before use, every object ID a row names must be well formed and must resolve to the trees it records. The restore preview and the restore therefore always describe the same trees.

Checkpoint indexes, review stores, and source-control working directories live in new, randomly named temporary directories that only the current user can access. Another local user can neither read them nor pre-create or redirect them.

Working tree review and source-control responses have size bounds, so a large repository or hostile server cannot exhaust memory.

The files recorded for its turn decide whether a finished assignment is ready for review. In a Git folder, they include the post-turn checkpoint diff, so a provider cannot skip review by omitting changed files. That diff covers the whole folder, so concurrent edits by others can also mark work for review. Folders without Git rely on the files the provider reports.

Restore is a scoped Git or filesystem operation, not a database rollback. It cannot change organizational messages, memberships, approvals, or the files of another project. Previewing and applying a restore are separate authority checks. Retryable cleanup records keep a failed step from appearing successful.

## Message authorship

In a shared space, every replica binds a message's author to the person whose device wrote it, or to one of that person's published agents, whose id embeds the owner's key digest. The [write rules](../access-control.md#people-in-spaces) hold an operation that names anyone else, so one person cannot post as another or as another person's agent. A device-local or built-in agent id never enters a shared space.

The display label is a writer claim, so readers of a shared-space message never show it, including search results and the channel history tool that agents read. Readers name the creating person or their published agent from the signed log. They use this device's contact name, then the name published in the space directory, then a neutral label. A member chooses their own directory name and can make it resemble another person's, so only a contact name is the reader's own choice.

References stay inside the space and its ancestors, and every replica refuses any other target when it seals and applies:

- Channel, task, and Notes page references name only an item of the same space or of a space that contains it. So a private channel never leaks into its project or a sibling space.
- An execution environment reference is refused, because it names a device-local worktree.
- Working folder and workspace path references are allowed, because they are project relative and replicate with Projects.

Channel and project agent instructions steer agents on one person's device, so they stay personal. A shared space accepts only empty instructions. A person's published agents carry a name, a hue, and a provider label, never provider configuration, and only their owner writes them.

In the personal space, a message's author and display label are claims by the writing device. A vault syncs one person's devices, so a false author grants nothing beyond membership. Apply does not refuse it, because a refused row could stop apply.

The message's `Sent from` action shows which devices created it and its current revision, from the signed operation log. A device can still repoint a message at an existing revision. This reproduces earlier text under that revision's creator but cannot add new text unattributed.

## Revocation

When membership, access level, profile, target, runtime, scratch, or audience authority is reduced, new native actions fail immediately. A continuation that already materialized restricted context is interrupted and discarded or quarantined before reuse.

Sync keeps revocation ahead of widening. When concurrent edits change one membership or access level, a removal or the narrower level wins over any widening. [Chat schema](../schema/chat.md#authorization-revisions) owns this merge rule.

Native work runs only on the device that executes it. After sync applies authority rows, that device revokes the active authorizations that the merged rows no longer cover:

- A synced narrowing of the app, project, or channel level revokes what it no longer covers, whichever row arrives first.
- A synced removal or archive revokes all of the agent's authorizations in that channel.
- Queued work whose frozen authorization is no longer covered is revoked and cancelled. Launch refuses a revoked authorization.
- The device stops a run whose assignment settled on another device.

A later widening or restore does not revive revoked authorizations. Changes to instructions, model, or provider between queueing and the claim are not narrowing and do not stop the work.

Queued work from an enrolled device needs no local acceptance, since a vault syncs one person's devices. So the revocation of queued work is what keeps narrowed access from starting. Removing a lost device stops its writes. Sharing a vault with other people must first restore consent on the executing device. A scratch run rechecks the agent's membership and the channel's level before it dispatches or reuses a generation.

Archiving the project or a run's folder, unbinding that folder, or rebinding it revokes the active runs that use the folder and stops their providers. The first provider event that fails the live authority check also revokes the run and stops the provider.

Cleanup after revocation has deadlines. Incomplete cleanup persists as a retryable record without weakening the revocation. Scratch removal never follows links, so a provider still running in the scratch cannot redirect deletion outside it.

Settings lists the provider and Chat terminal processes started during this app launch. Stopping one is a confirmed native action. It signals only the same registered process group, never the app or process 1, so a reused process ID cannot redirect the signal. Stopping a single row is available on Linux only.

A Linux resource scope removes the session bus variables before the provider starts, so the provider gains no session bus access. Ganbaru finds the scope launcher only at fixed absolute paths, never through `PATH`.
