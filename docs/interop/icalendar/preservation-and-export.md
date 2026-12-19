# Preservation and export

Status: Implemented for import, relational preservation, `VEVENT` projection, and merged export. Edit-risk status transitions, export warnings, and orphan cleanup are Planned.

This document owns the two-layer storage model, the import and export flow, the edit merge policy, deletion behavior, and the resource limits. The migrations in `crates/ganbaru-db/migrations/` own the exact schema.

## Storage model

### Projection layer

The normalized calendar tables are the app-facing model: `calendar_events` and its attendee, alarm, override, exdate, rdate, category, and extended-property children. They serve visible-window queries, recurrence expansion, editing, Focus, and notifications. The projection can lose iCalendar detail. Every projected row that came from an imported component keeps a link to that component.

### Preservation layer

Preservation stores accepted iCalendar structure relationally. It uses no column per RFC property and no JSON columns.

- `icalendar_objects`: one row per imported object. It holds the owning calendar, `source_kind` (`import-file`, `import-zip-entry`, `local-export-base`, `subscription`), source name, source fingerprint, and the object-level `PRODID`, `VERSION`, `METHOD`, and `CALSCALE`.
- `icalendar_components`: one row per component, including the `VCALENDAR` root and nested components. It holds parent, type, `UID`, recurrence identity, `SEQUENCE`, projection link, preservation status, and order.
- `icalendar_component_properties`, `icalendar_property_parameters`, `icalendar_value_nodes`: ordered properties, parameters, and recursive value trees (arrays, objects, and scalars). They keep value types, multiplicity, and extension data.
- `icalendar_object_diagnostics`, `icalendar_component_projection_warnings`: ordered parser diagnostics and projection warnings.

Timezone definitions are ordinary preserved components. Add a dedicated timezone lookup table or a component link join table only when measurements or new projections need it.

### Links between layers

- `calendar_events`, `calendar_event_overrides`, `calendar_event_attendees`, and `calendar_event_alarms` carry a nullable `icalendar_component_id`. Attendees also store `icalendar_property_index`, because `ATTENDEE` is a property on a `VEVENT`, not a component.
- Where one component maps to one row (master events, overrides, alarms), `icalendar_components.projected_kind` and `projected_id` give the reverse link. Attendees use only the forward link, so several attendees can reference the same `VEVENT`.
- `VTODO`, `VJOURNAL`, `VFREEBUSY`, and custom components are preservation-only until matching app surfaces exist.

### Preservation status

The schema accepts `lossless`, `partial`, `unsupported`, `needs-review`, `regenerated`, and `invalid`. Import assigns a status from the component type. An imported event with a source `UID` but no linked component reads as `regenerated`, so diagnostics show that no original is available. Status diagnostics must never block the rendering of valid projected data.

## Import flow

1. Read the `.ics` file or the `.ics.zip` entries through the native size and path checks.
2. Parse with `ical.js` into jCal, and enforce the parser limits below.
3. Store the accepted object and component tree in the preservation tables.
4. Project supported `VEVENT` components into calendar rows, and link each row to its component.
5. Preserve unsupported components without projecting them.
6. Emit warnings for narrowed projections, unsupported semantics, and repaired input.

Re-import identity:

- Within one file, duplicate master `VEVENT`s with the same `UID` resolve to the highest `SEQUENCE`, then the newest `LAST-MODIFIED`, `DTSTAMP`, or `CREATED`.
- Against stored rows, import matches `calendar_id` plus `source_uid`. Import skips a lower incoming `SEQUENCE`; an equal or higher one updates the row.
- Import clamps `SEQUENCE` to the range from 0 to the largest safe JavaScript integer. An out-of-range value affects only its own event and never fails the file.
- An update writes only what differs from the stored rows. A child row with matching content keeps its row and id. An event whose fields and children all match is not written, so a re-import of a matching file changes nothing.
- Where stored rows differ, the file wins. This includes edits from other devices that already arrived. Edits that arrive after the import merge as usual.
- Import replaces preservation objects by calendar, `source_kind`, and source name only when the import has no older event revision and the source differs from the stored objects. A replacement relinks every row of that source to the new components, so a changed file still rewrites its link columns.
- Overrides stay children of their selected master. Component type and `RECURRENCE-ID` are not independent upsert keys, and `source_fingerprint` is provenance, not an upsert key. Non-event components with independent projections may need a broader key: source, component type, `UID`, recurrence identity, and sequence.

