# Calendar recurrence editing

**Status: Implemented.** Native preview, reviewed Save, creation, and Project bulk scheduling share one Rust boundary on desktop and Android. Installed-app acceptance is tracked in the [Calendar overview](README.md).

Recurrence preview shows the visible calendar as it will look if the user saves the current draft and scope. It never detaches, splits, deletes, archives, transfers sessions, or writes data before Save. [Recurrence model](recurrence.md) defines the scopes `Only this`, `Following`, and `All`, and protection.

## Product contract

- Preview and Save use the same native plan over the same prepared rows.
- Switching scope re-projects one shared draft; it does not reset explicit edits.
- Missing fields and explicitly cleared fields are distinct.
- The selected occurrence stays visible unless the operation truly removes it.
- Save commits the Calendar mutation and Pomodoro reference changes atomically.
- After Save, the visible window refreshes from canonical persisted expansion. A preview or cache never becomes a second source of truth.
- Preview contours refer only to rendered events and always clear on close or completion. A Calendar occurrence that is not visible never keeps an invisible hit area.

## Ownership

The frontend owns the draft, immediate pointer feedback, and rendering. Its instant feedback during native review makes no recurrence or protection decisions.

Rust owns expansion, scope and protection decisions, draft validation, the visible preview, and the atomic write. It accepts no frontend clock or execution evidence, and reads acceptance time, the device date, and Focus history natively. Civil times from the editor carry their display zone, and Rust resolves them without changing the event's home zone.

Why: protection decisions depend on recorded Focus history and the current time. A frontend decision would let a stale view or skewed clock rewrite history.

## Field operations

Nullable and structurally meaningful fields use explicit operations:

- **Unchanged:** the user left the baseline value.
- **Set:** the user supplied a new value.
- **Cleared:** the user explicitly removed the value.

For recurrence, a missing property never means repeat was turned off. Turning repeat off and back on resolves from the final value compared with the baseline. Equivalent rules normalize to unchanged, and equivalent metadata does not cause a split.

## Scope selector

The selector appears only when the event belonged to a saved recurring series when the session opened, for both the template and generated occurrences. It is hidden for a standalone event (including one gaining recurrence) and for the selected active occurrence, where the effective scope is `Only this`.

## Preview

A change that affects recurrence meaning requests a debounced native preview, tagged with the edit generation. A stale result cannot replace a newer draft. Previews never write, so a failed preview retries silently a few times while its draft is current. Only a persistent failure shows a short notice with copyable details.

The preview projects only the affected series and leaves other cached events untouched. Preview and committed results keep stable identities. The app tracks the selected occurrence by identity, not geometry, because two overrides can share a displayed time.

Delete and archive previews use the same affected-set model: protected rows can keep their geometry while a contour explains that they will be archived.

## Save

Save revalidates against current data even if a preview was reviewed. The review is bound to the source rows, protection evidence, normalized intent, and scope; if any changed, Save is rejected rather than reinterpreted. One transaction applies template updates, exceptions, detachment, splitting, materialization, archive operations, active-run reference transfers, Focus reconciliation, and the retry receipt.

Detach and split copy the complete event: alarms, attendees, categories, extended properties, organizer, task links, Focus configuration, Music assignments, and an independent copy of imported iCalendar data. Mutations have explicit size limits (10,000 rows and 16 MiB) and fail rather than truncate.

## Retry and lost replies

Every Save carries a retry identity bound to the complete request. A retry returns the recorded result without running again, and reuse of the identity with different intent fails. When the outcome is uncertain, such as after a lost reply, the request stays unresolved. The UI then offers Retry with the exact original request, even after the panel closes or Calendar remounts. Only an authorized receipt lookup can conclude that a request was never accepted. This lookup also works after the vault becomes read-only. A failed refresh of the visible window after a confirmed Save does not repeat the write.

## Creation

Panel creation uses the same preview, Save, and receipt recovery. Rust validates the draft, canonicalizes recurrence, and assigns the event identity. The card the frontend shows during review never authorizes a write.

## Active Pomodoro sessions

A continuing active run keeps its identity through recurrence edits. When its occurrence receives a new event identity, current references transfer atomically while the original run identity, timestamps, and segment facts stay unchanged. Removing Focus configuration stops the owned run in the same transaction.

`End now` applies to one ongoing timed occurrence:

- It keeps the recorded start.
- It ends the occurrence at the start of the current minute. When the occurrence began within that minute, it ends at the exact acceptance time.
- It completes the run at the native acceptance time, including an open pause, and starts no later phase.

`Enable Focus` applies to an ongoing standalone event without Focus configuration. It starts a run only when no other run is active.

An earlier closed run also protects an ongoing occurrence: its start and date kind cannot change, its end cannot move before the current time, and its repeat chain cannot change.

## Opening other events during preview

Opening another card during preview resolves its baseline from persisted occurrences and re-verifies the source after details load. A proposed-only card cannot open as a saved source, and discarding a preview never carries unsaved values into another editor.

## Quality requirements

- Planning and projection stay deterministic.
- Protection decisions consider the complete affected range, not only visible dates.
- Recurrence that cannot be enumerated safely stops with a diagnostic rather than rewriting history.
- Preview and Save have parity tests, and transactions prove rollback across Calendar and Pomodoro changes.
- Required user scenarios live in [Calendar recurrence testing](../../testing/calendar-recurrence.md).
