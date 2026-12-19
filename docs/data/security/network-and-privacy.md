# Network and privacy

Ganbaru has no analytics, advertising, telemetry, crash-reporting, or behavioral-tracking service. It sends no Calendar, Focus, Notes, project, browsing-control, or Chat data to project-operated infrastructure. Offline use is a first-class mode. Every network-capable feature is explicit, bounded, and comes from a user choice or a configured integration. This page owns the network surfaces and their bounds, local and relay encryption, and the sync security reviews.

## Current network surfaces

Current code uses the network only for these feature-owned purposes:

- Update checks: the desktop updater and, on Android, the GitHub releases API. A direct APK update that the user starts downloads the release's `SHA256SUMS`, its signature, and the universal APK from GitHub release downloads.
- User-selected coding-agent providers. Their native processes contact their configured service.
- Chat hosted source control: GitHub, GitLab, and Azure DevOps through their user-installed CLIs, and Bitbucket through its API with a stored credential.
- YouTube playback, metadata, and thumbnails for the Music player.
- User-initiated Notion API import, and remote icon import from a user-supplied URL.
- Chat browser previews and URLs that the user opens explicitly.
- Sync on the local network: adding devices, concurrent sync, peer exchange, Chat live reads, contact requests, and discovery. The subsections below give their rules.
- Connections to a self-hosted [server](../../platforms/server/README.md), the one exception to local-only dialing.
- The Chrome extension's native-messaging connection. It is local, not a remote service.

YouTube metadata and thumbnail lookups share one client per purpose. They refuse redirects, time out, and run under a global concurrency bound. They abandon a response body as soon as it exceeds its size cap, instead of buffering it.

Icon requests use HTTPS only. An `http` URL, typed or reached by redirect, is upgraded to `https` before any request, so the icon never travels in plain text.

Each adapter owns its allowed schemes, origins, redirects, response bounds, timeouts, and credential handling. No generic command fetches an arbitrary URL with application credentials.

Provider network behavior follows the selected provider and its own policy. Ganbaru constrains the process, workspace, environment, host tools, and context it supplies. It cannot promise that an external provider does not keep submitted content. The UI must make provider choice and data transfer understandable.

### Local network address policy

Outgoing pairing and contact connections dial only local network addresses, because invitations and cards arrive as untrusted QR codes or text. The same ranges govern listener admission, the addresses a coordinator reports, and the discovered addresses an enrolled device dials:

- Private IPv4 and IPv4 link-local.
- The `100.64.0.0/10` overlay range, which Tailscale and carrier-grade NAT use.
- IPv6 unique local and link-local.
- Global IPv6 inside the /64 of the source address this device would use to reach it. For an inbound peer, this is the /64 of the address the connection arrived on.

Only development builds dial and admit loopback. Public, documentation, multicast, broadcast, and unspecified addresses are refused before any packet is sent. Invitations that carry them fail validation.

### Adding devices and the coordinator listener

Adding devices over the local LAN uses a snapshot bootstrap, pinned certificates, and mutual TLS ([Synchronization](../sync.md)).

- The desktop listener binds the IPv4 and IPv6 wildcard addresses. It drops every peer outside the local network ranges right after accept, before the connection budget, TLS, or any read.
- Invitations and contact cards name one reportable local address. This is the IPv4 source of the default route, otherwise another private or overlay IPv4 address, otherwise an IPv6 unique local address.
- A desktop starts the listener at launch only when it has enrolled devices, a copy in flight, or a person identity whose handed-out card may name it.
- Otherwise the listener starts when the user creates a pairing invitation, shows or regenerates their contact card, or sends a contact request.

The listener bounds connections before they cost work:

- Connections without an enrolled, unrevoked device certificate share a small global budget. They also share a smaller budget per IPv4 address or IPv6 /64.
- Enrolled devices draw from a separate budget, so a flood from one host cannot lock them out.
- Frames before authentication are capped at 16 KiB.
- Handshakes and idle reads time out.
- Transient accept errors back off instead of stopping the listener.
- An enrolled device refused for a full budget sees a retryable busy error.

