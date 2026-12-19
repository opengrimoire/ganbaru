# Channel-centered agent configuration

Status: Implemented. A second account of the same provider and generic ACP agents are deferred.

This document covers how people configure agents in Chat: the channel decides what agents do, read, and use. [Agents and coordination](agents-and-coordination.md) covers assignments and review. [Chat access control](../../data/access-control.md) is the normative authorization rule.

## Why

When each agent carries its own role, instructions, model, and approval mode, and per-channel switches edit its access, no single screen predicts what it does.

Ganbaru Chat follows Claude Tag, which configures the place, not the agent. Each channel decides how agents take part, what instructions they read, and which repositories they use. Ganbaru adds two local facts: several providers can be installed, and work runs on the person's own machine.

Agents are an exception for the model only: tagging `@Opus` or `@Luna 6` picks a model. Access and instructions still come from the channel.

## Principles

- The channel is the thing you configure. The channel shows what an agent can do there, and every agent in it works under the same rules.
- Settings inherit downward: app, then project, then channel. A lower level overrides a value and never needs to repeat it.
- An agent is a model line, a model, or a named model, not a persona. Agents carry no roles or per-agent instructions; behavior comes from the channel.
- Every control can be explained in one sentence, and no control has a single option.
- No silent downgrades. When a provider cannot honor a channel's setting, the channel says what that agent does instead.

## Agents

Agents appear the first time any device detects a supported provider (Claude, Codex, Cursor, Grok, OpenCode). Nothing is seeded, so a vault with no provider has no agents. A provider has no agent of its own, because people tag a model, not a company. Agent records are part of the vault and sync.

Detection creates these agents:

- One line agent per model line the provider offers, with an ID derived from the provider and the line. Claude has `@Fable`, `@Opus`, `@Sonnet`, and `@Haiku`; Codex has `@Astra`, `@Sol`, `@Terra`, and `@Luna`. A line agent always runs the newest model of its line on the executing device, so it needs no update when a model ships.
- `@Mythos`, which only some Claude accounts can run. A device creates it once its catalog offers it, and it is listed above `@Fable`.
- One model agent per catalog model, named after the model (`@Opus 5.5`, `@Luna 6`), with an ID derived from the provider and the model. Its effort is `medium`, else the model's highest. Model agents start off; only line agents are on until a person turns more on.

A person can also add a named agent from the Custom agent dialog in Settings > Agents:

- Its name is one word, unique ignoring case, and never a model line.
- Droplists set a model of that provider, its reasoning, and its speed. The model list shows each model line first (which always runs its newest model), then the catalog in the Settings > Agents order.
- Reasoning starts on `medium`, else the highest.
- Its ID is random, and its name syncs.

Settings > Agents lists every agent of a provider in one list with its `@` name: line agents first, then named agents, then model agents. Line agents carry a "Latest" mark. A switch turns each agent on or off for channels and mentions by archiving or restoring it. Removing a named agent deletes it when it was never used; otherwise it is archived and hidden until a person restores it (see [Agents and coordination](agents-and-coordination.md)).

Model names put the version after the line and drop a leading "GPT", so `GPT-6-Luna` reads `Luna 6`, like the agent people tag.

