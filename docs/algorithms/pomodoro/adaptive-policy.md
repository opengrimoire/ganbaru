# Adaptive Pomodoro policy

**Status: Implemented.** Adaptive Pomodoro is a local, explicit opt-in policy that adjusts bounded rhythm choices from the user's own history. Its goal is sustainable completed focus, not maximum timer length. It must not punish missed work or turn noisy behavior into confident advice. The policy is deterministic from persisted inputs, versioned, auditable, and reversible. `ganbaru-pomodoro` owns it.

## Objective

The policy balances clean completed focus, completion and stops, break return and skips, blocker pressure, planned-work completion, next-day return, and uncertainty from small samples.

More focus seconds are not automatically better. The policy must not prefer a treatment that lengthens one session but increases stops, avoidance, missed blocks, or break drift.

## Scope and consent

Analysis runs locally against the active vault. Behavioral history is never uploaded, and no cloud model takes part.

- Ordinary Pomodoro does not enable adaptation. The user must choose the adaptive preset.
- Custom rhythms stay user-authored.
- Leaving adaptive mode stops new assignments. It does not rewrite historical decisions or outcomes.

The product presents adaptation as experimental help based on local behavior, never inferred energy, strain, or avoidance as medical fact.

## Safe range

Adaptive choices stay within fixed bounds, whatever the evidence:

| Value | Range |
| --- | --- |
| Focus | 15 to 60 minutes in 5 minute steps (reductions stop at 25 unless recent focus failure justifies going lower) |
| Short break | 3 to 12 minutes |
| Long break | 10 to 30 minutes in 5 minute steps |
| Long-break cadence | Every 2 to 5 focus positions |

The active event end always clips the selected phase.

## Decision boundaries

Adaptation happens only at run start, at a phase boundary before the next segment starts, or through an explicit reconfiguration. It never changes the duration of a running phase.

The decision, any experiment assignment, and the new run or segment commit in one transaction, so a crash cannot leave an unexplained duration. The initial run rhythm stays an immutable snapshot, and later boundary choices are separate decisions. Recovery reads the latest accepted decision.

## Context

Context may include only validated local evidence in coarse categories, so evidence does not fragment:

- Time of day, session position, and recent completed focus.
- Event length, remaining window, and current and recent rhythm.
- Recent stops, focus failures, skipped breaks, break overtime, and blocker pressure.
- Same-day missed planned blocks and next-day return.
- Optional user-entered energy or environment.

Calendar titles, Notes, Chat, keystrokes, camera data, and arbitrary application activity are never features. Missing optional context stays unknown, never a negative assumption.

## Policy postures

Before experimentation, the deterministic policy picks a broad posture and records it as a decision kind: `fallback`, `recovery`, `guardrail`, `hold`, `explore`, or `exploit`.

- **Fallback:** confidence is too low, or there is no comparable history. Keep the current rhythm.
- **Recovery and guardrail:** recent stops, focus failure, high blocker pressure, repeated missed work, break drift, or weak return. Prefer a shorter or more conservative rhythm. Never assign a capacity-expansion treatment.
- **Hold:** evidence is mixed, sparse, or stable without a clear reason to change. Uncertainty favors holding.
- **Explore:** comparable history is sufficient, behavior is stable, completion is healthy, and strain, recovery debt, avoidance, and drift are low. A bounded treatment may be tried. Longer or earlier long breaks are explored only for a clean return-drift pattern without blocker pressure during overtime.
- **Exploit:** apply a treatment that already won in a compatible context.

Postures guide experiment eligibility. They do not prove that a treatment helps.

## Replay approval

At run start, the owner may evaluate the bounded candidate catalog against at most 50 historical opportunities, in the same snapshot as the decision.

- An outcome counts for a candidate only when the candidate's rhythm matches the rhythm actually observed.
- Comparable contexts need enough matching outcomes and an acceptable guardrail burden. Multi-parameter candidates are also compared with their individual components.
- Harmful actual exposure or an antagonistic component comparison vetoes a candidate.
- Sparse evidence stays inconclusive and does not overturn a passing context gate.
- Ties keep catalog order.
- Replay never overrides recovery, fallback, or guardrail decisions.
- Historical evidence excludes anything recorded after its observation cutoff.

