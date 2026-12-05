# Version policy

Status: Implemented.

Enrolled devices, anchors, relays, and people sharing spaces update at different times, so every durable or wire format must stay readable across a bounded skew and say clearly which side needs an update when it is not. This document owns the rules for evolving those formats. [Sync](sync.md) owns what each format carries.

## Families and windows

Each format family has one version and one window: the oldest version this build still reads (the minimum supported version) and the newest it reads (current). A family checks a remote version in exactly one place, through `VersionWindow` in `ganbaru-sync-contracts`, and a refusal names the family, both versions, and the side that needs an update. That check is the single translation point: code past it reads only versions inside the window and never branches on a raw number again.

| Family | Window | Outside the window |
| --- | --- | --- |
| LAN sync protocol (LAN control frames, anchor routes) | Exact | Refused; the `device_needs_update` or `server_needs_update` code names the older side when app versions order |
| Relay protocol | Exact | Refused with the relay's window, so Sync status names the relay or this device |
| Operation format | Base format to current | Newer operations are held until an update; older formats never occur |
| Sync manifest | 1 to current | Newer operations are held; zero is invalid |
| Mailbox message | Exact | Newer messages are authenticated and kept for an update; older ones are dropped |
| Relay record formats (records, asset chunks, heads, proposals, authorization records) | Exact | Refused with both versions |
| Discovery records | Exact | Ignored, and logged once per browse |

A window widens its minimum only when every format between the old and new minimum is still decoded by the current code. Raising the minimum drops support for older peers and is a deliberate, release-noted change.

## Changing a format

- Changes are additive. A new field is optional, with a default that keeps the old meaning; a new kind gets a new number or name.
- A version, field, or kind never changes meaning. If the meaning must change, add a new one and retire the old.
- Removal takes two steps: first stop writing the field or kind while still reading it, for at least one released version; then stop reading it and add its number or name to the family's retired list (`RETIRED_OPERATION_KINDS`, `RETIRED_MAILBOX_KINDS`, `RETIRED_CONTROL_KINDS`). A retired value is never assigned again, and tests check that it never decodes.
- The relay protocol should rarely need a bump, because relays are self-hosted and update on their own schedule. Prefer an optional request or response field that an older relay ignores and an older client does not need.
- Bump a version only when an older reader would misread the new encoding, not when it would only miss an optional field.

## Unknown content

- Unsigned wire messages (LAN sync control frames, relay requests and responses, relay lane pages) ignore unknown fields, so a newer peer can add an optional field without a protocol bump. Their digests and checks are computed from decoded fields, never from raw JSON, so an ignored field changes nothing that is verified.
- Signed or persisted payloads keep `deny_unknown_fields` (the relay checkpoint grant, the stored pairing state): the signature or the stored meaning covers the exact shape, so a new field there needs a new version rather than silent loss.
- Binary signed formats (operations, authorization records, mailbox messages, certificates) are verified over their raw bytes as received and never re-encoded before verification or storage, so a newer field a build cannot interpret still verifies and survives being stored and forwarded.

## Golden fixtures

Golden fixtures freeze the bytes each current format writes: operation, authorization, relay, backup, certificate, and mailbox vectors in `crates/ganbaru-sync-contracts/src/tests/vectors/`, and LAN sync control frames in `crates/ganbaru-sync-network/src/protocol/tests/control-frames.jsonl`. A mismatch means an encoding changed by accident. [Testing](../testing/README.md) describes how to regenerate them when a change is deliberate.
