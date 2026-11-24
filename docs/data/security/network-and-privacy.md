# Network and privacy

Ganbaru has no analytics, advertising, telemetry, crash-reporting, or behavioral-tracking service. It sends no calendar, focus, Notes, project, browsing-control, or Chat data to project-operated infrastructure. Offline use is a first-class mode, and every network-capable feature is explicit, bounded, and attributable to a user choice or configured integration.

## Current network surfaces

Current code uses the network only for these feature-owned purposes:

- Update checks: the desktop updater and, on Android, the GitHub releases API.
- User-selected coding-agent providers, whose native processes contact their configured service.
- Chat hosted source control: GitHub, GitLab, and Azure DevOps through their user-installed CLIs, and Bitbucket through its API with a stored credential.
- YouTube playback, metadata, and thumbnails for the Music player. Metadata and thumbnail lookups share one client per purpose, refuse redirects, time out, run under a global concurrency bound, and abandon a response body as soon as it exceeds its size cap instead of buffering it.
- User-initiated Notion API import and remote project-icon import from a user-supplied URL. Project icon requests use HTTPS only: an `http` URL, typed or reached by redirect, is upgraded to `https` before any request, so the icon never travels in plain text.
- Chat browser previews and URLs explicitly opened by the user.
- Local LAN device linking and snapshot bootstrap, with pinned certificates and mutual TLS (see [Synchronization](../sync.md)). The desktop listener binds the IPv4 and IPv6 wildcard addresses and drops every peer outside the local network ranges below right after accept, before the connection budget, TLS, or any read. Invitations and contact cards name one reportable local address: the IPv4 source of the default route, otherwise another private or overlay IPv4 address, otherwise an IPv6 unique local address. A desktop starts the listener at launch only when it has linked devices, a copy in flight, or a person identity whose handed-out card may name it; otherwise it starts when the user creates a linking invitation, shows or regenerates their contact card, or sends a contact request. The listener bounds connections before they cost work: connections without a linked, unrevoked device certificate share a small global budget and a smaller budget per IPv4 address or IPv6 /64, linked devices draw from a separate budget so a flood from one host cannot lock them out, frames before authentication are capped at 16 KiB, handshakes and idle reads time out, and transient accept errors back off instead of stopping the listener. A linked device refused for a full budget sees a retryable busy error. The device that sends a snapshot is not trusted with its authorization log: the receiver admits every record again against the charter it pinned (see [Carry-forward across replacement](../sync.md#carry-forward-across-replacement)).
- Concurrent sync of the [replicated domains](../sync.md#implemented-concurrent-replication) on the same listener. Every sync request is answered only after the peer is authenticated as an enrolled device of the vault it names; a hub stores and serves operations and accepts a new writer only when its certificate names the authenticated device. Requests carry the vault and device identifiers, version vectors, operation hashes, signed operations that contain values of replicated tables with the writer certificates, authorization records, and the bytes of managed assets of the registered classes that those operations reference; no other vault data travels this way. Asset bytes move only between linked devices over these links, never to a third party. Operations are signed but not separately encrypted, so the mutual TLS link is their only confidentiality protection.
- LAN peer exchange between members (see [Exchange](../sync.md#exchange)). A linked member desktop listens on the coordinator port while sync runs, with the same local network admission, connection budgets, and timeouts as the coordinator listener. It requires a client certificate and accepts only the fingerprints of devices the local selected authorization log enrolled and did not remove and that this installation did not quarantine; anything but a sync request or a Chat live read, including pairing, handoff, and contact requests, is refused with a typed code. Only the listener of the device the log names as anchor answers an authorization proposal, and no member listener answers a forward request. The handshake is configured from an admission read at most 5 seconds earlier, and every authenticated connection is checked against a fresh read before its request is answered. The listener stops when sync stops in the active vault. A linked phone listens only while the app is in the foreground, on IPv4 only, and stops when the app is hidden; background passes never listen. On Linux the listener admits nothing on a network until its firewall rule is confirmed. Members dial each other only at reported local network endpoints, pinned to the certificate the log recorded for that device, and the peer book of those endpoints stays device-local; reported observation times are clamped to their receipt, so a member cannot evict endpoints with future times.
- Chat live reads from a linked phone to the desktop that executes a work assignment (see [Exchange](../sync.md#exchange)), only while the reply thread is open in the foreground. The phone dials only the coordinator or member endpoints it already knows for that device, pinned to its enrolled certificate, and never a server; each answer is at most 600 KiB, and a wait is held at most 12 seconds.
- Contact requests and status polls on the same LAN listener. With enrollment requests, which must carry the invitation secret and link nothing until the coordinator user approves the matching code (see [Synchronization](../sync.md)), they are the only inbound messages accepted without a client certificate (see [Contacts and contact requests](../sync.md#contacts-and-contact-requests)); an enrollment request that presents a client certificate is refused. The surface is bounded: a card is at most 512 bytes and must carry a valid signature before anything is written, the recipient card nonce is compared in constant time, status polls are signed and rejected outside a five-minute window, pending received requests are capped at 64 with the oldest deleted first, accepted, declined, and expired requests are kept for 30 days and at most 512 at once, only pending requests are listed, and a blocked requester receives the same response as an accepted one, no sooner: every handled contact request is answered at least 250 ms after it arrives, so the skipped database write cannot reveal a block through timing. Contact messages are handled by a bounded worker apart from the coordinator actor, so they cannot delay handoff or sync; each source address (IPv4 host or IPv6 /64) spends a budget of 16 messages refilled at one per second, and a source past its budget or a full worker queue gets a retryable `recipient_busy` answer. Unauthenticated handling reads the identity row; the person key is loaded from the operating-system keyring only to answer an accepted status poll with the signed recipient card. Outbound, the requester connects only to the endpoint and certificate fingerprint named in the card it was handed.
- LAN discovery of the coordinator and of member listeners over DNS-SD on multicast DNS (UDP 5353). The desktop coordinator advertises `_ganbaru._tcp` while its listener runs and the active vault has a linked device, and a linked member desktop advertises the same way while its member listener runs; a linked desktop browses for the coordinator for at most 3 seconds, at most once a minute, and only after every known coordinator endpoint failed, and for the other members at most once a minute before a peer exchange pass. An Android background pass that reached no endpoint browses through the system `NsdManager` for at most 3 seconds and resolves only the expected instance names; Android never advertises. An advertisement carries the listener port, at most eight reportable addresses (never loopback or IPv6 link-local), the TXT record `v=1`, a host name taken from the member tag, so it changes every hour with the tag, and an instance name that is an HMAC-SHA256 member tag over the vault's current discovery key, the advertising device's certificate fingerprint, and the current hour. The key travels only inside the authorization log, and each removal replaces it; browsers also accept the replaced key for 24 hours. Browsers accept only the names expected for the previous, current, and next hour. A non-member that only listens learns that a Ganbaru sync listener runs on the network, its port, and its LAN addresses, but not the device name, the vault, or the certificate, and cannot link one hour's advertisement to the next from the advertisements. A LAN host that connects to the listener receives its TLS certificate, which names no device, vault, or person but stays the same, so it can link the listener across hours and networks. The responder never answers on loopback and does not run in the root firewall helper.
- Outgoing linking and contact connections dial only local network addresses, because invitations and cards arrive as untrusted QR codes or text, and the same ranges govern listener admission, the addresses a coordinator reports, and the discovered addresses a linked device dials: private IPv4, IPv4 link-local, the `100.64.0.0/10` overlay range used by Tailscale and carrier-grade NAT, IPv6 unique local and link-local, and global IPv6 inside the /64 of the source address this device would use to reach it (for an inbound peer, the /64 of the address the connection arrived on). Loopback is dialed and admitted only by development builds. Public, documentation, multicast, broadcast, and unspecified addresses are refused before any packet is sent, and invitations carrying them fail validation.
- Connections to a self-hosted [server](../../platforms/server/README.md) (TCP 43823 by default). These are the one exception to local-only dialing, and they occur in three cases, each over TLS 1.3 pinned to the fingerprint in the setup code: a linked device dials the endpoints the selected server configuration names; a desktop adding a server dials the endpoints in the pasted setup code before any server configuration exists; and a desktop or phone joining or recovering through an anchor server dials the endpoints in its setup code before it has the vault, from any network. These endpoints may be public. Release builds refuse loopback server addresses. Every other new device links on the local network.
- The Chrome extension's native-messaging connection, which is local and not a remote service.

Each adapter owns its allowed schemes, origins, redirects, response bounds, timeouts, and credential handling. There is no generic command that fetches an arbitrary URL with application credentials.

Provider network behavior follows the selected provider and its own policy. Ganbaru constrains the process, workspace, environment, host tools, and context it supplies, but cannot promise that an external provider does not retain submitted content. The UI must make provider choice and data transfer understandable.

## Planned network surfaces

Not implemented:

- A hosted or local BYOK chat widget separate from coding-agent Chat.
- A separately authorized external MCP service.
- A `ganbaru` CLI with external integration commands.

Their security requirements are design constraints. Documentation must not describe their proposed endpoints as current traffic.

## No hidden telemetry

Logs, diagnostics, and benchmark results stay local unless the user explicitly exports or copies them. Update and icon requests carry no unrelated vault content.

Do not add analytics SDKs, remote feature flags, session replay, tracking pixels, or automatic diagnostic uploads. A future optional diagnostic submission would need a separate design with preview, redaction, explicit consent, and a stated recipient.

## URL and request rules

Network adapters validate:

- Scheme and hostname allowlist.
- Redirect destination and count.
- Credentials embedded in URLs.
- Loopback, private, link-local, multicast, and unspecified addresses.
- Request and response size.
- Content type and parser limits.
- Connect, header, body, and inactivity deadlines.
- Secret placement in headers, query strings, logs, and errors.

An origin permitted by CSP is not automatically permitted by a Rust adapter, and an opener allowlist does not grant fetch authority.

Activated Notes hyperlinks use a feature-owned native command on desktop and Android. It applies the rich-text URL bounds, allows only HTTP, HTTPS, and validated email links, and rejects embedded credentials before opening the system handler. Opening a hyperlink does not fetch its content through the app or widen the opener allowlist.

## Local data encryption

The vault and SQLite database are not application-encrypted. Ganbaru relies on operating-system account isolation and full-disk encryption such as LUKS, BitLocker, or FileVault. Backup files leave that protection, so they are encrypted and open only with the space key or the recovery kit (see [backups](../sync.md#bootstrap-assets-backup-and-compaction)). Encryption gives confidentiality, not origin: the recovery public key is not secret, so a file the kit opens may have been written by anyone. Restore grants a backup file content, never authority, and places it in place only when its charter and full recovery public keys match the active vault; anything else becomes an independent copy that cannot act on the live space. Snapshot and backup archives are rewritten after device-local rows are cleared, so their database holds no freed page of those rows. An always-on anchor stores the same unencrypted vault on its server, so whoever controls that machine can read it.

Why: this keeps user files accessible to ordinary backup and editing tools and avoids a second fragile key-recovery system. The cost is that malware running as the same user can read the vault, and documentation must state that limitation honestly.

Secrets are different. Provider credentials live behind operating-system credential references and are materialized only at the native operation that needs them. They never belong in preference files, the vault database, provider DTOs, diagnostics, or exports.

Each installation holds one device root secret per vault and derives the writer key and the admin key of each space from it, so a writer key signs for one space only and neither key is stored. Desktop stores the root secret in the operating-system keyring; Android stores it in an app-private file sealed under a non-exportable Android Keystore key, like the person key (see [Synchronization](../sync.md)). Neither location is inside the vault, so the root secret and the keys it derives never enter snapshots, backups, or device transfers. A restored or copied database is detected and gets a new writer instead of reusing an old key's sequence.

Sync device keys and device encryption keys follow the same per-installation, per-vault rule and are never copied between devices; an admin key grants nothing until the authorization log names it, only desktops and servers offer theirs, and an always-on anchor derives its own and never receives another device's admin key or the person key. Plaintext space epoch keys exist only in memory; the vault stores them only sealed to a device or recovery encryption key or wrapped by the next epoch key. The recovery seed, which derives the recovery admin key that can promote a desktop to admin, stays in the desktop keyring only until the user confirms saving the recovery kit, then is deleted, so afterwards only the kit the user keeps can sign with it. Until then Settings shows the kit code again, and confirming there that the kit is saved deletes the seed. Using the kit derives the key in memory for one proposal, or for the forced handover and promotion it seals when the anchor is lost, and never stores it; no debug output shows a kit code. A recovery-signed handover may name any live enrolled desktop, so a kit code lets whoever holds it take the anchor on an enrolled computer without an existing admin. A fresh setup code from an anchor server is enough to join its vault as an admin desktop, because the server signs that enrollment with its own admin key; printing one takes a shell on the server, which already reads the whole vault, so it grants nothing that machine does not already have. A joined desktop never receives the person key.

The device linking TLS key follows the same rule. Desktop moves it from the private pairing state file into the operating-system keyring the first time linking needs it, and keeps it in the private file only when no keyring accepts it, so keyring-less Linux desktops can still link. Android keeps it in an app-private file sealed under a non-exportable Android Keystore key. A key that disappears from the keyring is never silently replaced while peers pin this device, because a new certificate would break every link; the device reports the problem and is relinked by the user.

## Relay encryption

**Implemented in source.** Records and asset chunks that pass through a relay are end-to-end encrypted in addition to TLS. The composition uses pinned TLS 1.3, XChaCha20-Poly1305 records, and HPKE with X25519 and HKDF-SHA256 for space keys, on top of the signed authorization log and the recovery kit, with key rotation on removal. It has had no external review, and a dependency audit is not a protocol security review. [Sync encryption](../../architecture/decisions/sync-encryption.md) owns the design.

The relay never receives record content, asset content, or a key it can open. It does observe metadata, and no padding reduces it:

- Connection addresses and timing, and the size of records and chunks.
- Routing fields in the clear: space id, writer id, sequence, key epoch, asset id, and asset chunk index and count. It holds no device identity for a connection.
- Whole authorization records for key epochs, which it receives as plain signed bytes, because members that lag behind fetch them before they can open anything. Each one shows the anchor device id, the author admin public key, the creation time, and the revision. A device id carries no name but encodes when the app first created it, so it reveals an install time. The key material, `wrapped_previous` included, stays sealed, but each record lists its recipients by opaque key id. An id stays the same for a device across epochs, so the relay can count recipients, the recovery key among them, and compare epochs to see when a device joined or was removed, without learning which device it is.
- The admin public keys of the space, which it checks to accept admin commands.

Relay credentials of old epochs never expire, because a member offline across a rotation catches up through them. A removed device that kept one keeps pulling the records sealed under that epoch, including ones members push before they learn the rotation, and keeps seeing key epoch records and when traffic arrives through waits. The relay refuses such a session the space state, so it does not see writer ranges, usage, or the admin set.

A removed or demoted admin keeps relay admin authority until a live admin device next completes a relay pass after learning the change, because only the devices hold the chain. That pass removes the key whether or not its pull drained the relay. Until then the key can run any relay admin command: it can remove honest admin keys, remove the space from the relay, or repair the relay epoch back to one it holds, so lagging members that trust the relay seal new records under an epoch the removed device can open.

An always-on anchor is outside this boundary, because it is a member that holds the keys and reads the whole vault. Revocation prevents future operations and key distribution but cannot erase plaintext already on an offline device or external provider. See [Synchronization](../sync.md).

## Sync security reviews

By maintainer decision, internal reviews replaced an external review for anchored authority and LAN peer exchange. They covered formats and wire encoding, device, admin, and recovery keys with Android Keystore wrapping, chain selection with the record store admission gate, exclusion and late changes, the member listener, and each round of record exchange changes. Every critical, high, and medium finding they rated as a blocker was fixed before the work landed.

The member listener holds against unauthenticated LAN peers, removed, held, or quarantined devices, and endpoint redirection: every connection needs a pinned client certificate of a device the selected log enrolled and this installation did not quarantine, a removed device completes the handshake but is served record exchange only, a held device receives no snapshot copy, person key, or managed asset, and every dial is pinned to the certificate the log recorded. An admitted member can degrade availability, within 16 authenticated connections per source address, and report false endpoints, which other members try only after the endpoints they observed themselves; it cannot read anything it is not already sent or redirect another member's dials. Authorization records, the only traffic removed and held devices receive, are bounded per link and by the storage backstop rather than refused, so a former admin can exhaust storage but not take authority; a writer carries records only when its certificate names the anchor device's enrolled key. Removed and held devices learn the discovery keys those records carry. Fork evidence travels with those records, but every replica stores and serves it as signed headers without operation bodies, so it exposes table ids, row keys, group masks, and value hashes, never row values.

Accepted by design: a recovery kit is a full admin key, the Android Keystore keys need no user authentication, the anchor or the kit can set a new recovery key, and Reset sync state keeps this installation's device key and root secret, so it is not a compromise remedy. Residual anchor risks are owned by [anchor handover](../sync.md#writers): a compromised kit is total, a stolen anchor whose kit is lost needs the space founded again, a stolen admin desktop can force a handover until its removal is stored, and losing the printed kit loses kit recovery and rotation for good.

Open follow-ups, rated medium or low and deferred:

- Any LAN host that connects receives the member's TLS certificate, which names no device or vault but stays the same, so a listener stays linkable across hourly discovery tags until a membership proof precedes the server certificate. Identities created before that change keep a device id in their certificate name until relinked.
- Record exchange holds unpaired fork evidence per peer and stream, up to about 288 MiB across 96 pinned peers with no total cap; a busy push charges held halves to the sender again; a page that carries two fork pairs of one writer keeps only the lower; and the kit slot lookup runs one query per bound carrier on every page.
- The record store has no byte budget per space for writers of unselected chains, and a removed device can mint up to 64 unnamed writers that each keep up to 1,024 entries.
- A grindable yield priority and a kit enrollment that binds a stolen enrollee key once per instance stay within their slot bounds.
- Wanted record rotation and backoff reset on restart, refetch hashes can be planted, and the proposal set is cloned per fork, which costs forks times chain length.
- A long-running coordinator stream, such as a bundle download, is not checked again after a removal.
- Restoring a late change from an admin that is not the anchor may count the anchor's restated value as a newer edit, and released anchor marks are not kept across a vault restore.
- Free disk space for the storage backstop is read only on Linux and Android; other targets rely on the byte and envelope bounds.
- A flood of unauthenticated connections to an anchor server from many addresses can fill the share of its budget open to unknown sources, which delays enrolled devices on addresses the anchor has not seen recently, joins, kit recovery, and new setups until it stops; addresses that recently authenticated keep a reserved share (see [Synchronization](../sync.md)).

## Data minimization

Every request carries the smallest data its feature needs:

- Update checks include no vault identity or activity history.
- Provider prompts include only explicitly selected and authorized context.
- Media requests include no Notes, calendar, or project data.
- Icon imports send only the user-supplied URL.
- Future availability sharing uses coarse user-approved capacity, not raw Pomodoro or idle history.

Derived data stays sensitive. A summary, embedding, screenshot, or search result can reveal the same information as its source and follows the same authorization and transfer policy.

## External content

Remote images, media metadata, HTML, Markdown, JSON, XML, provider events, and downloaded files are untrusted and are parsed by the narrowest feature adapter with bounds. Remote content cannot choose a local path, execute a command, access credentials, or create an organizational grant.

## User disclosure

Before a feature sends personal or repository content to an external service, the product should identify the provider, purpose, selected context, and material privacy consequence. Persistent background access requires a clear setting and a way to disable it. Disabling an integration stops new requests and cleans up local credentials according to its retention contract; it cannot recall data already sent.
