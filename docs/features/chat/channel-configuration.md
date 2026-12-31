# Channel-centered agent configuration

Status: Implemented. A second account of the same provider and generic ACP agents are deferred.

This document covers how people configure agents in Chat: the channel decides what agents do, read, and use. [Agents and coordination](agents-and-coordination.md) covers assignments and review. [Chat access control](../../data/access-control.md) is the normative authorization rule.

## Why

When each agent carries its own role, instructions, model, and approval mode, no single screen predicts what it does. Ganbaru Chat follows Claude Tag, which configures the place, not the agent. Ganbaru adds two local facts: several providers can be installed, and work runs on the person's own machine.

## Principles

- The channel is the thing you configure. Every agent in it works under the same access and instructions.
- Settings inherit downward: app, then project, then channel. A lower level overrides a value and never needs to repeat it.
- An agent is a model line, a model, or a named model, not a persona. The model is the only per-agent choice: tagging `@Opus` or `@Luna 6` picks a model.
- Every control can be explained in one sentence, and no control has a single option.
- No silent downgrades. When a provider cannot honor a channel's setting, the channel says what that agent does instead.

## Agents

Agents appear the first time any device detects Anthropic, OpenAI, Google, xAI, or OpenCode, or a person sets up GitHub, Kiro, Meta, or Pi there. Nothing is seeded, and a provider has no agent of its own, because people tag a model, not a company. Agent records sync with the vault. Detection creates these agents:

- One line agent per model line, such as `@Opus`, `@Luna`, `@Neon`, `@Spark`, or `@Grok`. A line agent always runs the newest model of its line on the executing device. Line agents start on, except a line that a newer line of its company replaces.
- One model agent per catalog model, such as `@Opus 5.5` or `@Neon 4`. Model agents start off.

A line that only some accounts receive, such as `@Mythos`, `@Wonder`, or `@Titanium`, gets its agent once the catalog offers it.

A person can also add a named agent from the Custom agent dialog in Settings > Agents. Its name is one word, unique ignoring case, and never a model line. It sets a model of that provider, its reasoning, and its speed.

Settings > Agents lists every agent of a provider with its `@` name, and a switch turns each one on or off. It is also provider setup: for each provider it shows whether the provider is installed and signed in on this device, and a test. Installation, executables, and credentials stay device-local. Removing a named agent deletes it when it was never used, and archives it otherwise (see [Agents and coordination](agents-and-coordination.md)).

On a device without the provider, its agents still appear in channels and history, and a person can mention them. An agent has no home device: [agents and coordination](agents-and-coordination.md) says which desktop runs the work. Android never executes agent work.

### Model names and order

One table, `apps/client/src/lib/chat/models/model-lines.json`, lists the model lines of each company from the most to the least capable. Rust and TypeScript both read it. Support for a new line is one entry there.

Names follow these rules:

- A model with a line drops its brand and puts the version after the line: "GPT 5.6 Luna" becomes `@Luna 5.6`.
- A model without a line keeps its brand, because the rest says nothing alone: `@Gemini 3.8 Flash`, `@Kimi K3.1 Pro`.
- A provider that serves models of other companies adds its own name: `@Opus 5.5 Copilot`.
- Google names its lines after chemical elements, so every element name is a line. A new element gets its line agent without an app update.
- Any other unknown name stays as its company writes it, and gets no line agent.

Every model and agent list uses the same order:

1. New models with an unknown name, in the order of the provider's catalog. Reason: companies add new names at the top of their range more often than below it.
2. Lines in table order, newest version first within each line. Google's lines follow the order of Google's own catalog, because element names have no rank.
3. Other models by version, then by size.
4. Routing entries such as Auto.

### Models the account does not offer

A provider's catalog lists the models that one account can use. A model can be missing because the provider retired it, or because the account's plan does not include it. The catalog does not say which, so Ganbaru never calls a model deprecated.

A line agent moves to the newest model of its line, so it misses its model only when the whole line is missing. Any other agent keeps its exact model. When the model is missing:

