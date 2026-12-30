# Sync

**Status: Partial.** This document is the entry point for how the devices of one person sync a vault, and how shared spaces extend sync to other people. Every device writes the whole vault, and there is no vault owner and no read-only copy. Replication, LAN enrollment, anchored authority, the relay, the always-on anchor, and sharing are implemented in source. [Delivery and acceptance](#delivery-and-acceptance) lists what physical acceptance and other work remain. Text merging is planned.

These domains replicate concurrently as signed operations:

- Quick notes, portable preferences, user themes, contacts, and the Music library.
- Projects with working folder bindings, and Calendar.
- Distraction rules, daily distraction usage totals, distraction block history, and the app list of each phone.
- Closed Focus runs, and device Focus activity with the phases of the open run.
- Chat organizational content: identity, agent settings, channels, conversations, memberships, messages, scheduled messages, work assignments, daily agent usage, and the provider status of each desktop.
- The Notes structure and databases: folders, pages, page aliases, blocks, databases, properties, values, views, templates, comments, suggestions, and assets.

The phone must give full offline access to portable Notes, Projects, Calendar, and other synchronized content. Each device runs its own Focus sessions, and can ask another device to change the session that device runs. [Focus authority](../algorithms/pomodoro/focus-authority.md) owns the execution and evidence rules.

Related documents:

- [Sync engine decision](../architecture/decisions/sync-engine.md) explains why the engine is built this way.
- [Sync topology and authority](../architecture/decisions/sync-topology-and-authority.md) explains why one anchor per space orders authority.
- [Sync merge rules](../algorithms/sync/README.md) owns merge semantics and worked examples.
- [Sync schema](schema/sync.md) owns the engine tables.
- [Network and privacy](security/network-and-privacy.md) owns the network surfaces, relay encryption, and the security reviews.

## How sync works

- **Every device writes.** Each installation is a writer with its own signing key. It records local changes as signed operations, and every other device merges them deterministically. Conflicts surface where a domain defines them.
- **Content needs no leader.** Any path can deliver operations: a direct LAN link, a hub, or a relay. Editing continues offline and while other devices are unreachable.
- **Authority is ordered once per space.** One anchor sequences an authorization log of enrollments, removals, roles, admin keys, and handovers. The anchor never gates content.
- **Devices join over the LAN.** The coordinator desktop pairs a new device and gives it a whole-vault snapshot copy to start from.
- **A space is the unit of sharing.** A vault is one space. A shared space carries a Notes page, a project, a Chat channel, or a Chat conversation to other people, with its own authorization log and anchor.
- **Servers are optional and self-hosted.** A relay stores encrypted records it cannot read. An always-on anchor is an enrolled member that holds the keys. It can run a relay beside itself to reach other people.

## Parts

- [Enrollment](sync/enrollment.md): pairing and transport, snapshot copies, replacing and recovering vaults, and carry-forward across replacement.
- [Replication](sync/replication.md): table classes and domains, capture and sealing, conflicts and recovery controls, and bootstrap, assets, backup, and compaction.
- [Authority](sync/authority.md): writer and device keys, key epochs, forks, founding, enrollment and removal, anchor handover, the recovery kit, and quarantine.
- [People and spaces](sync/people-and-spaces.md): people and capabilities, space ownership, joining and leaving shared spaces, write rules, and contacts and contact requests.
- [Exchange](sync/exchange.md): record exchange, budgets, relays, member listeners, compaction in exchange, managed assets, and the space handshake.

## Target concurrent synchronization

These sections describe the intended design. Most of it is implemented in source; the sections name what is not.

### Architecture

SQLite stays the durable local store. Replicas exchange validated domain operations and immutable assets. They never exchange raw database pages, arbitrary SQL, or unclassified configuration. Foreground saves never wait for the network.

Domain adapters own value codecs, intrinsic validation, and projections. The sync engine owns delivery, causality, and merging. Durable replication, live presence, and executable commands are separate protocols.

Notes text replicates per block as one value with surfaced conflicts. Character-level collaborative text with Yrs is deferred, in shared spaces too. The reason: Yrs keeps deleted items, so a hostile update can fill a block that never frees.

Adding devices on the local network needs no account or server. The optional `ganbaru-server` binary runs as a relay or as an always-on anchor. Releases ship static Linux binaries and a container image ([Release distribution](../operations/release/distribution.md#self-hosted-server)). [Self-hosted server](../platforms/server/README.md) is the setup guide. Hocuspocus is not used as the relay, because it stores Yjs documents on the server and so breaks the encrypted record boundary.

The relay can also hold the person mailbox. One desktop of the person polls it. Invitations, acceptances, code redemptions, ownership offers, checkpoint grants, and child enrollment requests travel through it as sealed messages. [Relay mailboxes](security/network-and-privacy.md#relay-mailboxes) owns their threat model.

The relay and the anchor server are the only exceptions to LAN-only dialing, and only for the endpoints that the server configuration names. The person's own devices may also dial the relay beside an anchor at the anchor's endpoints ([Companion relay](#companion-relay)). Release builds refuse loopback relay addresses.

#### Relay mode

The relay follows these rules:

- `relay setup` prints a one-time code with the endpoints, the pinned certificate fingerprint, and a token. The token is valid for 10 minutes and claims one space.
- The relay stores sealed records, sealed authorization records, and asset chunks that it cannot open. It keeps key epoch records as plain signed bytes for members that lag behind.
- It admits a device that signs the TLS session with the relay access key of the epoch. Only a holder of the current epoch can register the next one.
- It accepts admin commands that the admin set of the space signs, with increasing counters.
- An admin of a claimed space can claim more spaces without a token, up to a claim limit. [Shared spaces](../platforms/server/README.md#shared-spaces) owns claims and how they split a quota.
- It trims records and assets behind per-writer floors, by age, and by one quota per claimant. The storage limit that the relay reports for a space is the limit that applies.
- Unauthenticated connections are capped in total and per source. Authenticated requests share one bounded memory budget and answer busy when it is full.

The relay cannot verify that a registered key is the real next epoch key, so the first registration wins. A wrong registration locks the space out of the relay until the anchor repairs it with an admin-signed command. Only the device that the chain names as anchor repairs the epoch; every other device stops with a typed problem. [Epoch repair](security/network-and-privacy.md#epoch-repair) owns the repair rules. Confidentiality never depends on the registration, because the relay never holds space keys.

When the server configuration names a relay, every unpaused pass also runs a relay pass. Pulled records reach the store only through the verified operation path. A live admin device keeps the relay admin set equal to the admin keys of the chain, and removes taken-away keys on every pass.

A live admin desktop adds a relay when the user pastes its setup code. The desktop claims the space with the admin keys of the chain and the recovery key as the relay admin set, then proposes the server configuration. To remove the relay, it proposes an empty configuration and asks the relay to drop the space. Other devices show the server, its reachability, and its compatibility read-only.

#### Anchor mode

In anchor mode, `anchor` runs one vault as a headless enrolled replica, and `anchor setup` prints a one-time code. A server never dials peers, so its enrollment runs in reverse. A live admin desktop does these steps:

1. It proves the code and learns the server's device, writer, and admin keys.
2. It proposes the server's enrollment with the server configuration.
3. It uploads a snapshot once the anchor sequenced the proposal.
4. By default, it hands the anchor to the server.

A desktop or phone that syncs with nothing can join the vault of an anchor server with a fresh setup code. The server signs and sequences the device's admin enrollment itself. This is safe because proving the code takes a shell on the server, which already holds an admin key. A phone replaces its vault, and first backs it up unless it is the untouched starter vault. The code is spent once the enrollment is sequenced. [Adding a device through the server](../platforms/server/README.md#adding-a-device-through-the-server) owns the steps, recovery with the kit included.

A desktop that syncs with nothing can add either kind of server, and its next pass founds the space.

The anchor listener is reachable from the Internet, so it has its own connection budget, separate from the LAN budget. A connection that neither authenticates nor proves a setup secret within 30 seconds is closed.

#### Companion relay

An anchor server can run a relay beside itself for shared spaces and person mailboxes. So one server serves both the person's devices and other people. It is off until an admin desktop turns it on. [Companion process](security/network-and-privacy.md#companion-process) owns its confinement.

- The personal log decides whether it runs. The server entry of an anchor may name a companion, with its own public endpoints, certificate fingerprint, and listening port. The server follows the log.
- To turn it on, a live admin desktop asks the anchor over their authenticated link. The anchor starts the companion on trial for 10 minutes, or answers why it cannot. The desktop checks the address and then proposes the entry.
- A companion that answers at the public address with the right certificate passes the check. When only the anchor's own endpoint reaches it, turning on continues, and the app says that it could not check the address.
- The companion takes the live admin keys from the anchor, so it needs no setup code and no admin pass. It never holds the personal space, and it refuses every claim of it.
- Shared spaces and mailboxes name it as an ordinary relay. The personal pass never dials it, so a vault that shares nothing makes no additional request.
- A device tries the address that worked last. It tries the other one of the public endpoint and the anchor's endpoint only after a failure. The anchor's endpoint is never written into a shared space's log.
- When the log stops naming the server, each device that knew it brings it the newer log, in up to three passes. A server that nobody reaches then keeps its companion running until somebody stops it.
- Turning it off, or removing the server, stops the process and keeps its storage and certificate. Turning it on again makes the existing shares work again, and the person mailbox follows a new address of the same server.
- A shared space or person mailbox that already names another server stays there, also when the vault's server is replaced.

### Topology and authority

Content merges without a leader, and any path may deliver signed operations. Only authority is ordered, once per space. [Sync topology and authority](../architecture/decisions/sync-topology-and-authority.md) gives the reasons.

| Role | Meaning |
| --- | --- |
| Coordinator | The desktop that pairs devices, serves their first snapshot copies, and runs the main hub. It founds the space and is its first anchor. It stays coordinator after a handover moves the anchor. |
| Hub | Any member installation that stores and serves operations. Every member desktop, and a phone while the app is in the foreground, serves its LAN peers over mutual TLS. |
| Anchor | The one member desktop or always-on server per space that sequences the hash-chained authorization log. It never gates content. The app calls it the main device. |
| Relay | A self-hosted store-and-forward service for encrypted records. It holds no keys and reads no content, but it sees [some metadata](security/network-and-privacy.md#relay-encryption). It is never an anchor. |
| Companion relay | A relay that an always-on anchor runs beside itself, as a separate confined process, for shared spaces and person mailboxes. |
| Always-on anchor | A self-hosted server that runs as an enrolled admin with its own keys and the operation log. It is also a hub that every network reaches, and a backup. |

Editing and delivery continue while the anchor is unreachable. Only authorization proposals wait. [Authority](sync/authority.md) owns admin keys, removal cutoffs, quarantine, fork evidence, handover, and the recovery kit. [Exchange](sync/exchange.md) owns member listeners and record exchange. [Authorization and exclusion](../algorithms/sync/README.md#authorization-and-exclusion) owns the pure selection and exclusion logic.

### Storage ownership

Every persisted field has an explicit replication classification, and unknown fields fail closed. Device-bound state that must change atomically with vault data lives in local tables and columns of the vault database. [Table classes and domains](sync/replication.md#table-classes-and-domains) owns both rules.

| Domain | Portable data | Device-local data |
| --- | --- | --- |
| Notes | Folders, pages, blocks, databases, templates, comments, suggestions, reactions, Trash, assets | Page history, editor undo, held edits, comment read and mute state, mention delivery, notification settings, block view state, search and link indexes |
| Projects, Calendar, Quick notes | Content, relationships, templates, archive, Trash, retained history, favorites | Recents, current selection, navigation, viewport layout |
| Preferences | Profile, themes, quick-toggle theme pair, language, time format, rhythm defaults, favorites, sidebar orders | Active theme, font family and scale, Calendar view mode, title bar, Notes notification delivery, automatic update notifications and check time, multiline terminal paste confirmation, recents, selection, and collapsed sidebar state |
| Distraction blocker | Rule definitions, daily usage totals per device, block history, the app list of each phone | Raw usage samples, permissions, application bindings, enforcement state, the native host spool |
| Music | Library items and metadata, the skipped parts of each track, roots, which devices link a folder to each root, locations, source collections, playlists and memberships, snoozes, soundscapes and presets, assignments, artwork, copies of the files of chosen playlists, and listening statistics per device | Root binding folder paths, availability and file observations, the files of the user, sessions and checkpoints, refresh jobs, current playback, volume, routing |
| Chat | Organizational content and work assignments | Unsent drafts, review history, execution processes, provider configuration, credentials, provider homes, terminals, native trust, paths, caches |
| Managed assets | Immutable content and metadata | Transfer staging, local availability, caches |
| Focus | Closed runs with their segments, pauses, and run events; per-device activity rows with the phases of the open run and its companion document; per-device control request rows | Open runs, execution state, receipts, heartbeats, adaptive state, local activity sources, native alarms and effects |

Portable preferences live in the vault table `vault_preferences`, so a preference change and its outbound record commit atomically. Each key replicates on its own, and concurrent edits of one key resolve without a visible conflict. The profile picture travels as a managed asset.

A user theme replicates as one row. Its seed is fixed at creation, and name and icon take the latest edit. Its editor content merges as one unit, so concurrent saves surface as a conflict.

Device preferences, device-local Chat settings included, live in a per-vault file in the app config directory. The vault holds no configuration file.

### Transactional operation boundary

Every synchronizable mutation commits its canonical changes, required projections, and capture marks in one transaction. This includes imports, restores, scheduled jobs, and native background writes. Sealing then turns captures into signed operations. Required history and asset references join the boundary as their domains convert. [Replication](sync/replication.md) owns capture and sealing.

UI invalidation and native effects follow the commit. The engine validates incoming operations and applies them in bounded transactions with capture suppressed. Operations with missing dependencies stay pending.

A relay receipt means delivery to the relay, not that another device committed the change. The UI separates three states: saved on this device, received by the relay, and confirmed on another device.

Authoritative connections use WAL with `synchronous=FULL`, because WAL with `NORMAL` can lose committed transactions on power failure. See [SQLite synchronous](https://www.sqlite.org/pragma.html#pragma_synchronous).

### Conflict semantics

Valid concurrent operations converge in any delivery order. Rejecting whichever operation arrives second is not enough.

- Independent fields merge. Concurrent values for one scalar keep alternatives, a deterministic displayed value, and a visible resolution action.
- Calendar start, end, timezone, and recurrence form one coupled value. A conflict suspends automatic occurrence activation until it is resolved. Reminders and Android alarms follow the winning value.
- A background Android sync pass runs without the app. Reminders, Android alarms, and Guardian rules that it changes refresh when the app next opens. Until then, Guardian keeps enforcing the rules it last applied.
- Notes and project placement use stable identities, a parent reference, and an order key per row. The engine repairs cycles and too-deep rows deterministically ([Trees and acyclic edge sets](../algorithms/sync/README.md#trees-and-acyclic-edge-sets)). It does not use a replicated move log, which every replica would have to undo and replay in one order.
- Deletion creates tombstones. Concurrent edits stay recoverable in Trash or conflict recovery. Old operations never silently restore deleted content.
- A table may declare a retention rule, so selected rows outlive their tombstone while their parent is shown. A project's managed working folder works this way. The rule is a pure read of merge state, so replicas agree without sealing a repair.
- Database property type changes keep incompatible values for resolution.
- History restore writes a safety version and new operations against the current state. It never rewinds causal history.
- Cross-feature actions, such as task scheduling, form one operation group.
- Scheduled messages and other executable jobs have one execution device and stable execution receipts. Receiving their records never executes them. A scheduled message from a peer posts like a local one, and fails with nothing posted when its request disagrees with its row.
- Work assignments that a peer queues for this device start without a local acceptance when the agent can run here. The reason: a vault syncs one person's devices, so a peer's write is the user's own. Removing the device is the mitigation for a lost device. Sharing a vault with other people must first restore a local consent. Synced narrowing still stops queued work ([Chat security](security/chat.md#revocation)).

### Notes editing

Notes writes replace complete block payloads. A block's text replicates as one surfaced value, so concurrent edits to one block's text are a conflict, not a character merge. An open page reloads received changes around held local edits. It rebases an edit when at most one side changed the block's text, or when both sides changed separate words. Otherwise it offers the choices in [Editor](../features/notes/editor.md#persistence).

Local undo never replays remote changes. Writer IDs are unique across installations, restored copies, and windows. Character-level merging is deferred.

### Keys and enrollment

Both enrolling devices show a verification code, and the existing device confirms before it releases vault keys ([Enrollment](sync/enrollment.md)). The cryptography:

- Direct connections use TLS 1.3 with pinned device identity.
- Operations are signed.
- Relay records and asset chunks use XChaCha20-Poly1305.
- Space key distribution uses HPKE with X25519 and HKDF-SHA256.
- Secrets live in native credential storage or under Android Keystore wrapping.

[HPKE](https://www.rfc-editor.org/rfc/rfc9180.html) alone gives no authorization, replay protection, or downgrade protection, so the composition needs its own review. It has had no external review.

Mutual TLS with pinned device certificates is the confidentiality boundary for direct links over any allowed private or overlay range. Operation signatures give integrity and authenticity, not secrecy. Record encryption applies only on the relay, the one intermediary that stores records without keys. That includes the relay beside an anchor. An always-on anchor is a member that holds the keys and stores the vault in plaintext.

[Authority](sync/authority.md) owns enrollment, removal, key rotation, and the recovery kit. A removal rejects new operations from the removed device but cannot erase copies that the device already holds.

### Settings and Android delivery

Settings shows these items:

- Your devices with their roles, and the anchor. On the coordinator, each device's last acknowledgement.
- Connection method, last successful sync, pending and unconfirmed changes, conflicts, recovery entries, late changes, and the recovery kit.
- Pause, retry, quarantine, removal, and reset controls.
- Relay delivery counts while the space uses a relay, and the server with its setup and removal, and whether an anchor server delivers to other people.

Unavailable assets and the same controls during onboarding are planned. [Replication](sync/replication.md) owns the implemented controls.

The sync status names the network class (local or overlay) and the coordinator address last reached. It also names the degraded reasons the device can detect:

- Android background and standby restrictions.
- A connection refused because local network access is denied.
- A Linux firewall that blocks the coordinator listener or a member listener.
- On an enrolled desktop whose browse found nothing, a firewall that may block discovery.

Settings shows each reason with its recovery action where the app has one. A blocked listener is left to the Local network access switch, which owns that grant.

Android background sync follows these rules:

- It uses WorkManager only, never a foreground service.
- Background passes dial and never listen. Only the visible app serves other members.
- Views that a background pass changed reload when the app returns to the foreground.
- A LAN pass runs only while the vault has other devices and the network has a Wi-Fi, Ethernet, or VPN transport. Cellular alone cannot reach a LAN coordinator.
- While the space uses a relay, relay passes run on any connected network: periodically, after a network change, and when the app goes to the background with pending changes.
- User background restriction and the restricted standby bucket show as degraded connectivity, with a link to battery settings. Battery optimization alone does not, because WorkManager still runs in Doze maintenance windows.
- Background service availability never establishes focus or idle activity.

## Delivery and acceptance

Every milestone still needs physical multi-device acceptance on desktop and Android. The table lists the other remaining work.

| Milestone | Status | Remaining work |
| --- | --- | --- |
| Focus correctness and contracts | Partial | Physical acceptance of Focus control between devices; each device executes its own runs |
| Durable mutation and storage boundaries | Partial | Scoped preferences and capture coverage for the remaining domains |
| Concurrent secure local sync | Partial | Typed bootstrap |
| Device enrollment and snapshot bootstrap, with every device writing every synced domain and no vault owner | Implemented | Checkpoints from compacted history (anchor-signed) are planned |
| Acknowledgements, stability, dormancy, operation body compaction, managed asset collection, and the vault lock | Implemented | Release-profile budget measurements |
| Concurrent replication of Quick notes, portable preferences and the profile picture, user themes, contacts, the Music library, Projects, Focus history and device activity, and Chat organizational content | Implemented | None beyond acceptance |
| Anchored authority and LAN peer exchange | Implemented | None beyond acceptance |
| Concurrent replication of Calendar | Implemented | Android reminder rescheduling |
| Concurrent replication of distraction rules, usage totals, block history, and phone app lists | Implemented | The first Android build of the Guardian export |
| Connectivity: address refresh, DNS-SD discovery, overlay networks, firewall scopes, and Android background sync | Implemented | The first Android build of the background sync module |
| Concurrent replication of the Notes structure, databases, comments, suggestions, and assets | Implemented | Text merging is planned |
| Encrypted backups | Implemented | None beyond acceptance |
| Delivery beyond the LAN | Implemented | Acceptance of the relay and the always-on anchor, including the budgets that need a real network, an arm64 server, and Android ([results](../performance/results.md#sync-server)) |

Required tests cover these cases:

- Reordered, duplicated, delayed, and interrupted delivery.
- Text and tree convergence.
- Deletion, undo, and history restore.
- Crashes at persistence and acknowledgement boundaries.
- Full disks, corrupt staging, and missing assets.
- Invalid identity, signatures, invitation replay, revocation, key epochs, payload bounds, and protocol versions.
- Anchor handover failure and expired commands.
- Duplicate jobs.
- Long-offline replicas, compaction, restored backups, and cloned writers.

Queues and caches stay bounded. Pairing, key lifecycle, native bridges, and remote capabilities need a security review. [Sync security reviews](security/network-and-privacy.md#sync-security-reviews) summarizes the internal reviews and their open follow-ups. The relay cryptography has had no external review. Physical acceptance covers sleep, force-stop, reboot, permissions, manufacturer restrictions, clock changes, and disconnected use.
