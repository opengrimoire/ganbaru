# Decisions

This log records architecture decisions for iCalendar compatibility. Each entry gives a date, status, decision, and rationale.

## 2026-05-14: use structured preservation plus normalized projection

Status: accepted.

Decision: Ganbaru pursues broad `.ics` compatibility with two layers:

- A structured iCalendar preservation layer
- The existing normalized app projection layer

Rationale: this preserves unsupported standard semantics without loading every iCalendar field into the calendar UI model. Startup and visible-window performance depend only on projected rows, and semantic round trips still work. The design does not promise byte-for-byte reproduction of source serialization.

## 2026-05-14: preserve scheduling metadata but do not act without transport

Status: accepted.

Decision: Ganbaru parses and preserves RFC 5546 scheduling fields as metadata. It does not send replies, cancellations, invitations, or updates unless a future transport that the user configures exists.

Rationale: offline `.ics` compatibility needs no accounts or tokens. Real scheduling actions need identity and delivery.

## 2026-05-14: keep preserved components lazy-loaded

Status: accepted.

Decision: the normal calendar boot path and visible-window queries must not load full preserved iCalendar component trees.

Rationale: full compatibility must not slow everyday calendar rendering. Import, export, diagnostics, and detail views load preserved data on demand.

## 2026-05-14: client quirks are test docs, not standards

Status: accepted.

Decision: client documents record the behavior of Google, Outlook, Apple Calendar, Thunderbird, Nextcloud, Proton Calendar, and Fastmail. Standards documents define correctness.

Rationale: client behavior changes over time and can deviate from RFCs. Ganbaru stays standards-based and still tests real-world interoperability.

## 2026-05-14: use structured export merging, not raw text splicing

Status: accepted.

Decision: export generates output from structured preserved data plus projected edits. Imported relational rows stay as source provenance during ordinary editing, and export overlays generated-owned fields in memory. The app may keep raw component text for diagnostics, but it never splices that text with edited fields.

Rationale: raw text splicing risks duplicate properties, stale values, broken folding, and invalid parameter escaping. Structured merging is safer and testable.
