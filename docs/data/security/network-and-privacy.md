# Network and privacy

Ganbaru has no analytics, advertising, telemetry, crash-reporting, or behavioral-tracking service. It sends no Calendar, Focus, Notes, project, browsing-control, or Chat data to project-operated infrastructure. Offline use is a first-class mode. Every network-capable feature is explicit, bounded, and comes from a user choice or a configured integration. This page owns the network surfaces and their bounds, local and relay encryption, and the sync security reviews.

## Current network surfaces

Current code uses the network only for these feature-owned purposes:

- Update checks: the desktop updater and, on Android, the GitHub releases API. A direct APK update that the user starts downloads the signed checksums and the APK from GitHub releases.
- User-selected coding-agent providers. Their native processes contact their configured service.
- The public ACP registry: its list of agents and their icons, read from `cdn.agentclientprotocol.com` when the person opens the agent picker, at most once a day. The request names only a generic client. Redirects are refused, and the list, each icon, and the number of agents have limits. Icons draw as images, so their markup never enters the page.
- Chat hosted source control: GitHub, GitLab, and Azure DevOps through their user-installed CLIs, and Bitbucket through its API with a stored credential.
- YouTube metadata and thumbnails for the Music player. Playback and playlist reading happen in the user's own browser, on the YouTube website, with the session of that browser.
- Spotify covers for the Music library, from `i.scdn.co`, and the address behind a short link that the user adds, from `spotify.link`. That request sends no account data, and only an address on `open.spotify.com` is accepted. Playback and the reading of names happen in the user's own browser, on the Spotify website, with the session of that browser.
- User-initiated Notion API import, and remote icon import from a user-supplied URL.
- Chat browser previews and URLs that the user opens explicitly.
- Sync on the local network: adding devices, concurrent sync, peer exchange, Chat live reads, contact requests, and discovery. The subsections below give their rules.
- Connections to a self-hosted [server](../../platforms/server/README.md), the one exception to local-only dialing.
- The Chrome extension's native-messaging connection and the loopback connection that carries [music tab messages](application-boundaries.md#music-tab-endpoint). Both are local, not remote services.

