# Exchange

**Status: Partial.** This file defines how devices exchange authorization records, operations, and managed assets: through the coordinator hub, directly between members on the LAN, and through a relay. It states what each side must prove before it gets anything, and what it refuses. Shared spaces exchange per space, and a member cannot yet learn the endpoints of an anchor that another person handed over (see [Space handshake](#space-handshake)).

[Sync](../sync.md)

The coordinator desktop is the main hub. Sync requests and asset transfers use the mutual TLS listener of the LAN sync protocol, with one request and one response per connection. Every request names a space and the device. The listener first authenticates the device as an enrolled peer. The hub answers only after the selected log of that space shows that it enrolls the device.

Each row has a home space (see [home spaces](../../algorithms/sync/README.md#home-spaces)). A device installs a shared space charter only when the parent's log binds its digest, so it refuses a second charter for the same id. The long poll, member exchange, and LAN discovery run in the personal space only. A shared space exchanges with the coordinator, the anchor server, the desktop that anchors it, and its relay.

## Authorization record exchange

Before the operation lanes, every session exchanges authorization records in pages.

- The session runs with every paired peer. Removed, held, and not yet enrolled devices get these records and nothing else. Quarantined devices get nothing.
- A page serves first what settles authority: kit records, yields and objections, and the ancestors and certificates the peer is missing. Records of live devices come next, then the rest, which always keeps a share of each page.
- A record gets live priority only when its writer's certificate names a device live and not held at the local selected head, with the key that chain enrolls for it.
- A kit-signed record gets kit priority only when its writer's certificate names the device key that the signed content or the selected chain fixes. A false claim only delays the record. Kit priority also has a fixed number of slots, so it cannot be flooded.
- An envelope that is neither a record nor a certificate is kept only as fork evidence.

A replica keeps asking every peer, with backoff, for the parents and certificates that its stored records reference.

An envelope whose writer has no stored certificate waits pending. When the certificate arrives, the replica deletes a pending copy that does not verify and requests the hash again. Reason: the envelope hash leaves out the signature, so an honest copy that arrived while the bad one was held was dropped.

## Record budgets and storage backstop

Each peer has a record budget per 10 seconds:

| Peer | Bytes | Envelopes |
| --- | --- | --- |
| Removed, held, or not live at the local head | 64 KiB | 64 |
| Live | 8 MiB | 2,048 |

Budgets, cursors, and backoff count per space and device id, because another person can enroll a device id in a space of their own. No preference raises the backstop bounds or lowers the low budget below a fixed floor.

The storage backstop protects the device's disk:

- It stops the operation lanes once records take 2 GiB or 2,097,152 envelopes, or free disk space falls below 512 MiB.
- Kit records, yields, objections, and missing ancestors keep arriving from a 256 MiB reserve, part of it only for kit records.
- Everything stops below 128 MiB of free space, or once a kit record no longer fits the reserve.
- Settings shows the stop with a resume action. It alerts when one device's records pass 64 MiB, all records pass 1 GiB, or a writer has two verified certificates or a verified fork.
- A device is charged only for writers whose verified certificate names it with the key the selected chain enrolls for it. Other writers count only in the total.

The backstop state is device-local and resets on restart or a vault change. Linux and Android read free space on the vault volume. Other platforms, Windows included, apply only the byte and envelope bounds.

The operation lane of a held device stops at its first row change, because a chain admits no gap. Its later authorization records still spread through record pages. A record that changes the store applies in the same pass even when no operation arrived, so its holds take effect.

## Records on a relay

A relay carries the same records in one sealed lane per space. [Relay encryption](../security/network-and-privacy.md#relay-encryption) owns what the relay can observe.

- Only the anchor fills the lane, from its own store. It does so only while its log is open and not frozen, no removal waits for its key, and it holds the newest key epoch of the log.
- The anchor uploads only verified envelopes, the selected chain and its certificates first. Other kinds get bounded shares of the lane. What the anchor does not upload travels over direct links.
- Every member admits the lane's envelopes as a page from a peer, with the same budgets and backstop. The relay's arrival order selects nothing, and a member refuses a forged or out-of-chain record as on a direct link.
- The lane is never trimmed. It holds at most 16 MiB and 65,536 records per space.

## Member exchange

Members also exchange with each other over the LAN.

- An enrolled member desktop runs a sync listener on the coordinator port while sync runs, unless it coordinates.
- An enrolled phone runs the listener only while the app is in the foreground. It binds IPv4 only, never advertises, and never answers `SyncPropose`, because a phone never anchors. Android background passes only dial.
- A member listener serves sync requests and, on a desktop, vault copies (see [Bootstrap, assets, backup, and compaction](replication.md#bootstrap-assets-backup-and-compaction)). It refuses pairing, other enrollment, and contact requests.
- Only the listener of the anchor that the selected log names answers `SyncPropose`. No member listener answers `SyncForward`.

Pairing stays with the coordinator, because the pairing connection also serves the first copy. The coordinator proposes the enrollment, and the anchor sequences it like any proposal.

Only the anchor settles a proposal. A sequencing appears as a signed log entry. A final rejection is unsigned, so a device trusts it only from a connection pinned to the anchor's enrollment. A coordinator that handed the anchor over may relay rejections that the anchor reported.

Admission:

- Mutual TLS accepts exactly the certificate fingerprints of devices that the selected authorization log enrolled and this installation did not quarantine.
- A removed device is admitted for record exchange only, because it still needs the records that settle its branch. In a shared space, a device that a pending removal names gets the same until its key rotation completes.
- A held device keeps its sync session but receives no snapshot copy, person key, or managed asset.
- The TLS handshake may reuse a recent admission read. Every authenticated connection is checked again against a fresh read.
- Refusals are logged without keys or certificates.

Members learn each other's endpoints from hellos and keep them in a device-local peer book, pruned to the live members of the log. The book holds only address hints, so a damaged book starts over. Endpoints that a member announced itself outrank reported ones, so no member can push real endpoints out.

A pass exchanges with other members after its coordinator exchange, or when the coordinator is unreachable. It dials the anchor first, then members found on the LAN, then peer book endpoints. It pins each member to the certificate its enrollment recorded. What a member refuses is retried on the next pass and never becomes this device's status. While the coordinator is away, the long poll goes to a reachable anchor.

LAN discovery runs on desktops only. A member desktop advertises its listener over DNS-SD under an hourly member tag derived from the discovery key, and browses for the tags of live members. A phone neither advertises nor browses.

After a handover, the log names the new anchor. Each device keeps a device-local anchor pin with the anchor's device id and certificate fingerprint. Every pass rewrites it from the selected log, which always wins. The pass dials the anchor pinned to that fingerprint, without pairing again, and sends waiting proposals to it directly.

## Requests

Every request has one typed response. The code owns the exact request and response shapes.

- **State:** `SyncHello` compares version vectors and finds a clone with the same chain length. `SyncWait` is the long poll. `SyncSpaces` is the [space handshake](#space-handshake).
- **Records:** `SyncRecords`, `SyncRecordGet`, and `SyncRecordPush` exchange authorization records.
- **Operations:** `SyncPush` and `SyncPull` move operations. `SyncHashes`, `SyncForkEvidence`, and `SyncWriterHead` locate and prove forks.
- **Assets:** `SyncAssetQuery`, `SyncAssetPut`, and `SyncAssetGet` check presence and move file chunks.
- **Authority:** `SyncPropose` sends an admin-signed proposal to the anchor. `SyncForward` lets an anchor that is not the hub report rejections and collect proposals the hub holds for it.
- **Chat:** `ChatLiveRead` and `ChatApprovalResolve` (see [Chat live reads and approvals](#chat-live-reads-and-approvals)).

## Operation transfer

- Operations travel in bounded pages, and building a page never reads the whole log. The device applies what it pulled before the exchange continues.
- The hub refuses a push at a gap, a fork, a revoked or unknown writer, an invalid operation, a newer format, or a writer past its limit. It stores everything before the first refusal.
- The hub accepts a writer's genesis only from the device its certificate names, and other operations only for writers whose genesis it holds.
- A writer's device checks the signed operation at the hub's stored head before it takes a claimed fork as proven.
- The hub only stores and serves. Its own sync service applies what it stored, so apply runs in one code path on every device.
- An operation is acknowledged only after it is committed. A hub receipt means delivery, not that another device applied it.
- An operation from a newer format or manifest, or one that fails intrinsic validation, is stored, forwarded, and held, with its reason in status. Everything causally after it waits. After an app update, the first pass classifies held operations again, so the writer's lane resumes.

## Stability

The coordinator's service pass recomputes stability: the operations that every counted device holds. Every `SyncState` reports it, never beyond what the hub stores.

- Counted devices are the anchor and every other device that the selected log enrolls, has not removed, and does not find dormant.
- A device without an active writer acknowledges nothing and holds stability at nothing.
- A device is dormant when the coordinator's clock is more than 90 days past the newest receipt of its operations, or past its enrollment when it has none. Receipt time is used so a skewed device clock cannot make others dormant.
- A device whose enrollment time is unknown is neither counted nor dormant, and Data settings asks to add it again.
- Dormancy and stability are derived on every pass and never stored, so a returning device counts again at once.

## Compaction

Only the personal space is compacted. A shared space keeps every operation body, because a person who joins starts from its full signed history. Its log grows until checkpoints can start from a compacted history.

- Compaction empties the bodies of applied change and acknowledgement operations at or below the stable vector, and keeps their headers.
- It never compacts a writer's head, genesis, or revocation. It compacts the device's own active writer only up to the head the hub last confirmed, and a forked writer only through its cutoff.

A peer whose knowledge is behind what the hub compacted needs a fresh copy of the vault. A fork pushed inside the compacted range gets the same answer, and so does a replica that refuses fork evidence the hub reports.

- The peer still pushes its own operations, but pulls nothing until it receives the copy.
- Data settings explains the state and offers the fresh copy as one confirmed action, never started automatically.
- The copy carries forward every local operation the snapshot lacks and keeps a rollback copy (see [Carry-forward across replacement](enrollment.md#carry-forward-across-replacement)).

## Managed assets in exchange

Managed assets travel as files beside the operations that reference them. Each domain declares its asset classes in the manifest. A class fixes the vault directory of its files and their byte bound, at most 64 MiB.

| Class | Bound | Content check |
| --- | --- | --- |
| Quick note images | 25 MiB | Supported image of the referenced type |
| Quick note recordings | 24 MiB | WebM, Ogg, or MP4 audio container of its type |
| Music artwork | 10 MiB | Supported image of the referenced type |
| Music tracks | 64 MiB | Regular file with a supported audio type |
| Profile pictures, project images, Notes page icons | 3 MiB | Supported image of the referenced type |
| Notes page covers | 8 MiB | Supported image of the referenced type |
| Notes files | 50 MiB | A previewable content type must carry its signature |
| Chat attachments | 50 MiB | Supported image or UTF-8 text of its type |

Receiving rules:

- A receiver refuses an unregistered class or a size above the class bound before it creates a file. The hub also refuses an upload for a domain that replicas cannot write.
- A file moves into place only when the digest, size, and class checks pass.
- An anchor server checks only digest and size. The receiving clients run the class checks before they commit the file. Reason: an anchor renders nothing, and keeping image parsing out of an Internet-facing process is worth more than refusing early.
- A presence answer does not renew a file's cleanup grace, so a peer cannot keep an unreferenced file alive by asking about it.
- A held device gets no presence answer, chunk, or upload. Its client skips the asset pass silently until the hold ends.

Music tracks are a bulk class, because one playlist can hold gigabytes:

- They transfer after every other missing asset.
- They never travel through a relay, and archives and backups leave them out. A device fetches them again over the LAN.
- A device refuses one when less than 1 GiB of free space would remain, and tries again on a later pass.
- A device can serve a bulk file from outside the vault, from its device-local list of originals. A listed file whose size or modification time changed does not count as held.

A client uploads the referenced assets the hub lacks before it pushes, so a peer that pulls a reference finds the file. It downloads the assets it lacks after it applies. Interrupted uploads resume, and a file that is not on the hub yet is asked for again later.

## When clients exchange

- Clients exchange after commits, on start, on Android resume, on Sync now, and on a fallback interval. They keep a long poll open while enrolled.
- Failures back off up to five minutes. Changes queue locally while the hub is unreachable.
- Outside the foreground, Android exchanges through WorkManager. It runs a 15 minute periodic pass while enrolled, and a one-time pass when the network changes or the app leaves the foreground with changes waiting.

## Version refusals and update status

- A version refusal on any path names the older side: another device, the anchor, the relay, or a listener. Passes stop asking a relay that refused this app's version for a while.
- Sync status keeps one Rust-owned projection of who needs an update, including held operations, mailbox messages, and proposals that wait for an update.
- Sync shows this projection instead of a bare offline, and the sync button carries a warning. When this device is the older side, the updates button checks for a release.
- Exchanges in the own vault carry each side's app version and platform. Shared spaces never carry them, so other people do not learn them.
- The updates panel lists the own devices and servers that run an older version than the newest one known, each with steps to update it. Stable releases are compared only with stable versions.

## Chat live reads and approvals

`ChatLiveRead` is the one read of application data outside replication, and `ChatApprovalResolve` is the one write. Both travel only on the LAN, to the listener of the executing desktop, never through a relay or anchor server.

Chat execution timelines stay on the device that runs the work. A phone with a reply thread open pulls the newest runs of its work assignments from the executing desktop.

- The desktop admits each read against a fresh read of the selected log and its own quarantine, and fails closed. It answers only work it executes.
- It returns a bounded, allowlisted page. It never serves approval requests, secrets, provider and environment data, folders, or changed files.
- Off the LAN, the phone shows the synced work row, and the reply arrives by replication.

`ChatApprovalResolve` answers an approval that the phone sees in the replicated approval reply. That reply carries the offered decisions and the concrete subject, without the folder.

- The answer is one decision: Allow once, Deny, or Cancel turn. The protocol refuses session grants and edited tool input.
- The desktop admits the request like a live read and answers only work it executes. It resolves the approval through its own approval path, so its access checks and its stale and duplicate rejection apply.
- When the approval is no longer open, or those checks refuse the answer, the phone says so and the person answers on the desktop.

## Space handshake

Every `Sync*` request names one space. A listener holds one enrollment table per space of its vault. The wire, the hub, the listeners, the service pass, the relay, and managed assets all work per space.

Checks:

- A device names in `SyncSpaces` only spaces whose selected log shows the peer, so the request tells the peer nothing about other spaces. The answer names only offered spaces that the hub holds and answers the device in.
- Each named space may carry a head digest. Equal digests skip only the operation lanes. Record exchange and asset collection still run, because the digest does not cover them. A removed or held device gets no digest.
- The hub checks every request against the selected log of the named space. The device must be enrolled and not removed there, whatever a handshake said before.
- The hub answers a space it does not hold exactly like one that never enrolled the device, so a request cannot probe which spaces exist. A hub of another vault refuses the device for every space.
- Record exchange of a shared space reaches only devices its selected log enrolls or enrolled, because a shared space has devices of other people. The personal space reaches every device.
- A member listener admits the TLS certificates of the devices of every space it holds, then checks each request against the space it names.
- Forwards, member endpoints, and the coordinator contact are served in the personal space only. One exception: a desktop that anchors a child space names its endpoints in the parent's hellos. The parent's anchor accepts them only from the desktop the bind points at.

**Assets per space.** Asset files are stored once per vault. A hub serves an asset for a space only while that space reaches it (see [Spaces and binds](../../algorithms/sync/spaces.md#assets)).

- An asset the space does not reach gets the answer of an absent file. An upload of such a file is received and verified again. So a request cannot list or read files of another space. A member who already has the exact file can learn that the other device has it too.
- A shared space takes uploads only from devices with an active writer in it.
- A client or relay pass moves only the assets its space reaches, so a space's relay never holds another space's files.

**Pass order.** A pass runs the personal space first, then every active shared space. Each shared space seals, exchanges, applies, and moves its assets on its own.

- Stability, anchor marks, and the confirmed head of a space come only from the peer that anchors it.
- A space that fails or cannot be read reports its own problem and leaves the other spaces running. A shared space failure never changes what the personal space waits for.
- The operations of a shared space wait for its bind in the parent log.
- Sync status is kept per shared space and summed into the one sync status the interface shows.

**Relay of a shared space.** While the personal log names a relay, or an anchor server with a [companion relay](../sync.md#companion-relay), the desktop that anchors a shared space with no server claims that relay for it. A failed claim leaves the space direct, with its reason in the space's status. The desktop adopts an existing claim only when the relay accepts the space's access key and names this desktop's admin key. A space keeps its server when the personal relay changes.

**Keys and proposals.** Each shared space keeps its own key epochs, which its anchor seals.

- A member hands its proposals to the space's anchor, or deposits them sealed on the space's relay. The anchor applies the checks of a direct proposal, and only the log settles a proposal.
- Only the device that anchors a space sequences its proposals, and only in the space the request names.
- A proposal that the log did not settle within 8 days of its signed time lapses. The space reports it, and the person makes the change again.
- A device that confirms a join but cannot reach the anchor asks for a signed log head through the relay (see [Sync encryption](../../architecture/decisions/sync-encryption.md)).

**Admin keys.** Each shared charter names an admin key derived from its own space id. A shared space thus signs relay claims and admin passes with a key unrelated to any other space's key. A founded charter takes the kit admin key that the parent log names at founding, and the parent's current recovery keys, so the kit that opens the personal space also opens the new one.

**Reaching the anchor.** A device in a shared space whose anchor is a desktop other than the coordinator dials that desktop directly. It pins the certificate that the space's log enrolled, and names only the spaces that enroll that desktop. The endpoints come from one of these sources:

- The peer book, for the person's own devices.
- For an anchor of another person: a joined invitation whose anchor address names the same device id and certificate fingerprint as the log's anchor.
- For the desktop that founded a child space: the last report of the parent's anchor.

An anchor that none of these names is not dialed, and the space status reports it as unreachable. Records and proposals then move through the space's relay when it has one; otherwise proposals wait.

Implementation gap: after another person hands the anchor over, a member learns no endpoints for the new anchor until a new invitation names it. A signed endpoint hint over the person mailbox is not implemented yet.

**Anchor restore.** Each space restores on its own. While the database of an anchor desktop holds less of a space's log than it sealed, that space sequences nothing and reports why. A desktop that anchors the personal space also holds the shared spaces it anchors while its personal anchor is not ready.

**Anchor handover.** A planned handover of the personal space also moves each open shared space that the old anchor anchors, one space per pass. This applies only when the old anchor is a live desktop.

- The new anchor proves that it holds its admin key of the space. The old anchor accepts this only for the new personal anchor.
- Until its move completes, a space keeps its old anchor. A space that a server anchors stays with the server.
- A kit recovery of the personal space forces, with the same kit, each shared space the lost anchor anchored whose charter names the kit admin key. A space that cannot follow reports why.

**Idle spaces.** A shared space is idle when the handshake found it in step and it has nothing to seal, apply, or send. An idle space costs its digest in the handshake, a periodic record exchange, and the endpoint reports of child space anchors.

**Removed and closed spaces.**

- A space whose selected log removed the device stops all operation work and keeps only the record exchange.
- A space that its log or a superseded bind closed exchanges records only. A later local edit in it stays on that device and never blocks other spaces.
- The anchor answers a proposal of a closed space as closed, which ends it. A proposal of a space that a superseded bind closed waits.

**Purge.** A purge removes a shared space from a device whose person left it or was removed. It deletes the space's rows, log, keys, and scopes without an operation. Personal rows that would cascade from them, such as read cursors, go as ordinary edits, so the person's other devices drop them too. The purge is refused while a row outside the space references one of its rows, because a cascade would change another space unrecorded. Unsealed edits of the space are discarded and only counted.

**Anchor server.** The anchor server holds one vault per process. It is a replica of every space of that vault that it holds and whose log enrolls it.

- Its hub checks each request against the log of the named space. Its pass applies and acknowledges each space and compacts the personal one, without dialing anyone.
- It receives shared spaces with the uploaded snapshot, verified through their binds as [carry-forward](enrollment.md#carry-forward-across-replacement) describes. It joins spaces founded later like the person's other devices.
