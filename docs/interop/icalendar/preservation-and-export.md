# Preservation and export

Status: Implemented for import, relational preservation, `VEVENT` projection, and merged export. Edit-risk status transitions, export warnings, and orphan cleanup are Planned.

This document owns the two-layer storage model, the import and export flow, the edit merge policy, deletion behavior, and the resource limits. The migrations in `crates/ganbaru-db/migrations/` own the exact schema.

## Storage model

### Projection layer

The normalized calendar tables (`calendar_events` and its children) are the app-facing model. They serve visible-window queries, recurrence expansion, editing, Focus, and notifications. The projection can lose iCalendar detail. Every projected row that came from an imported component keeps a link to that component.

### Preservation layer

Preservation stores accepted iCalendar structure relationally, with no column per RFC property and no JSON columns.

- `icalendar_objects`: one row per imported object, with its calendar, source kind, source name, fingerprint, and the object-level `PRODID`, `VERSION`, `METHOD`, and `CALSCALE`.
- `icalendar_components`: one row per component, from the `VCALENDAR` root down to nested components, with `UID`, recurrence identity, `SEQUENCE`, projection link, and preservation status.
- Property, parameter, and value node tables keep ordered properties, parameters, and value trees with their value types, multiplicity, and extension data.
- Diagnostic tables keep ordered parser diagnostics and projection warnings.

Timezone definitions are ordinary preserved components.

### Links between layers

- Events, overrides, attendees, and alarms carry a nullable link to their component. Attendees also store a property index, because `ATTENDEE` is a property on a `VEVENT`, not a component.
- Where one component maps to one row (master events, overrides, alarms), the component also links back to the row.
- `VTODO`, `VJOURNAL`, `VFREEBUSY`, and custom components are preservation-only until matching app surfaces exist.

### Preservation status

The schema accepts `lossless`, `partial`, `unsupported`, `needs-review`, `regenerated`, and `invalid`. Import assigns a status from the component type. An imported event with a source `UID` but no linked component reads as `regenerated`, so diagnostics show that no original exists. Status diagnostics never block the rendering of valid projected data.

## Import flow

1. Read the `.ics` file or the `.ics.zip` entries through the native size and path checks.
2. Parse the text natively within the parser limits below. The same transaction then finds or creates the calendar and writes steps 3 and 4. File text does not reach the frontend.
3. Store the accepted object and component tree in the preservation tables.
4. Project supported `VEVENT` components into linked calendar rows. Preserve other components without projecting them.
5. Emit warnings for narrowed projections, unsupported semantics, and repaired input.

Re-import identity:

- Within one file, duplicate master `VEVENT`s with the same `UID` resolve to the highest `SEQUENCE`, then the newest `LAST-MODIFIED`, `DTSTAMP`, or `CREATED`.
- Against stored rows, import matches calendar plus source `UID`. Import skips a lower incoming `SEQUENCE`; an equal or higher one updates the row.
- Import clamps `SEQUENCE` to the range from 0 to the largest safe JavaScript integer. An out-of-range value affects only its own event.
- An update writes only what differs, so a re-import of a matching file changes nothing.
- Where stored rows differ, the file wins, including edits from other devices that already arrived. Later edits merge as usual.
- Import replaces the preservation objects of a source only when it has no older event revision and the source content changed. The replacement relinks every row of that source.
- Overrides stay children of their selected master. Component type, `RECURRENCE-ID`, and the source fingerprint are not independent upsert keys.

## Export flow

1. Read the calendar in a single SQLite read transaction, so every value comes from one snapshot.
2. For a linked event, rebuild the preserved component and overlay generated-owned fields from the projection.
3. For a local event without a preserved component, generate it from the projection.
4. Emit preserved `VTIMEZONE` definitions before generated timezone stubs. Pass preserved top-level `VTODO`, `VJOURNAL`, `VFREEBUSY`, and custom components through unchanged.
5. Serialize with CRLF line endings, 75-octet UTF-8-safe folding, TEXT escaping, and RFC 6868 parameter escaping, and write the file atomically.

Content-line safety: no stored value can end its content line and add a property or component.

- Values that are not TEXT (UID, URI, calendar address, time zone identifier, trigger) drop control characters other than tab.
- Preserved property and parameter names must match the RFC 5545 name grammar.
- Extended properties must have `X-` names.

Rules:

- Export never splices stale raw text with edited fields. It merges structured data. See [decisions](./decisions.md).
- Malformed or oversized snapshots fail explicitly, with no partial export.
- An event appears in export only through a live projected event or override, never as a top-level preserved `VEVENT` alone.
- Export generates the object level: `PRODID`, `VERSION:2.0`, `CALSCALE:GREGORIAN`, and `X-WR-CALNAME` from the current calendar name.
- Export reuses a preserved `METHOD` only when the calendar has exactly one valid distinct method. Otherwise it emits `METHOD:PUBLISH`, because one `VCALENDAR` carries one method.
- Export does not merge other preserved object-level properties, because metadata from several imports can conflict.

## Edit merge policy

Supported edits update projection rows only, and preserved components stay as import provenance. Export rebuilds them and overlays the current projection.

Export replaces these generated-owned `VEVENT` fields from the projection:

