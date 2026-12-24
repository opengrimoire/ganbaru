# Version policy

Status: Implemented.

Enrolled devices, anchors, relays, and people sharing spaces update at different times. Every durable or wire format must stay readable across a bounded version skew. When it is not readable, the refusal must say which side needs an update. This document owns the rules for evolving those formats, and [Sync](sync.md) owns what each format carries.

## Families and windows

Each format family has one version and one window. The window runs from the oldest version this build still reads (the minimum supported version) to the newest it reads (current). A family checks a remote version in exactly one place, through `VersionWindow` in `ganbaru-sync-contracts`. A refusal names the family, both versions, and the side that needs an update. Code past that check reads only versions inside the window and never branches on a raw version number again.

| Family | Window | Outside the window |
| --- | --- | --- |
| LAN sync protocol (LAN control frames, anchor routes) | Exact | Refused; the `device_needs_update` or `server_needs_update` code names the older side when app versions order |
| Relay protocol | Exact | Refused with the relay's window, so Sync status names the relay or this device |
| Operation format | Exact | Newer operations are held until an update; zero is invalid |
| Sync manifest | 1 to current | Newer operations are held; zero is invalid |
| Mailbox message | Exact | Newer messages are authenticated and kept for an update; older ones are dropped |
| Relay record formats (records, asset chunks, heads, proposals, authorization records) | Exact | Refused with both versions |
| Discovery records | Exact | Ignored, and logged once per browse |

A window widens its minimum only when the current code still decodes every format between the old and the new minimum. Raising the minimum drops support for older peers, so it is a deliberate, release-noted change.

## Changing a format

- Make additive changes. A new field is optional, and its default keeps the old meaning. A new kind gets a new number or name.
- Never change the meaning of a version, field, or kind. When the meaning must change, add a new one and retire the old one.
- Remove a field or kind in two steps:
  1. Stop writing it, but keep reading it, for at least one released version.
  2. Stop reading it and add its number or name to the family's retired list (`RETIRED_OPERATION_KINDS`, `RETIRED_MAILBOX_KINDS`, `RETIRED_CONTROL_KINDS`). A retired value is never assigned again, and tests check that it never decodes.
- Avoid relay protocol bumps. Relays are self-hosted and update on their own schedule. Prefer an optional request or response field that an older relay ignores and an older client does not need.
- Bump a version only when an older reader would misread the new encoding. Do not bump it when an older reader would only miss an optional field.

## Unknown content

- Unsigned wire messages ignore unknown fields. These are LAN sync control frames, relay requests and responses, and relay lane pages. A newer peer can therefore add an optional field without a protocol bump. Digests and checks use decoded fields, never raw JSON, so an ignored field changes nothing that is verified.
- Signed or persisted payloads keep `deny_unknown_fields`. These are the relay checkpoint grant and the stored pairing state. The signature or the stored meaning covers the exact shape, so a new field there needs a new version instead of silent loss.
- Binary signed formats (operations, authorization records, mailbox messages, certificates) are verified over their raw bytes as received. They are never re-encoded before verification or storage. A newer field that a build cannot interpret therefore still verifies, and it survives storage and forwarding.

## Golden fixtures

Golden fixtures freeze the bytes that each current format writes. Operation, authorization, relay, backup, certificate, and mailbox vectors are in `crates/ganbaru-sync-contracts/src/tests/vectors/`. LAN sync control frames are in `crates/ganbaru-sync-network/src/protocol/tests/control-frames.jsonl`. A mismatch means that an encoding changed by accident. [Testing](../testing/README.md) describes how to regenerate the fixtures for a deliberate change.