The receiver does not trust the authorization log of the device that sends a snapshot. It admits every record again against the charter it pinned ([Carry-forward across replacement](../sync.md#carry-forward-across-replacement)).

### Concurrent sync

Concurrent sync of the [replicated domains](../sync.md#implemented-concurrent-replication) uses the same listener.

- The listener answers a sync request only after it authenticates the peer as an enrolled device. Per request, the selected log of the named space must also enroll that device.
- A hub stores and serves operations. It accepts a new writer only when the writer certificate names the authenticated device.
- Requests carry the space and device identifiers, version vectors, operation hashes, and authorization records.
- Requests also carry signed operations with values of replicated tables, their writer certificates, and the bytes of the managed assets of registered classes that those operations reference. No other vault data travels this way.
- Asset bytes move only between enrolled devices over these connections, never to a third party.
- Operations are signed but not separately encrypted. The mutual TLS link is their only confidentiality protection.

The [space handshake](../sync.md#space-handshake) hides spaces from peers outside them:

- A device names to a peer only the spaces whose selected log shows that peer.
- A peer answers only offered spaces that enroll the device. It refuses an unknown space and a space that never enrolled the device alike.
- A head digest is a truncated hash. It reveals only whether two devices hold the same selected log head and stored operations of a space.

### LAN peer exchange between members

An enrolled member desktop listens on the coordinator port while sync runs ([Exchange](../sync.md#exchange)). It uses the same local network admission, connection budgets, and timeouts as the coordinator listener.

- It requires a client certificate. It accepts only the fingerprints of devices that the local selected authorization log enrolled and did not remove, and that this installation did not quarantine.
- It refuses everything except a sync request or a Chat live read with a typed code. This includes pairing, enrollment, and contact requests.
- Only the listener of the device that the log names as anchor answers an authorization proposal. No member listener answers a forward request.
- The handshake uses an admission read at most 5 seconds old. Before it answers a request, the listener checks every authenticated connection against a fresh read.
- The listener stops when sync stops in the active vault.
- An enrolled phone listens only while the app is in the foreground, on IPv4 only. It stops when the app is hidden. Background passes never listen.
- On Linux the listener admits nothing on a network until its firewall rule is confirmed.
- Members dial each other only at reported local network endpoints, pinned to the certificate that the log recorded for that device.
- The peer book of those endpoints stays device-local. Reported observation times are clamped to their receipt, so a member cannot evict endpoints with future times.

The coordinator listener also serves other people's devices. It pins the certificates of the devices that a shared space's selected log enrolled and this installation did not quarantine. It answers their sync requests, checkpoints included, for those spaces alone, with the member listener's rules. The personal space and every other service still need an enrolled device. A person who joins a shared space can thus reach its anchor directly at the address the invitation names, without waiting for the relay.

### Chat live reads

An enrolled phone reads Chat live from the desktop that executes a work assignment ([Exchange](../sync.md#exchange)).

- The phone reads only while the reply thread is open in the foreground.
- It dials only the coordinator or member endpoints it already knows for that device, pinned to its enrolled certificate. It never dials a server.
- Each answer is at most 600 KiB. The desktop holds a wait for at most 12 seconds.

### Contact requests

Contact requests and status polls use the same LAN listener ([Contacts and contact requests](../sync.md#contacts-and-contact-requests)). They and enrollment requests are the only inbound messages accepted without a client certificate. An enrollment request must carry the invitation secret and links nothing until the coordinator user approves the matching code ([Synchronization](../sync.md)). The listener refuses an enrollment request that presents a client certificate.

The contact request surface has these bounds:

- A card is at most 512 bytes. It must carry a valid signature before anything is written.
- The recipient card nonce is compared in constant time.
- Status polls are signed. The listener rejects them outside a five-minute window.
- Pending received requests are capped at 64. The oldest from strangers is deleted first. A stranger never displaces a contact or someone this person sent a request.
- Accepted, declined, and expired requests are kept for 30 days, and at most 512 at once.
- Only pending requests are listed.
- A blocked requester receives the same response as an accepted one, and no sooner. Every handled contact request is answered at least 250 ms after it arrives, so the skipped database write cannot reveal a block through timing.
- A bounded worker, apart from the coordinator actor, handles contact messages, so they cannot delay enrollment or sync.
- Each source address (IPv4 host or IPv6 /64) spends a budget of 16 messages, refilled at one per second. A source past its budget, or a full worker queue, gets a retryable `recipient_busy` answer.
- Unauthenticated handling reads the identity row. The app loads the person key from the operating-system keyring only to answer an accepted status poll with the signed recipient card.

Outbound, the requester connects only to the endpoint and certificate fingerprint named in the card it was handed. On a desktop, when that endpoint does not answer, it connects to the relay that the card names.

### LAN discovery

The coordinator and member listeners are discovered over DNS-SD on multicast DNS (UDP 5353).

- The desktop coordinator advertises `_ganbaru._tcp` while its listener runs and the active vault has an enrolled device.
- An enrolled member desktop advertises the same way while its member listener runs.
- An enrolled desktop browses for the coordinator only after every known coordinator endpoint failed: for at most 3 seconds, at most once a minute.
- An enrolled desktop browses for the other members at most once a minute, before a peer exchange pass.
- An Android background pass that reached no endpoint browses through the system `NsdManager` for at most 3 seconds. It resolves only the expected instance names. Android never advertises.
- The responder never answers on loopback and does not run in the root firewall helper.

An advertisement carries these items:

- The listener port.
- At most eight reportable addresses, never loopback or IPv6 link-local.
- The TXT record `v=1`.
- An instance name: an HMAC-SHA256 member tag over the vault's current discovery key, the advertising device's certificate fingerprint, and the current hour.
- A host name taken from the member tag, so it changes every hour with the tag.

The discovery key travels only inside the authorization log, and each removal replaces it. Browsers also accept the replaced key for 24 hours. Browsers accept only the names expected for the previous, current, and next hour.

A non-member that only listens learns that a Ganbaru sync listener runs on the network, its port, and its LAN addresses. It does not learn the device name, the vault, or the certificate. It cannot link one hour's advertisement to the next from the advertisements. A LAN host that connects to the listener receives its TLS certificate. The certificate names no device, vault, or person, but it stays the same, so that host can link the listener across hours and networks.

### Server connections

Connections to a self-hosted [server](../../platforms/server/README.md) use TCP 43823 by default. They are the one exception to local-only dialing. Each uses TLS 1.3 pinned to the fingerprint in the setup code. They occur in three cases:

- An enrolled device dials the endpoints that the selected server configuration names.
- A desktop that adds a server dials the endpoints in the pasted setup code, before any server configuration exists.
- A desktop or phone that joins or recovers through an anchor server dials the endpoints in its setup code, before it has the vault, from any network.

These endpoints may be public. Release builds refuse loopback server addresses. Every other new device joins on the local network.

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

An origin that CSP permits is not automatically permitted by a Rust adapter. An opener allowlist does not grant fetch authority.

Activated Notes hyperlinks use a feature-owned native command on desktop and Android. The command applies the rich-text URL bounds and allows only HTTP, HTTPS, and validated email links. It rejects embedded credentials before it opens the system handler. Opening a hyperlink does not fetch its content through the app or widen the opener allowlist.

## Local data encryption

The application does not encrypt the vault or the SQLite database. Ganbaru relies on operating-system account isolation and full-disk encryption such as LUKS, BitLocker, or FileVault. An always-on anchor stores the same unencrypted vault on its server, so whoever controls that machine can read it.

Why: this keeps user files open to ordinary backup and editing tools, and avoids a second fragile key-recovery system. The cost is that malware that runs as the same user can read the vault. Documentation must state that limit honestly.

Backup files leave the disk protection, so they are encrypted ([backups](../sync.md#bootstrap-assets-backup-and-compaction)):

- Only the space key or the recovery kit opens a backup file.
- Encryption gives confidentiality, not origin. The recovery public key is not secret, so anyone may have written a file that the kit opens.
- Restore grants a backup file content, never authority. It puts the file in place only when its charter and full recovery public keys match the active vault.
- Any other backup becomes an independent copy that cannot act on the live space.
- Snapshot and backup archives are rewritten after device-local rows are cleared, so their database holds no freed page of those rows.

### Secrets and keys

Provider credentials live behind operating-system credential references. The app materializes them only at the native operation that needs them. They never belong in preference files, the vault database, provider DTOs, diagnostics, or exports.

Each installation holds one device root secret per vault. It derives the writer key and the admin key of each space from that secret, so a writer key signs for one space only and neither key is stored.

- Desktop stores the root secret in the operating-system keyring.
- Android stores it in an app-private file sealed under a non-exportable Android Keystore key, like the person key ([Synchronization](../sync.md)).
- Neither location is inside the vault. The root secret and its derived keys never enter snapshots, backups, or device transfers.
- The app detects a restored or copied database and gives it a new writer, instead of reusing the sequence of an old key.

Sync device keys and device encryption keys follow the same rule: one per installation and vault, never copied between devices.

- An admin key grants nothing until the authorization log names it. Only desktops and servers offer theirs.
- An always-on anchor derives its own keys. It never receives another device's admin key or the person key.
- Plaintext space epoch keys exist only in memory. The vault stores them only sealed to a device or recovery encryption key, or wrapped by the next epoch key.
- A joined desktop never receives the person key.

The recovery seed derives the recovery admin key, which can promote a desktop to admin.

- The seed stays in the desktop keyring only until the user confirms that they saved the recovery kit. The app then deletes it, so afterwards only the kit the user keeps can sign with it.
- Until then, Settings shows the kit code again. Confirming there that the kit is saved deletes the seed.
- Using the kit derives the key in memory, never stored. It serves one proposal, or the forced handover and promotion that the kit seals when the anchor is lost.
- No debug output shows a kit code.
- A recovery-signed handover may name any live enrolled desktop. A kit code thus lets its holder take the anchor on an enrolled computer without an existing admin.

A fresh setup code from an anchor server is enough to join its vault as an admin desktop, because the server signs that enrollment with its own admin key. Printing a code takes a shell on the server, which already reads the whole vault. The code therefore grants nothing that machine does not already have.

The device pairing TLS key follows the same per-installation rule.

- Desktop moves it from the private pairing state file into the operating-system keyring the first time pairing needs it.
- Desktop keeps it in the private file only when no keyring accepts it, so Linux desktops without a keyring can still link.
- Android keeps it in an app-private file sealed under a non-exportable Android Keystore key.
- A key that disappears from the keyring is never silently replaced while peers pin this device, or while a vault's space names it beside anyone else. A new certificate is a new device id, which would break every pairing and membership.
- Instead the device reports the problem. The user removes it from sync, resets sync, restarts, and adds it again. [Sync](../sync.md) owns the exact rule.

## Relay encryption

**Implemented in source.** Records and asset chunks that pass through a relay are encrypted end to end, in addition to TLS. The design uses pinned TLS 1.3, XChaCha20-Poly1305 records, and HPKE with X25519 and HKDF-SHA256 for space keys. It builds on the signed authorization log and the recovery kit, and rotates keys on removal. It has had no external review, and a dependency audit is not a protocol security review. [Sync encryption](../../architecture/decisions/sync-encryption.md) owns the design.

The relay never receives record content, asset content, or a key it can open. It does observe metadata, and no padding reduces it:

- Connection addresses and timing, and the size of records and chunks.
- Routing fields in the clear: space id, writer id, sequence, key epoch, asset id, and asset chunk index and count. It holds no device identity for a connection.
- The number, sizes, key epochs, arrival order, and opaque ids of the sealed authorization records, and which admin key uploaded them. An id is an HMAC under a subkey of the epoch 1 key, so the relay cannot match a record it holds sealed to one it knows in the clear.
- The number, sizes, key epochs, arrival order, and opaque ids of the sealed proposals. Also either the admin key that signed a deposit or a salted tag of its source address. The id has the same construction under another subkey, so repeated deposits of one proposal match each other and nothing else. A joining device's head request is one of these sealed proposals.
- The number, sizes, key epoch, order, and opaque ids of the sealed log heads, which admin key stored each, and which connection fetches which id. An id is an HMAC over the device and the nonce it drew, so it names neither.
- Whole authorization records for key epochs, as plain signed bytes, because members that lag behind fetch them before they can open anything. The next paragraph lists what they show.
- The admin public keys of the space, which it checks to accept admin commands. Each shared space has its own relay space, epochs, and access keys. But a shared charter names the admin key of its parent personal space. A relay that holds several spaces of one vault thus sees the same admin key in each and can tell they belong together. The recipient key ids of a device also repeat across those spaces.
- Which space claimed which, when an admin adds a space without a setup code. The relay stores that link to share one quota and one claim limit. It never sees a person key.

Each key epoch record shows the anchor device id, the author admin public key, the creation time, and the revision. A device id carries no name or install time. It is a truncated hash of the device's TLS certificate fingerprint, so whoever knows the certificate can recognize it. The key material, `wrapped_previous` included, stays sealed. Each record lists its recipients by opaque key id. An id stays the same for a device across epochs. The relay can thus count recipients, the recovery key among them, and compare epochs to see when a device joined or was removed. It does not learn which device it is.

### Removal on the relay

A removal cuts the relay once the anchor registers the new epoch there.

- From then on, a credential of an older epoch reads, lists, probes, and writes no lane. This holds whatever epoch a record was sealed under, and whether its session was already open.
- For 30 days, unless the server sets another window, the old credential can still authenticate and fetch the one key epoch record after its own. A member offline across the rotation catches up through it.
- The removed device opens nothing in that record. It sees its size, opaque recipient ids, and time. A wait it had open ends once.
- After the window, the relay refuses the credential.
- An admin command can end the window early, but nothing in the app sends it.

Before the registration, a device that stored the removal seals nothing for the relay. It checks its committed state in the read of every operation page, before every asset and checkpoint chunk, and as it seals every record, proposal, and head. Content it read before the removal committed may still go out under the old epoch. That content is not new to a device that was a member when it was written. A device that has not learned the removal keeps pushing under the old epoch until the registration. This includes an anchor that does not know it was replaced.

### Epoch repair

Only the device that the verified chain names as anchor moves a relay back from an epoch it cannot explain. It does so only with no removal pending. Any other device may lag behind the rotation and would restore the removed device's credential.

- The anchor first retires the admin keys its chain took away.
- It then takes the relay's epochs at its authorization epoch. The relay grants them to no lower authorization epoch while the holder's key is in the admin set, so it refuses an anchor that a later one replaced.
- The pass that moves the relay back pushes nothing.
- The anchor replaces a wrong key epoch record in place. No device registers an epoch past a record that is not its chain's.
- Every other device stops, pushes nothing, and reports that it waits for the anchor.

### Known relay limits

These outcomes stay possible:

- A current member can always pass on content or keys.
- A current member that registers the next epoch falsely stops the relay until the anchor's next pass.
- A current admin can lock the space out, by removing the honest admin keys or by taking the epochs with a higher authorization epoch.
- After a demoted admin held the epochs, a false record whose chain nobody stored lasts until the anchor holds them again or seals its next rotation.
- A wrong access key at an epoch below the current one leaves the devices behind it to a direct link.
- Anyone who knows an admin public key of a space learns whether an admin counter is stale.
- After a forced handover, members register nothing until the new anchor's first relay pass.
- Anyone can tell the current epoch number from refusals.
- A server restored from a backup serves the epoch it held then, until an up-to-date pass registers the newer one again.
- A server clock that jumps forward closes windows early.
- A member away past the window needs a direct connection. A removed device learns of its removal over one.

A removed or demoted admin keeps relay admin authority until a live admin device learns the change and next completes a relay pass. Only the devices hold the chain. That pass removes the key whether or not its pull drained the relay. Until then, the key can run any relay admin command:

- Remove honest admin keys.
- Remove the space from the relay.
- Take the relay's epochs.
- Repair the relay epoch back to one it holds. Members that have not learned the removal then seal new records under an epoch the removed device can open.

The anchor retires the key before it looks at the epoch. A demoted admin that moved the relay first therefore delays the space but does not keep the anchor out. In a space claimed with a setup code, the key can also claim further spaces, up to the claim limit. Those spaces stay after the key is removed. The first such claim lowers the limit of that space to half of its quota. The relay then trims its oldest data above that limit, until the last claimed space is removed.

Members of a shared space, read-only ones included, can fill it on the relay, because the relay checks only the access key. That never trims the vault that claimed the space. It can trim another shared space of the same claimant when that one is the larger.

An always-on anchor is outside this boundary, because it is a member that holds the keys and reads the whole vault. Revocation prevents future operations and key distribution. It cannot erase plaintext already on an offline device or external provider. See [Synchronization](../sync.md).

### Relay mailboxes

**Implemented in source; the desktop polls the mailbox.** A relay can also hold contact mailboxes. A desktop creates one under Settings > Contacts > Invitations.

- The person creates the mailbox with an owner key derived from the person secret.
- The creation also needs a relay setup code, or, on the relay their vault uses, a vault admin key signature under the `ganbaru-sync/relay-mailbox-claim/v1` domain. That signature tells the relay which vault created which mailbox.
- Anyone who holds the address can deposit into the mailbox. Only the owner key polls, acknowledges, and removes.
- Each message is sealed with HPKE to the recipient's encryption key. The sender's person key signs it inside the seal, so the relay cannot read it or learn who sent it.

The relay is untrusted. It sees the mailbox id and the size, timing, and source address of each deposit. The owner's polling address can link the mailbox to the spaces that address syncs.

The relay bounds deposits and polls and rate limits them per source address. This bounds one address, but not a sender with many addresses. A flood from many addresses can fill the limiter and delay new sources, the owner included, until it drains.

Every polled message is therefore hostile input. The recipient opens, verifies, and deduplicates it, and caps it per unknown sender key, before use. The cap is per key, so one source with many keys can block new contact requests for up to 8 days. Mailbox rotation is the mitigation ([Collaboration security](collaboration.md#known-limits)).

Accepting or declining a request that arrived by mailbox connects to the relay that the requester's card names. Each pass sends a few answers, with growing delays. A request that nobody answered, or one from a blocked person, connects nowhere.

## Sync security reviews

By maintainer decision, internal reviews replaced an external review for anchored authority and LAN peer exchange. They covered these areas:

- Formats and wire encoding.
- Device, admin, and recovery keys, with Android Keystore wrapping.
- Chain selection, with the record store admission gate.
- Exclusion and late changes.
- The member listener.
- Each round of record exchange changes.

Every critical, high, and medium finding that the reviews rated as a blocker was fixed before the work landed.

The member listener holds against unauthenticated LAN peers, against removed, held, or quarantined devices, and against endpoint redirection:

- Every connection needs a pinned client certificate of a device that the selected log enrolled and this installation did not quarantine.
- A removed device completes the handshake, but the listener serves it record exchange only.
- A held device receives no snapshot copy, person key, or managed asset.
- Every dial is pinned to the certificate that the log recorded.

An admitted member can degrade availability, within 16 authenticated connections per source address. It can also report false endpoints, which other members try only after the endpoints they observed themselves. It cannot read anything it is not already sent, or redirect another member's dials.

Authorization records are the only traffic that removed and held devices receive. They are bounded per link and by the storage backstop, not refused. A former admin can thus exhaust storage but cannot take authority. A writer carries records only when its certificate names the anchor device's enrolled key. Removed and held devices learn the discovery keys that those records carry.

Fork evidence travels with those records. Every replica stores and serves it as signed headers without operation bodies. It thus exposes table ids, row keys, group masks, and value hashes, never row values.

Accepted by design:

- A recovery kit is a full admin key.
- The Android Keystore keys need no user authentication.
- The anchor or the kit can set a new recovery key.
- Reset sync state keeps this installation's device key and root secret, so it is not a compromise remedy.

[Anchor handover](../sync.md#writers) owns the residual anchor risks. A compromised kit is total. A stolen anchor whose kit is lost needs the space founded again. A stolen admin desktop can force a handover until its removal is stored. Losing the printed kit loses kit recovery and rotation for good.

Open follow-ups, rated medium or low and deferred:

- Any LAN host that connects receives the member's TLS certificate. It names no device or vault but stays the same. A listener thus stays linkable across hourly discovery tags until a membership proof precedes the server certificate.
- Record exchange holds unpaired fork evidence per peer and stream, up to about 288 MiB across 96 pinned peers, with no total cap.
- A busy push charges held halves to the sender again.
- A page that carries two fork pairs of one writer keeps only the lower.
- The kit slot lookup runs one query per bound carrier on every page.
- The record store has no byte budget per space for writers of unselected chains, and a removed device can mint up to 64 unnamed writers that each keep up to 1,024 entries.
- A grindable yield priority and a kit enrollment that binds a stolen enrollee key once per instance stay within their slot bounds.
- Wanted record rotation and backoff reset on restart, refetch hashes can be planted, and the proposal set is cloned per fork, which costs forks times chain length.
- A long-running coordinator stream, such as a bundle download, is not checked again after a removal.
- Restoring a late change from an admin that is not the anchor may count the anchor's restated value as a newer edit, and released anchor marks are not kept across a vault restore.
- Free disk space for the storage backstop is read only on Linux and Android; other targets rely on the byte and envelope bounds.
- A flood of unauthenticated connections to an anchor server from many addresses can fill the share of its budget open to unknown sources. Until the flood stops, this delays joins, kit recovery, new setups, and enrolled devices on addresses the anchor has not seen recently. Addresses that recently authenticated keep a reserved share ([Synchronization](../sync.md)).

## Data minimization

Every request carries the smallest data its feature needs:

- Update checks include no vault identity or activity history.
- Provider prompts include only explicitly selected and authorized context.
- Media requests include no Notes, Calendar, or project data.
- Icon imports send only the user-supplied URL.
- Future availability sharing uses coarse user-approved capacity, not raw Pomodoro or idle history.

Derived data stays sensitive. A summary, embedding, screenshot, or search result can reveal the same information as its source. It follows the same authorization and transfer policy.

## External content

Remote images, media metadata, HTML, Markdown, JSON, XML, provider events, and downloaded files are untrusted. The narrowest feature adapter parses them, with bounds. Remote content cannot choose a local path, execute a command, access credentials, or create an organizational grant.

## User disclosure

Before a feature sends personal or repository content to an external service, the product should name the provider, the purpose, the selected context, and the material privacy consequence. Persistent background access requires a clear setting and a way to turn it off. Turning off an integration stops new requests and cleans up local credentials under its retention contract. It cannot recall data already sent.
