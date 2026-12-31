# Calendar schema

The Calendar domain keeps editable local events, imported source data, recurrence identity, notification state, project scheduling links, and Pomodoro history. No UI projection is authoritative. Exact tables live in `crates/ganbaru-db/migrations/`.

## Calendars and events

Every event belongs to a calendar. The built-in local calendar has a stable identity and cannot be removed. Each imported calendar has its own identity, so an import can be reviewed, removed, or repeated without mixing its source into the local calendar.

Event rows hold the editable canonical projection. Archive rows keep events that cannot be hard-deleted because history, project links, imported identity, or another durable relationship refers to them. Archive is a data-preservation state, not a hidden UI filter.

Timed events store instants plus an IANA home zone. All-day events use floating inclusive dates. Do not compute elapsed duration by subtracting wall-clock labels across a timezone transition.

Calendar services validate ranges, ownership, recurrence consistency, and protected relationships before they write. Multi-row edits commit in one transaction.

## Recurrence identity

A recurring series has three identities: the template (original event), the civil recurrence date that the rule selects, and a concrete override or generated occurrence. Pomodoro and project history keep both the concrete event identity and the original-series identity. An occurrence edit must not make earlier history point to a newly generated ID.

Normalized recurrence data stores the rule, exception dates, additional dates, and overrides. The normalized form drives behavior. Raw iCalendar data is kept separately, so export can include unsupported properties without claiming the app applied them. [Recurrence expansion](../../algorithms/calendar/recurrence-expansion.md) owns the expansion rules. A scoped edit is validated as one complete plan, then applied in one transaction.

## Edit receipts

Each semantic Calendar command stores a receipt in `calendar_edit_receipts`, in the same transaction as its Calendar and Focus changes. A receipt binds a command identity to its complete intent and accepted result, which a retry returns even if the source later changed or was removed. Receipts survive restart and follow the command receipt retention in [Canonical, derived, and device-local state](README.md#canonical-derived-and-device-local-state).

## Import preservation

iCalendar import is staged: parsing and validation produce a bounded plan before any row commits. Calendar, component, property, parameter, timezone, alarm, organizer, attendee, attachment, and unknown-property data stay attached to stable imported identities.

Preservation data is not a second editable event model. An edit of an imported event updates the canonical projection and keeps enough provenance to export source values under the interoperability policy.

Every iCalendar value node carries its property's `property_id`, parameter nodes included. Every component written for an event, alarm, or override gets its projection (`projected_kind`, `projected_id`) in the transaction that inserts it.

Sync carries each Calendar group that owns rows as one value. The groups are an event's timing, alarms, attendees, organizer, categories, notifications, extended properties, Focus settings, music assignments, and task links. An iCalendar component's property graph is one more group.

- Each value is bounded to 256 KiB by a deterministic upper-bound estimate (`ganbaru-calendar::value_bound`). Ids count at no less than the generated id allowance, so an archive or split copy with derived ids fits wherever its source fit.
- An edit, creation, split, or Undo over the bound is refused. Timing over the bound reports "too many changed occurrences".
- An import does not project an event with an oversized value. The iCalendar object keeps the full source, and a diagnostic names the event. Oversized preserved properties of a component are dropped with a counted warning.
- A calendar event links at most 100 tasks, which keeps the task link value well inside the bound under concurrent adds.

Import deduplication uses source identities and explicit replacement behavior; titles, timestamps, and display order are not identity. A failed import leaves the previous calendar intact.

## Replication

Calendar is a sync domain (tables 160 to 166). A table is a replicated row when anything outside its owner points at it. Every other Calendar table belongs to its event, archive, or iCalendar object and travels inside the owner's value. Its key is the owner key and an `ordinal`; a nested table uses its parent row's key and `ordinal`. Owned rows keep `id` as a unique data column, because patches, archives, and export address rows by id. A writer that rewrites an owner keeps the ids of unchanged rows. The archive import object and task link tables use a derived `sync_key`.

The same file imported on two devices gives two events with one `(calendar_id, source_uid)`. Duplicate repair keeps the lower key, so every device shows one event. Focus runs follow it to the kept event. Task links name the event in their identity, so a link to the hidden duplicate stays hidden. Music assignments carry the event as an opaque owner id, so the duplicate's assignments keep pointing at it.

- `calendars.visible` and `last_synced` are device-local, so hiding a calendar is a per-device choice.
- `icalendar_components.projected_kind` and `projected_id` are derived columns, rebuilt after apply from the event and override component links.
- No replicated column is a real number. Event and archive `geo_lat` and `geo_lng` are integer millionths of a degree, the precision RFC 5545 `GEO` allows. `icalendar_value_nodes.number_value` is text holding the parsed JSON number literal, so preservation stays lossless.

The Calendar domain manifest in `crates/ganbaru-sync/` owns the group and merge kinds.

## Notifications

Notification definitions are portable event data. Scheduled native alarms and delivery state are platform-specific projections, reconciled against canonical intent and recreated where safe. Delivery callbacks must be idempotent. Android exact-alarm and permission state are device-local facts.

## Projects and Pomodoro

An event names a project, a project group, or neither, and never both. An edit that sets one clears the other. Only an event of a project can link to tasks.

Task scheduling links reference exact task and event identities and record what the link means. Moving or archiving an event does not erase the task. Deleting a task does not erase a protected event.

Pomodoro configuration attaches to the event, but each run snapshots the rhythm and event context that its history needs. Later Calendar edits never rewrite elapsed runs or segments. A run's references to Calendar events are nullable current aliases; the original run identity and segment facts never change. See invariants 6 and 7 in [Data invariants](../invariants.md).

`music_output_device` on an event names the kind of device that plays its music: `desktop` or `mobile`. Null means desktop. Archives, restores, and series splits keep the value. Events created in the app store the choice of the event panel, which starts as `desktop`. Imports and other writers leave null.

## Deletion and repair

Hard deletion is allowed only when no protected relationship or preservation requirement remains. Domain services choose among hard delete, archive, recurrence detach, and relationship removal. Generic callers do not bypass that choice.

An archive keeps the complete event: normalized children, Focus configuration, task-link meaning and timestamps, and Music assignments with their original versions. These do not cascade away when the referenced task or Music object is removed later. Each archive records its original occurrence identity and, for scoped operations, its recurrence date. A duplicate archive key fails instead of replacing an earlier snapshot.

Each archive owns an independent copy of its imported data, with explicit archive-to-object ownership. Cleanup after a restore thus never deletes data that another live or archived event uses. Removing a calendar moves archive-owned imported data into the built-in local calendar's storage custody, and the archive keeps its original calendar identity. Local exports do not publish archive-only imported data.

Deletion updates nullable Calendar references in the same transaction as any authorized Focus stop, recurrence writes, and the receipt. Short-lived Undo keeps its preimage only in process memory, so an accepted Undo receipt does not keep an indefinite copy of hard-deleted data. A permanent archive restore first validates the source calendar, recurrence, and task relationships. See [Deletion and undo](../../features/calendar/deletion-and-undo.md).

Repair routines may rebuild derived indexes and native schedules. They must not build event identity from mutable presentation fields or discard unknown imported data that the UI does not show.