- Title, description, and location map to `SUMMARY`, `DESCRIPTION`, and `LOCATION`. The event link and promoted conference URLs map to `URL`.
- Start, end, and all-day state map to `DTSTART` and `DTEND`, or to `DURATION` when the source used it. Floating source times stay floating.
- Recurrence maps to `RRULE`, `RDATE`, `EXDATE`, and override `RECURRENCE-ID`. Regenerated `RRULE` loses rule parts the projection cannot represent, although storage keeps them. See [recurrence and timezones](./recurrence-and-timezones.md).
- `STATUS`, `TRANSP`, `CLASS` (`PUBLIC` or `PRIVATE`; imported `CONFIDENTIAL` projects as `PRIVATE`), `PRIORITY`, `SEQUENCE`, `CATEGORIES`, `GEO`, and the Google guest-permission extensions.
- `ORGANIZER` and `ATTENDEE`: export generates `CN`, `ROLE`, `PARTSTAT`, `RSVP`, and the address, and merges other parameters back from preservation, such as `SENT-BY`, `DELEGATED-FROM`, `MEMBER`, and `CUTYPE`.
- `VALARM`: export generates `ACTION`, `TRIGGER`, and `DESCRIPTION` and keeps the other alarm fields.
- `DTSTAMP`: export generates it at export time.

Everything else on a linked event comes from the preserved component: `COMMENT`, `RESOURCES`, `CONTACT`, `RELATED-TO`, `REQUEST-STATUS`, `CREATED`, `LAST-MODIFIED`, attachments, unknown registered properties, non-alarm nested components, and `RANGE=THISANDFUTURE` on overrides.

Detach and split copy the preservation of the master into an independent object and component graph:

- The copy includes the envelope and timezone definitions, and excludes unrelated sibling `VEVENT`s.
- Copies survive deletion of the original import and move with the event to another calendar.
- Export replaces `UID` and recurrence identity from the current projection.

### Structural edit risks (planned safeguards)

Some edits make the preserved source questionable:

- Converting a timed recurring event to all-day
- Changing recurrence frequency with complex overrides
- Changing timezone while a custom `VTIMEZONE` remains
- Changing organizer or attendees on a scheduling request
- Editing an event with `METHOD:REQUEST` or `METHOD:CANCEL`
- Editing a component with unrepresented recurrence parts

Planned behavior, not implemented:

- Status transitions: `lossless` to `partial` when projection narrows semantics; `partial` to `needs-review` when a structural edit makes the merge uncertain; `needs-review` to `regenerated` when the user accepts app-generated output; any status to `invalid` on unrecoverable structure.
- Export warnings that name the component `UID` when a component is `needs-review` or `invalid`, a regeneration dropped fields, a scheduling component was edited offline, a custom timezone could not be read, or recurrence expansion was capped.

Repair is explicit. Re-import of the original file is the preferred repair. The app must not invent unsupported values that storage never held.

## Deletion and retention

- Deleting a calendar removes its projected rows and, by cascade, its preserved objects, components, and diagnostics.
- Deleting or archiving one event removes it from the projection but keeps the linked preservation rows, so Undo can restore it. The event does not come back in export, because export never passes through preserved `VEVENT`s alone.
- Deleting one occurrence of a series adds an `EXDATE` or override according to the [Calendar recurrence rules](../../features/calendar/recurrence.md).
- Planned: a cleanup policy for preservation rows that single-event deletion leaves orphaned.

## Lazy loading and performance

Rendering loads only projected rows in the requested window and the slim recurrence data that expansion needs. Visible-window queries never join preservation tables. Preserved components, full parameters, diagnostics, and export metadata load on demand. Import and export can be slower than rendering, but they stay bounded and report diagnostics.

## Limits

| Boundary | Limit |
| --- | --- |
| Plain `.ics` file and each zip entry | 25 MiB |
| Zip archive | 1,024 entries and 64 MiB total, counted from decompressed bytes; entries larger than their declared size, unsafe paths, encrypted entries, and wrong extensions are rejected |
| Parser | 2 MiB per unfolded line, 50,000 components, 500,000 properties, 1,000 parameters per line, nesting depth 32, 1 MiB per inline binary `ATTACH` |
| Preserved jCal | Depth 32 and 64 MiB per import |
| Native import | 250,000 events per import, or the import is rejected. An event with more than 10,000 attendees, 1,000 alarms, 50,000 overrides, or 50,000 excluded or added dates, or with dates that expansion cannot read, is skipped with a warning |
| Export snapshot | 500,000 records and 64 MiB of text, checked before allocation |
| Export output file | 25 MiB |
| Export concurrency | One export at a time; overlapping requests are rejected, not queued |
| Recurrence expansion | See [recurrence and timezones](./recurrence-and-timezones.md#expansion) |

Export limits apply to the whole calendar, so several imports that each passed can make a calendar too large to export. A limit violation rejects the operation without truncation. Progress reporting and streaming for large imports and exports are Planned.

## Security posture

Calendar files are untrusted input. Beyond the limits above, the app never fetches external URLs, treats attachments and `URI` values as inert data until the user opens them, and sanitizes descriptions before rendering.
