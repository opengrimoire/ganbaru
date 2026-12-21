# AI provider runtimes

Status: Implemented on desktop for Anthropic, OpenAI, Google, xAI, GitHub, OpenCode, Kiro, Meta, and Pi.

Each provider adapter turns provider-native events into stable Ganbaru contracts. It keeps enough native detail for inspection and recovery. [Chat security](../../data/security/chat.md) owns the security side of each provider: launch confirmation, project configuration, and confinement.

## Shared contract

Each adapter supports exactly the capabilities its metadata advertises. Anything else stays absent or disabled. Ganbaru never simulates approval, continuation, cancellation, interactive input, model selection, or reasoning controls that the provider cannot truthfully perform. Agent threads offer no provider direct actions. There, commands only insert text into the message ([slash commands](../chat/conversations.md#slash-commands)).

Agent runs follow the same user and project instruction files (`AGENTS.md`, `CLAUDE.md`, and rules) as a direct run in that folder. Codex loads them natively. Ganbaru sends them as text to Claude and OpenCode, which skip some files under agent restrictions ([Chat security](../../data/security/chat.md#project-provider-configuration)).

A provider that silently starts a fresh session in place of a continued one counts as a lost session ([runs and provider threads](../chat/execution-and-workspace.md#runs-and-provider-threads)).

### Transport limits

Provider output is untrusted input. Every transport bounds parsing, payload size, and time, and cleans up the whole process tree on cancellation. Unknown events may stay for diagnostics, but they never become typed application state without validation.

### Idle stop

A provider session stops after it is idle for the time set in Settings > Chat (30 minutes by default). It never stops while work the agent started may still run:

- A running turn or a pending request.
- Background commands or agents that the provider reports (Claude does).
- On Linux, processes below the provider that still use CPU.

Reason: an agent often leaves long work, such as a test run, going after its turn ends. Stopping the CLI would kill it.

### Usage reports

Usage reports carry provider facts only. Context fill is the size of the newest root model request, measured against the main model's context window. For every provider, input excludes cache reads and writes, and output includes reasoning.

Each report names what its counts cover: one model request (OpenCode), the running turn (Claude), or the thread's lifetime total (Codex). A report with no documented scope shows but never counts toward usage. Rate limit status carries the windows and reset times the provider reports, and a provider that reports none shows none.

### Launch configuration

Users may set any launch arguments, environment variables, and provider settings their CLI accepts. Values outside a small per-family allowlist apply only after one native confirmation on this device. Arguments that duplicate options Ganbaru manages, such as output format or session selection, are always rejected. [Chat security](../../data/security/chat.md#provider-configuration-and-secrets) owns these rules. Claude agent runs accept no launch arguments, so a Claude instance with launch arguments cannot run agents.

Default commands and Settings discovery search `PATH` and the usual user install folders. They skip any program that every local account can write, so a planted copy never silently becomes a provider. xAI discovery looks for `grok` first. It accepts a program named `agent` or `cursor-agent` only when that program reports a supported Grok version, and links to one program count once.

Discovery sets up an installed Anthropic, OpenAI, Google, xAI, or OpenCode program by itself. It shows any other installed program as found, and the person sets it up. Reason: a short default list stays readable.

A family can have several configurations, but each must launch something different on this device. Settings rejects a configuration that matches another in what it runs and how it connects; labels and model lists do not count. Settings marks a synced duplicate and never removes it automatically.

### Preferences page

Settings > Agents > Preferences lists each provider instance beside the user files it reads, under the full path of their folder. For each, it shows the global instructions file, typed controls for common preferences, the raw configuration file, and documentation links.

- The typed controls cover display, compaction, output limits, update, sharing, and telemetry switches. For Claude, they are the preferences that agents keep.
- The controls leave out models and effort, approvals, sandboxes and permissions, MCP servers, providers, credentials, and hooks. These stay in the raw editor or in Ganbaru's own provider settings.
- Edits stay drafts until one Save writes them. A preference edit changes only that entry and keeps other keys, their order, and comments. A file that does not parse must be fixed in the raw editor first.

Files follow the folders the CLI reads, such as the private home of a Grok instance with an API key. Sources that the page cannot show, or that agents skip, get a short notice with the path and a documentation link. An example is Claude's home rules folder.

## Vendor rules

Every provider adapter keeps these rules, the generic ACP agent included. Reason: people use their own subscriptions through Ganbaru, and the vendors' terms allow that only with the vendor's own program, sign-in, and documented interface. A feature that needs an exception is left out.

- **Program:** run the vendor's own CLI as the person installed it. Never change, repackage, bundle, or download it. Ganbaru shows the install command and does not run it.
- **Interface:** use only an interface that the vendor documents for other programs. Never use a CLI as a proxy that gives raw model access to something else.
- **Sign-in:** the person signs in through the vendor's own command or page. Ganbaru shows that command, and never runs, replaces, or hides a sign-in method.
- **Tokens:** never read, copy, store, log, or forward an account sign-in token. To learn the account state, ask the CLI and do not look at its files.
- **Service endpoints:** never call a vendor's private endpoint. Plan limits and account facts come only from the CLI.
- **Identity:** use the name Ganbaru wherever the protocol has a client name. Never claim to be the vendor's own client.
- **Accounts:** never pool accounts, rotate them, or switch to another one when a limit is reached.
- **Owner:** a subscription serves the person who owns it, so only that person starts work on it.
- **Unattended starts:** a timer or another agent starts work only where the vendor's terms clearly allow it ([unattended starts](../../data/access-control.md#unattended-starts)).
- **Background traffic:** no polling, no turns that keep a session alive, and no turns that check a status.
- **API keys:** a key that the person gives to Ganbaru stays a supported choice. It lives in the credential store.

An environment entry can pass on a sign-in token variable, such as `CLAUDE_CODE_OAUTH_TOKEN`, only by inheriting it from the person's own environment. Ganbaru refuses the same variable as a typed value or a stored secret.

Kernel confinement of agents limits the process from outside and changes nothing in the program, so it keeps the first rule. When a CLI cannot sign in or run inside it, that family gets fewer permissions and no workaround.

The vendors' own pages are the authority, and they change:

- Anthropic: [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance).
- OpenAI: [Codex app-server](https://learn.chatgpt.com/docs/app-server).
- Google: [Antigravity CLI over ACP](https://antigravity.google/docs/cli/acp/) and [questions about other interfaces](https://antigravity.google/docs/faq/).
- xAI: [headless scripting and ACP](https://docs.grok.com/build/cli/headless-scripting#acp).
- GitHub: [Copilot CLI ACP server](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server).
- OpenCode: [server](https://opencode.ai/docs/build/api).
- Kiro: [CLI over ACP](https://kiro.dev/docs/cli/acp/) and [headless mode](https://kiro.dev/docs/cli/headless/).
- Meta: [subscriptions](https://dev.meta.ai/docs/muse-code/subscriptions) and [command line](https://dev.meta.ai/docs/muse-code/cli).
- Pi: [RPC mode](https://docs.pi.dev/latest/rpc) and [extensions](https://docs.pi.dev/latest/extensions).

## Discovery and model catalogs

Native discovery owns provider readiness, model identities, and capability options, including cached catalogs. The frontend validates the catalog and never infers capabilities from model IDs or labels.

Chat loads cached history and settings first. Then discovery starts once per vault in the background, so the providers are ready before Chat opens. Explicit refresh is always available. A failed probe leaves local history usable. A status check never authenticates or creates a session; model refresh does.

Probes run in a fresh empty directory, so project configuration in the app's start folder never loads. Rationale: probes spawn external processes, so they must not slow startup or block local history.

### Plan limits

Each device keeps, per provider instance, the newest plan limits it observed. Ganbaru never polls for limits:

- A status probe of a signed-in Codex account, or of a Claude account with a plan, reads them once without starting a turn.
- Claude turns refresh them from their rate limit events.
- The first time Chat opens in an app session, providers without a fresh reading get one background status probe.

The agent profile card and the Settings provider header show the 5-hour and weekly windows with the share left and the reset time. Both say when the reading is older than an hour.

Rationale: extra provider requests could look automated to the provider and cost memory and battery.

### Provider order

Model pickers, the Settings provider list, and the choice of provider for a new thread use one order. Ready providers come first, then providers limited until a future reset, then providers that need setup or sign-in. Ties go, in order, to:

1. The account plan the probe read: a paid plan or an API key, then a provider that does not say, then a plan the provider names as free.
2. The most recent use.
3. The company order OpenAI, Anthropic, Google, xAI, GitHub, OpenCode, Kiro, Meta, Pi, and other ACP agents.

The plan comes before recent use, so a trial turn on a free plan does not outrank a paid one.

## Codex

Codex uses its native app-server protocol. The app-server thread is an execution detail and never replaces the Chat conversation or agent identity.

- Ganbaru records the model, reasoning, approval, and sandbox choices with the run.
- A checkpoint restore rewinds the native thread to the restored turn, so the provider context matches the restored conversation. A turn that Codex no longer has fails the restore before any workspace change.

## Claude

Claude uses its native stream-JSON control protocol. Ganbaru speaks it directly, not through the TypeScript Agent SDK. Reason: the SDK wraps the same CLI protocol and would add a Node runtime and its dependency tree.

A resumed session keeps its authorized project and execution target, and never silently resumes in a different folder.

- Agent runs load no Claude settings files. They keep only the user preferences that shape answers, such as response language, thinking defaults, and the context window. So an agent answers like the user's own runs.
- A turn whose instructions differ from the running session's fails with a retryable conflict. Ganbaru never changes them silently.
- Effort and Fast mode change in the running session without a restart.
- Host proxy and CA certificate variables reach the CLI.

A Claude request stays rate limited until every limit type that rejected it resets. Rate limits and API retries become typed notices. Implementation gap: the timeline does not render them yet.

## ACP agents

Google, Grok, GitHub, Kiro, Meta, and any other agent that speaks the Agent Client Protocol (ACP v1) run on one ACP runtime. The named families keep their own discovery, credentials, model handling, and diagnostics. A generic ACP agent instance names its own executable.

Real turns with a signed-in Grok CLI 2.0 confirmed Grok's messages, host tools, and deny rules. The sections below say what is confirmed for the other families, and [Chat providers](../../testing/chat-providers.md) lists the manual pass.

An ACP agent in a channel holds conversations only, because no ACP agent proves a folder boundary ([Chat security](../../data/security/chat.md#conversation-only-agents)). Direct threads are not affected.

- Capabilities such as native resume and image input come from the agent's own declaration.
- Host tools reach a generic agent only when it supports HTTP MCP servers. Otherwise its sessions run without them.
- A resumed session does not replay its history into the thread. Reason: the provider already restores its own context, and the Ganbaru timeline is the history the user sees.

### Google

Google runs through the person's own Antigravity CLI and its ACP server, `agy acp`. No real turn with a Google account has confirmed it yet.

- The account signs in with `agy login`. Ganbaru asks the CLI for the account state with `agy login --status`, and never asks the agent to sign in, because that would open a browser.
- A configuration with `GEMINI_API_KEY`, or with `GOOGLE_CLOUD_PROJECT` and `GOOGLE_CLOUD_LOCATION`, uses that key or project and never the account.
- A direct thread offers full access or custom permissions only. Reason: the CLI edits files without asking, so Ganbaru cannot promise to ask before an edit.
- A message can steer the running turn. While the CLI waits for an answer to a permission request, it refuses another message, so that message goes out with the next turn.

### GitHub

GitHub runs through the person's own Copilot CLI and its ACP server, `copilot --acp --stdio`. GitHub offers that server as a public preview. No real turn with a GitHub account has confirmed it yet.

- The account signs in with `copilot login`. The CLI has no command that reports the account state, so a status check cannot tell whether an account is signed in. A model refresh or the first turn reports it.
- A configuration with `COPILOT_GITHUB_TOKEN`, `GH_TOKEN`, or `GITHUB_TOKEN` uses that token. Ganbaru passes on the last two only when the person sets them on this configuration. Reason: they also serve other Git tools, and Copilot would silently sign in with them.
- `COPILOT_PROVIDER_BASE_URL` and its companions select the person's own model provider.
- The thread decides about approvals, so Ganbaru refuses the variable `COPILOT_ALLOW_ALL` and the arguments that widen permissions.
- A message can steer the running turn.

### Kiro

Kiro runs through the person's own Kiro CLI and its ACP server, `kiro-cli acp`. No real turn with a Kiro account has confirmed it yet.

- The account signs in with `kiro-cli login`. Ganbaru asks the CLI for the account state with `kiro-cli whoami` and uses only its exit code.
- A configuration can hold a `KIRO_API_KEY`. The CLI prefers a saved sign-in over the key, and Ganbaru cannot change that.
- A session of the CLI runs every tool without asking unless told otherwise. Ganbaru turns that off before the first message, except in a direct thread with full access. A session without that switch does not start.
- Only a person starts Kiro's work. A scheduled message or another agent cannot, because Kiro's terms do not permit third-party automation.
- The CLI opens an empty session for an unknown session identity. So Ganbaru asks for the list of sessions before it resumes one.

### ACP registry picker

Settings > Agents > Providers lists the agents of the [public ACP registry](https://agentclientprotocol.com/registry), so a person can add one without typing its command. The picker shows only where local agents can run.

- The list shows agents that have a build or a package for this platform, and searches by name. An agent with a provider family of its own appears only in a search, and leads to that family.
- Picking an agent fills in an ordinary ACP configuration. The person reviews, tests, and saves it. Its command, arguments, and environment need the same [native confirmation](#launch-configuration) as typed ones. Reason: a public list is not proof that a program is safe.
- When the program is already on this device, the configuration points at it. Otherwise, the picker shows the install command with the exact version, and without install scripts for npm packages. For an agent that ships only as a download, it links to the agent's page.
- Ganbaru never downloads, unpacks, or installs an agent, and never starts one through `npx` or `uvx`. Reason: those commands can fetch new code at every start.
- The app reads the registry only when the person opens the picker, and at most once a day. Without a connection, the picker shows the last list with its date, or an error with a retry.
- The registry is untrusted data. The app drops an entry with a malformed field and keeps the rest. [Network and privacy](../../data/security/network-and-privacy.md#current-network-surfaces) owns the request rules.

### Meta

Meta runs through the person's own Muse Code CLI and its ACP server, `muse acp`. A recorded session with a local stand-in for the model confirms the protocol. No real turn with a Meta account has confirmed it yet.

- The account signs in with `muse login`. The CLI has no command that reports the account state, so a status check cannot tell whether an account is signed in. The first turn reports it. Ganbaru never asks the agent to sign in, because that would open a browser.
- A configuration with `META_API_KEY` uses that key. Ganbaru passes the key on only when the person sets it on this configuration. Reason: the CLI prefers the key over the account.
- A direct thread offers full access or custom permissions only. Reason: the CLI edits files of the folder without asking in every mode, so Ganbaru cannot promise to ask before an edit.
- The CLI ignores the host tools in a folder that the person did not trust in Muse.
- A subscription starts in Contributor mode, which lets Meta train on the content. It stays the person's own setting. Settings > Agents > Agent files shows it, and a settings file that Ganbaru creates starts with it off. Reason: without a file, the CLI keeps it off for these sessions.
- A message cannot steer the running turn. It goes out with the next one.

## OpenCode

OpenCode runs as a local server. Ganbaru reconciles streamed and fetched history, and keeps subagent sessions out of the thread. When the user allows a request for the session, Ganbaru keeps that grant itself and never writes it into OpenCode configuration.

## Pi

Pi runs through the person's own install in its RPC mode, `pi --mode rpc`. It uses the models, sign-ins, extensions, and skills of that install. A recorded session with a local model confirms the protocol. No real turn with a vendor account has confirmed it yet.

- The person signs in inside Pi with `/login`, or with `pi auth login`. Each model names its own vendor, and that vendor's terms apply to it.
- Pi has no approvals of its own. So Ganbaru loads a small extension into each session with the documented `--extension` option, and never writes it into the Pi home. The extension asks Ganbaru before every tool call. Ganbaru sends no message before the extension reports that it is in place.
- Ganbaru decides each call. Files of the working folder need no approval. Commands, other paths, and the tools of extensions ask, except with full access.
- A folder without trust starts with `--no-approve`, so Pi ignores the project files that need its own trust. In a trusted folder, the decision that the person saved in Pi applies. Ganbaru never answers Pi's question.
- Questions from an extension appear as questions in the thread.
- A message can steer the running turn. Resume and fork use Pi's own session files.

Known limit: an extension of the person runs inside Pi. It can change the input of a call after the approval, or act without a tool call.

## Compatibility

Recorded replay transcripts and focused tests define the supported protocol surface. An incompatible provider protocol change updates the adapter and its fixtures without weakening the shared authorization boundary. [Chat dependency decisions](../../architecture/decisions/chat-dependencies.md) records dependency choices and rejected alternatives.

### Version ranges

Each provider has a minimum version, a newest tested version, and optionally a ceiling. The ceiling is where a protocol line begins that Ganbaru has no runtime for. Ganbaru refuses a version below the minimum or at the ceiling with a recoverable error, prereleases of the ceiling included. A newer untested version below the ceiling runs without a notice, because provider CLIs release faster than the tested range moves.

- Codex accepts 0.156.0 and later, is tested through 0.167.1, and stops at 1.0.0.
- Google accepts Antigravity CLI 1.5.28 and later, is tested through 1.6.1, and stops at 2.0.0. The minimum is the first version that reports the account state without side effects.
- xAI accepts Grok CLI 2.0.21 and later and stops at 3.0.0. Below the minimum, the notice names the command that reaches the unified line: `grok update --channel unified` for 1.x, and `cursor-agent update --channel grok` for a dated build of the legacy agent CLI.
- GitHub accepts Copilot CLI 1.0.127 and later, is tested through 1.0.129, and stops at 2.0.0. The minimum is the first version that asks before read-only shell commands.
- Kiro accepts Kiro CLI 3.12.0 and later, is tested through 3.13.0, and stops at 4.0.0. The minimum is the first version that loads no MCP server of a folder without trust.
- Meta accepts Muse Code 1.5.0 and later, is tested with 1.5.1, and stops at 2.0.0.
- Pi accepts 1.1.0 and later, is tested through 1.10.0, and stops at 2.0.0. The minimum is the first version that says whether a turn was cancelled.
- Claude and OpenCode keep their ranges beside their protocol code.

Agent runs can need a newer version than direct threads:

- Claude agents need 2.1.314, or 2.1.325 where the sandbox helper confines their commands.
- OpenCode agents need 1.19.5.

The status probe reports that minimum, so a run does not fail later. Settings > Agents > Providers names the needed version with the provider's own update command: `claude update`, `codex update`, `agy update`, `grok update`, `copilot update`, `opencode upgrade`, `kiro-cli update`, or `pi update self`. Meta's CLI updates itself, so its notice has no command.

### CLI updates

Where automatic update notifications are on, the app checks each enabled provider for a newer CLI shortly after startup, then at most daily:

| Provider | Update check |
| --- | --- |
| Claude | Reads its release channel (`autoUpdatesChannel`) from `downloads.claude.ai`. |
| Codex, GitHub, OpenCode, Pi | Read their npm package's latest version. |
| Google, Kiro | None, because the vendor publishes no list of versions. |
| Meta | None, because the CLI updates itself. |
| Grok | Runs `grok update --check --json`. |
| An agent from the ACP registry | Compares its version with the saved registry list while that list is under a day old. The check sends no request and shows no Update button. |

Ganbaru never offers a release at or past the family ceiling. Settings > Agents > Providers names the new version with the update command. An Update button runs that command, unless a package manager owns the install. After an update, open conversations keep their running work and restart onto the new program once they are idle for a minute.

While the app or a configured provider CLI has an update, the desktop title bar shows an updates indicator. Its panel lists this app first, then each of the person's devices on an older version, then each CLI update, with release notes links where the provider publishes them.

The app names each provider by its company: Anthropic, OpenAI, Google, xAI, GitHub, OpenCode, Kiro, Meta, and Pi. A program that the person configures is an ACP agent. Interface text does not use the name of the CLI product, such as Claude Code. Commands, paths, and model names keep their real names.

### Setup steps

Setup steps show when a provider has no configuration, its probe cannot find the program, or it reports a signed-out account. They show in Settings > Agents > Providers and Preferences, and in the desktop welcome tour's coding agents setup. They first show where this device found the default command, if it found one, then these steps:

1. Open a terminal or PowerShell.
2. When discovery cannot find a tool the installer needs, install it and reopen the terminal. On Windows this is Node.js through `winget`, for OpenCode's npm package.
3. When the program is missing, run the provider's own documented installer for the platform. Then close and reopen the terminal, because a running terminal never sees the `PATH` that an installer changes.
4. Run the provider's sign-in command: `claude auth login`, `codex login`, `agy login`, `grok login`, `copilot login`, `opencode auth login`, `kiro-cli login`, or `muse login`. Pi signs in inside its own program with `/login`. Right after an install, the step names the program by its folder when the installer leaves that folder off `PATH`.
5. Refresh, which adds a program it finds for a family with automatic setup. For the other families, use Set up instead.

A link to the provider's install page follows. Ganbaru never runs an installer or a sign-in itself. Manual setup stays available as an advanced action. It is the only path for a family without automatic setup, and for one whose configuration the user removed to turn it off.