- The agent and its messages stay, and its name never changes. A crossed bot icon follows the name in Settings, in Project settings, in channel member lists, and where agents are added. Its tooltip says "Not available on your account". The `@` menu shows that text under the name.
- A mention of it starts no work. The composer says why, and the person picks another agent. Ganbaru never swaps the model.
- One row appears in [Notifications](../notifications.md) when the agent is on and in a channel. A line that the account never offered adds no row, because nothing changed for the person.

The agent works again when the catalog lists the model again, for example after the person renews a subscription.

Only a current, complete, and non-empty catalog from a working provider can say that a model is missing. A failed connection, a signed-out account, and a shared catalog that leaves models out say nothing.

### Deferred: extra accounts and ACP agents

A person will add a second account of the same provider, or a generic ACP agent, by hand in Settings > Agents with a short label. The label will become its name and handle (`Claude (work)`, `@claude-work`), so mentions are never ambiguous. Each device will bind the agent to one of its own provider installations; until then, the agent counts as not installed there.

## Configuration scopes

| Scope | Where it is edited | What it sets |
| --- | --- | --- |
| App | Settings > Chat | Instructions for every channel, and the default access |
| Project | The project's Chat settings panel | Project instructions, the project's folders, and the access its channels inherit |
| Channel | The gear next to Agents in the channel dialog | Channel instructions, the agents in the channel, and the access |

Ganbaru concatenates instructions in that order, so a channel adds to what is above it instead of replacing it. Instructions guide the agent but do not limit it: only access decides what an agent may touch.

Channel notes are facts the channel keeps, and every agent in the channel reads them. A person saves a note; an agent may only suggest one. Channel notes play the role of Claude Tag's channel memory.

Work reads its instructions and model when it starts, so an edit changes only new work. Access is different: lowering it applies to running work at once, and raising it applies to work that starts afterward.

The channel's agent settings show an inherited access with its source ("From project"), and an access set for the channel with a reset to inherit.

## Agents in a channel

An agent works in a channel only after a person adds it from the channel's member settings, as in Slack. It gets the channel's access at once and reads the channel like a person who joins it. The mention menu offers only current members.

An agent acts only when mentioned. A reply in its assignment thread continues its work without a new mention. Automatic replies to messages that do not mention it are a later option.

## Access

Access is one setting per channel, inherited from the project and the app. It applies to every agent in the channel and to every folder of the project.

| Option | What agents can do |
| --- | --- |
| Talk only | Agents reply from the channel alone, with no folder, file name, or path from disk. |
| Read only | Agents read the project's folders but cannot change them. |
| Ask before commands | Agents edit files and ask you before running each command. |
| Work on their own (default) | Agents edit files and run commands without asking, confined to the project's folders. |

Under Ask before commands and Work on their own, editing files inside the project's folders never asks. An edit to a hidden path, such as `.git` or a provider's settings folder, goes to a person or is refused.

Work on their own is available only on a device that can confine commands, through the provider's own sandbox or Ganbaru's sandbox. Elsewhere the option shows as disabled with the reason, and a channel that inherits it works as Ask before commands.

