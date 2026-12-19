# External AI integrations

Status: Planned. None of these surfaces are implemented.

External integrations are separate from the internal coding-agent runtime. Each one requires its own authorization. None infers access from a shell, a provider login, or Chat membership.

## BYOK assistant

A compact surface for general users answers questions, writes summaries, and takes bounded actions over explicitly selected Ganbaru context. Users choose a hosted or local provider and see what context goes out before an action runs.

The assistant never becomes an ambient reader of the vault. Context comes from the current surface, selected records, or a named context action. Destructive or externally visible actions require typed commands and appropriate confirmation.

## External MCP service

A separately authorized MCP service gives external clients bounded resources and typed tools for Calendar, Projects, Notes, and derivative reports. It is distinct from the ephemeral loopback MCP endpoint of internal coding-agent runs, which is application infrastructure, not a general external API.

## CLI

A `ganbaru` CLI serves explicit external queries and derivative exports for scripts, agents, and collaborators. It uses application-owned authorization and data services; direct database or filesystem access never counts as permission. Documentation must not imply that the executable already ships.

## Context actions

Reusable context actions select bounded information, for example:

- Today's calendar and the active Focus run.
- One project with its open tasks and selected Notes.
- A chosen Notes page with its linked context.
- A project status summary.

Context actions respect participant access, the selected workspace, provider, budget, and redaction policy. They never build one unbounded memory of the vault.

## Multi-person behavior

Human collaboration raises encryption, revocation, historical visibility, and per-participant authorization questions. So external AI access cannot be finalized independently of the [sync](../../data/sync.md) and [access control](../../data/access-control.md) rules.
