# Calendar deletion and undo

**Status: Implemented.** Reviewed native deletion, archive, and short-lived Undo are implemented for desktop and Android. Installed-app acceptance is tracked in the [Calendar overview](README.md).

Ganbaru has no general Calendar undo and redo stack. Creates, edits, moves, resizes, and recurrence changes commit directly. Delete and archive are the only Calendar actions with an Undo opportunity.

## Delete versus archive

Future untracked events may be hard deleted. The app archives an event instead when it started, has timer history, is active, or owns another durable reference, such as task links or imported preservation state. One scoped recurrence operation can archive protected occurrences and remove mutable future occurrences together.

The action label follows the native review: Delete, Archive, or Remove for mixed or still-unreviewed selections. The confirmation explains the effective result.

Scope uses original recurrence identities, even when an override moves the displayed occurrence:

- Starting from an already started occurrence is history-only: scoped started occurrences archive while later mutable occurrences stay live.
- A future `All` selection keeps already-started occurrences, removes mutable future members, and archives protected future members.
- A future `Following` selection keeps the original prefix and archives protected members on the removed side.
- Selecting the active occurrence forces `Only this`. A wider operation that affects another active occurrence names the exact run that must stop, and the user must explicitly confirm stopping it.

The run stops in the same transaction as the archive, recurrence changes, history reference updates, and retry receipt. Rust reads the reviewed source again before it writes. If the selection changed since review, Rust rejects the command instead of reinterpreting it, and no run stops.

Archives keep the complete event: metadata, task-link kinds and timestamps, Focus configuration, Music assignments with their versions, and an independent copy of imported iCalendar data. Original execution identities and timestamps never change. Removing a calendar keeps archives of its protected events with their original calendar identity; the built-in local calendar holds them in storage. Restoring an archive checks that its calendar, recurrence, and linked tasks still admit it, and otherwise fails without partial writes. The [Calendar schema](../../data/schema/calendar.md#deletion-and-repair) owns storage details.

## Pending and completed state

When deletion begins, the event panel closes and a toast reports the pending operation. The calendar shows the final visible result at once, so a scoped operation does not remove occurrences one by one.

After the write succeeds, the toast reports whether events were deleted, archived, or both. It offers `Undo` for five seconds and a dismiss control. While the toast offers `Undo`, the undo shortcut does the same from anywhere in the app. Only the latest completed operation can be undone, and a new deletion finalizes the previous one.

## Undo scope

Undo restores the snapshot and recurrence structure captured by the operation:

- A standalone delete restores the event.
- `Only this` restores the prior exception and occurrence state.
- `Following` restores the prior recurrence boundary and any detached survivor.
- `All` restores the prior historical and mutable series state.
- Archive undo restores archived records to their active representation.

If Undo expires, is dismissed, or the app closes, the operation stays committed. Archived history remains recoverable through archive surfaces; a hard-deleted future event has no indefinite recovery.

## Undo guarantees

- The undo snapshot lives only in native process memory and is bound to the current vault and process. It is never written to SQLite or accepted from the frontend, so no copy of deleted data stays indefinitely.
- Expiry uses monotonic time, also capped by wall time, so sleep or clock rollback cannot extend the window. Retries and restarts cannot renew it.
- Undo checks that nobody recreated or edited the deleted source since. It rejects the Undo instead of overwriting later changes.
- Undo has its own retry receipt, so a retried Undo returns its recorded result instead of restoring twice. A lost deletion reply can still be undone within the window once its accepted receipt is confirmed.

## Pomodoro interaction

If deletion stopped an active run, Undo restores calendar data only. It does not restart the run, delete interruption history, or rewrite completed segments, because focus history is append-only.

## Failure behavior

A scoped plan applies atomically. A failure restores the canonical visible window and reports an error rather than leaving a partial split, archive, exception, or run-reference transfer.

See [Recurrence model](recurrence.md) and [data invariants](../../data/invariants.md).