Google, xAI, GitHub, Kiro, Meta, and Pi agents work as Talk only at every level, because nothing can confine them to a folder ([Chat security](../../data/security/chat.md#conversation-only-agents)).

### Web access

Agent commands have no network access under confinement.

- Claude and Codex agents, and OpenCode agents where OpenCode offers web search, search the web at every level, Talk only included, without asking. A search runs on the provider service and only returns results.
- Claude and OpenCode agents can also open a web page. The fetch runs from this device and can reach its local network, so each fetch asks a person, Work on their own included.
- Codex searches use OpenAI's cached index and never open a live page.
- xAI agents do not search the web or open pages.

### Remembered approvals

A request that asks a person can offer Allow and don't ask again beside Allow once. That choice records an approval for that channel and agent, for pages of one public web origin, one exact command, or one tool. Ganbaru then answers matching requests itself, on whichever device runs the work. Requests about a file path, a search pattern, or a query never offer it.

The channel's agent settings list these approvals. An approval ends when the channel's effective access drops below its level at approval time, when the agent leaves or is archived, or when a person revokes it. [Chat security](../../data/security/chat.md#remembered-approvals) owns the exact matching rules.

### Push requests

Pushing to a Git remote is never part of a level. Agents under Ask before commands or Work on their own may request a push through a host tool. Every push needs a person's decision on a desktop device, Work on their own included. The confirmation card names the branch, destination, remote URL, and commit. [Chat security](../../data/security/chat.md#push-requests) owns the checks.

Push and don't ask again records that decision for that channel, agent, folder, push URL, and destination branch. The channel's agent settings list these approvals. One ends when the channel's effective access drops below Ask before commands, when the agent leaves the channel, or when a person revokes it.

### Scratch, provider limits, and folders

Private scratch follows the same level. Talk only and Read only offer no scratch, and the two higher levels run scratch commands as they run folder commands. Promoting scratch files into a folder needs a level that edits files.

When a provider cannot honor the level, the agent works at the closest narrower level it supports, never a wider one. For example, under Ask before commands, a provider that cannot ask before commands but can keep edits inside the folder edits files without running commands. The channel lists each agent with one line that says what it actually does on this device, and the reason when the level is narrower.

A channel uses every folder of its project. A run picks its target in this order:

1. A target chosen explicitly when the work starts.
2. The folder its thread already works in.
3. A folder the message names.
4. The project's primary folder.

Under Talk only a run has no folder. The reply names the folder when the project has more than one. A request can still name private scratch as its target.

## Model and effort

Each agent runs its own model. A line agent runs the newest model of its line; any other agent runs the model and effort it was made with. A channel has no default model and no model override.

A thread switches its own model with `/model` in a message that starts or continues the work. Ganbaru removes the token from what the agent reads. When work is created, it freezes the first of these that applies:

1. The model that `/model` in the starting message names.
2. For work that continues a thread, the model the thread last froze.
3. For a line agent, its line.
4. The model of the agent's policy.
5. The provider default.

The executing device then runs the frozen model, or the newest model of a frozen line. When its catalog no longer offers that model, the work fails with that reason and runs nothing. Without a current catalog on that device, the frozen model runs as named. Work without a frozen model runs the catalog's recommended model, else the model set in the provider's own tool.

The thread shows which model ran. The composer has no other model control, so a post never carries hidden model choices.

## Common journeys

- **First use:** the person installs Claude Code. Settings > Agents shows Anthropic as ready with `@Fable`, `@Opus`, and each Claude model. After the person adds `@Opus` to `#general`, it can edit the project folder and run confined commands on its own.
- **A brainstorming channel:** the person sets the channel's access to Talk only. Every agent in it replies without touching files.
- **A second device:** the laptop shows the same agents and channel settings. Work mentioned there runs on the laptop, which offers setup when the provider is missing. Work mentioned from a phone runs on the desktop that last ran that agent, or on the only desktop in the vault.

## Data consequences

An agent channel membership holds only presence. Access and instructions sync with the rest of Chat, and concurrent access edits keep the narrower level. In a shared project, a level that another person set can only narrow this person's own. Each assignment freezes its model and composed instructions when it is created, and records the model that ran. [Chat schema](../../data/schema/chat.md) owns the tables.

## Decisions

- A person adds agents to a channel explicitly; they do not join every channel of a project. Reason: a channel can then stay human-only, as in Slack.
- A channel uses every folder of its project. Narrower folder sets wait for human collaborators, since one person's channels rarely need different folders.
- Delegation names the helper agent and the task. The helper works under the same channel access, capped by the delegating work.

## Open questions

- How do planned human collaborators combine with channel access? Recommendation: a collaborator's agent works under the channel's access, capped by that collaborator's role.
