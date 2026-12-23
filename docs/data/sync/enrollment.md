# Device enrollment and vault replacement

**Status: Implemented.** This document covers how a device joins a vault over the LAN and gets a whole-vault snapshot copy to start from. It also covers how a copy replaces a vault, how replaced data stays recoverable, and how local operations survive the replacement. After enrollment, every domain replicates concurrently and every device writes, with no vault owner, write transfer, or read-only refresh.

Overview: [Sync](../sync.md).

## Pairing and transport

The administration desktop runs one embedded coordinator for the vault. The coordinator serves up to 32 enrolled desktops and phones. It listens on every local IPv4 and IPv6 address, so a new lease or network needs no restart.

- Phones join when they scan a short-lived, single-use QR invitation. Desktops paste the complete textual invitation.
- Every device authenticates with its own certificate and pins the coordinator fingerprint from the invitation. Mutual TLS 1.3 protects all later traffic.
- The coordinator admits a client certificate only when it is byte for byte the certificate of a device it enrolled or revoked, with no certificate chain.
- Device certificates are self-signed, name no device, and are trusted only by pin. Their validity dates never decide trust, so a long-enrolled device never expires.
- A certificate fingerprint is the SHA-256 of the certificate as 64 lowercase hex characters. Pins compare exactly, and any other spelling is rejected, so two encodings never name one identity.
- There is no account, hosted service, relay, internet traversal, or general remote procedure interface. The one read of application data outside replication is the bounded Chat live read in [Exchange](exchange.md).

