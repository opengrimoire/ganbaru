# Chat security

This document describes how native boundaries enforce Chat security. Chat starts native provider processes that work in folders the user selects. Provider CLIs, protocol events, model output, repository instructions, terminal output, URLs, Git metadata, and errors are untrusted. Rust is the policy boundary. [Chat access control](../access-control.md) owns organizational authorization.

## Provider lifecycle

Rust owns provider discovery, startup, transport, cancellation, event ingestion, and shutdown. The frontend selects a configured provider and sends typed commands. It cannot spawn an arbitrary executable, choose an arbitrary provider home, or connect directly to a provider's local server.

Ganbaru always authenticates the local OpenCode servers it owns, because every local user can reach a loopback port:

- Every start generates a fresh 32-byte password from the operating-system CSPRNG.
- The password passes only through the child environment and stays in memory for basic authentication. It is never persisted.
- Startup fails closed unless a request without credentials to a protected route returns 401.
- Only an owned, authenticated server receives the internal MCP endpoint and its bearer token. External OpenCode servers never do.

One driver generation owns an active thread. Events from a stopped, settled, or mismatched generation never enter the projection stream. Shutdown rejects new commands, flushes bounded pending events, and enforces deadlines even when a provider hangs. Reads, interrupts, approvals, and status checks use an existing runtime owner and never create one. Only sends, restores, and forced stops of existing threads create owners. A stopped owner that nothing references is evicted after the idle timeout.

Provider-native approval, trust, sandbox, or workspace state is defense in depth. It never widens the folder, channel, runtime, or internal-tool authority that Ganbaru grants.

Provider update checks and updates run only for an instance whose runtime values this device confirmed, because the Grok check and every update run the configured program:

- They use the confirmed environment of the instance without its secrets. The credential store stays closed, and no update process receives a key.
- The webview names only an instance and a target version.
- Rust accepts only a plain version that the check would offer: newer than the last probe and below the family ceiling.
- Rust builds the fixed update command of the family with no other arguments, and refuses an install that a package manager owns.
- One update runs at a time, with a null stdin, a timeout, and bounded output.
- Release documents are read over HTTPS without redirects, with a timeout and a size bound. Only a version string is kept.

An approval answers the tool call that the provider asked about:

- Claude approvals forward the provider's own tool input. Rust rejects a different replacement input from the webview, because no approval flow edits tool input.
- Rust assembles question answers from the offered option IDs.
- A future edit flow must validate the edited input against the schema of that tool in Rust.
- Codex and OpenCode approvals list the write root or permission patterns that "Allow for session" approves. They withhold that option when the grant cannot be shown in full.

Some in-app confirmations only guard against UI mistakes: permanently deleting a thread (typed title), closing a running terminal, recreating a deleted file, cleaning up scratch folders, and starting a preview recording. They are not a control against a compromised app webview. The command ACL limits that webview to the app-owned windows, and other commands those windows may call reach each of these effects. Rust mints the consent that must hold against a compromised webview, such as provider launch confirmations and preview origin grants.

## Provider configuration and secrets

Provider configuration, executable paths, provider homes, discovery caches, and process state are device-local. Provider configuration holds nonsecret values and opaque credential references. It lives in the `chat` entry of the device preference file. It never replicates and never travels with backups or snapshot copies. See [the Chat schema](../schema/chat.md).

A desktop shares only a reduced provider status with its enrolled devices: whether each family can start there, a bounded catalog of model names and option labels, and the plan limit usage windows. Admission refuses any status row that is not already in that canonical form. So instance ids, executables, paths, account emails, and raw provider payloads cannot ride along. Only the owning device writes its rows.

Folders that Ganbaru creates for provider homes, the Codex shadow home, and provider files are private to the current user (mode 0700 on Unix). Ganbaru refuses an existing Codex shadow home that another account owns.

Some portable runtime values can run code, widen permissions, or redirect traffic: launch arguments, environment entries, and non-cosmetic provider settings. They apply only after the user confirms them in a native dialog on this device:

- Rust classifies each value and stores the approved per-value SHA-256 digests in device-local state.
- Every provider launch, probe, model refresh, and provider-file access checks those digests.
- A stored value that this device has not confirmed is paused and listed in Settings until confirmed.
- Per-family allowlisted values and the family defaults apply silently.
- Typed executable and provider home paths are confirmed at save or test. The confirmation warns when another account owns the typed program, or a group other than the user's own can write it.
- Short-lived in-memory receipts vouch for native picker selections. They are never persisted.
- Rust always rejects arguments that duplicate managed transport options.

Plaintext environment values stay valid. A secret-like name has a whole `KEY`, `TOKEN`, `SECRET`, `PASSWORD`, `AUTH`, or similar segment. Such a value shows a warning with a one-click move to the credential store, and runtime confirmations hide it. Name matching cannot tell credentials from settings like `MAX_THINKING_TOKENS`, so it never rejects.

Rust derives each provider credential reference from the instance ID and environment variable name. The webview never names one. Before Rust reads the store, it rejects any reference that is not the derived one for that instance and variable. So an edited or imported configuration cannot read the secret of another instance. Source-control tokens use a different credential-store service than provider secrets.

Rust reads secrets from the operating-system credential store immediately before the operation that needs them. Diagnostics and DTOs never hold temporary provider environments. Replacing or removing a credential invalidates the affected probe and model caches. Cleanup errors do not expose secret values or credential-store details.

The provider-file settings portal is a narrow exception for user configuration and instruction files:

- Rust resolves fixed file names from the family default home, the app process environment, or provider homes and environment values confirmed on this device.
- The portal refuses to open until the runtime values of the instance are confirmed.
- A custom OpenCode configuration named by `OPENCODE_CONFIG` must be a JSON or JSONC file in an existing folder. A save may create only the provider home.
- A Grok instance with an API key shows its private home. Rust finds it from the shape of the credential settings without reading the secret.
- Preference edits accept only catalog entries whose values pass their type check. They change no other key and keep the comments of TOML and JSONC files.
- The Codex, Grok, and OpenCode catalogs leave out every key that changes models, approvals, sandboxes, permissions, MCP servers, providers, credentials, hooks, or endpoints. So a typed control never widens what a provider may do.
- The webview receives home-relative display paths.
- Reads and writes reject symlinks, invalid UTF-8, null bytes, traversal, oversized data, stale revisions, and unsupported files.
- Saves use restrictive permissions and sibling temporary replacement.
- These files may contain secrets. They are never copied into the vault, SQLite, diagnostics, or logs.

## Project provider configuration

