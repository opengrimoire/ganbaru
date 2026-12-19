# iCalendar compatibility

Status: Partial. Offline `.ics` import, structured preservation, `VEVENT` projection, and merged export are implemented. Non-event projections, full recurrence and timezone semantics, and manual client runs are incomplete. The [conformance audit](./conformance/README.md) owns the exact status.

Ganbaru imports, preserves, edits where possible, and exports iCalendar files without Google, Outlook, CalDAV, email, or any hosted service. The goal is broad offline round trips. Import keeps unsupported structured data, projects supported `VEVENT` data into the calendar, and export merges the current projected fields over the preserved source.

Preservation is semantic, not byte-for-byte. Legal changes to property order, case, escaping, quoting, and line folding are acceptable. Component meaning and unsupported structured data must survive within the documented parser limits.

## Standards

- **RFC 5545 (iCalendar):** the core format and data model for components, properties, parameters, value types, recurrence, `VTIMEZONE`, and line serialization. This is the primary target.
- **RFC 6868 (parameter value encoding):** caret escaping for parameter values.
- **RFC 5546 (iTIP scheduling):** invitation and reply semantics. Ganbaru preserves this metadata offline but does not act on it. See [scheduling boundary](./scheduling-boundary.md).
- **RFC 7265 (jCal):** the shape of the in-memory parser and serializer. SQLite stores the same model relationally.
- **RFC 7986 (property extensions):** calendar names, colors, images, and conference properties. Ganbaru preserves them but does not merge them into object-level export.
- **IANA iCalendar registries:** the live list of registered components, properties, parameters, values, and methods.

Google Calendar, Outlook, Apple Calendar, Thunderbird, Nextcloud, Proton Calendar, and Fastmail are compatibility targets and fixture sources. Their quirks do not define correct behavior. See [clients](./clients/README.md).

## Compatibility levels

1. **Offline round trip (main goal):** accept legal input within safety limits, record unsupported structured data, and export a legal object with equivalent meaning. This level needs no accounts, tokens, or network access.
2. **Semantic app support (incremental):** understand data well enough to render, edit, search, notify, expand recurrence, and connect it to Focus. This applies to `VEVENT` first. `VTODO`, `VJOURNAL`, and `VFREEBUSY` can follow when matching app surfaces exist. Unsupported semantics must still be preserved.
3. **Scheduling workflow (planned, depends on a transport):** send invitations, replies, and cancellations, or sync with CalDAV or a provider API. This level needs identity and a transport. Levels 1 and 2 do not need it.

## Design summary

Two layers keep compatibility data out of always-loaded app state. The structured preservation layer stores imported objects and components relationally. The app projection layer holds the normalized calendar rows for rendering, editing, Focus, search, and visible-window queries. Startup and visible-window queries use only projected rows. [Preservation and export](./preservation-and-export.md) owns the details.

## Preservation rule

Unsupported standard data must be preserved, unless it is invalid or unsafe, exceeds configured limits, or the user explicitly discards it. When the app cannot project or edit a field, it must keep the field for export and diagnostics.

## Non-goals

- Scheduling automation. Replies, cancellations, invitations, email alarms, and remote updates need a transport. See [scheduling boundary](./scheduling-boundary.md).
- A UI for every component. Ganbaru preserves `VTODO`, `VJOURNAL`, and `VFREEBUSY` before the app has surfaces for them.

## Completion principle

A feature counts as compatible only when it has a standards interpretation, a preservation rule, import and export rules, and an edit policy. It also needs automated fixtures where practical, and manual coverage in major clients when the behavior is client-sensitive.

## Documents

- [Preservation and export](./preservation-and-export.md): import and export flow, storage model, edit merge policy, deletion, and limits.
- [Recurrence and timezones](./recurrence-and-timezones.md): value types, all-day dates, floating times, `VTIMEZONE`, recurrence, and DST.
- [Scheduling boundary](./scheduling-boundary.md): offline scheduling metadata versus actions that need a transport.
- [Conformance](./conformance/README.md): audited status, gaps, component and property coverage, serialization, and fixtures.
- [Clients](./clients/README.md): shared manual procedure and dated client observations.
- [Decisions](./decisions.md): dated architecture decision log.

## References

- RFC 5545: <https://www.rfc-editor.org/rfc/rfc5545>
- RFC 5546: <https://www.rfc-editor.org/rfc/rfc5546>
- RFC 6868: <https://www.rfc-editor.org/rfc/rfc6868>
- RFC 7265: <https://www.rfc-editor.org/rfc/rfc7265>
- RFC 7986: <https://www.rfc-editor.org/rfc/rfc7986>
- IANA iCalendar registries: <https://www.iana.org/assignments/icalendar/icalendar.xhtml>
