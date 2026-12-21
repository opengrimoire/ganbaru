# Chat provider acceptance

**Status: Partial.** Automated tests replay recorded or documented protocol exchanges for every family. A maintainer with each account runs the pass below. [Provider runtimes](../features/ai/provider-runtimes.md) specifies the behavior.

## Pass

Run these steps for each provider, in an empty project folder, with the cheapest model and the lowest effort.

1. Open Settings > Agents > Providers and follow the setup steps. The sign-in command runs in your own terminal, never in Ganbaru.
2. Refresh. The card shows the program's version and a ready state, and shows no account token.
3. Send a first message in a direct thread. The answer streams in and the turn ends.
4. Ask for a shell command with Ask before commands. Deny it once, and the command does not run. Allow it once, and it runs.
5. Start a long answer and press Stop. The turn ends, open tool calls close, and the next message works.
6. Close Ganbaru, open it, and send a message in the same thread. The agent remembers the earlier turns.
7. Attach an image, for a provider whose composer offers it.
8. Run the update command that Settings shows, if a newer version exists. The card shows the new version after a refresh.

Then check work for another person, with a second person in a shared channel:

| Account of the agent | Expected |
| --- | --- |
| Subscription, or a vendor whose terms keep it to the owner | Grants show as paused. A mention gets one reply that only the owner can prompt the agent. |
| API key from Anthropic, OpenAI, Google, xAI, or Meta | A granted mention starts work. |
| The key is removed between two turns | The next turn for the other person does not start. The owner's work continues. |

## Providers

| Provider | Program | Real turns so far | Also check |
| --- | --- | --- | --- |
| OpenAI | `codex` | No pass recorded for this matrix | A plan limit notice names its reset time. |
| Anthropic | `claude` | No pass recorded for this matrix | Effort changes without a restart. |
| Google | `agy` | None | The sign-in stays with the CLI, and the client identifies as `ganbaru`. |
| xAI | `grok` | Messages, host tools, and deny rules on 2.0 | A 1.x build is refused with the update command. |
| GitHub | `copilot` | None | A model the plan lacks shows its own error. |
| OpenCode | `opencode` | No pass recorded for this matrix | Models of every connected vendor are listed. |
| Kiro | `kiro-cli` | None | Scheduled messages and delegation are refused. |
| Meta | `muse` | None; a local model stand-in only | The first message works right after the sign-in. |
| Pi | `pi` | None; a local model only | Extensions and skills of the install load. |
| Other ACP agent | From the registry picker | None | The picked command asks for native confirmation. |

## Results

No maintainer run is recorded yet.