Project provider configuration in a working folder can run commands as soon as a provider starts. So it follows the folder trust record described in [Git and hosted CLIs](#git-and-hosted-clis). Trusted folders load it exactly as the CLI does in the user's terminal. Only folders without trust are restricted. The rules of each provider family follow.

**Claude, direct runs.**

- The provider digest covers `.claude/settings.json`, `.claude/settings.local.json`, `.mcp.json`, and the `.claude/skills`, `.claude/agents`, and `.claude/commands` trees.
- When no decision covers the current configuration of the folder, a start asks once and retries. An unattended assignment turn starts restricted instead.
- Restricted launches pass `--setting-sources user`. With the pinned Claude version, this drops project settings, hooks (including skill hooks), project MCP servers, skills, commands, agents, and project `CLAUDE.md`. It keeps the user's own settings, hooks, and MCP servers.
- A `--setting-sources` launch argument that the user confirmed on this device overrides this.
- Direct runs do not use `--strict-mcp-config` or `disableAllHooks`, because these also drop the user's own servers and hooks.

**Claude, organizational runs.** Organizational runs (agent assignments) load no settings at all. They launch with these options:

- `--restricted`. It ignores user, project, and local settings, refuses `bypassPermissions`, and refuses file access outside the working folder even when approved. It also disables auto memory, cross-session messaging, and cloud sessions.
- `--setting-sources ""`.
- `--strict-mcp-config` with only the internal server.
- `--tools` with the built-in allowlist of the target scope. A conversation or read grant gets Read, Glob, Grep, ExitPlanMode, AskUserQuestion, TodoWrite, WebSearch, and WebFetch. An edit grant adds Edit, Write, and NotebookEdit. Execute, publish, and scratch targets add Bash.
- `--disallowed-tools` naming Task, Agent, and every built-in tool that the scope leaves out, as defense in depth.
- `--settings` with `permissions.blockReadsOutsideWorkingDirectories`, `permissions.blockWritesOutsideWorkingDirectories`, and `permissions.ask` for WebSearch and WebFetch. When the scope loads the shell, Bash joins that `permissions.ask` rule and `useAutoModeDuringPlan: false` is set.
- The `default` or `plan` permission mode, so every edit and command reaches Ganbaru as a permission request.
- No configured launch argument. Any CLI flag could select another session or widen tools, settings, agents, plugins, the system prompt, or folders.

Ganbaru enforces these rules on organizational Claude runs:

- Before the session is ready, and at the start of every turn, the driver checks three things. The internal server is connected, no other MCP server is loaded, and every listed built-in tool is on the allowlist. Otherwise the driver stops the process.
- Bash, WebSearch, and WebFetch are never pre-approved or offered for the session. So every command, search, and fetch reaches Ganbaru as a permission request.
- Organizational runs never use Claude's auto mode. Its reviewer let fetches reach loopback and private network addresses. Deny rules match hosts exactly, so they cannot block address ranges.
- Ganbaru allows every web search itself, because searches run on the provider service and only return results.
- Ganbaru never answers a fetch itself in any safety mode, unless a person chose to always allow its origin (see [Remembered approvals](#remembered-approvals)). So the person sees each other URL.
- Ganbaru denies a fetch whose URL is not http or https, carries control characters, or is longer than 2048 bytes.
- Fetches run in the unconfined CLI process. Beyond the provider API, a search or a person-approved fetch is the only network path of a confined run.
- Where the Linux command sandbox is available, every command of a scope that loads the shell runs under it through `CLAUDE_CODE_SHELL_PREFIX` (see [Confined shell commands](#confined-shell-commands)).
- With the sandbox, Ganbaru answers a command itself only in an Approve for me or full access Build turn whose folder Git metadata is unchanged. Otherwise it asks the person.
- Ganbaru answers a Build edit itself when the path stays in the working folder and names no hidden file or folder. An edit under a hidden path such as `.git` or `.claude` reaches the person.
- Without the sandbox, a scope that loads the shell requires Ask for approval, and the person approves every command.
- Ganbaru denies a permission request for a tool outside the scope, or for a file path or Glob pattern outside the working folder. It does not ask the person.
- Organizational approvals offer no session grants.
- An unconfined approved command reaches whatever the person allowed. A publish target reaches its remote through the push request host tool (see [Internal MCP host tools](#internal-mcp-host-tools)).

No settings load, so user settings, `apiKeyHelper`, and settings `env` do not apply to organizational runs. The exception is an allowlist that Ganbaru copies from the user settings file:

- The `language`, `alwaysThinkingEnabled`, `showThinkingSummaries`, and `attribution` keys join `--settings`, below the keys that Ganbaru sets.
- `env` variables that only shape thinking, output and context limits, timeouts, compaction, or telemetry join the process environment. Examples are `CLAUDE_CODE_DISABLE_1M_CONTEXT` and `MAX_THINKING_TOKENS`. Ganbaru checks each against its type. Variables that change models, credentials, endpoints, tools, or the shell never join.
- Credentials come from the Claude configuration directory or the provider instance environment. Host proxy and CA certificate variables are inherited.

Claude versions:

- Agent launches need Claude Code 2.1.314 or newer. It includes `--restricted` (2.1.248), its messaging fix (2.1.290), the fix for tools registered late (2.1.295), and `blockWritesOutsideWorkingDirectories` with a `--setting-sources` value that ignores left-out files (2.1.314).
- Ganbaru refuses an older CLI for agents and shows an update hint. Direct threads keep the family minimum. So one instance can be healthy for direct runs and refused for agents.
- Confined commands need Claude Code 2.1.325 or newer, the version that the shell prefix was verified with. Below it, commands stay unconfined under Ask for approval, and other safety modes are refused for a scope that loads the shell.
- The allowlisted Read tool stays inside the working folder. The pinned Claude version also refuses the process environment under `/proc`.

**Codex.**

- The provider digest covers the `.codex` tree.
- Codex loads project `.codex/config.toml`, hooks, and rules only for folders that its own configuration trusts by path. Worktrees of a trusted repository inherit that trust. So a path that the user once trusted in Codex would load whatever a handoff or provider later writes there.
- Restricted launches in a folder with a `.codex` entry pass `-c projects={"<launch directory>"={trust_level="untrusted"}}`. This overrides a trusted path or parent repository for that launch only. It never changes the user's Codex configuration.
- Folders without `.codex` keep Codex's own trust and defaults.
- MCP status reads without a live session start restricted rather than asking.

Organizational Codex runs follow these rules:

- They launch with a Ganbaru permission profile. Its workspace root is read-only for conversation and read targets, and writable otherwise.
- The profile turns network off and sets web search to `cached`. Cached search returns results from OpenAI's index, never opens a live page from the device, and needs no approval.
- Shell tools are off, except for execute, publish, and scratch targets. Their commands run in the Codex sandbox.
- Ganbaru reads the effective configuration, profile, and thread back. It refuses to dispatch when anything differs, including rules that a trusted project configuration merged into the profile.
- Accepting a Codex approval retries the operation outside its sandbox, even when it names no wider root. So Ganbaru declines every native approval of an organizational run, from subagent threads too.
- Approve-for-me runs use the `never` policy, because the automatic reviewer approves writes outside the folder. Commands therefore count as confined rather than person approved.
- On Linux, Ganbaru checks once per app run that the Codex sandbox can start. It runs `codex sandbox` with the organizational command profile, without a model thread. Where the sandbox cannot start, Codex reports conversation support only and refuses folder and scratch sessions instead of running unconfined. An example cause is AppArmor restricting unprivileged user namespaces.
- Every supported Codex version ignores `notify`, `otel`, `model_provider`, `model_providers`, `profile`, and the base URL keys in project configuration. So only the user's own configuration chooses where credentials go.
- Organizational runs keep the user's provider and base URL choices. They launch with `notify` empty and every OpenTelemetry exporter off, and refuse to dispatch unless both read back that way. The notification program runs outside the sandbox with turn content, and an exporter sends turn activity outside the agent's scope.

**Cursor and Grok.**

- The provider digest covers `.cursorrules` and the `.cursor` and `.grok` trees.
- Both load Claude hooks from `.claude/settings.json` through their documented compatibility. Cursor loads skills from `.claude/skills` and `.codex/skills`. Grok loads `.mcp.json` and `.cursor/hooks.json`. Those covered paths count for them too.
- Unconfined, Cursor holds no folder boundary. It writes files itself without asking the client. A project `.cursor/cli.json` allowlist runs the shell unasked, in every mode and with `--sandbox`. Cursor holds read and edit authority only under the Linux command sandbox, and never runs agent commands (see [Cursor agents](#cursor-agents)).
- Unconfined, Grok holds no folder boundary either. Its subagents and workflows write files directly, and `agent stdio` ignores its tool deny and subagent switches. A trusted Grok folder starts project hooks and MCP servers. Grok holds folder authority only under the Linux command sandbox, which stops all of these in the kernel (see [Grok agents](#grok-agents)).
- Without the sandbox, a conversation agent of either provider starts in a neutral directory with the user's home. This sets where its file tools start but does not bound them, because both agents write files themselves.

**OpenCode.**

- The provider digest covers `opencode.json`, `opencode.jsonc`, and the `.opencode` tree. OpenCode also loads `.claude/skills`.
- No restriction is verified for direct runs, so OpenCode has no restricted launch. Local server starts in a restricted folder still set `OPENCODE_DISABLE_PROJECT_CONFIG=1` as defense in depth. The gate below does not rely on it.
- Organizational runs need an owned local server that reports OpenCode 1.19.5 or newer. With that variable, this version ignores project permission rules, MCP servers, plugins, and tools. Organizational runs also turn off formatters and language servers.
- Organizational session permission rules start by denying everything. OpenCode applies session rules after user configuration. Reads stay allowed. An edit grant allows edits inside the folder, asks for edits under a hidden path, and denies `.git`. Outside directories, code search, subagent, skill, and language-server tools stay denied.
- Web searches run without asking. Every web fetch asks the person, and Ganbaru rejects a fetch whose URL is not a short http or https URL.
- Only execute, publish, and scratch targets load the shell.
- Where the Linux command sandbox is available, an owned local server runs every command through it. It names the helper as OpenCode's `shell` setting (see [Confined shell commands](#confined-shell-commands)). Commands ask in Ask for approval, and run unasked in Approve for me and full access.
- Without the sandbox, commands ask and require Ask for approval.
- Internal host tools ask unless pre-approved. Other MCP tools are denied.
- Provider commands are sent as plain text, because their templates can run commands.
- Ganbaru rejects out-of-scope requests without asking and offers no session grants.
- Unconfined, network access from the device therefore goes only through commands and fetches that the person approves. The user's own global OpenCode plugins still load.

Each driver declares whether it enforces a restricted launch. A provider without one never starts where restriction is needed and the launch folder has any covered entry. Ganbaru refuses the start with `trust_decision_required` and names the files found, instead of loading content that the user never accepted:

- A user start asks first, as above.
- A folder that the user trusted, or that holds no covered entry, is unaffected.
- Declining leaves the folder refused for these providers. The next start asks again.
- An unattended assignment fails with that reason. The user can trust the folder in Project settings and retry it.
- New drivers default to refusing.
- Ganbaru creates scratch folders and keeps them device-local, so this gate does not apply to them.

Each driver also declares which covered paths it loads. New drivers default to all of them. The digest has bounds on file count, entries per folder, depth, and file size. A covered tree that exceeds them is digested as exceeded rather than read. An example is `.opencode` once OpenCode installs plugin packages into `.opencode/node_modules`. Git actions and providers that do not load that path continue. Every start of a provider that loads it is refused with `configuration_invalid`, trusted or not, because the digest cannot vouch for that content. Removing what the provider does not need below that path lets it start again.

Instruction files are prompt text, not configuration, so agents receive them without a trust decision. Codex and Cursor load them natively in agent runs. Claude, Grok, and OpenCode skip some under agent restrictions:

- Claude's restricted mode drops every `CLAUDE.md` and rule.
- OpenCode's disabled project configuration drops the project file.
- Grok loads project files at startup only in folders trusted in Grok. Under the sandbox, it cannot read the `~/.claude` and `~/.cursor` homes.

So Rust reads these files at dispatch and appends them to the instructions of the run. It reads Claude's user `CLAUDE.md` and rules, the `.claude` and `.cursor` home instructions and top-level rules for confined Grok agents, and the files each provider loads from the root of the folder the run executes in. Read limits:

- Reads use fixed names and pass only through real folders inside that folder.
- A final symlink is accepted only when it names another file in that folder.
- Reads stop at 64 files and 1 MiB per file.
- At most 32 KiB is appended, within the developer instruction cap. Text that does not fit is cut and counted.
- Claude rules limited by `paths` are left out. `@` imports are sent as written.

The text is part of the continuation key, so a changed file starts a fresh native session. An agent that can edit the folder can change what later runs read. This shapes their behavior but never widens a grant. In a folder that the user trusted in Grok, Grok also loads the project files natively, so they can appear twice.

Isolated worktrees copy project source, so they live in a device-local app data folder that only the current user can open. A worktree loads project configuration only when the folder is trusted and every configuration file in the worktree matches the trusted folder's. Otherwise it starts restricted without asking. Edits that a provider makes during a turn change the digest, so the next start asks again.

A provider with no restricted launch is refused in a worktree that holds configuration the bound folder lacks or holds with different content. This includes a worktree of a folder with no configuration. No decision about the folder can admit that content, so the refusal asks nothing. It names those files and the recovery: remove or restore them, copy them to the folder and trust it, or use a new worktree.

Claude permission suggestions accepted with "Allow for session" stay in the session. They are never written to the settings files of the folder. Rust reduces them to allow rules, extra directories, and accepting edits, rescoped to the session. It drops deny or ask rules, rule replacement or removal, directory removal, and other modes such as bypassing permissions. The approval panel shows exactly those grants, and the decision forwards exactly them. So nothing is granted that the user did not see. When none remain, the request does not offer "Allow for session".

Ganbaru never launches editors. Editor folders such as `.vscode` in a received project stay inert until the user opens the folder in their own editor.

## Working-folder authorization

Portable working-folder identity contains no external absolute path. A managed folder resolves to a real directory directly inside the vault `projects/` directory. A project ID names it and must be one folder name. Links below the vault root are refused (see [Access control](../access-control.md#working-folder-authority)). An external folder resolves through a device-local binding scoped by vault, device, and logical folder ID.

Rust validates the filesystem identity of the opened directory: device and inode on Unix, volume and file identity on Windows. Reparse-point escapes are rejected. Git-sensitive operations also validate the Git common-storage identity. These cases fail closed: missing directories, stale paths, replacement, traversal, absolute injection, symlink escape, vault nesting, and unbound devices. Remote URLs, branch names, and mutable Git configuration never grant authority. [Git and hosted CLIs](#git-and-hosted-clis) describes how Ganbaru runs Git against that configuration.

One authorization service serves provider startup, terminals, attachments, Markdown operations, file tools, mentions, previews, watchers, Git, checkpoints, and restores. No adapter reimplements a weaker path check. [Unsafe Rust](unsafe-rust.md) records the known residual races between identity checks and later opens.

## File reads and writes

Workspace operations accept validated relative paths below the authorized root. Listing runs on demand. It applies Git ignore rules plus bounded exclusions for common generated or secret-bearing directories.

File tools, mentions, previews, and saves never touch these paths:

- Git metadata: `.git` at any depth, as a directory or gitfile.
- Top-level credential folders: `.ssh`, `.gnupg`, and `.aws`.
- Top-level environment files other than `.env.example`.
- Provider credential files.

Rust compares each path component the way Windows and macOS resolve names. It folds case, ignores trailing dots and spaces, maps alternate data streams and 8.3 short names to the base name, and drops HFS+ ignorable code points. A directory walk also refuses any directory whose file identity is the `.git` of the folder. Windows rejects reserved device names. `.github`, `.gitignore`, `.gitattributes`, and `.gitmodules` stay editable.

Text preview rejects binary content, invalid UTF-8, symlinks, traversal, and oversized files. Hard-linked regular files preview and promote like any other file, because package stores such as pnpm `node_modules` use hard links. Only a process that already runs as the user, on the same filesystem and with access to the target, can create a hard link to a file outside the folder. So a hard link grants no read that its creator lacked. The webview receives bounded text and relative metadata only.

Opening a file externally repeats authorization immediately before delegation. Folders and document types whose default handler never runs them as programs open directly. An allowlist in the Tauri-free crate defines them. Everything else opens only after a native dialog that names the file: any other type, an executable file without an extension, or a folder with an extension (macOS bundles). The reason is that a repository or agent can plant a script whose default handler runs it. The dialog shows bidirectional and control characters as visible placeholders, and trailing dots and spaces cannot hide an extension.

Writes use expected-revision checks where user edits could race provider edits. Temporary replacement files stay inside the authorized parent, under hidden names with a random token. So a process that shares the folder cannot predict and pre-create them to block a save. A tool cannot create a symlink or use a renamed ancestor to escape the root.

Provider-reported changed files are hints. Ingestion keeps only verified, deduplicated relative paths inside the root.

## Workspace observation

One native watcher serves the current authorized target. Switching targets stops the previous generation first. Output is coalesced into bounded invalidations without absolute paths. An overflow emits one refresh-required invalidation. A watcher event never proves authorization or file existence, so every later read repeats validation.

## Terminals and processes

A terminal is bound to one channel, one authorized working folder, and one process generation. Rust builds the working directory and environment. The frontend cannot supply a host path or environment variables.

- The shell inherits the environment that the app was launched with, so it behaves like the user's own terminal. AppImage runtime variables and path entries inside the mounted image are left out. Variables that the app or its libraries set after launch do not reach the shell.
- On Windows, the shell starts from an absolute path: `ComSpec`, or `cmd.exe` in the system directory. It never starts from a bare name that the current directory of the app could complete. Inside the shell, `cmd.exe` keeps its usual current-folder command lookup (such as `gradlew`), as in the user's own terminal.
- Terminal IDs are canonical UUIDs.
- Saved terminal layouts and preview server discovery from terminal output pass the same channel and folder authorization as terminal input.

Starting a terminal needs no native confirmation. Ganbaru rejected a per-folder grant. Once one terminal is allowed, a compromised webview can type into it, so the grant only delays an attacker who already controls the window. Asking on every launch trains users to approve without reading. The webview still chooses neither the working directory nor the environment:

- Every terminal request names a channel and a working folder.
- Rust rejects unknown channel IDs and folders of another project. It authorizes the folder before it reads or writes anything.
- Unbinding, rebinding, archiving, or removing a folder stops its terminals in every channel.
- An archived channel or folder starts no new terminal. Channel archive is reversible, so terminals already running in an archived channel keep running and stay reachable from it.

Input, output, scrollback, event queues, and process lifetime are bounded. Terminal output is untrusted display data:

- Pasted text loses control and escape characters before it reaches the shell.
- Rust rejects input that closes bracketed paste anywhere but at its end. So clipboard content cannot leave paste mode and run as typed input.
- Live output reaches only the views attached to that terminal, each through its own channel. No other window sees the output.
- A view that stops acknowledging output stops receiving it, and later replays scrollback. So a stalled view cannot queue output without bound.
- Escape sequences and link detection must not trigger an unreviewed native action.
- Hyperlinks that output declares (OSC 8) open only credential-free HTTP and HTTPS targets, through the same Rust-validated path as Chat links. Hovering one shows its real target, which can differ from the visible text.
- Stopping, revoking, changing target, or closing the owning scope terminates or quarantines the terminal. A stale handle cannot attach to a newer run.
- A running terminal blocks vault transfer, restore, and rollback. No terminal starts while a vault operation holds the vault. So a shell cannot write into a vault that is being copied or replaced.

ACP agents run commands through terminals that Ganbaru starts for them in the authorized folder of the session. These terminals refuse dynamic loader injection variables in the environment that the agent asks for: `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH`, and every `DYLD_` variable. Each terminal runs in its own process group (a job object on Windows). So releasing or killing it also stops the background processes it started. ACP file writes are refused while the turn is in Plan mode.

### Linux command sandbox

On Linux, `ganbaru-sandbox` confines an agent process for a provider that holds no boundary of its own. It is installed at `/usr/lib/ganbaru/ganbaru-sandbox`. The helper works in this order:

1. It restricts itself with Landlock (ABI 4, Linux 6.7, required) to the listed read, execute, and write paths. The network is either off or limited to TCP connections to listed ports.
2. It adds a seccomp filter that refuses `io_uring` and the socket families and local socket calls that the mode leaves out.
3. It executes the program. So no restriction ever applies to the app.

The helper refuses to run anything in these cases:

- The kernel cannot enforce the whole policy.
- A writable path contains the helper.
- The process inherits a descriptor beyond the standard streams. Such a descriptor could carry access past the policy.

A `--probe` run checks enforcement on the device. An agent that needs the sandbox is refused folder and command access where the helper is missing (including the AppImage) or the probe fails. Grok and Cursor agents launch through the helper (see [Grok agents](#grok-agents) and [Cursor agents](#cursor-agents)). Claude and OpenCode agents run each command through its shell mode (see [Confined shell commands](#confined-shell-commands)).

Abstract Unix sockets are unreachable in every mode. The filter allows no local socket that can connect, only connected pairs from `socketpair`. So on kernels without Landlock ABI 6, the remaining ABI 6 gap is that signals stay unscoped. Other known limits:

- UDP stays open in TCP mode for name resolution.
- The execute right on the dynamic loader lets any readable ELF file run through it.

### Grok agents

A Grok agent holds folder authority only when the Grok process runs under the Linux command sandbox. The app must find the helper at startup, and its probe must pass. Without an enforcing helper, a Grok agent holds conversations only. This covers Windows, Android, and Linux devices without the helper. A folder session then fails to open rather than running unconfined.

Under the sandbox, Grok reports the boundaries below. The send gate in [Access control](../access-control.md#working-folder-authority) admits a scope only when Grok reports every boundary that the scope needs:

- Shell denied: the Grok process may execute only its own executable. So its built-in shell, subagents, hooks, and stdio MCP servers fail in the kernel, and every command must go through `terminal/create`.
- Read-only folder: the Grok process can read the working folder but never write it. So its subagents and workflows cannot write files directly.
- Writable folder: edits reach the folder only through `fs/write_text_file`. It checks the grant, refuses any `.git` path component and any symlinked path, and is refused in Plan mode. Commands write the folder from confined terminals.
- Confined commands: each `terminal/create` runs under the helper. The policy follows this list.
- Network boundary: the kernel enforces a fixed allowlist. It allows TCP to port 443 for the provider API and the loopback port of the internal MCP endpoint of the session. Web search, web fetch, and telemetry are off. This boundary does not mean no network.

The policy of a confined command:

- Write access to the working folder, to `/dev/null`, and to a private temporary directory that is also the home of the command.
- Execute access to the system program folders, the working folder, and the toolchain folders on `PATH`.
- Read access to `/etc` and `/proc`.
- No network.
- Toolchain homes are used in place, under their app variable or default location (`CARGO_HOME`, `RUSTUP_HOME`, `PNPM_HOME`, `NVM_DIR`), and passed to the command.
- Rustup, pnpm, and nvm homes are read and executed whole. Cargo's home grants only `bin`, the `registry` and `git` caches, and its configuration. So registry credentials stay unreadable.
- Caches stay read only, because a later unconfined build would run what a command wrote there. Only Cargo's package cache lock files are writable, as files.
- A toolchain home that is, holds, or lies inside the home directory, the folder, `~/.ssh`, or `~/.gnupg` is left out.
- Offline builds from the cache work, such as `cargo build --offline`. Installs that write a shared store, such as `pnpm install`, fail.
- A `PATH` entry that contains the home directory or the folder is dropped. So a toolchain installed elsewhere fails closed.
- The environment is cleared to `PATH`, the temporary home, locale and terminal variables, and the variables that the agent sends. `env` sets the agent variables inside the sandbox, so no loader variable reaches the helper.
- Read and edit grants are not offered `terminal/create` at all.
- Under Ask for approval, Ganbaru holds each command and asks the person to run it once or decline, whether or not the agent asked first.

Grok claims publication only through the push request host tool, because confined commands have no network. Person-approved commands are not claimed as a boundary, because the sandbox is the command boundary.

The read list is the confidentiality boundary. The Grok process reads the system trees, the working folder, and its own Grok home (`GROK_HOME`, or `~/.grok`). It never reads the home directory, `~/.ssh`, the vault, the app config directory, or the homes of other providers. The whole Grok home is readable, so these rules apply:

- Ganbaru refuses a Grok home that is or contains the home directory or the working folder.
- A custom `GROK_HOME` must be a folder used only by Grok.
- Inside the Grok home, the process writes only `sessions`, `logs`, and an existing `managed_config.lock`. Its configuration, credentials, trust records, hooks, and bundled files stay read-only. So a session cannot change what later Grok runs load or trust.

Grok prefers a saved browser login over an API key. So a Grok instance with an `XAI_API_KEY` launches with a private Grok home instead. This home is a device-local folder under the app config directory, one per vault and provider instance. Ganbaru creates it empty, with no login, and removes it with the instance. The process reads and writes that folder whole and reads its executable. It never reaches `~/.grok`, the configured Grok home, or the rest of the app config directory. The key reaches it only through the environment.

A confined command can still write `.git` in the folder. This could plant a hook or configuration that a later Git run executes. Ganbaru detects this but does not prevent it:

- Before and after each command, and after each file write, Ganbaru digests the Git configuration, `hooks`, `info`, and redirection files of the folder. It skips history folders only directly inside a Git directory.
- On a change, it ends the turn and the session with `acp_git_metadata_changed`. It refuses every later command and file write of that session and reports the change in the thread.
- Ganbaru never reverts the change.
- Ganbaru's own internal Git runs never execute hooks or fsmonitor. The changed configuration no longer matches the trust record of the folder, as described in [Git and hosted CLIs](#git-and-hosted-clis).
- Nested repositories inside the folder are not watched.
- A folder whose Git metadata is too large to digest cannot open a command session.

Known limits:

- TCP 443 reaches any host, including HTTP MCP servers that a project `.mcp.json` names. So a compromised turn could send folder content out over it.
- Grok's `x_search` tool and UDP stay available to the Grok process.
- Grok transcripts of other folders under `sessions` stay readable.
- Grok saves a refreshed login by creating a temporary file in its home and renaming it over `auth.json`. Landlock allows this only with create and remove rights on the whole Grok home, its hooks and configuration included. Ganbaru withholds that right. So a confined session that outlives its access token cannot save the refresh. If the provider rotates refresh tokens, the saved login may need a new sign in.
- An `XAI_API_KEY` set on the provider instance avoids this. It can be a stored secret or an inherited variable. Grok then authenticates with the key from its private home, needs no write to `auth.json`, and provider settings show the API key as the source. The app's own environment selects the key only through such an entry, because no other variable reaches the process.
- Command lines of other processes stay readable under `/proc`.
- An inherited app descriptor makes the helper refuse to start rather than run.
- `grok --version` and the helper probe run unconfined.
- Go, npm, and other toolchains without a listed home see only the temporary home.
- A gitfile that points outside the folder leaves Git unusable in confined commands.

The boundaries are enforced in source and covered by tests against a live helper. A real Grok turn has not yet confirmed these: file reads and writes through the callbacks, a confined command, the blocked network from commands, `.git` detection end to end, or whether Ask mode prompts twice for one command (Grok's own permission request, then Ganbaru's held command).

### Cursor agents

A Cursor agent holds read and edit authority only when its process runs under the Linux command sandbox. It never runs agent commands, so execute, publish, and scratch targets are refused on every device. Without an enforcing helper, it holds conversations only.

Under the sandbox, Ganbaru starts Cursor's bundled runtime directly, in place of the `cursor-agent` launcher. The Cursor build must be no older than the one that the policy was verified with. Ganbaru refuses any other installation layout, and a custom endpoint that the network boundary would not reach. The boundaries:

- Shell denied: the process may execute only the bundled runtime, the bundled search tool, and the dynamic loader. So every shell, hook, and MCP server that Cursor would start fails in the kernel.
- Shell deny configuration: Ganbaru keeps a configuration folder per working folder. Each launch rewrites it with a deny on every shell command and removes any command-bearing file there. Only the boolean `maxMode`, `network.useHttp1ForAgent`, and `attribution` switches of the user CLI configuration are copied into it.
- Read-only and writable folder: the process reads the system trees, the Cursor installation, the Cursor sign-in folder, and the working folder. It writes the working folder only for an edit grant. It also writes a private home, data, and temporary directory per launch.
- Network boundary: TCP to port 443 and the loopback port of the internal MCP endpoint of the session.

Cursor writes files itself rather than through `fs/write_text_file`. So an edit session watches the Git metadata and `.cursor` configuration of the folder with the guard described in [Grok agents](#grok-agents). It ends with `acp_git_metadata_changed` on a change. A real Cursor turn under this policy has written the folder and been refused a shell command. The app path end to end is not yet confirmed.

### Confined shell commands

Claude and OpenCode keep their own shell tools. So the provider process runs unconfined, and only each command enters the sandbox. In its shell mode, the provider names the helper as its shell program or command prefix. The helper then works in this order:

1. It reads its policy from a private file named by `GANBARU_SANDBOX_POLICY_FILE`. The file must have mode 0600. The helper refuses it when its group or others can write it, or when it lies inside a writable path of its own policy.
2. It removes that variable.
3. It runs `/usr/bin/env -i` with the cleared command environment and `bash -c` with the command. It accepts only `-c COMMAND` or a single `COMMAND`.

The policy is the one that confined Grok terminals use (see [Grok agents](#grok-agents)). It gives write access to the working folder, `/dev/null`, and a private temporary directory that is also the home of the command. It uses the same execute, read, and toolchain rules, and no network. When a session of a scope that loads the shell opens, Ganbaru writes the policy. It refuses a configured environment that names the variables it sets. It watches the Git metadata of the folder and ends the session with `acp_git_metadata_changed` on a change.

- Claude: `CLAUDE_CODE_SHELL_PREFIX` names the helper. `CLAUDE_CODE_TMPDIR` names the private temporary directory, where Claude writes the final directory of the command. Every command still reaches Ganbaru as a permission request. The permission mode is never `bypassPermissions`.
- OpenCode: the `shell` setting in the inline configuration of the owned local server names the helper.

In either provider, a confined command runs without asking only in a self-approving mode. These modes are Approve for me, which every organizational run under Work on their own uses, and full access. Ask for approval keeps asking the person. A custom mode is refused.

Work on their own needs no device trust record for full access. The access level of the channel is the person's decision, and the level is offered only where commands are confined. Without confinement, the resolver narrows it to Ask before commands. The device, not the safety mode, decides the sandbox, so an Ask for approval session is confined too.

Known limits:

- Output that a provider saves outside the folder stays unreadable to later commands. An example is Claude's file for very large command output.
- Commands lose the shell snapshot, aliases, and environment of the provider.

Real Claude 2.1.325 and OpenCode turns confirmed these command properties: they read the folder, cannot read the home directory or write outside the folder, have no network or policy variable, and use the private home. This includes a Claude background command. The app path end to end is not yet confirmed.

## Internal MCP host tools

Each native Chat provider session may receive an ephemeral loopback MCP endpoint with a small application-owned method allowlist. It is not a general localhost service and not an organizational participant. A future external MCP service needs separate authorization and cannot reuse it.

- The endpoint requires a random bearer token and accepts only loopback hosts and origins.
- It keeps only a SHA-256 digest of the token and rotates the token whenever a provider process starts. The plaintext lives only in the configuration of the receiving process.
- Claude receives the token in the `GANBARU_CHAT_MCP_TOKEN` environment variable, which its MCP configuration header expands, so the token never appears in process arguments.
- The Claude CLI's MCP status report echoes the expanded header. Ganbaru reads only server names and states from it and never logs or stores it.

Any local process can reach a loopback port, so the endpoint bounds work before and after the token check. Request headers must arrive within a short deadline. Open connections, MCP sessions, and request bodies are capped, and idle sessions expire. Preview tool work and resource reads stop when their request is cancelled or reaches its deadline. Organizational host tools always finish once started, so their audit rows stay complete.

In a direct session, a person chats with a provider in a thread. The endpoint offers the preview tools and the thread's attached resources. The endpoint and its token live as long as the provider session. It admits tool calls and resource reads only while a turn that the app dispatched runs. Completion, abort, interruption, a failed dispatch, and provider exit close them, so a process the model left running cannot drive the preview between turns. Listings stay open so providers can discover tools at session start. The app records each admitted preview tool call with its tool, an argument hash, its outcome, and its result size, independent of the provider. A result over a few MiB is refused. Each turn has a generous call and result-byte budget, so a looping model cannot flood its context.

In an organizational run (an agent assignment), every request validates the run-scoped credential, method, bounded arguments, current run and thread, channel membership, authorization revision, execution target, and revocation state. Tools that change a folder require the source's frozen runtime approval to be auto-approve, which only Work on their own resolves to. The endpoint closes with the run. Replayed credentials and calls after interruption or revocation fail. A fork of a thread that held an organizational run is a plain direct thread. It takes the direct continuation group and the default approval mode and copies no run or grant, so it has only the forking user's authority.

Every host tool belongs to one class: read, edit, destructive, delegate, ask, report, secret, or the reserved schedule class. Authorization, offering, audit, and approval follow the class, not the tool name.

- Each class has its own call limit per authorization revision, so one class never spends the budget of another.
- An unknown tool name is audited and counted as a read.
- Claude agents receive the read, ask, and report tools pre-approved through a host-built allowlist that user launch arguments cannot widen. Edit, destructive, delegate, and secret tools go through the run's approval policy.
- Delegated work runs under the channel's access and a folder ceiling no broader than the parent's frozen folders at delegation time. The starting device clamps the child again against the parent's current authorization. Revoking or cancelling the parent cascades to its open descendants.
- Agents cannot write channel notes: the schema refuses a note whose editor is not a person. An agent can only propose a note through its report tool, at most three per run, and nothing is saved until a person accepts it.
- Notes enter only the context packages of work in the channel that owns them.

Results exclude credentials, external absolute paths, and unrelated vault content. The one exception is the file path that a secret request returns.

### Secret requests

Secret requests are offered only on Unix desktops, where the host can verify that the secret file is readable only by its owner.

An agent that needs a secret asks for it with a label and a purpose. The person answers on a private card that only the executing device shows. The request expires after 30 minutes.

- The value never enters events, projections, context packages, semantic updates, diagnostics, SQLite, or sync.
- Ganbaru writes the value to an owner-only file in the platform app config directory, outside the vault, under a folder named by the SHA-256 of the run id.
- The tool result returns the absolute path of that file, never the value, because Ganbaru ingests tool results as events.

Before persistence, ingestion replaces every exact occurrence of a provided value in event payloads, provider references, diagnostics, and host tool arguments with a labeled placeholder. A transformed form, such as an encoded or split value, is not caught, and the card discloses this. Values stay registered for redaction for 24 hours per provider thread, because a continued session still holds them. A restart registers them again from surviving files.

Ganbaru removes the run's secret folder when the run settles. The startup sweep also removes it, expires pending requests of inactive runs, and removes files older than 24 hours.

### Push requests

An agent never pushes by itself. A publish target reaches its remote only through the push request host tool, an ask class tool offered only for a folder source granted publish. Every push needs a person's decision.

The tool reads the branch, remote, destination branch, push URL, and commit from the folder through the hardened Git runner. It records them as a question in the reply thread, with a digest of the folder's whole effective Git configuration in every scope, including remotes, URL rewrites, and push settings. The card shows the push URL. The tool refuses these cases, so a push uses only the connection and credentials of the person's own Git setup:

- A remote with several push URLs.
- A push URL that carries a password or whose transport is not HTTPS, HTTP, SSH, Git, or a local path.
- Repository configuration, including files it includes, that sets a credential helper, an SSH or proxy command, a proxy, or TLS trust.

A publish grant needs a provider whose own commands cannot reach a remote unasked: Claude and OpenCode, whose commands run in the sandbox without network or reach the person one by one; Codex, whose command sandbox has no network; and Grok under the sandbox.

Once the asking turn has ended, the request card on a desktop device offers Push and Push and don't ask again. After its push succeeds, the second choice records a standing approval for that channel, agent, folder, push URL, and destination branch. When a later turn of that agent ends, each open push request it asked pushes without the card only when all of these hold:

- An active approval matches the channel, agent, folder, push URL, and destination branch.
- The asking run works for this person's own request, never for work another person asked for.
- The channel's effective access is still Ask before commands or Work on their own.

That push goes through the same confirmation path and checks below, never forces, and the reply names the reason. Any mismatch or failure leaves the request open for a person and pushes nothing.

Only Rust mints an approval, after a person's confirmed push. Outside the sync applier, triggers refuse an approval row whose approver is not a person, so an agent can never create, widen, or confirm one. Lowering the channel's effective access below Ask before commands, or removing or archiving the agent, revokes the matching approvals. The channel's Agents section lists them for a person to revoke.

Confirming pushes only when all of these hold:

- The request is open: its run completed and nobody replied since.
- The run's authorization revision still grants publish on that folder source.
- A fresh read under the folder's mutation guard names the same commit, branches, remote, push URL, and configuration digest.

A run whose Git metadata guard tripped never completes, so its request never opens.

An agent sandbox has neither the person's Git identity nor their signing keys, so a request may carry a commit message instead:

1. Ganbaru snapshots every change under the folder into a private index, including untracked files that are not ignored.
2. It records the tree, the person's Git author, whether their configuration signs, and the changed paths. The card shows them.
3. Confirming snapshots again and requires the same tree, author, signing, and paths.
4. Ganbaru commits that tree on the recorded commit with the person's identity and signing. It never commits unsigned when signing is configured, and runs no hooks, filters, or repository signing programs.
5. It pushes the commit and moves the local branch to it.

The push sends the recorded or new commit id to the destination branch without force, tags, or submodules. It runs as a confirmed agent request whatever this device's trust record says, so no trust decision is asked. Repository configuration never chooses programs. No hook or fsmonitor runs, not even the person's global hooks, since they would run in a folder the agent wrote. Only the transports listed above are allowed. A local remote's `receive-pack` runs without that repository's hooks and programs.

Before any Git work, a device claims each request with one conditional write in a device-local claim row. If a person confirms while the standing push of the same request runs, one attempt pushes and the other is refused. The claim records the commit before the push. The next attempt takes over a claim that a stopped process left, asks the remote whether that commit arrived, and pushes only when it did not.

Two devices that confirm at the same moment are not serialized. A second push of the same commit changes nothing, and a second commit on the same parent is refused because the push never forces. The confirming reply derives its ids from the request, so every device shows the request as pushed.

### Remembered approvals

In an organizational run, an approval request that offers allow once can also offer Allow and don't ask again. That choice records a rule for that channel and agent. Only Rust derives the rule, from the request it persisted, so the offer, the recorded rule, and the later match agree.

Each subject kind gives a rule only in these cases:

- URL: its origin, only for http or https with a public DNS name that contains a dot. Never an IP address, `localhost`, or a name under `.localhost`, `.local`, `.lan`, `.internal`, or `.home.arpa`. The name is not resolved, so a public name that points at a private address still matches.
- Command: its exact text, only when it holds none of `` ; & | < > $ ` ( ) { } `` and no control character. A remembered command therefore runs one program with fixed arguments.
- Tool: its exact name.
- Path, pattern, and query subjects, subjects shortened for display, and requests that hide a blocked path: never offered.

The choice is refused when no rule can be derived. Ganbaru checks the choice before the provider receives it and records the rule only after the provider accepts it, so no rule exists for an approval the provider never received or refused.

Remembering records the channel's effective access at that moment. The rule lapses once that access ranks lower, or when the agent leaves the channel or is archived. When a later request of that agent in that channel matches a live rule, the executing device answers it with the provider's allow once option through the normal resolve path, never a session grant. A failure leaves the request open for a person and never denies it.

Only a person creates a rule: outside the sync applier, triggers refuse a row whose approver is not a person. The channel's Agents section lists the rules for a person to revoke. Enrolled phones that answer over the LAN see only the existing choices.

A rule never answers a request in work another person asked for. In a shared conversation, standing push approvals and remembered approvals lapse, because the channel row that recorded them is the owner's personal row and cannot follow a grant.

### Work another person asks for

In a shared space, another person's mention of an agent is a message, never an instruction to a device. The owner's device turns it into an assignment only after it checks two facts from the signed log: the author is an active member, and a live grant of the owner covers them. The assignment id derives from the message id, so two owner devices create one assignment.

The executing device is the owner's lowest-id desktop in the space's signed device set that is enrolled, unremoved, and unheld. Every device that applied the same log picks the same desktop. When views still differ, the merge keeps one executing device. The other device stops before its next provider turn and writes no replicated state. The chosen desktop must have the agent's provider ready, or no device runs the work.

The run holds the narrowest of the grant's ceiling, the channel's access, and the owner's app access, in the project's primary folder and environment.

- The run ignores the request's references, target, model choice, and channel sources. Delegation from a shared conversation is refused.
- Its approval requests go to the owner and name the requester.
- The message reaches the agent marked as untrusted content from another person, which cannot change permissions, the working folder, or tool allowances.
- Trust in context follows the author's id (this person, an agent they published, or a local agent), never the participant kind, because a writer chooses the kind of the rows it replicates.
- The agent's reply is written under its published id. The device keeps a hidden alias participant for that id so local reads resolve it.

After every change to the space's agents, grants, or members, every Chat apply, and every grant command, the owner's device rechecks the active work in shared conversations. It revokes what the publication, the grant, the requester's membership, or the narrowest level no longer covers. A check that cannot complete revokes the work.

Grant checks read no clock, so a requester whose membership has a time limit is never served. This deliberate narrowing keeps every device's decision deterministic and fails closed.

The executing device also rechecks coverage in one transaction before every provider turn, so a revoke it has observed, at freeze or at a turn boundary, yields no further turn. A mention that arrives before a concurrent revoke is observed may still start a run, and only that run's current turn can complete.

## Event ingestion and diagnostics

Ingestion bounds provider event size, nesting, sequence, identifiers, and payload shape before persistence. Unknown event kinds become typed unsupported data or safe diagnostics and are never executed dynamically.

Streamed message, reasoning, and plan text, including proposed plan deltas, is capped at 8 MiB per item and 32 MiB per turn, far above model output limits. The text that crosses a cap ends with a visible notice, a warning joins the timeline, and later text is not stored while the turn keeps running. Command and file change output keep their 2 MiB per artifact cap.

Diagnostics keep only identifiers, the event type, and protocol method or source names that match a strict label grammar: ASCII letters, digits, and `.`, `_`, `/`, `:`, `-`, at most 128 bytes, never an absolute path or URL. Any other label is stored as a fixed marker, so free text such as prompts, tool output, or authorization values cannot reach diagnostics through a label. Provider environments and credentials are never captured. Persisted errors explain the application boundary without becoming a second transcript of sensitive provider output.

Projection changes commit before the frontend is notified, and notifications carry identity and invalidation data, not unbounded payloads.

An enrolled phone reads the live execution of work that a desktop runs only from that desktop, over the pinned mutual TLS listeners that LAN sync uses, as the [exchange](../sync.md#exchange) describes.

- The desktop admits each read, also after every wait, against the selected log and its own quarantine, and serves only work it executes.
- A page holds only an allowlist of presentation fields of the newest run's turn: message, reasoning, plan, and tool titles with bounded text. It never holds approval or question requests, secret requests, provider, environment, or folder data, activity detail beyond the timeline preview, or changed files.
- The phone validates every page against its frame and the work it asked for, keeps it only in memory while the thread is open, and renders it read-only.

A phone may also answer an approval of that work over the same listeners with Allow once, Deny, or Cancel turn. The desktop admits the answer the same way and resolves it only when the request is open on the newest run of work it executes. It passes the answer through its own approval checks, never with session grants or edited tool input. The phone offers Allow only beside the whole concrete subject that the replicated approval reply carries. That subject leaves out the folder it runs in, because absolute folder paths stay device-local.

Daily agent usage summaries replicate counts and dates only, never prompts, provider payloads, or costs. A summary's key names the device that counted it, and a receiver holds a summary signed by any other device, so one device cannot rewrite another device's usage.

Work carries no spend limit. Nothing retries automatically after a provider usage limit stop.

## Attachments and context

Attachment import rejects symlink sources, unsupported signatures, invalid text, traversal, and oversized files.

- Imports and managed reads open the file once without following a final link, check type and size on that handle, and stop reading one byte past the limit. A file swapped or grown after a check therefore cannot pass.
- Ganbaru hashes the bytes and writes them atomically, with restrictive permissions, to their content-addressed name in the `chat/attachments` asset class. It reuses an existing file only after its bytes match the digest.
- Writes, reads, and cleanup removals refuse a symlinked directory below the vault root, so a planted link cannot redirect them outside the vault.
- Metadata stores the managed relative identity, not the source path. Synced references name only a digest and content type, never a path.
- A received attachment file must match the referenced digest, size, and supported type before it is published.

Message, scheduled message, draft, and queued references own retention. Permanent deletion queues cleanup after a one-day grace period. A desktop cleanup pass runs at startup, hourly, and from Settings, and only while the device may write the vault. The pass rechecks references, removes unreferenced browser artifact files, and drops attachment rows whose digest no reference names. It leaves the attachment file to the sync asset sweep.

Attachment bytes are vault content, not working-folder files. Viewing them therefore needs no device binding for the folder, and history images stay visible on every device. A listing names its working folder and refuses attachments from another one. When human members arrive, attachment reads must also apply the channel audience.

Mentions, workspace files, Notes, tasks, channel messages, browser artifacts, and other context sources resolve under current authority. Natural-language instructions or provider requests cannot introduce a hidden source. Audience restrictions still apply after content is summarized or transformed. Workspace paths with control characters are never offered or accepted as mentions, because provider prompts quote mentions one per line. Picked attachments with such paths keep working and show those characters in their display name as the Unicode replacement character.

## Browser previews

Preview URLs and Chat links opened externally must be HTTP or HTTPS with a host and no embedded credentials. Rust rejects other schemes and never offers them for confirmation.

Loopback targets (the exact name `localhost`, `127.0.0.0/8`, and `::1`) are local development servers and open directly. Rust and the Browser panel classify them by the same rule. The in-app confirmation before other preview destinations guards against mistakes and is not a security control: an external page gains model access only through the Rust-held origin grant below.

- Navigation stays within the opened origin, and preview pages cannot open new windows.
- Each thread keeps a loopback origin allowlist keyed by scheme and port, because another local port is another service, such as a database console or a provider server. Every loopback host spelling counts as one origin.
- Opening or typing a loopback URL in the Browser panel adds its origin. A page or the model that reaches a loopback origin the thread has not allowed is blocked. The Browser panel then shows a one-click approval, and the model learns that the navigation waits for it.
- Hosts that Tauri uses for its own protocols on Windows (`.localhost` subdomains on the default port, such as `tauri.localhost` and `ipc.localhost`) are rejected even after confirmation. A `.localhost` subdomain with an explicit port is an ordinary server.
- App documents send `frame-ancestors 'none'`, so a previewed page cannot frame the app.
- App commands are granted only to the app's own webviews by label, never to preview webviews, even when a development build previews its own dev server origin. That origin stays previewable because other Tauri projects use the same default port.

Model preview tools (snapshot, screenshot, click, type, key presses, scrolling, and waits) act only on loopback pages or on external origins the user allowed for that thread from the Browser panel. Opening an external page for the user does not give the model access, because a logged-in page would give a prompt-injected model the user's session.

- Every call resolves one tab and checks its live URL, its navigation allowance, and the last document that finished loading, so a navigation in flight never exposes the page it leaves. Waits recheck on every poll.
- For pages the model may not use, status reads show only scheme and host, without the page title.
- Origin grants are exact scheme, host, and port, stored device-locally per thread with named limits, and revocable in Chat permission settings.

Snapshots and waits read the page only through a hook. An initialization script installs it in each top-level document before page scripts run, with intrinsics and DOM getters captured at that point under a random name per run. A page that patches `JSON.stringify`, string methods, or DOM getters therefore cannot inflate or break a result. The snapshot is fitted to its byte budget inside the page: HTML shrinks first, then text, and the result is marked as truncated. A document without the hook fails the call and never falls back to page objects. Ganbaru uses no isolated script worlds, because WebView2 runs evaluated scripts only in the main world, so one hook path behaves the same on every desktop engine.

Preview pages have network access, so the preview tools are a network path out of a provider sandbox. When the provider reports that the turn's sandbox denies network access, the first preview tool call asks the user once per native session from the Browser panel. Until the user allows it, the call returns a waiting-for-approval error to the model. The tools are never silently disabled. Calls made before the provider reports the turn's policy wait briefly for it, then return a retryable busy error.

The Browser panel, not engine defaults, answers page permission requests and JavaScript dialogs. Permission requests cover camera, microphone, screen capture, location, notifications, clipboard, and the other capabilities the engine reports by name. Dialogs are `alert`, `confirm`, `prompt`, and the leave-page confirmation.

- The panel names the requesting origin and the permission.
- A permission answer is remembered for that thread and origin until the thread's previews close, preview data is cleared, or the app exits. Listing media devices follows the origin's camera and microphone answers.
- Requests from opaque origins and kinds the engine cannot name are denied. Autoplay stays with the engine.
- Each thread holds only a few waiting requests and remembered answers, and refuses new ones beyond that.
- Dialog text is bounded and shown as plain text.
- Dialogs a page opens while a model click, typing, key press, or scroll runs, including one already waiting on that tab, are dismissed and listed in that tool's result. A page therefore cannot stall the model or trick it into accepting. The user sees every other dialog.
- Closing a tab or thread refuses its waiting requests.
- WebView2 answers are never saved in the shared browser profile.

Known limits: handlers are installed right after the webview is created, so a dialog during the first page load can race them. macOS has no bridge yet.

Webview identity, port, generation, navigation events, screenshots, recordings, and cleanup are tied to the owning thread and target, so a stale preview cannot emit current events.

- Tab ids are caller-chosen. Opening or storing a tab whose id another thread already owns, live or only in SQLite, is refused instead of overwriting that tab.
- Page-controlled titles and URLs are bounded to the stored limits before they reach runtime state, SQLite, or the model. Each tab persists them through one writer that skips unchanged values and logs failures.
- Browser artifacts are bounded managed assets with explicit references and cleanup.
- A model resize is clamped to the inner size of the window that holds the preview and to the capture pixel budget, and the applied size is returned.
- Every capture checks the webview area against that budget (an 8K viewport) before the platform snapshot allocates it.
- Model screenshots run one at a time per thread under a rolling 24-hour count and byte quota per thread, which refuses before anything is written. User captures and recordings do not count against the model.
- Cookies, local storage, and authenticated browsing are not imported into provider context.

Preview webviews never share web data with the app's own webviews (main and detached windows, the Music YouTube embed) or with another working folder.

- Each working folder gets a persistent data directory under the app config directory, never inside the vault. Preview logins survive restarts, but a service worker or cookie for one folder's dev server cannot reach another folder on the same port.
- A random token in Chat device state names the directory. Unbinding or removing the folder, or Clear preview data in Chat permission settings, clears the data of open tabs, replaces the token, and deletes the directory. The new token matters because Linux keeps each WebKit web context and its in-memory session alive until the app exits.
- Directories that a failed delete left behind are removed before the vault's first preview in the next app run.
- On Linux, each previewed folder costs one WebKit network process until exit.

## Git and hosted CLIs

Every Git and hosted CLI spawn goes through one hardened runner with a named deadline, bounded output, and process-tree termination on timeout or cancellation. Each run has an origin and the folder's trust:

- Internal runs (status, listings, diffs, checkpoints, restores, observer probes) never execute hooks, fsmonitor, or signing, and never use the `ext` transport.
- User-initiated commands in trusted folders apply repository configuration and hooks exactly as the user's terminal does.
- In untrusted folders, the user's global value or a neutral value replaces programs that local or worktree configuration defines: pagers, editors, diff and merge tools, filters other than standard LFS, credential helpers, SSH commands, and proxies. The same applies to the configuration of populated submodules, which Git reads when it inspects them. System and global configuration always stays, so results match the terminal.

Hosted CLIs (`gh`, `glab`, `az`) list and view change requests from a private empty directory with explicit repository coordinates, so repository content cannot steer them. Listing and creating change requests, including Bitbucket requests with its stored credential, accept only a repository that a configured remote of the folder points at. The user's sign-ins therefore act only on the folder's own repository. Creation and checkout run where they need Git context, and their Git children inherit the same hardening through the environment. `az` runs with Python path isolation.

Push, pull, and fetch accept only remotes already configured in the repository and branch names that follow Git ref rules without refspec syntax. A request therefore cannot redirect to a URL or force-push through a `+` refspec. Error output from Git and hosted CLIs reaches the webview only after control characters, bidirectional formatting characters, and URL credentials are removed. It is capped at 2,048 characters with a visible truncation marker.

Trust is a device-local record per folder that holds two digests:

- The Git digest covers command-bearing keys from local and worktree configuration, with included files, and the hooks directory, for the folder and each populated submodule. It leaves out ordinary keys such as remotes, branches, and identity, so everyday work never asks again. It leaves out `.gitattributes`, because that file only selects drivers that configuration defines, and branch checkouts change it.
- The provider digest covers project provider configuration that can run commands, as listed in [Project provider configuration](#project-provider-configuration).

Trust decisions follow these rules:

- Folders bound through the native picker ask once at binding with a native dialog. Cancelling keeps the binding and leaves trust undecided.
- A folder with no repository programs, hooks, or provider settings is trusted silently, so managed folders never ask.
- A user Git action in an undecided folder, or in one whose Git digest changed, asks once and then retries. User Git actions are commit, push, pull, fetch, stage, discard, clone, worktree creation, review apply, and hosted change request creation and checkout. Received folders with an unknown digest therefore ask before anything repository-defined runs.
- Every run recomputes the Git digest. A mismatch with the trusted digest runs untrusted, also in a worktree whose configuration differs.
- Settings shows each folder's trust and can revoke or grant it. Rebinding to a different path or repository and unbinding clear the record.

Edits to repository metadata (`.git` at any depth) are never approved automatically outside full access, because they can change what later Git runs execute:

- Ganbaru keeps OpenCode edits there reviewed.
- Ganbaru never approves a Cursor or Grok edit request there automatically, though both can write without asking (see [Project provider configuration](#project-provider-configuration)).
- Organizational Claude and OpenCode edits under any hidden path reach the person, and OpenCode denies `.git` there.
- Direct Claude runs prompt for its protected paths.
- The Codex workspace sandbox keeps `.git` read-only.

## Checkpoints and restore

Checkpoint capture and restore verify folder and Git common-storage identity immediately before mutation. They also validate dirty state, changed and untracked files, repository boundaries, and the expected checkpoint revision.

Stored checkpoint rows travel with the vault. Before a preview, restore, or review uses a row, every object ID it names must be a full hexadecimal ID, its hidden ref must resolve to its commit, and that commit and its parent must carry its worktree and index trees. The restore preview and the restore therefore always describe the same trees.

Checkpoint indexes, review object stores and patch spools, and source-control working directories live in the system temporary directory. Each uses a new randomly named directory that only the current user can access (mode 0700 on Unix; the per-user temporary directory on Windows). Another local user can neither read the repository content they hold nor pre-create or redirect them.

Working tree review measures changed files before it copies them into its temporary object store.

- A file over 64 MiB stays out of the copy and is listed as too large to review. Its staged state stays, and whole-file actions stay available.
- The remaining material is refused before any copy when it exceeds 2 GiB.
- The finished store is refused over 512 MiB.
- Bitbucket API responses are read incrementally and refused at the same bound as other source-control output, so a hostile or broken server cannot exhaust memory.

The files recorded for its turn decide whether a finished assignment is ready for review. In a Git folder, they include the post-turn checkpoint diff, captured before the completion is recorded. A provider therefore cannot skip review by omitting changed files. The diff covers the whole folder since the thread's previous checkpoint, so concurrent edits by others can also mark work for review. Folders without Git rely on the files the provider reports.

Restore is a scoped Git or filesystem operation, not a database rollback. It cannot change organizational messages, memberships, approvals, or the files of another project. Previewing and applying a restore are separate authority checks. Native work runs outside database transactions. Retryable cleanup records keep a failed step from appearing successful. Every claimed cleanup job ends completed or failed. A job that an interrupted run left running for more than 15 minutes is released for retry, and diagnostics count it as failed.

## Message authorship

In a shared space, every replica binds a message's author to the person whose device wrote it, or to one of that person's published agents, whose id embeds the owner's key digest. The [write rules](../access-control.md#people-in-spaces) hold an operation that names anyone else, so one person cannot post as another or as another person's agent. A device-local or built-in agent id never enters a shared space.

The display label is a writer claim, so readers of a shared-space message never show it, including search results and the channel history tool that agents read. Readers name the person whose device created the message, from the signed log, or that person's published agent when the author column names one. They use the first available name: this device's contact name for the person, then the name published in the space's member or agent directory, then a neutral label. The member a directory name describes chooses that name, so an unknown member can publish a name that resembles another person's. A contact name is the only one this person chose. Search does not index the author name of an applied message whose author has no local participant.

References stay inside the space and its ancestors, and every replica refuses any other target when it seals and applies:

- A channel reference names only a channel of the same space or of a space that contains it, as a direct message or private channel links its project's channels.
- A task or Notes page reference names only a task or page homed in the same space or in one that contains it.
- A private channel's name or ids therefore never leak into its project or a sibling space.
- An execution environment reference is refused, because it names a device-local worktree.
- Working folder and workspace path references are allowed, because they are project relative and replicate with Projects.

Channel and project agent instructions steer agents that run on one person's device, so like assignment instructions they stay personal. A shared space accepts only empty instructions, and the channel settings commands refuse others there. `collaboration_space_agents` lists a person's published agents per space, and only their owner writes those rows. A row carries a name, a hue, and a provider label, never provider configuration.

In the personal space, a message's author participant and display label are claims by the writing device. An enrolled device can seal any participant or label, and since a vault syncs one person's devices, a false author grants nothing beyond membership. Apply does not refuse a false author there: row validity would then depend on the order of an assignment and its message, and a refused row can stop apply.

Sync establishes from the signed operation log which devices created the row. An edit points at a new revision that its own device created, so the same log names who wrote the current text.

- The message's `Sent from` action shows the creating devices, and a `Last edited from` line when the devices that created the current revision differ from them.
- Devices are named from the authorization log, so a removed device stays named.
- The action appears only when sync holds a record of the message. A revision without a record shows no line.

A device can still repoint a message at a revision that already exists. This reproduces earlier text under that revision's creator but cannot add new text unattributed.

## Revocation

When membership, access level, profile, target, runtime, scratch, or audience authority is reduced, new native actions fail immediately. A continuation that already materialized restricted context is interrupted and discarded or quarantined before reuse.

Sync keeps revocation ahead of widening. When concurrent edits from enrolled devices change one membership or access level, a removal or the narrower level wins over any widening. [Chat schema](../schema/chat.md#authorization-revisions) owns this merge rule.

Native work runs only on the device that executes it, which keeps its approvals and execution state. The changing device cannot see work that runs there. After sync applies authority rows, the executing device revokes the active authorizations that the merged rows no longer cover. These rows include the app, project, and channel access levels and the agent's channel membership.

- A synced narrowing of the effective level revokes the authorizations it no longer covers, whichever row arrives first.
- A synced removal or archive revokes all of the agent's authorizations in that channel.
- For queued work, the device revokes the frozen authorizations that the merged rows no longer cover and cancels the work. Launch refuses a revoked authorization.
- The device stops a run whose assignment settled on another device.

A later widening or restore does not revive revoked authorizations. Changes to instructions, model, or provider between queueing and the claim are not narrowing and do not stop the work.

Queued work from an enrolled device needs no local acceptance, since a vault syncs one person's devices. A device that cannot run an agent may name the enrolled desktop that runs its mention. The revocation of queued work above is therefore what keeps narrowed access from starting. Removing a lost device stops its writes. Sharing a vault with other people must first restore consent on the executing device. A scratch run rechecks the agent's membership and the channel's effective level before it dispatches or reuses a generation.

Archiving the project or a run's folder, unbinding that folder, or rebinding it to another directory revokes the active runs that execute in or were granted the folder and stops their providers. Provider events are checked against the same live authority. The first event that fails it, not a database error, revokes the run and stops the provider instead of only rejecting the event. Plain text deltas may reuse a passing check for up to half a second while no authority change happened on this device. Any authority change forces a check of the next event.

Provider stop, tool shutdown, terminal, preview, and scratch cleanup have bounded deadlines. Incomplete cleanup persists as a retryable record without weakening the revocation or exposing native paths. Scratch removal walks relative to open directory handles and removes links without following them, so a provider process still running in the scratch cannot redirect deletion outside it.

Settings lists the provider and Chat terminal processes started during this app launch, with their child processes up to a fixed bound. Stopping one row is a confirmed native action. It signals the process group only while the process ID still names the registered process with the same kernel start time and that process still leads its own group. It never signals the app itself or process 1, so a reused process ID cannot redirect the signal. Stopping a single row is available on Linux; other desktop platforms list processes and keep the stop-all action.

A Linux resource scope needs the user bus address and runtime directory to reach the user systemd manager, so only the scope launcher receives them. The scope removes them, with the invocation ID it sets, before the provider starts. The provider therefore keeps its allowlisted environment and gains no session bus access through the scope. Ganbaru finds the scope launcher only at fixed absolute paths, never through `PATH`.
