# Interoperability

This section documents file formats and the behavior of external clients. Standards define correctness. Client observations explain practical compatibility, but they never override a standard.

## Supported domains

- [iCalendar](./icalendar/README.md): offline `.ics` import, structured preservation, app projection, export, recurrence, timezones, conformance, and client observations.
- [Notes clipboard](./notes-clipboard.md): Markdown and semantic HTML exchange, supported content, limits, and verification evidence.

A new format gets its own folder only when it has a durable standards scope, an implementation boundary, and a conformance strategy.

## Document roles

- Standards and design documents define the intended interoperability contract.
- Conformance documents record implementation status and known gaps against current source and tests.
- Client documents record dated observations from real applications and services.

Compatibility claims are semantic and based on evidence, not byte-for-byte.