An enrolled device reaches the coordinator through every address it knows. Each sync state reports the current listener endpoints of the coordinator, and the device stores them with its coordinator pin. A dial tries the last endpoint that answered, then the reported ones, then the invitation endpoint. Every candidate follows the [local network address policy](../security/network-and-privacy.md#local-network-address-policy). So a coordinator address change costs one slower dial, not a new pairing.

When every candidate fails, the device uses DNS-SD discovery. [LAN discovery](../security/network-and-privacy.md#lan-discovery) owns the advertisement, its member tag, and the browse limits.

- The charter names the first discovery key, and every removal names a fresh one, so a removed device stops recognizing advertisements. Devices also browse for the replaced key for 24 hours.
- Discovered endpoints are dial candidates in memory only. Only an endpoint that answers is stored, as the last endpoint.
- An Android background pass browses when it reaches no candidate. The foreground app on Android does not browse.

An invitation alone enrolls nothing, because an invitation can leak:

- The enrolling device and the coordinator both show a confirmation code. The code derives from the invitation id and both certificate fingerprints, so another holder of the same invitation sees a different code.
- The coordinator persists no peer and sends no vault data until its user approves on the screen that shows the code.
- One request waits at a time, for up to 120 seconds.
- Declining spends the invitation. A timeout or a closed connection keeps it. A new invitation cancels the waiting request.

Enrollment is idempotent for the same device identity and coordinator. An enrolled client must leave sync before it accepts an invitation from a different coordinator, vault, or certificate.

A device id derives from the TLS certificate of the installation. A reinstalled app, or an app outside sync that lost and replaced its TLS key, has a new device identity. That identity stays a separate membership until the user removes the old entry.

At startup, the app replaces a lost identity only when every vault the installation knows releases it. A vault releases it when it takes part in no space, or only in a personal space that this installation founded and anchors alone. Any other vault, and any unreadable vault, keeps the id. The app then reports the lost key until the user resets sync in that vault.

Memberships are device-local and recorded per vault. Only the enrolled devices of the active vault count, so a new or switched vault starts with no other devices. Enrolling a device under another vault replaces its earlier membership.

Device labels follow the display text rule in `ganbaru-contacts`, which person names share. Enrollment rejects an invalid label before it spends the invitation. On load, the app repairs a stored label that fails the rule, because labels are unsigned display data. If the saved pairing state still does not load, adding devices is disabled for that run with a visible reason, and the vault stays writable. The user can rename any device in Settings > Sync, as a portable preference that wins over the enrolled label on every device.

Every invitation, copy request, and archive declares the LAN sync protocol and a fingerprint of the embedded SQLite migration set. A mismatch is rejected before snapshot preparation, with a request to update both devices. Equal package versions do not prove an equal data format, so versions serve only diagnosis.

### Linux firewall authorization

On Linux, when an active host firewall blocks the coordinator, the app explains the request and opens the authorization agent of the operating system. The app never receives the administrator password.

- Installed packages use a named PolicyKit action that runs only a separate root-owned helper with no GUI libraries. The helper revalidates every argument. Development and portable builds use a generic authorization fallback.
- The action asks for the password on every run and never reuses an authorization, so no other process in the session can run the helper silently.
- The app and the helper run authorization and firewall commands only from fixed system paths that only root can replace.
- The app manages only its own rules. A listener rule admits TCP 43821 in production and 43822 in development. A discovery rule admits UDP 5353 to the multicast DNS group. Overlays get no discovery rule, and a failed discovery rule never blocks adding a device.
- The source range never extends past the block that holds the local address: the private, link-local, unique local, or overlay block, or the /64 of a global IPv6 address.
- The helper accepts no other port, protocol, destination, or source. It reads the host addresses itself to check a global IPv6 /64 and does not trust the caller.
- The app records each rule before it applies it, so removing access also removes a rule whose grant failed.
- Rules match addresses, not networks. The app records each network the user allowed, by the hardware address of its default gateway. On another network that reuses the same addresses, the coordinator closes LAN connections before the TLS handshake until the user allows that network. Allowing a network needs no administrator authorization, and a network without a resolvable gateway counts as allowed.
- The app never disables the firewall. The user can remove its rules from Data settings, and removing the installed package removes them too.

## Snapshot copies

A whole-vault copy only gives a device a starting point, and the replication engine merges every later change. A device takes one after enrollment, and again when it fell behind compaction. Every copy follows one bounded path:

1. The serving device briefly fences new writes, seals pending changes, and creates a consistent SQLite snapshot. Writers resume as soon as the snapshot exists, and running Chat terminals keep running.
2. The serving device archives the portable vault, and the receiver streams the archive into device-local staging.
3. The receiver validates identities, bounds, archive size and hash, paths, required files, the migration set, the schema, and SQLite integrity. The hash catches corruption, not tampering. Authenticity comes from the pinned mutual TLS connection, and the content checks apply whichever device sent the copy.
4. The receiver fences its own vault, carries forward its undelivered changes (see [Carry-forward across replacement](#carry-forward-across-replacement)), and atomically activates staging.

The receiver records the activation before it moves any folder, so the next pass can finish or undo an interrupted activation from disk. A failure or cancellation before activation leaves the vault in use untouched. A dropped connection is not a failure at once: the receiver asks again for the same copy and resumes it until 45 seconds pass after a drop without progress. A refusal ends the copy at once. Running Chat terminals block a replacement, a backup restore, and a database rollback, and no new terminal starts while a vault operation holds the vault.

Copy limits:

- The coordinator prepares one copy at a time and offers it for 30 minutes. A busy source changes nothing, and the request reports busy or tries the next source.
- Each device can start only a fixed number of copies per hour. So a device that keeps requesting and cancelling copies cannot keep writers paused.
- Every request gets a new copy, because no change marker can prove that an older archive is still current.

The archive carries only the documented vault layout:

- It holds `vault.json`, the SQLite snapshot, and the `projects` and `assets` directories with their contents.
- Directly below `projects`, it holds only folders whose names do not start with a dot, because Git and providers search the parents of a project folder for configuration.
- Anything else is left out on creation and skipped on extraction. The receiver keeps its own entries outside the layout. So a planted `.git` or provider folder at the vault root never arrives, and local files there are never lost.
- Managed project folders travel whole, including `.git` and provider configuration, because Git working folders and checkpoints need them. The internal Git of Ganbaru never runs repository-defined programs.
- User Git actions and provider launches follow the device-local, digest-keyed folder trust in [Chat security](../security/chat.md#git-and-hosted-clis). Unchanged content asks nothing, and changed or new content asks once.
- These stay device-local: external music and project folders, credentials, executable and provider paths, operating-system permissions, the active-vault pointer, device keys, pairing records, live process state, Chat provider configuration, and runtime approvals.

An enrolled device writes to its copy whether or not the coordinator is reachable. While its copy is missing, the device reports that it needs a first copy. A phone starts its first copy as part of joining, after the user confirms the replacement of a vault that holds data. Otherwise a copy never starts by itself, because it replaces the vault in use. After activation, Android rebuilds Calendar notification schedules and republishes distraction rules. A whole-vault copy is an explicit operation and never replaces incremental sync.

## Replacing and recovering vaults

Adding a device never merges two independent vaults. The new device copies the synced vault from the coordinator in one confirmed action, before it exchanges any operation. The confirmation states where the device keeps the vault in use.

On a computer:

- The synced vault goes into a folder the user may choose. A chosen folder must be missing or empty.
- Without a choice, it uses the default platform folder when that folder is missing or empty. Otherwise it uses an empty sibling named after the vault.
- The previous vault folder is never touched and stays in the vault picker. The chosen folder comes from native state, never from the webview.

On Android:

- A vault other than the synced one is first written as a portable backup into an app-private replaced-vault set. The set keeps the two newest backups.
- When that backup cannot be written, the enrollment is refused. The device discards the replaced folder only after the backup is written.
- Settings > Sync lists the backups with Restore, Export to Downloads, and Delete. Restore is refused while the phone is enrolled.
- Export seals the copy as an encrypted backup to the recovery kit of the vault in use, so the plaintext never leaves app-private storage. Another device restores it with that kit as an independent copy. Export is refused until that vault has a kit.
- An untouched starter vault from first-use onboarding is replaced without a backup. Only native code decides this.

Once the synced vault is active, enrollment is scoped to its vault id. While another vault is open, the device neither receives nor serves copies, so switching vaults pauses enrollment and does not retarget it.

Every device keeps what a copy replaced:

- When an activation replaces the same vault, its database moves into the device-local `.database-rollbacks/` set as a bounded replacement copy.
- A replacement is flagged when it holds less than half of the data it replaces, once the previous vault holds at least a megabyte. The replacement is still accepted.
- A flagged copy keeps the whole previous vault, and a startup notice offers a one-action restore or a dismissal in Settings > Sync. Ordinary replacements never push flagged copies out, and dismissed flagged copies age out after a month.
- Restoring replaces only the database of this device, as a backup restore does. A live database that the app cannot read does not block a restore.
- An active anchor with other live devices cannot restore a copy whose authorization head differs from its live head, because members already follow entries the copy lacks. [Restored anchor](authority.md#restored-anchor) owns the full rule.
- A member, a sole device, or an anchor whose head is unchanged restores freely. Its own proposals survive in the device-local outbox and are sequenced again.
- A failure to measure or retain never deletes data. The device keeps the previous folder as a visible sibling instead.

Removing a device never merges or discards a copy. Any device, the coordinator included, can be removed while unreachable. On reconnect, the coordinator denies the removed device, which clears its enrollment and keeps its copy writable. Network and TLS failures never clear membership. If the coordinator is lost for good, an explicit recovery action removes this device from every peer, and the device keeps a standalone writable vault.

A snapshot copy is not the concurrent sync system. It has no conflict resolution and never runs in both directions. [Replication](replication.md) owns merging.

## Carry-forward across replacement

Snapshot copies and backup restore never lose operations.

### Preparing the copy

- The source seals pending captures under the write fence, and the snapshot carries the full operation log and engine state.
- The copy empties local tables, resets local columns, and deletes local drafts such as open Focus runs. Those runs publish to the receiver once closed.
- The cleared copy is rewritten so that the archived database keeps no free page of a cleared row.

### Checking the authorization log of a copy

The receiver does not trust the sender of a copy with the authorization log. It admits every stored record again against a charter the sender does not control:

- The charter pinned when this device enrolled.
- Otherwise, the charter of the live vault.
- For a recovery through a server, the charter the recovery enrolled under.

A recovery through a server is also bound to the recovery kit. The server must answer with the kit's keys from its log before the device discloses the kit's admin key, and the copy opens only when its log names the kit the same way. So the copy opens only from a log that knew the kit's public keys before this attempt. This does not stop a server that already learned those keys.

Other admission rules:

- A join through a server opens the copy only when its log enrolls this device as a live admin.
- A copy under another charter is refused, and the next source is tried.
- A record that fails admission is dropped, and the derived authorization state is rebuilt from the rest.
- When the live vault continues the same log, its verified records join the copy, so a sender cannot hide a removal the receiver already holds.
- A coordinator that the local log removed or this installation quarantined is not asked for a copy.
- An anchor server checks an uploaded snapshot the same way, under the charter of its setup.

A copy carries every space of the vault. The receiver trusts a shared space of the copy only through its parent:

- Shared spaces are rebuilt parent first, each under its own charter. That charter must be bound by the verified log of its parent, or equal the charter the live vault holds.
- An active space under an unverified or closed parent, or that no verified bind names, refuses the copy.
- The copy forgets which installation the sender was in every space, so the receiver takes part under its own writers.

### Carrying local operations forward

Before activation, the receiver seals its own captures under the same fence. It exports every stored operation that the staged database lacks into a bounded device-local bundle per space. Captures that cannot be sealed refuse the replacement.

The receiver checks the staged heads against the live log before it trusts them. It refuses the replacement when a staged writer of this device has another key or device, or when a staged head conflicts with the live log or lacks a valid signature. So a sender cannot claim this device's unsent operations in order to drop them.

- A copy under another personal charter carries nothing in any space. A new enrollment after Reset sync state brings nothing of the old log forward.
- A shared space whose log differs carries nothing in that space alone.
- A copy that lacks a shared space where this device has local operations refuses the replacement instead of dropping them.
- The receiver also copies managed asset files the staged vault lacks, when their bytes match their digest. So assets not yet uploaded survive with the operations that reference them.

The bundle is applied in the staged database, and the receiver's local tables are copied in, before the staged database is renamed into place.

- An own carried operation that the staged database refuses fails the replacement and keeps the bundle. The writers that the live database certifies decide what is this device's own, not the staged rows.
- Refused operations of other devices are counted and logged, because their own devices still hold them.
- A failure at any step leaves the current vault in use. A leftover bundle is included in the next replacement or imported at service start.

### In-place restore and independent copies

- An in-place backup restore carries nothing forward. It is allowed only while no other device is enrolled, so no operation exists elsewhere. A successor writer seals later captures, and the replaced database stays in `.database-rollbacks/`.
- An independent copy starts a new space and carries nothing.
