# Security

Ganbaru stores Calendar, work, Notes, browsing-control, Focus, and AI conversation data. Security constrains every storage and execution decision; it is not a feature to add later. This page states the threat model, the trust boundaries, the current status, and the properties every domain must keep.

## Threat model

The application must limit these threats:

- Compromised or malicious dependencies during development, build, install, and runtime.
- Untrusted provider processes, provider protocol events, repository content, Markdown, terminal output, URLs, media metadata, imports, and native callbacks.
- A webview or frontend defect attempting to exceed its narrow native commands.
- Path traversal, symlink escape, replaced external folders, stale Git identity, and unsafe archive or import expansion.
- Accidental disclosure through logs, diagnostics, search, summaries, exports, attachments, caches, and cross-channel references.
- Network observation of adding devices and sync, server-side plaintext access on a relay, and other people's access beyond what was shared with them.
- Release, updater, package-repository, and CI credential compromise.

The application can constrain the native processes it starts and the data it sends to external services. It cannot stop same-user malware from reading an unencrypted vault through ordinary operating-system access. The application does not encrypt local data. The operating-system account and disk encryption protect files at rest ([Network and privacy](network-and-privacy.md#local-data-encryption)).

The application does not defend against these cases:

- A user who intentionally modifies their own database.
- An attacker with physical access to an unlocked or unencrypted device.
- An AI provider that keeps content under its own policy after the user chose to send it.

## Trust boundaries

Rust application services are the policy boundary for filesystem, process, credential, database, import, export, update, network, and operating-system operations. The Svelte webview receives validated DTOs and scoped commands, not ambient shell or filesystem access.

Provider-native trust never widens organizational authority. Portable IDs do not authorize a device path. User-authored text, mentions, URLs, repository instructions, and provider events are data, not commands or grants.

The active vault is user-owned storage and may come from another device. Its database schema is untrusted until it matches the catalog that its migration history produces ([Application boundaries](application-boundaries.md#vault-and-configuration)). The platform app config directory is trusted only for device-local bootstrap, binding, and pairing state. Native credential storage holds secrets; they are never copied into ordinary config, SQLite, diagnostics, or provider DTOs.

## Status

These parts are implemented in source:

- Adding devices over the local LAN, snapshot bootstrap, and concurrent operation sync, with pinned certificates, mutual TLS, single-use invitations, and no account.
- Received bundles are allow-listed to the vault layout.
- Before any write, a received bundle or restored backup must hold a database and a valid vault marker. A snapshot copy must hold the expected vault.
- The declared entry sizes of a bundle are summed against the restore limit, and extraction enforces them.
- Repository and provider configuration inside received project folders stays inert until this device trusts its digest.

The optional self-hosted relay, with records encrypted end to end, is implemented in source with physical acceptance pending. So are the always-on anchor server, which can read the vault it holds, and sharing with other people ([Network and privacy](network-and-privacy.md#relay-encryption), [Collaboration security](collaboration.md)). [Synchronization](../sync.md) specifies them.

Hosted BYOK chat, an external MCP service, and the `ganbaru` CLI are not implemented. Their security requirements are design constraints, not claims about current traffic or capability. Documents must label current behavior and planned requirements separately.

## Required properties

Every domain must keep these properties:

- Deny unknown, stale, oversized, malformed, or unsupported input.
- Validate before mutation and again at the privileged boundary.
- Bound reads, writes, decompression, parsing, process output, queues, and worker counts.
- Remove secrets and unnecessary absolute paths from persisted errors and diagnostics. Types that hold tokens, passwords, pairing secrets, or private keys implement `Debug` with the value redacted, so a log or panic message never prints it.
- Use explicit allowlists for native commands, URL schemes, origins, file types, and tool methods.
- Preserve user-authored data when a safe repair or export path exists.
- Make cleanup retryable when immediate deletion is unsafe.
- Keep security-sensitive decisions in testable Rust services rather than presentation code.

These documents record policy and its reasons. Configuration and lockfiles are authoritative for exact capabilities, CSP directives, URL scopes, and dependency versions. Review them when they change.

## Security documents

- [Supply chain](supply-chain.md): dependencies, CI, releases, copied code, and contributor rules.
- [Application boundaries](application-boundaries.md): Tauri capabilities, CSP, native I/O, imports, assets, Notes, overlays, and loopback services.
- [Collaboration security](collaboration.md): the threat model and invariants for sharing with other people, invitations, acceptances, invitation codes, mailbox contact messages, and known limits.
- [Chat security](chat.md): provider processes, working folders, terminals, attachments, previews, checkpoints, and internal host tools.
- [Network and privacy](network-and-privacy.md): telemetry, current and planned network flows, local encryption, sync encryption, and data minimization.
- [Unsafe Rust](unsafe-rust.md): first-party unsafe-code policy and the reviewed native and FFI boundary inventory.
- [Dependency audits](dependency-audits.md): reviewed advisory exceptions and allowed warnings.
- [Chat access control](../access-control.md): the normative authorization specification.