Each adapter owns its own request rules ([URL and request rules](#url-and-request-rules)). No generic command fetches an arbitrary URL with application credentials. YouTube and Spotify lookups refuse redirects and stop reading a body past its size cap. Icon requests use HTTPS only: an `http` URL, typed or reached by redirect, is upgraded before any request.

On Android, requests to public websites trust the certificate files of the system. They leave out the certificates that the user turned off, and never trust the ones that the user added. This path has no revocation checks.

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

- The desktop listener binds the IPv4 and IPv6 wildcard addresses. It drops every peer outside the local network ranges right after accept, before TLS or any read.
- Invitations and contact cards name one reportable local address of this device.
- A desktop runs the listener only when it has enrolled devices, a copy in flight, or a handed-out contact card that may name it. Otherwise it starts when the user creates a pairing invitation, shows their contact card, or sends a contact request.

The listener bounds connections before they cost work. Unauthenticated connections share a small global budget and a smaller budget per IPv4 address or IPv6 /64. Enrolled devices draw from a separate budget, so a flood from one host cannot lock them out. Frames before authentication are capped at 16 KiB, and handshakes and idle reads time out.

The receiver does not trust the authorization log of the device that sends a snapshot. It admits every record again against the charter it pinned ([Carry-forward across replacement](../sync/enrollment.md#carry-forward-across-replacement)).

### Concurrent sync

Concurrent sync of the [replicated domains](../sync/replication.md) uses the same listener.

- The listener answers a sync request only from an authenticated device that the selected log of the named space enrolls.
- A hub accepts a new writer only when the writer certificate names the authenticated device.
- Requests carry authorization records, signed operations with values of replicated tables, and the bytes of managed assets that those operations reference. No other vault data travels this way, and never to a third party.
- Operations are signed but not separately encrypted. The mutual TLS link is their only confidentiality protection.

The [space handshake](../sync/exchange.md#space-handshake) hides spaces from peers outside them. A device names to a peer only the spaces whose selected log shows that peer. A peer refuses an unknown space and a space that never enrolled the device alike. A head digest reveals only whether two devices hold the same log head and stored operations of a space.

### LAN peer exchange between members

An enrolled member desktop listens on the coordinator port while sync runs ([Exchange](../sync/exchange.md)). It uses the same address admission, budgets, and timeouts as the coordinator listener.

- It requires a client certificate of a device that the selected log enrolled and this installation did not quarantine. A removed or held device receives authorization records only ([Sync security reviews](#sync-security-reviews)). The listener rechecks admission before it answers each request.
- It serves only sync requests and Chat live reads. It refuses pairing, enrollment, and contact requests.
- Only the anchor's listener answers an authorization proposal.
- An enrolled phone listens only while the app is in the foreground, on IPv4 only. Background passes never listen.
- On Linux the listener admits nothing on a network until its firewall rule is confirmed.
- Members dial each other only at reported local endpoints, pinned to the certificate that the log recorded for that device. The peer book of those endpoints stays device-local.

The coordinator listener also serves other people's devices that a shared space's selected log enrolls. It answers their sync requests for those spaces alone, under the member listener's rules. The personal space and every other service still need an enrolled device. An invitation names this listener's address, so a person who joins can reach the shared space's anchor directly.

### Chat live reads

An enrolled phone reads Chat live from the desktop that executes a work assignment ([Exchange](../sync/exchange.md)). It reads only while the reply thread is open in the foreground. It dials only endpoints it already knows for that device, pinned to its enrolled certificate, and never a server.

### Contact requests

Contact requests and status polls use the same LAN listener ([Contacts and contact requests](../sync/people-and-spaces.md#contacts-and-contact-requests)). They and enrollment requests are the only inbound messages accepted without a client certificate. An enrollment request must carry the invitation secret and links nothing until the coordinator user approves the matching code ([Synchronization](../sync.md)).

The contact request surface has these bounds:

- A card must carry a valid signature before anything is written.
- Status polls are signed and refused outside a five-minute window.
- Pending received requests are capped at 64. When the cap is reached, the oldest request from a stranger goes first. A stranger never displaces a contact or someone this person sent a request.
- Accepted, declined, and expired requests are kept for 30 days and are not listed.
- A blocked requester receives the same response as an accepted one, at the same delay, so timing cannot reveal a block.
- Contact messages run on a separate bounded worker with a rate budget per source address, so they cannot delay enrollment or sync.
- Unauthenticated handling never loads the person key. The app loads it from the keyring only to answer an accepted status poll.

Outbound, the requester connects only to the endpoint and certificate fingerprint named in the card it was handed. On a desktop, when that endpoint does not answer, it connects to the relay that the card names.

### LAN discovery

The coordinator and member listeners are discovered over DNS-SD on multicast DNS (UDP 5353).

- A desktop advertises `_ganbaru._tcp` while its coordinator or member listener runs and the vault has an enrolled device.
- Enrolled desktops browse only when known endpoints fail or before a peer exchange pass, briefly and at most once a minute.
- An Android background pass that reached no endpoint browses briefly through the system `NsdManager`. Android never advertises.
- The responder never answers on loopback and does not run in the root firewall helper.

An advertisement carries the listener port and up to eight reportable addresses. Its instance and host names are an hourly member tag keyed by the vault's discovery key. The discovery key travels only inside the authorization log, and each removal replaces it.

A non-member that only listens learns that a Ganbaru sync listener runs on the network, its port, and its LAN addresses. It does not learn the device name, the vault, or the certificate. It cannot link one hour's advertisement to the next. A LAN host that connects to the listener receives its TLS certificate. The certificate names no device, vault, or person, but it stays the same, so that host can link the listener across hours and networks.

### Server connections

Connections to a self-hosted [server](../../platforms/server/README.md) use TCP 43823 by default. Each uses TLS 1.3 pinned to the fingerprint in the setup code. They occur in these cases:

- An enrolled device dials the endpoints that the selected server configuration names.
- A desktop that adds a server dials the endpoints in the pasted setup code.
- A desktop or phone that joins or recovers through an anchor server dials the endpoints in its setup code, from any network.

They occur in one more case with TCP 43824 by default. A device that shares through an anchor server dials the [companion relay](../sync.md#companion-relay) at its public address, or at the anchor's own address after a failure. Both use the companion's own pinned certificate.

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

- Scheme and host allowlist.
- Redirects.
- Credentials embedded in URLs.
- Loopback, private, link-local, multicast, and unspecified addresses.
- Request and response size, content type, and parser limits.
- Deadlines.
- Secret placement in headers, query strings, logs, and errors.

An origin that CSP permits is not automatically permitted by a Rust adapter. An opener allowlist does not grant fetch authority.

Activated Notes hyperlinks use a feature-owned native command. It allows only HTTP, HTTPS, and validated email links, and rejects embedded credentials before it opens the system handler. It does not fetch the content or widen the opener allowlist.

## Local data encryption

The application does not encrypt the vault or the SQLite database. Ganbaru relies on operating-system account isolation and full-disk encryption such as LUKS, BitLocker, or FileVault. An always-on anchor stores the same unencrypted vault on its server, so whoever controls that machine can read it.

Why: this keeps user files open to ordinary backup and editing tools, and avoids a second fragile key-recovery system. The cost is that malware that runs as the same user can read the vault. Documentation must state that limit honestly.

Backup files leave the disk protection, so they are encrypted ([backups](../sync/replication.md#bootstrap-assets-backup-and-compaction)):

- Only the space key or the recovery kit opens a backup file.
- Encryption gives confidentiality, not origin. The recovery public key is not secret, so anyone may have written a file that the kit opens.
- Restore grants a backup file content, never authority. It puts the file in place only when its charter and recovery public keys match the active vault. Any other backup becomes an independent copy that cannot act on the live space.
- Snapshot and backup archives hold no freed pages of the device-local rows they clear.

### Secrets and keys

Provider credentials live behind operating-system credential references. The app materializes them only at the native operation that needs them. They never belong in preference files, the vault database, provider DTOs, diagnostics, or exports.

Each installation holds one device root secret per vault. The writer key and the admin key of each space derive from it, so a writer key signs for one space only and neither key is stored.

- Desktop stores the root secret in the operating-system keyring. Android seals it under a non-exportable Android Keystore key, like the person key.
- The root secret and its derived keys never enter the vault, snapshots, backups, or device transfers. Sync device keys and device encryption keys follow the same rule: one per installation and vault, never copied between devices.
- A restored or copied database gets a new writer, so an old key's sequence is never reused.
- An admin key grants nothing until the authorization log names it. Only desktops and servers offer theirs.
- An always-on anchor derives its own keys. It never receives another device's admin key or the person key. A joined desktop never receives the person key either.
- Plaintext space epoch keys exist only in memory. The vault stores them only sealed to a device or recovery encryption key, or wrapped by the next epoch key.

The recovery seed derives the recovery admin key, which can promote a desktop to admin.

- The seed stays in the desktop keyring only until the user confirms that they saved the recovery kit. The app then deletes it, so only the kit the user keeps can sign with it. Until then, Settings can show the kit code again.
- Using the kit derives the key in memory, never stored. No debug output shows a kit code.
- A recovery-signed handover may name any live enrolled desktop. A kit code thus lets its holder take the anchor on an enrolled computer without an existing admin.

A fresh setup code from an anchor server is enough to join its vault as an admin desktop. Printing a code takes a shell on the server, which already reads the whole vault, so the code grants nothing that machine does not already have.

The device pairing TLS key follows the same per-installation rule. Desktop keeps it in the keyring, or in a private state file when no keyring accepts it. Android seals it under a Keystore key. A key that disappears is never silently replaced while peers pin this device, because a new certificate is a new device id. The device reports the problem instead ([Device keys and key storage](../sync/authority.md#device-keys-and-key-storage)).

## Relay encryption

**Implemented in source.** Records and asset chunks that pass through a relay are encrypted end to end, in addition to TLS. The design uses pinned TLS 1.3, XChaCha20-Poly1305 records, and HPKE with X25519 and HKDF-SHA256 for space keys. It builds on the signed authorization log and the recovery kit, and rotates keys on removal. It has had no external review, and a dependency audit is not a protocol security review. [Sync encryption](../../architecture/decisions/sync-encryption.md) owns the design.

The relay never receives record content, asset content, or a key it can open. It does observe metadata, and no padding reduces it:

- Connection addresses and timing, and the size of records and chunks. It holds no device identity for a connection.
- Routing fields in the clear: space id, writer id, sequence, key epoch, asset id, and asset chunk index and count.
- For sealed authorization records, proposals, and log heads: their number, sizes, key epochs, order, and opaque ids, and which admin key uploaded each. A proposal deposited without an admin signature, such as a joining device's head request, shows a salted tag of its source address instead. The relay also sees which connection fetches which log head. Opaque ids match repeated deposits of one proposal, but never link a sealed record to its plain content, and a log head id does not name its device.
- Whole key epoch records, as plain signed bytes, because members that lag behind fetch them before they can open anything. The next paragraph lists what they show.
- The admin public keys of each space, which it checks for admin commands. Each shared space has its own relay space, epochs, and access keys, but a shared charter names the admin key of its parent personal space, and a device's recipient key ids repeat across spaces. A relay that holds several spaces of one vault can thus tell they belong together.
- Which space claimed which, when an admin adds a space without a setup code, so that they share one quota and claim limit. It never sees a person key.

Each key epoch record shows the anchor device id, the author admin public key, the creation time, and the revision. A device id carries no name or install time, but whoever knows the device's TLS certificate can recognize it. The key material stays sealed. Recipients appear as opaque key ids that stay the same for a device across epochs. The relay can thus count recipients, the recovery key among them, and see when a device joined or was removed, but not which device it is.

### Removal on the relay

A removal cuts the relay once the anchor registers the new epoch there.

- From then on, a credential of an older epoch reads, lists, probes, and writes nothing, even in an open session.
- For a grace window (30 days by default), the old credential can still fetch the one key epoch record after its own, so a member offline across the rotation can catch up. A removed device opens nothing in that record.
- After the window, the relay refuses the credential.

Before the registration, a device that stored the removal seals nothing new for the relay. Content it read earlier may still go out under the old epoch, but that content is not new to a device that was a member when it was written. A device that has not learned the removal, a replaced anchor included, keeps pushing under the old epoch until the registration.

### Epoch repair

Only the device that the verified chain names as anchor moves a relay back from an epoch it cannot explain, and only with no removal pending. Any other device may lag behind the rotation and would restore the removed device's credential. The anchor first retires the admin keys its chain took away, then takes the relay's epochs. The relay refuses an anchor that a later anchor replaced. Every other device stops pushing and waits for the anchor.

### Known relay limits

These outcomes stay possible:

- A current member can always pass on content or keys.
- A current member that registers the next epoch falsely stops the relay until the anchor's next pass.
- A current admin can lock the space out, by removing the honest admin keys or by taking the epochs.
- After a forced handover, members register nothing until the new anchor's first relay pass.
- Anyone can tell the current epoch number from refusals.
- Anyone who knows an admin public key of a space learns whether an admin counter is stale.
- A server restored from a backup serves its old epoch until an up-to-date pass registers the newer one.
- A member away past the window needs a direct connection. A removed device learns of its removal over one.

On a companion relay, the anchor supplies the admin keys from its verified log. So an admin who was removed can claim nothing more there once the server learns of the removal. On any other relay, a removed or demoted admin keeps relay admin authority until a live admin device learns the change and completes a relay pass, because only the devices hold the chain. Until then, the key can run any relay admin command: remove honest admin keys, remove the space, or take or repair the relay's epochs. A repair back to an old epoch makes lagging members seal new records the removed device can open. The anchor retires the key first, so a demoted admin can delay the space but not keep the anchor out. In a space claimed with a setup code, the key can also claim further spaces that outlive its removal. While a space has claimed others, it keeps only half of its quota, and the relay trims its oldest data above that.

Members of a shared space, read-only ones included, can fill it on the relay, because the relay checks only the access key. That never trims the vault that claimed the space. It can trim another shared space of the same claimant when that one is the larger.

An always-on anchor is outside this boundary, because it is a member that holds the keys and reads the whole vault. Revocation prevents future operations and key distribution. It cannot erase plaintext already on an offline device or external provider. See [Synchronization](../sync.md).

### Companion process

**Implemented in source.** An anchor server that delivers to other people runs the relay as a second process. The anchor holds the vault and its keys, and the companion takes bytes from strangers. The operating system must therefore separate them:

- The companion confines itself before it reads any input or starts a thread. Landlock lets it reach only its own `companion` folder. A list of allowed system calls refuses everything else.
- It can open no connection, start no program, and act on no other process. The anchor opens the listening port and hands it over.
- It checks from inside that both mechanisms refuse something, and only then reports that it is confined.
- Without this confinement, it does not start. The anchor keeps the full copy, and the app says that it cannot deliver to other people. There is no unconfined mode.
- The anchor treats it as hostile. They exchange only small messages of fixed maximum size over one local socket, and the anchor never opens a file in `companion`. It receives public keys and a space id, and never a secret of the vault.
- It has limits for memory, files, threads, and disk. A crash restarts it with growing waits, and never stops the anchor.
- The anchor process is not dumpable, so another process of the same user cannot read its memory.

Strangers reach nothing more than on a relay: the bounded handshake and the mailbox deposits below. The companion issues no setup code.

The limits of this separation:

- It needs Linux 5.13 or later, built with Landlock. Raspberry Pi OS, Unraid, and Synology DSM do not have it.
- It relies on the kernel. A kernel flaw could break it, which a relay on another machine avoids.
- A companion that was broken into can ask whether a file with a known name exists, and how large it is. It cannot list folders or read contents.
- A hostile companion can fill the disk until the next check, at most 10 seconds later. The anchor then stops it and deletes its folder.
- People who share with the person learn the public address of their server.

### Relay mailboxes

**Implemented in source; the desktop polls the mailbox.** A relay can also hold contact mailboxes. A desktop creates one from the **Invitation server** row in Settings > Contacts.

- The owner key derives from the person secret.
- Creation needs a relay setup code, or a vault admin key signature on the relay that the vault uses, a companion relay included. That signature tells the relay which vault created which mailbox.
- Anyone who holds the address can deposit. Only the owner key polls, acknowledges, and removes.
- Each message is sealed with HPKE to the recipient's encryption key and signed inside the seal by the sender's person key. The relay cannot read it or learn who sent it.

The relay is untrusted. It sees the mailbox id and the size, timing, and source address of each deposit. The owner's polling address can link the mailbox to the spaces that address syncs.

The relay rate limits deposits and polls per source address. A sender with many addresses can still flood it and delay new sources, the owner included. Every polled message is therefore hostile input. The recipient opens, verifies, and deduplicates it, and caps it per unknown sender key, before use. One source with many keys can still block new contact requests for up to 8 days. Mailbox rotation is the mitigation ([Collaboration security](collaboration.md#known-limits)).

Accepting or declining a request that arrived by mailbox connects to the relay that the requester's card names. A request that nobody answered, or one from a blocked person, connects nowhere.

## Sync security reviews

By maintainer decision, internal reviews replaced an external review for anchored authority and LAN peer exchange. They covered formats, keys, chain selection, exclusion and late changes, the member listener, and record exchange. Every critical, high, and medium finding that the reviews rated as a blocker was fixed before the work landed.

The member listener holds against unauthenticated LAN peers, against removed, held, or quarantined devices, and against endpoint redirection, because every connection and dial is pinned to a certificate that the log recorded. An admitted member can degrade availability within its connection budget, and it can report false endpoints, which others try last. It cannot read anything it is not already sent, or redirect another member's dials.

A removed or held device still completes the handshake, but receives only authorization records: no other operations, snapshot copy, person key, or managed asset. Its records are bounded per link and by the storage backstop, not refused, so a former admin can exhaust storage but cannot take authority. Removed and held devices learn the discovery keys that those records carry. Fork evidence travels with those records as signed headers without operation bodies. It exposes table ids, row keys, and value hashes, never row values.

Accepted by design:

- A recovery kit is a full admin key.
- The Android Keystore keys need no user authentication.
- The anchor or the kit can set a new recovery key.
- Reset sync state keeps this installation's device key and root secret, so it is not a compromise remedy.

[Anchor handover](../sync/authority.md#known-limits-of-anchor-handover) owns the residual anchor risks. A compromised kit is total. A stolen anchor whose kit is lost needs the space founded again. A stolen admin desktop can force a handover until its removal is stored. Losing the printed kit loses kit recovery and rotation for good.

Open follow-ups, rated medium or low and deferred:

- A listener stays linkable across hourly discovery tags through its constant TLS certificate ([LAN discovery](#lan-discovery)).
- Memory and storage held for fork evidence and for writers of unselected chains have per-peer and per-writer bounds, but no total cap. A removed device can still mint a bounded number of such writers.
- Restoring a late change from an admin that is not the anchor may count the anchor's restated value as a newer edit.
- Free disk space for the storage backstop is read only on Linux and Android.
- An unauthenticated flood from many addresses can delay joins, kit recovery, new setups, and enrolled devices on addresses the anchor server has not seen recently. Addresses that recently authenticated keep a reserved share.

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