## Evidence bounds

Evidence reads are bounded in the same snapshot as the calculation: 100,000 history rows, 1,000,000 replay rows across all opportunities, 4,096 experiments per policy, and 4,096 resolved local instants per decision. Replicated rows can exceed these bounds or carry timestamps that the decision cannot use. Either case narrows the decision and never fails the Focus transition:

- Oversized or unusable current history skips the adaptive decision. The transition writes no decision row and commits on the configured rhythm at run start, or on the latest accepted rhythm mid-run.
- Oversized or malformed replay evidence keeps the baseline decision with no replay candidate.
- A bound never substitutes an empty aggregate, truncates evidence, or deletes history, because a truncated aggregate looks complete and would silently bias decisions.
- Storage failures still reject the transition.
- Raising a bound requires measured work and memory evidence.

## Evidence hierarchy

Analysis prefers the most comparable evidence with enough observations in both arms:

1. Exact coarse context.
2. Paired neighboring contexts with similar session, time, event, workload, energy, and environment.
3. Broader non-context evidence for the same experiment.
4. Global experiment evidence.
5. Inconclusive when none is sufficient.

Neighboring and broader evidence is discounted to a small prior. Sparse evidence never yields a confident win only because its point estimate is positive.

## Assignment and outcomes

An eligible run receives a deterministic assignment from a persisted seed, experiment identity, policy version, participant scope, and context. Retries return the existing assignment. Control is a real assigned variant, never only unrelated historical defaults.

Assignment and outcome are separate records. Outcomes attach only once mature: clean focus, completion, stops and focus failures, blocker pressure, skipped breaks, break overtime, same-day missed work, and next-day return. Unknown outcomes stay absent and do not count as failure. Recomputing aggregates never rewrites assignments or raw outcomes.

## Conservative analysis

Binary outcomes use conservative interval comparisons with severe point-harm stops. Numeric outcomes keep counts, sums, and squared sums, so noisy differences stay inconclusive until uncertainty is small.

- A treatment wins only when its primary outcome improves meaningfully and every guardrail holds.
- Control wins when a guardrail shows conservative or severe harm.
- Otherwise the result is inconclusive, and exploration waits for more observations.

Common guardrails: completion, same-day planned work, and next-day return do not worsen, and stops, focus failures, blocker pressure, skipped breaks, and break drift do not rise. Clean focus does not fall where it is a guardrail.

An experiment may add stricter guardrails. It may not omit a known material risk to reach a result sooner.

## Terminal state and cooldown

A terminal result records completed (treatment won) or abandoned (guardrails forced control). It creates no synthetic assignment. A 14-day cooldown follows.

- An abandoned experiment holds control during cooldown.
- A completed treatment applies only within its supported context, never as a universal preference.
- Lanes keep independent results. Harm in a bundle does not prove that each component is harmful.

## Explainability

Every selected value keeps its policy and experiment version, previous and selected value, variant, context key, reason codes, posture, state scores, seed identity, and later result.

User-facing explanations summarize the main reason and the uncertainty in plain language. They never expose raw feature vectors or claim causation.

## Privacy and retention

Raw adaptive history stays in the vault, and derived aggregates are rebuildable. Export or synchronization of detailed Pomodoro behavior is off by default and requires an explicit audience. Sensitive traits are never inferred from Notes, Chat, Calendar titles, browsing history, or biometric data.

## Versioning

A material change to eligibility, context bucketing, assignment, outcomes, statistics, guardrails, or terminal interpretation increments the policy or experiment version. Older decisions stay interpretable under their original version. A refactor that keeps the semantics does not bump versions.

## Non-goals

Beyond the rules above, Adaptive Pomodoro does not diagnose burnout, attention, sleep, or mood, and does not hide assignments or history.

[Adaptive experiments](adaptive-experiments.md) lists the current lanes.