## Export flow

1. Read one export snapshot of the calendar in a single SQLite read transaction. Every value in one export comes from that snapshot, even when writes commit at the same time.
2. For a linked event, rebuild the preserved component and overlay generated-owned fields from current projection data.
3. For a local event without a preserved component, generate it from projection data.
4. Emit preserved `VTIMEZONE` definitions before generated timezone stubs. Pass preserved top-level `VTODO`, `VJOURNAL`, `VFREEBUSY`, and custom components through unchanged.
5. Serialize with CRLF line endings, 75-octet UTF-8-safe folding, TEXT escaping, and RFC 6868 parameter escaping, and write the file atomically.

Content-line safety: no stored value can end its content line and add a property or component.

- Values that are not TEXT (UID, URI, calendar address, time zone identifier, trigger) drop control characters other than tab.
- Preserved property and parameter names must match the RFC 5545 name grammar.
- Extended properties must have `X-` names.

Rules:

- Export never splices stale raw text with edited fields. It merges structured data. See [decisions](./decisions.md).
- Malformed or oversized snapshots fail explicitly. There is no partial export fallback.
- Export never passes through a top-level preserved `VEVENT` on its own. An event appears in export only through a live projected event or override.
- Export generates the object level: `PRODID`, `VERSION:2.0`, `CALSCALE:GREGORIAN`, and `X-WR-CALNAME` from the current calendar name.
- Export reuses a preserved `METHOD` only when the calendar has exactly one valid distinct method. Otherwise it emits `METHOD:PUBLISH`, because the generated `VCALENDAR` carries one object-level method.
- Export does not merge other preserved object-level properties. Blind passthrough of conflicting object metadata from several imports is unsafe.

## Edit merge policy

Supported edits update projection rows only. Preserved components stay as import provenance, and edits do not rewrite them. Export rebuilds them and overlays the current projection.

Export replaces these generated-owned `VEVENT` fields from the projection:

- Title, description, and location map to `SUMMARY`, `DESCRIPTION`, and `LOCATION`. The app sanitizes descriptions before persistence. The event link maps to `URL`; promoted conference URLs also use it.
- Start, end, and all-day state map to `DTSTART` and `DTEND`, or to an imported `DURATION` shape when the source used one. Floating source times keep their floating shape.
- Recurrence maps to `RRULE`, `RDATE`, `EXDATE`, and override `RECURRENCE-ID`. Export regenerates `RRULE`, so it loses rule parts that the projection cannot represent, although storage keeps them. See [recurrence and timezones](./recurrence-and-timezones.md).
- `STATUS`, `TRANSP`, `CLASS` (`PUBLIC` or `PRIVATE`; imported `CONFIDENTIAL` projects as `PRIVATE`), `PRIORITY`, `SEQUENCE`, `CATEGORIES`, `GEO`, and the Google guest-permission extensions.
- `ORGANIZER` and `ATTENDEE`: export generates `CN`, `ROLE`, `PARTSTAT`, `RSVP`, and the address. It merges other parameters back from preservation, such as `SENT-BY`, `DELEGATED-FROM`, `MEMBER`, and `CUTYPE`.
- `VALARM`: export generates `ACTION`, `TRIGGER`, and `DESCRIPTION` and keeps the other alarm fields.
- `DTSTAMP`: export generates it at export time.

