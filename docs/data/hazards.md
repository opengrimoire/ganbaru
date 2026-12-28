# Cross-cutting hazards

These scenarios cross feature, persistence, and platform boundaries. They do not replace tests or [invariants](invariants.md). They describe failure sequences to check again whenever nearby behavior changes.

## 1. Event boundary timing

One Calendar occurrence ends exactly when another begins. The first run must close at the boundary before the second occurrence starts or inherits progress. A late scheduler must keep boundary order and must not count the delay twice.

Inheritance applies only across adjacent or overlapping eligible occurrences; any real gap starts a fresh session. An event shorter than its focus phase ends the segment as interrupted at the boundary. A break in the derived plan alone creates no break row.

**Governed by:** [Pomodoro state machine](../algorithms/pomodoro/state-machine.md), [Pomodoro schema](schema/pomodoro.md), and invariant 6.

## 2. Event edits during a run

The user shortens, moves, reconfigures, archives, or deletes the event that owns the active run. The timer evaluates eligibility and the deadline again. Elapsed segments stay immutable. A shortened event can interrupt the active phase at once, and a moved event cannot leave an orphaned running timer. The app archives or detaches protected events instead of hard-deleting them.

**Governed by:** [Pomodoro state machine](../algorithms/pomodoro/state-machine.md), [Calendar schema](schema/calendar.md), and invariants 6 and 7.

## 3. Crash, suspend, and process kill

These cases require different evidence:

- During a live suspend, ordinary progress waits until the return decision is complete.
- On desktop cold start, the last valid heartbeat and persisted pause evidence bound stale open state. Orphaned work is interrupted, never extended to now.
- On Android cold start, recovery may use the current time only within a committed phase and its deadline. A native reminder is not execution evidence. Expired state closes conservatively, and an open pause stays paused.
- On either platform, time away never becomes focus time.

Recovery writes are transactional and idempotent: repeated recovery cannot create another segment, pause, or terminal run event.

**Governed by:** [Pomodoro state machine](../algorithms/pomodoro/state-machine.md), [Plan and history](../algorithms/pomodoro/plan-and-history.md), and invariants 5 and 16.

## 4. Overlap and containment

Several Pomodoro-enabled events overlap, or a short event sits inside a longer one. The already-active eligible event stays the owner, because a switch would split one real session into fragments. Without an active owner, selection is deterministic, and the rail never shows competing bands for the same time.

**Governed by:** [Time conflict detection](../algorithms/calendar/time-conflict-detection.md) and invariant 4.

## 5. DST and timezone boundaries

A local clock label is not an elapsed duration. In New York, spring 01:30 to 03:30 spans one hour, and in the fall 01:00 occurs twice, so parsing needs an explicit disambiguation policy. Recurring events keep their local start across a DST change. History rows keep their original instants; a device zone change affects display only.

**Governed by:** [Calendar schema](schema/calendar.md) and [Recurrence expansion](../algorithms/calendar/recurrence-expansion.md).

## 6. Rapid and repeated actions

The user double-clicks start, stops during a commit, or two windows send the same command. Commands need stable receipts or state preconditions, and database uniqueness prevents duplicate active state. Callers handle the losing operation without reporting success for a write that did not occur. Notification, overlay, and media effects run only after the transition commits and tolerate repeated delivery.

**Governed by:** transactional command services, command receipts, and invariants 1 through 3.

## 7. Multiple runs for one event

Stopping and restarting the same event creates another run. Every segment, pause, adaptive decision, and run event belongs to its exact run. Display may aggregate runs but must not merge their identities. Two dates of one recurring series are different occurrences, even with the same title.

**Governed by:** [Pomodoro schema](schema/pomodoro.md), [Calendar schema](schema/calendar.md), and invariant 5.

## 8. Pause boundaries

Manual and idle pauses freeze the remaining duration, and resume moves the deadline by the effective pause. A paused phase never completes because its former deadline passed. A pause at a phase boundary belongs to exactly one phase, by committed transition order. Repeated pause or resume commands are idempotent.

Idle backdating cannot precede the segment start or overlap a closed pause. Stopping while idle never turns idle time into focus. Suspend handling wins over idle detection when the gap shows the system was asleep.

