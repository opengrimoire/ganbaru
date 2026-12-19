# AI provider runtimes

Status: Implemented on desktop for Codex, Claude, Cursor, Grok, and OpenCode.

Each provider adapter turns provider-native events into stable Ganbaru contracts. It keeps enough native detail for inspection and recovery.

## Shared contract

Each adapter supports exactly the capabilities its metadata advertises. Anything else stays absent or disabled. Ganbaru never simulates approval, continuation, cancellation, interactive input, model selection, or reasoning controls that the provider cannot truthfully perform. Agent threads offer no provider direct actions. There, commands only insert text into the message ([slash commands](../chat/conversations.md#slash-commands)).

Agent runs follow the same user and project instruction files (`AGENTS.md`, `CLAUDE.md`, and rules) as a direct run in that folder:

- Codex and Cursor load them natively.
- Ganbaru sends them as text with the agent instructions to Claude, Grok, and OpenCode.
- Claude, Grok, and OpenCode skip some files under agent restrictions. For Grok, these are the `~/.claude` and `~/.cursor` home files that the sandbox hides. See [Chat security](../../data/security/chat.md#project-provider-configuration).

A provider that silently starts a fresh session in place of a continued one counts as a lost session ([runs and provider threads](../chat/execution-and-workspace.md#runs-and-provider-threads)).

### Transport limits

All transports apply bounded parsing, payload limits, timeouts, cancellation, process-tree cleanup, redaction, and stable error categories. Short probes (version, account, and catalog queries) read each output stream only up to a fixed limit. A probe stops the whole process tree once a stream exceeds the limit or the probe times out. Provider output is untrusted input. Unknown events may stay for diagnostics, but they never become typed application state without validation.

### Idle stop

A provider session stops after it is idle for the time set in Settings > Chat (30 minutes by default). It never stops while work the agent started may still run:

- A running turn or a pending request.
- Background commands or agents that the provider reports (Claude does).
- On Linux, processes below the provider that still use CPU.

Reason: an agent often leaves long work, such as a test run, going after its turn ends. Stopping the CLI would kill it.

### Usage reports

Usage reports carry provider facts only. Context fill is the size of the newest root model request, measured against the main model's context window. Turn and thread counts are the totals the provider reports. Cache writes appear only when the provider sends them. For every provider, input excludes cache reads and writes, and output includes reasoning.

Each report names what its counts cover: one model request (OpenCode), the running turn (Claude), or the thread's lifetime total (Codex). Claude reports before the turn ends, so failed and interrupted turns still count. A report with no documented scope, such as an ACP context update, shows but never counts toward usage. Rate limit status carries the windows and reset times the provider reports. A provider that reports none shows none.

### Launch configuration

Users may set any launch arguments, environment variables, and provider settings their CLI accepts. [Chat security](../../data/security/chat.md#provider-configuration-and-secrets) owns which values apply at once, which need one native confirmation on this device, and which are always rejected.

- Values on the per-family allowlist apply at once. It holds formatting and locale variables, telemetry, timeout, and context window switches, inherited API key variables, and a few cosmetic flags.
- Executables and provider homes chosen with the native picker, and the family default command, apply without asking.
- Anything else, including values typed in settings, applies after one native confirmation on this device.
- The always rejected arguments duplicate options Ganbaru manages: protocol mode, output format, session selection and continuation, and permission and approval transport.
- Claude agent runs accept no launch arguments, so a provider instance with launch arguments cannot run agents.

Default commands and Settings discovery search only absolute `PATH` entries, the usual user install folders, and Homebrew where the platform has it. They skip any program that every local account can write, or that sits in a folder that every local account can write. So a planted copy never silently becomes a provider.

A family can have several configurations, but each must launch something different on this device. Settings rejects one that matches another in executable, provider home, launch arguments, environment, credential references, and connection settings. Paths compare as this device resolves them: a bare command matches its full path, and an empty home equals the family default. Labels, enabled state, model lists, and behavior switches do not count. Settings marks a synced copy that matches an earlier configuration as a duplicate and never removes it automatically.

### Preferences page

Settings > Agents > Preferences lists each provider instance beside the user files it reads, under the full path of their folder. For each, it shows the global instructions file, typed controls for common preferences, the raw configuration file, and documentation links. Each control names its settings key or environment variable.

- For Claude and Cursor, the catalog is the allowlist their agents keep.
- Codex and Grok `config.toml` and OpenCode `opencode.json` and `opencode.jsonc` (both read as JSONC) get catalogs of switches. These cover reasoning display, compaction, output limits, update, sharing, and telemetry. Agents load them natively with the rest of the file.
- The catalogs leave out models and effort, approvals, sandboxes and permissions, MCP servers, providers, credentials, and hooks. These stay in the raw editor or in Ganbaru's own provider settings.

Edits stay drafts until one Save writes them, one write per file. Control values apply on top of any raw edit of the same file. A preference edit changes only that entry and keeps every other key, its order, and the comments of TOML and JSONC files. Ganbaru rewrites a Claude or Cursor JSON file pretty-printed. A file that does not parse must be fixed in the raw editor first. The page flags a value outside its type instead of showing it.

Files follow the folders the CLI reads:

- A Grok instance with an API key uses its private home.
- Cursor follows `CURSOR_CONFIG_DIR`, then an XDG configuration folder that holds `cli-config.json`.
- An OpenCode instance with its own home also shows the global configuration that OpenCode still loads.

Sources that the page cannot show, or that agents skip, get a short notice with the path and a link to the provider documentation:

- Cursor User Rules kept in the Cursor account.
- The user's own Grok home that an API key instance replaces.
- Grok's home rules folder, and the `~/.claude` and `~/.cursor` home instructions that Grok also loads.
- A non-empty Codex `AGENTS.override.md`, which also shows as an editable file.
- OpenCode's fallback to `~/.claude/CLAUDE.md`, and the files its `instructions` field lists.
- Claude's home rules folder.

The Cursor CLI loads no home-level rules or `AGENTS.md`, so the private home of a confined Cursor agent drops nothing.

## Discovery and model catalogs

Native discovery owns provider readiness, model identities, and capability options, including cached catalogs. The frontend validates the catalog and never infers capabilities from model IDs or labels. Distinct routing aliases stay selectable even when they share a display name.

App startup and vault preparation load cached Chat history and settings first. Then automatic discovery starts once per vault in the background, so the providers are ready before Chat opens. Explicit refresh is always available.

- Probes, catalog queries, and thread lifecycle calls outside a session run in a fresh empty directory that only the user can access. So project configuration in the app's start folder never loads.
- A failed probe leaves local history usable.
- Late results never overwrite settings from another vault or a newer load.
- A status check never authenticates or creates a session. Model refresh does.

Rationale: probes spawn external processes, so they must not slow startup or block local history.

### Plan limits

Each device keeps, per provider instance, the newest plan limits it observed and when it last used that instance. Ganbaru never polls for limits:

- A status probe of a signed-in Codex account, or of a Claude account with a plan, reads them once. It uses the connection the probe already opened and starts no turn.
- Claude turns refresh them from their rate limit events.
- The first time Chat opens in an app session, some enabled providers get one background status probe. These are the ones without a successful probe or limit report for an hour. So limits and sign-in state stay current without a visit to Settings.
- The Claude read uses the CLI's experimental usage request. A CLI that lacks it, or changes its reply, only leaves the last observation in place.

The agent profile card and the Settings provider header show the 5-hour and weekly windows with the share left and the reset time. Both say when the reading is older than an hour.

Rationale: extra provider requests could look automated to the provider and cost memory and battery.

### Provider order

Model pickers, the Settings provider list, and the choice of provider for a new thread use one order. Ready providers come first, then providers limited until a future reset, then providers that need setup or sign-in. Ties go, in order, to:

1. The account plan the probe read: a paid plan or an API key, then a provider that does not say, then a plan the provider names as free.
2. The most recent use.
3. The company order OpenAI, Anthropic, xAI, Cursor, OpenCode, and other ACP agents.

The plan comes before recent use, so a trial turn on a free plan does not outrank a paid one.

## Codex

Codex uses its native app-server protocol. Ganbaru owns the process, thread association, event ingestion, interaction requests, cancellation, and workspace authority. The app-server thread identity is an execution detail. It never replaces the Chat conversation or agent identity.

- Ganbaru records provider-supported model, reasoning, approval, and sandbox choices with the run.
- Agent instructions join the thread when it opens or resumes.
- A checkpoint restore rewinds the native thread to the restored turn, so the provider context matches the restored conversation. A turn that Codex no longer has fails the restore before any workspace change.
- Codex rate limit updates are sparse. Ganbaru merges them per metered limit and reports every known window together.

## Claude

Claude uses its native bidirectional stream-JSON protocol. Ganbaru speaks that control protocol directly, not through the TypeScript Agent SDK. Reason: the SDK wraps the same CLI protocol and would add a Node runtime and its dependency tree. Replay transcripts and compatibility ranges catch protocol drift.

Ganbaru owns the process and translates streamed messages, tool activity, permission requests, questions, and completion into canonical events. Session identity stays provider-local. A resumed session must keep its authorized project and execution target, and never silently resumes in a different folder. Subagent frames stay out of the root stream and never move the resume cursor.

- Agent runs load only an allowlist of built-in file, planning, and question tools beside the internal server. They stop when the CLI reports any other built-in tool. See [Chat security](../../data/security/chat.md#project-provider-configuration).
- Agent runs load no Claude settings files. They keep an allowlist of user preferences that only shape answers, thinking, limits, and reporting: response language, thinking defaults, commit attribution, and variables such as `CLAUDE_CODE_DISABLE_1M_CONTEXT`. Ganbaru copies these from the user settings file or the host environment and checks them against their types. So an agent answers like the user's own runs and uses the context window that the model picker shows.
- Confined Cursor agents likewise keep the boolean Max mode, HTTP/1 transport, and attribution switches of the user CLI configuration.
- Agent instructions join the system prompt when a session opens or resumes. They go inline, or through an owner-only file when they exceed 16 KiB.
- CLI versions 2.1.267 and later record the system prompt of a conversation. Ganbaru turns that record off for launches with instructions, so a resumed session follows the current instructions, not the ones it first opened with.
- A turn whose instructions differ from the running session's fails with a retryable conflict. Ganbaru never changes them silently.
- Effort and Fast mode change in the running session without a restart.
- Host proxy and CA certificate variables reach the CLI.

Claude reports each rate limit type separately. Ganbaru merges them per type, and a request stays limited until every rejected type resets. Rate limits and root API retries become typed notices. The timeline does not render them yet.

## ACP agents

Cursor, Grok, and any other agent that speaks the official Agent Client Protocol (ACP v1) run on one bounded ACP runtime. Cursor and Grok keep provider-specific executable discovery, credentials, model handling, interactions, continuation, and diagnostics. A generic ACP agent instance names its own executable.

- Capabilities such as native resume and image input come from the initialize negotiation.
- Host tools reach a generic agent only when it advertises HTTP MCP server support. Otherwise its sessions run without them.
- A status probe sends only initialize.
- Agent instructions travel with the first prompt of each native session, and again only when they change. A session loaded to continue a reply thread under an unchanged continuation key already holds them, so its turns omit them.
- Loading a native session for resume suppresses the history the agent replays. Reason: the provider already restores its own context, and the Ganbaru timeline is the history the user sees. Ganbaru cancels permission requests that arrive during the load.

## OpenCode

OpenCode runs as a local server that Ganbaru reaches through its HTTP and event-stream interfaces. Ganbaru:

- Reconciles streamed and fetched history and deduplicates events.
- Keeps events whose own or nested session ID names another session, such as a subagent, out of the thread.
- Reconnects within bounds, and keeps cancellation and session ownership explicit.
- Keeps a session grant when the user allows a request for the session, and answers each later matching request once itself. It never writes the grant into OpenCode configuration.
- Reconnects and reconciles history when the event stream stays silent for 180 seconds while a turn is busy. Idle time does not count.

## Compatibility

Recorded bidirectional replay transcripts and focused tests define the supported protocol surface. An incompatible provider protocol change updates the adapter and its fixtures without weakening the shared authorization boundary. [Chat dependency decisions](../../architecture/decisions/chat-dependencies.md) records dependency choices and rejected alternatives.

### Version ranges

Each provider has a minimum version, a newest tested version, and optionally a ceiling. The ceiling is where a protocol line begins that Ganbaru has no runtime for. Ganbaru refuses a version below the minimum or at the ceiling with a recoverable error. A newer untested version below the ceiling runs without a notice, because provider CLIs release faster than the tested range moves.

- Codex accepts 0.156.0 and later, is tested through 0.167.1, and stops at 1.0.0.
- OpenCode takes its range from its compatibility range table (`OPENCODE_COMPATIBILITY` in `crates/ganbaru-chat-providers/src/opencode/cli.rs`). Ganbaru refuses releases at its ceiling, prereleases included, until a runtime for that protocol exists.
- Claude, Cursor, and Grok keep their ranges beside their protocol constants. Grok accepts 1.0.77 and later and stops at 2.0.0.

Agent runs can need a newer version than direct threads:

- Claude agents need 2.1.314, or 2.1.325 where the sandbox helper confines their commands.
- OpenCode agents need 1.19.5.
- Confined Cursor agents need the verified Cursor build.

The status probe reports that minimum, so a run does not fail later. Settings > Agents > Providers names the needed version with the provider's own update command: `claude update`, `codex update`, `cursor-agent update`, `grok update`, or `opencode upgrade`.

### CLI updates

Where automatic update notifications are on, the app checks each enabled provider for a newer CLI shortly after startup, then at most daily:

| Provider | Update check |
| --- | --- |
| Claude | Reads its release channel (`autoUpdatesChannel`) from `downloads.claude.ai`. |
| Codex, OpenCode | Read their npm package's latest version. |
| Grok | Runs `grok update --check --json`. |
| Cursor | Not checked, because its CLI updates itself. |

Ganbaru never offers a release at or past the family ceiling. Settings > Agents > Providers names the new version with the update command. An Update button runs that command, unless a package manager owns the install. OpenCode and Grok are pinned to the checked version. Codex and Claude update along their own channel.

After an update, open conversations on that provider keep their running work. They restart onto the new program once they are idle for a minute.

While the app or a configured provider CLI has an update, the desktop title bar shows an updates indicator. Its panel lists this app first, with its version change, an in-app update where the install allows one, and a release notes link. Each of the person's devices on an older version follows. Each CLI update comes last, with the same actions and the provider's release notes.

The release notes link goes to the release itself for Claude Code (its changelog anchor), Codex CLI, and OpenCode (their GitHub release tags). For Grok Build it goes to the changelog page. Cursor CLI, whose changelog address leads elsewhere, and a generic ACP agent get none.

Provider families are named by the CLI product they run: Codex CLI, Claude Code, Cursor CLI, Grok Build, and OpenCode. The model picker names the company behind each model. A default instance label takes the family name. The updates panel shows an instance label next to the product only when the person wrote one.

### Setup steps

Setup steps show when a provider has no configuration, its probe cannot find the program, or it reports a signed-out account. They show in Settings > Agents > Providers and Preferences, and in the desktop welcome tour's coding agents setup. They first show where this device found the default command, if it found one, then these steps:

1. Open a terminal or PowerShell.
2. When discovery cannot find a tool the installer needs, install it and reopen the terminal. On Windows this is Node.js through `winget`, for OpenCode's npm package.
3. When the program is missing, run the provider's own documented installer for the platform. Then close and reopen the terminal, because a running terminal never sees the `PATH` that an installer changes.
4. Run the provider's sign-in command: `claude auth login`, `codex login`, `cursor-agent login`, `grok login`, or `opencode auth login`. Right after an install, the step names the program by its folder when the installer leaves that folder off `PATH`. On Windows it calls npm and OpenCode through their `.cmd` files, so the default PowerShell execution policy does not block them.
5. Refresh, which adds a program it finds for a family without a configuration.

A link to the provider's install page follows. Preferences lists every provider family available on the platform, so a family without a configuration shows these steps instead of files.

Manual setup stays available as an advanced action. It is the only path for a family whose configuration the user removed to turn off automatic setup. Discovery also searches each installer's program folder. On Windows, discovery and provider launches also read the current user and machine `PATH` settings. So Ganbaru finds a program, or a needed tool such as Node.js, installed while it runs. Ganbaru never runs an installer or a sign-in itself.