Everything else on a linked event comes from the preserved component: `COMMENT`, `RESOURCES`, `CONTACT`, `RELATED-TO`, `REQUEST-STATUS`, `CREATED`, `LAST-MODIFIED`, attachments, unknown registered properties, non-alarm nested components, and `RANGE=THISANDFUTURE` on overrides.

Detach and split copy the preservation of the master into an independent object and component graph:

- The copy includes the envelope and timezone definitions. Attendee and alarm references point to the copy.
- The copy excludes unrelated sibling `VEVENT`s.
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
- Export warnings that name the component `UID` when a component is `needs-review` or `invalid`, a regeneration dropped fields, a scheduling component was edited offline, a custom timezone could not be interpreted, or recurrence expansion was capped.

Repair is explicit. When preservation is missing or incomplete, re-import of the original file is the preferred repair. The app must not invent unsupported values from the projection when storage never held them.

## Deletion and retention

- Deleting a calendar removes its projected rows. Foreign-key cascades then remove its preserved objects, components, and diagnostics.
- Deleting or archiving one event removes it from the projection but keeps the linked preservation rows. Archives hold their own references to the import objects they need, so Undo can restore the event. Export never passes through top-level preserved `VEVENT`s, so the deleted event does not come back.
- Deleting one occurrence of a series adds an `EXDATE` or override according to the [Calendar recurrence rules](../../features/calendar/recurrence.md).
- Planned: a tombstone or cleanup policy for preservation rows that single-event deletion leaves orphaned.

## Lazy loading and performance

- Always loaded for rendering: projected rows in the requested window, and the slim recurrence and override data that expansion needs.
- Loaded on demand: preserved components, full attendee and organizer parameters, full alarms, unsupported components, diagnostics, and export metadata.
- Never required for startup: raw `.ics` text, every preserved component of a calendar, or recurrence instances for all time.

Visible-window queries do not join preservation tables. Import and export can be slower than rendering, but they must stay bounded and report diagnostics.

## Limits

| Boundary | Limit |
| --- | --- |
| Plain `.ics` file and each zip entry | 25 MiB |
| Zip archive | 1,024 entries, 64 MiB total uncompressed, counted from decompressed bytes; an entry larger than its declared size is rejected; unsafe paths, encrypted entries, and wrong extensions are rejected |
| Parser | 2 MiB per unfolded line, 50,000 components, 500,000 properties, nesting depth 32, 1 MiB per inline binary `ATTACH`; lines split on LF exactly as ical.js splits them, and the parsed tree is rechecked for depth and component count |
| Preserved jCal | Each preserved component stores only its own name and properties; children are stored as their own rows and rebuilt on export. Native import rejects trees deeper than 32 levels and more than 64 MiB of preserved jCal per import |
| Native import | 250,000 events per import, five times the parser component limit, or the import is rejected. An event with more than 10,000 attendees, 1,000 alarms, 50,000 overrides, or 50,000 excluded or added dates, or with a start, end, or listed date that recurrence expansion cannot read, is skipped with a warning while the rest import; unsupported rules, unresolved zones, and empty ranges are kept for preservation and reported per event |
| Export snapshot | 500,000 records and 64 MiB of text, preflighted before allocation; preserved trees at most 32 levels; reconstructed and serialized output also capped at 64 MiB |
| Export output file | 25 MiB, enforced by the native writer |
| Export concurrency | One export prepares at a time; overlapping requests are rejected, not queued |
| Recurrence expansion | See [recurrence and timezones](./recurrence-and-timezones.md#expansion) |

Export limits apply to the whole calendar. Several imports that each passed can make a calendar too large to export in one snapshot. A limit violation rejects the operation without truncation. Progress reporting and streaming for large imports and exports are Planned.

## Security posture

Calendar files are untrusted input. The app:

- Keeps file and zip limits.
- Caps component, property, and recurrence work.
- Never fetches external URLs.
- Treats attachments and `URI` values as inert data until the user explicitly opens them.
- Sanitizes descriptions before rendering.
