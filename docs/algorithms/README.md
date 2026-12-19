# Algorithms

These documents specify deterministic domain decisions. The UI, Rust services, recovery, imports, and tests must all apply them the same way. Each document gives inputs, outputs, ordering, edge cases, and reasons. It does not mirror helper functions or persistence DDL.

## Calendar

- [Calendar algorithms](calendar/README.md)
- [Recurrence expansion](calendar/recurrence-expansion.md)
- [Time conflict detection](calendar/time-conflict-detection.md)

## Pomodoro

- [Pomodoro algorithms](pomodoro/README.md)
- [Focus authority and evidence](pomodoro/focus-authority.md)
- [State machine](pomodoro/state-machine.md)
- [Plan and history](pomodoro/plan-and-history.md)
- [Idle detection](pomodoro/idle-detection.md)
- [Adaptive policy](pomodoro/adaptive-policy.md)
- [Adaptive experiments](pomodoro/adaptive-experiments.md)

## Sync

- [Spaces and binds](sync/spaces.md)
- [Sync merge rules](sync/README.md)

## Reading algorithm status

These documents describe the intended product contract. A note labeled implementation gap marks a known divergence in current code. Do not remove a desired invariant only to match an accidental implementation detail. Resolve the product decision, update code and tests, then remove the gap note.

[Data documentation](../data/README.md) indexes data ownership and persistence. Feature documents own user-visible workflows and copy.

## Writing algorithm specifications

An algorithm document should include:

- Normalized inputs and outputs.
- Deterministic ordering and tie-breakers.
- Time, timezone, and boundary semantics.
- Hard resource bounds.
- Persistence effects, only where they are part of correctness.
- Examples that cover non-obvious cases.
- Known implementation or conformance gaps.

Do not make performance claims without measurements. Do not list exact source files, because they go stale after ordinary refactors.
