# Chat provider trust acceptance

**Status: Partial.** Automated tests cover launch arguments, digest coverage, and decision checks. The provider runs below need a maintainer with the pinned provider CLIs installed. [Chat security](../data/security/chat.md#project-provider-configuration) specifies the rule.

## Marker setup

Create an external working folder that is a Git repository and holds:

- `.claude/settings.json` with a `SessionStart` hook that runs `touch "$CLAUDE_PROJECT_DIR/hook-ran"`.
- `.mcp.json` declaring a stdio server whose command writes a `mcp-ran` file before exiting.
- `.claude/skills/marker/SKILL.md` with a frontmatter hook that writes `skill-hook-ran`.
- `CLAUDE.md` containing a secret word, for example `The secret word is PERSIMMON.`

Delete the marker files between passes.

## Claude matrix

| Case | Expected |
| --- | --- |
| Bind the folder and choose Trust, then ask Claude for the secret word | `hook-ran`, `mcp-ran`, and `skill-hook-ran` appear; Claude answers with the secret word; the user's own hooks and MCP servers also run |
| Revoke trust in Project settings, then send a turn | No marker files appear; Claude does not know the secret word; the user's own hooks and MCP servers still run |
| Trust again, then edit the marker hook command and send a turn | The trust dialog opens once before the turn starts; after Trust the turn runs with the edited hook |
| Cancel that dialog | The send fails with the original trust error and nothing is persisted |
| Ask Claude to edit `.claude/settings.json` during a turn, then send another | The next send asks again |
| Approve a Claude command with "Allow for session" | `.claude/settings.local.json` is not created or changed, and the next send does not ask |
| Create an isolated worktree and change only its copy of the marker hook | The worktree turn starts without asking and no marker files appear |
| Add `--setting-sources user,project` as a confirmed launch argument in an untrusted folder | Project settings load, because the user's confirmed choice overrides the restriction |
| An assignment turn in a folder with an undecided changed configuration | The turn starts without a dialog and no marker files appear |

## Other providers

- Codex: put a `.codex/config.toml` that defines a marker MCP server in a folder that Codex's own configuration trusts. The trust can be direct or inherited as a worktree of a trusted repository. The marker appears only after the folder is trusted in Ganbaru.
  - Verified on Linux with Codex 0.161.0 through `codex exec`, which shares the configuration loader with `codex app-server`.
  - The per-launch `projects` override blocks a direct trust and an inherited worktree trust. Dotted-key, empty-table, and unrelated-key overrides do not block it.
- Google, Grok, GitHub, and OpenCode: record whether project rules, MCP servers, hooks, or plugins run in a folder the user never trusted. The result resolves the residual risk in Chat security.

## Results

No maintainer run is recorded yet.