**Governed by:** [Idle detection](../algorithms/pomodoro/idle-detection.md), [Plan and history](../algorithms/pomodoro/plan-and-history.md), and invariant 5.

## 9. Reconfiguration chains

Reconfiguration compares elapsed active work with the new phase duration. When elapsed work already meets a shorter duration, the boundary is due at once; a longer duration extends only the remainder. Past segments never change. Repeated reconfiguration must not lose inherited focus or give one segment two rhythm positions.

**Governed by:** [Pomodoro state machine](../algorithms/pomodoro/state-machine.md), [Plan and history](../algorithms/pomodoro/plan-and-history.md), and invariant 3.

## 10. Notes placement and graph divergence

A page move updates navigation but not project membership, or history restore brings back a stale parent. Placement, project association, folder ancestry, links, and search projections change in one transaction, and cycle checks run against the resulting graph. Restore keeps the current placement unless it includes a validated move, and derived indexes rebuild after it. Exports never repair the canonical graph.

**Governed by:** [Notes and projects schema](schema/notes-and-projects.md) and invariant 8.

## 11. Working-folder identity drift

An external path can later point to a different directory, and Git's common directory can change on its own. Every privileged operation revalidates the device-local folder identity. Git, checkpoint, diff, and restore fail closed when only the Git identity changed. A missing folder never falls back to a similarly named path.

**Governed by:** [Chat access control](access-control.md), [Chat security](security/chat.md), and invariants 9 and 10.

## 12. Conversation and provider-session conflation

A provider continuation may fail, be replaced, fork, or disappear while the channel stays valid. Provider cleanup never cascades into messages, approvals, assignments, or decisions. Archiving a channel does not stop a native provider process. Shutdown and cleanup stay explicit bounded operations.

**Governed by:** [Chat schema](schema/chat.md) and invariant 11.

## 13. Permission leaks through derived data

Search, summaries, unread state, exports, cached prompts, and sync envelopes can reveal restricted content even when direct reads are correct. Every derivative declares its authorization inputs and invalidates when membership, agent access level, profile revision, or audience changes.

**Governed by:** [Chat access control](access-control.md) and invariant 12.

## 14. AI identity used as an authority bridge

Mentioning an agent, writing channel instructions, or choosing a capable provider grants no membership, folder, terminal, Git, or tool authority beyond the channel's access level. Assignment review shows unresolved targets and denied capabilities instead of inferring them from instructions.

**Governed by:** [Chat access control](access-control.md) and invariant 13.

## 15. Restricted context retained by a continuation

After authority shrinks, a provider continuation may still hold earlier restricted context, and filtering new reads cannot remove it. The revocation workflow interrupts the continuation and discards or quarantines it. Failed cleanup stays visible as retryable state without leaking native paths.

**Governed by:** [Chat access control](access-control.md#revocation-and-materialized-context) and invariant 15.

## 16. Destination audience expands around a reference

A broader channel references a message in a restricted channel whose audience is not a subset. Rendering the source title, excerpt, thumbnail, or summary would leak the message. The destination receives an opaque unavailable reference unless strict audience and history checks pass. Declassification creates a new destination-owned statement with provenance and never relaxes the source.

**Governed by:** [Chat access control](access-control.md#strict-disclosure) and invariant 14.

## 17. Planned work mistaken for execution

A scheduled phone event or cached phase projection must not create running state or focus history while a desktop is unavailable. The [companion document](../algorithms/pomodoro/focus-authority.md#companion-document) of another device is such a cached projection. It can enforce a phase only until the end that it carries, as [Following](../algorithms/pomodoro/focus-authority.md#following) defines. Silence from a device means unavailable, never focus or idle.

**Governed by:** [Focus authority](../algorithms/pomodoro/focus-authority.md) and invariant 16.

## 18. A domain constraint meets a replicated row

A CHECK, trigger, or foreign key on a replicated table judges what apply writes. A constraint that stops apply would let one signed row hold up a vault's sync. The coverage test `every_applier_visible_trigger_is_classified` classifies every aborting trigger on a replicated table: mirrored by a validation rule, guaranteed by hiding, out of apply's reach, or left to the refusal net. A state-reading trigger left to the net can refuse on one replica and not another, but merge state stays identical.

**Governed by:** [Refused rows](../algorithms/sync/README.md#refused-rows).