Settings > Agents is also provider setup. For each provider it shows whether the provider is installed and signed in on this device, its agents, and a test. Agents and their models sync. Installation, executables, and credentials stay device-local. When a device's provider does not offer the chosen model, the run uses that provider's recommended model; [Model and effort](#model-and-effort) gives the full rule.

On a device without the provider, its agents still appear in channels and history, and a person can mention them. An agent has no home device: [agents and coordination](agents-and-coordination.md) says which desktop runs the work. Android never executes agent work; it shows the agents, their work, and reviews.

### Deferred: extra accounts and ACP agents

A person will add a second account of the same provider, or a generic ACP agent, by hand in Settings > Agents with a short label. Its ID will be random. The label will become its name and handle (`Claude (work)`, `@claude-work`), so mentions are never ambiguous. The label will sync. Each device will bind the agent to one of its own provider installations; until then, the agent counts as not installed there.

## Configuration scopes

| Scope | Where it is edited | What it sets |
| --- | --- | --- |
| App | Settings > Chat | Instructions for every channel, and the default access |
| Project | The project's Chat settings panel | Project instructions, the project's folders, and the access its channels inherit |
| Channel | The channel's details panel, under Agents | Channel instructions, the agents in the channel, and the access |

Ganbaru concatenates instructions in that order (app, project, channel), so a channel adds to what is above it instead of replacing it. Instructions guide the agent but do not limit it: only access decides what an agent may touch.

Channel notes are facts the channel keeps, and every agent in the channel reads them. A person saves a note; an agent may only suggest one. Channel notes play the role of Claude Tag's channel memory.

Work reads its instructions and model when it starts, so an edit changes new work and leaves running threads alone. Access is different: lowering it applies to running work at once, and raising it applies to work that starts afterward.

The channel's Agents section shows each resolved value with its source ("From project") and a reset to inherit. The channel dialog keeps name, topic, and members. A person adds and removes agents there or in the details panel; both open the same controls.

## Agents in a channel

An agent works in a channel only after a person adds it, as in Slack. Adding needs no follow-up choices: the agent gets the channel's access at once. An agent reads the channel the way a person who joins it does, within the bounded context package. There is no separate history switch or history range.

An agent acts only when mentioned. A reply in its assignment thread continues its work without a new mention. Automatic replies to messages that do not mention it are a later option; its setting appears only when that second mode exists.

The mention menu offers only the channel's current members. An agent therefore joins a channel from the channel's member settings, never from the composer or a message alone.

## Access

Access is one setting per channel, inherited from the project and the app. It applies to every agent in the channel and to every folder of the project.

| Option | What agents can do |
| --- | --- |
| Talk only | Agents reply from the channel alone, with no folder, file name, or path from disk. |
| Read only | Agents read the project's folders but cannot change them. |
| Ask before commands | Agents edit files and ask you before running each command. |
| Work on their own (default) | Agents edit files and run commands without asking, confined to the project's folders. |

Under Ask before commands and Work on their own, editing files inside the project's folders never asks. An edit to a hidden path, such as `.git` or a provider's settings folder, goes to a person, or the provider's sandbox refuses it where it keeps that path read-only.

Work on their own is available only on a device that can confine commands, through the provider's own sandbox or Ganbaru's sandbox. Elsewhere the option shows as disabled with the reason. A channel that inherits it there, including through the default, works as Ask before commands.

### Web access

Agent commands have no network access under confinement.

- Claude and Codex agents, and OpenCode agents where OpenCode offers web search, search the web at every level, Talk only included, without asking. A search runs on the provider service and only returns results.
- Claude and OpenCode agents can also open a web page. The fetch runs from this device and can reach its local network, so each fetch asks a person with the URL, Work on their own included.
- Codex searches use OpenAI's cached index and never open a live page.
- Cursor and Grok agents use the web behavior of their own CLI.

### Remembered approvals

A request that asks a person can offer Allow and don't ask again beside Allow once. That choice records an approval for that channel and agent, for one of these subjects: pages of one public web origin, one exact command, or one tool. Ganbaru then answers matching requests of that agent in that channel itself, on whichever device runs the work.

Requests that name a file path, a search pattern, or a query never offer it, and neither do requests whose subject was shortened.

The channel's Agents section lists these approvals. An approval ends when a person lowers the channel's effective access below its level at approval time, removes or archives the agent, or revokes the approval there.

### Push requests

Pushing to a Git remote is never part of a level. Agents under Ask before commands or Work on their own may request a push through a host tool. Every push needs a person's decision on a desktop device, Work on their own included. The confirmation card names the branch, destination, remote URL, and commit, checked as in [Chat security](../../data/security/chat.md#push-requests). Nothing reaches the remote before that decision.

Push and don't ask again records that decision for that channel, agent, folder, push URL, and destination branch. Later matching requests then push when their turn ends. The channel's Agents section lists these approvals. Lowering the channel's effective access below Ask before commands, removing the agent from the channel, or revoking the approval there ends one.

### Scratch, provider limits, and folders

Private scratch follows the same level:

- Talk only and Read only offer no scratch.
- Ask before commands asks before each command in scratch.
- Work on their own runs commands in scratch without asking, under the same confinement rule.
- Promoting scratch files into a folder needs a level that edits files.

The channel lists each agent with one line that says what it actually does under the current access on this device. Examples: "Asks before every command" or "Read only here: Cursor cannot ask before commands". When a provider cannot honor the level, the agent works at the closest narrower level it supports, and that line says so. It never widens and never hides the difference. A provider that cannot ask before commands, but can keep edits inside the folder, works under Ask before commands by editing files without running commands.

A channel uses every folder of its project. A run picks its target in this order:

1. A target chosen explicitly when the work starts.
2. The folder its thread already works in.
3. A folder the message names.
4. The project's primary folder.

Under Talk only a run has no folder. The reply names the folder when the project has more than one. A request can still name private scratch as its target.

## Model and effort

Each agent runs its own model. A line agent runs the newest model of its line; any other agent runs the model and effort it was made with. The channel's Agents section shows which. A channel has no default model and no model override.

A thread switches its own model with `/model` in a message that starts or continues the work. Ganbaru removes the token from what the agent reads. When work is created, it freezes the first of these that applies:

1. The model that `/model` in the starting message names.
2. For work that continues a thread, the model the thread last froze.
3. For a line agent, its line.
4. The model of the agent's policy.
5. The provider default.

The executing device then picks the model that runs:

- A frozen model that its provider catalog offers runs as frozen.
- A frozen line runs the newest model of that line in the catalog.
- Otherwise, the run uses the catalog's recommended model.
- Without a catalog on that device, the frozen model runs as named.
- When the catalog recommends nothing, the provider runs the model set in its own tool.

The thread shows which model ran. The channel composer has no other model control, so a post never carries hidden model choices. The agent card shows the model an agent runs; replies do not repeat it.

## Common journeys

- **First use:** the person installs Claude Code. Settings > Agents shows Claude as ready with `@Fable`, `@Opus`, and each Claude model. Adding `@Opus` to `#general` from the channel's member settings puts it in that channel's mention menu. It can then edit the project folder and run commands on its own, confined to it.
- **A brainstorming channel:** the person sets the channel's access to Talk only. Every agent in it replies without touching files.
- **A trusted project on Linux:** the person sets the project's access to Work on their own. Every channel of the project inherits it unless it overrides.
- **A second device:** the laptop shows the same agents and channel settings. Work mentioned there runs on the laptop, which offers setup when the provider is not installed there. Work mentioned from a phone runs on the desktop that last ran that agent, or on the only desktop in the vault.

## Data consequences

An agent channel membership holds only presence. Access and instructions are values on the app settings, the project, and the channel, and they sync with the rest of Chat. Concurrent access edits keep the narrower level.

An agent record holds its provider family and model. A line or model agent takes its name from the line or model; a named agent keeps the name a person gave it. Each assignment freezes its model and composed instructions when it is created, and records the model that ran. [Chat schema](../../data/schema/chat.md) owns the tables.

## Decisions

- A person adds agents to a channel explicitly; they do not join every channel of a project. Reason: a channel can then stay human-only, as in Slack.
- A channel uses every folder of its project. Narrower folder sets wait for human collaborators, since one person's channels rarely need different folders.
- Delegation names the helper agent and the task. The helper works under the same channel access, capped by the delegating work.

## Open questions

- How do planned human collaborators combine with channel access? Recommendation: a collaborator's agent works under the channel's access, capped by that collaborator's role.
