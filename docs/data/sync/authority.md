# Sync authority: writers, devices, and the anchor

**Status: Implemented.** This document defines who may sign sync operations and how the anchor-sequenced authorization log decides which devices and keys count. It covers writer and device keys, key epochs, forks, enrollment and removal, anchor handover, the recovery kit, and quarantine. People, capabilities, spaces, and write rules are in [People and spaces](people-and-spaces.md).

Overview: [Sync](../sync.md).

## Writer keys and records

- Every installation signs with its own Ed25519 writer key. Its device key certifies the writer key, and the writer's first operation carries that certificate.
- A replica accepts a writer certificate only while the authorization log enrolls that device key and has not removed it.
- A device-local writer record reserves each sequence durably before signing.
- At service start and after every database replacement, the service checks the writer record against the operation log. A restored or copied database, or a lost key, retires the writer and creates a successor. So one installation never signs a sequence twice.
- A space admits at most 64 writers per device over its lifetime, and 4096 in total. Honest devices mint a successor only after a restore, a copied database, a lost key, or a clone, so the caps sit far above real use. Past a cap, the device keeps its changes locally, and status explains the limit.
- Every enrolled installation seals its writer's first operation on its first sync pass after its enrollment arrives. So the coordinator knows the writer and can count what it applied. A device whose person key is not released yet has no writer.
- Writers seal signed acknowledgements without changes, so peers learn their causal context. A writer whose newest operation is older than 7 days seals one as a keepalive. Acknowledgements never trigger acknowledgements, so the traffic settles.

## Device keys and key storage

- Each installation creates its Ed25519 device key before pairing and sends it in the pairing request.
- A device seals nothing until the authorization log it received enrolls it. Its captures stay pending until then.
- Sealing also waits while the person key is unavailable. Status reports waiting for identity, and the device requests the key, as [Contacts and contact requests](people-and-spaces.md#contacts-and-contact-requests) describes.
- Each installation holds one device root secret per vault. It derives the writer key and the admin key of each space from that secret, so it stores no writer or admin key. See [sync encryption](../../architecture/decisions/sync-encryption.md#derived-space-keys).
- Desktop keeps the device key and the root secret in the operating-system credential store.
- The device id names the vault's device key, root secret, and encryption key. An installation with a new id starts with fresh keys and a fresh writer.

Android keeps the root secret, the device key, the person key, and the device pairing TLS key in app-private files. Backup and device transfer exclude these files. Each file is sealed under a non-exportable Android Keystore key and bound to the vault and the key it holds.

Android key rules:

- Android never stores sync or person keys unsealed. When the Keystore is temporarily unusable, it does not write the key, and a later pass retries.
- An unsealed key file found at startup may be a copy. An enrolled device first leaves sync, then deletes the file.
- A key counts as lost only when a sealed file can no longer be opened while the Keystore itself still works. The cause is a lost or invalidated Keystore key, or a damaged file. Error text never counts as a loss.

After a key loss:

- The device removes the key files and the Keystore key of the affected vault. Other vaults keep their keys.
- An enrolled device leaves sync only when it lost its pairing key or the keys of a vault it is enrolled for.
- A lost root secret is never recovered, so the next enrollment brings a fresh writer.

## Owner-bound rows

A row that records one device's own activity is owner-bound. Examples are a daily usage total and a Focus device activity row. Only a writer certified for that device may write it. Reason: replicas cannot tell a false value of such a row from a true one.

- Every replica holds a change from any other device as invalid, which blocks that writer's lane. An existence-only write is exempt, because it merges on its own.
- Every late change to an owner-bound row is the removed device's own. So Settings offers only discard for it.
- Copied installations of one device share its id and so its rows. Their writes merge as usual.

## Key epochs

Each installation keeps a static X25519 device encryption key per vault. It publishes the public half in a `device key` entry signed by its device key. The anchor sequences such an entry only for an enrolled device that is neither removed nor quarantined.

The anchor creates key epoch 1 with the first `recovery key` entry. After that, a `key epoch` entry follows every removal, recovery key change, or kit `set role`. A `key epoch` entry holds a fresh random space key, sealed to every live device with a published key and to the recovery key. It also wraps the previous epoch key under the new one. A removed device receives no envelope, so it opens nothing sealed after its removal. Plaintext epoch keys stay in memory only. [Sync encryption](../../architecture/decisions/sync-encryption.md#relay-formats) owns the sealed formats.

On the relay:

- Once the relay registers an epoch, a credential of an older epoch gets only the next epoch's `key epoch` record, for 30 days by default. [Relay access](../../architecture/decisions/sync-encryption.md#relay-access) gives the reason.
- A kept device that lags opens its own envelope of that record and continues at the next epoch. It only reads with that key until the selected chain yields it.
- A device pushes no content while a removal is pending, or once a newer epoch committed.

Removal in a space with a key epoch:

- A removal takes effect only once the log holds its `key epoch` at the next revision. Until then it is pending, which is neither a fork nor a freeze.
- While a removal is pending, the anchor sequences only that `key epoch` and its own `device key`. So an anchor reached by handover before it published its key can still complete the removal.
- An anchor that cannot open the current epoch, through its own envelope or the recovery envelope, refuses to rotate. It never seals an epoch that nobody can open.
- Before any key epoch exists, a removal applies alone.

## Forks and cloned installations

A full-disk clone copies the writer key, so two machines can sign the same sequence. Two signed operations of one writer at one sequence are fork evidence. Every replica that receives the pair stores and forwards it. It keeps the writer's chain through the shared prefix and refuses anything past it.

- Every replica except the writer's own device excludes both branches, as [Sync merge rules](../../algorithms/sync/README.md#authorization-and-exclusion) describe. A fork leaves no late changes.
- Each installation of the device keeps the branch it applied. It rotates to a successor writer and re-seals the branch under it, so both histories survive.
- An installation destroyed before it re-seals loses its branch.
- The anchor re-seals the current value of every live group that the excluded branch wrote. So every replica converges to the anchor's state, and the exclusion never reverts. Until that re-seal arrives, two devices can show different values of a register the branch wrote.

A device retires its own writer only on signed proof of a fork. On an unsigned claim it keeps the writer, treats the coordinator as away, and reports `forkClaimUnproven`. Reason: otherwise a hub could burn the device's writers on its word alone.

Owner-bound rows are the exception, because the anchor cannot seal another device's row. After a fork or handover exclusion, replicas can differ on such a row until the owner device writes it again. A removed or destroyed owner never writes again, so the difference stays, limited to that device's own activity rows.

A fork of a writer of the anchor device freezes the anchor epoch below the fork. The anchor then re-seals only domain changes. Authorization continues only after a handover.

A compacted range is final. A replica refuses fork evidence inside it, because the branch bodies are gone. This is a device-local guard, not an authority rule. A replica that then disagrees with the hub takes a fresh copy.

## Founding, enrollment, and removal

The coordinator founds the space on its first pass with another enrolled device. The person key signs a charter that names the coordinator as anchor, with its device key, admin key, and recovery commitment. The anchor's device key and root secret survive Reset sync state, so a new charter names the same device and admin keys.

- The pairing response carries the charter and the person public key over the pinned TLS session. The new device verifies and pins both, and refuses any other charter.
- The anchor seals an `enroll` entry when it approves a pairing, and a `remove` entry when a device is removed.
- Each pass repairs a crash between pairing and sequencing. It proposes an enrollment for each approved device that the log lacks, and a removal for each device this coordinator removed.
- Pairing the same device again needs a new invitation and approval. A removed device id never enrolls again.

Proposals wait in a device-local outbox until the selected chain holds them or the anchor rejects them finally. An admin device sends its proposals to the hub, and the anchor's pass sequences them.

Removal cutoffs:

- A removal revokes the device's writers at the cutoff the entry records. The cutoff is what the anchor had stored of each writer.
- Every replica except the removed device stores a bounded number of operations past the cutoff. It holds them as excluded and forwards them. It refuses the rest.
- Every replica keeps the same operations of a removed device in any arrival order. So an honest operation never waits for operations that no replica keeps.

An admin restores or discards each late change through a `resolve late` entry. [Sync merge rules](../../algorithms/sync/README.md#authorization-and-exclusion) owns exclusion, displaced versions, and late changes. On top of those rules:

- A device that a newly selected chain no longer enrolls keeps its applied operations. Its new operations wait until a chain that enrolls it is selected again.
- A row whose every creating operation is excluded stays hidden until an operation creates it again.
- After a handover, the anchor re-seals the current value of every live group that excluded operations wrote. In the charter epoch no earlier anchor exists, and nothing is re-sealed. A restore by another admin may keep the anchor's re-sealed value for a group instead of the late value.

## Anchor handover

An enrolled desktop sends its admin public key at pairing, so the coordinator can propose making it an admin.

An admin desktop can take the anchor after a complete exchange left it current with the coordinator. It seals a handover to itself, which opens the next epoch.

- The handover records what the old anchor had stored, without writers of devices this desktop quarantined. The new anchor refuses removals as `catching_up` until it knows every writer that record names.
- Proposals that the old anchor sequenced after the handover point return from outboxes and reach the new anchor.
- The anchor refuses a proposal that a later entry of its own abandoned branch reversed. So replaying one signed entry of a losing branch cannot restore what the branch itself undid.
- The coordinator keeps the hub, pairing, and first copies. Members keep dialing it, learn the anchor from the log, and also reach the anchor through [LAN peer exchange](exchange.md).
- While a server anchors, the coordinator is one more device beside it. An admin desktop takes the anchor from the server, and forces the handover when the server stopped answering.

A shared space changes owner through the same take. After an accepted ownership transfer, the owner's anchor makes the candidate desktop an admin. That desktop then seals a handover to itself, which also names its person as owner. See [ownership transfer](../security/collaboration.md#ownership-transfer).

## Forced handover

When the anchor is lost, a forced handover needs no answer from it.

- An enrolled admin desktop seals a handover to itself with its admin key, frozen or not.
- An enrolled desktop that is not an admin derives the recovery admin key from a kit code in memory and seals the handover with it. Right after it, the desktop seals a recovery-signed `set role` that makes it an admin.
- The engine accepts a handover to a desktop that is not an admin only when the recovery key signed it. The new anchor must still be a live enrolled desktop, so a kit cannot make an unenrolled computer the anchor.
- A forced handover records nothing of the old anchor's state. So entries that only the lost anchor sequenced lose to the new epoch, and their proposals return from outboxes.
- Only an enrolled device forces a handover. The coordinator keeps its own anchor path.
- The user can quarantine the lost anchor with the handover. This quarantines it on this installation and proposes its removal to the new anchor.
- A kit handover continues from the highest ranked entry where the forcing desktop is still live. That entry may lie below a stolen anchor's removal or demotion of the desktop. The new anchor then removes the old one.
- When the log names a recovery encryption key other than the kit's, the new anchor first seals a kit-signed `recovery key` entry for the kit's key. So a key that a stolen anchor planted receives no new epoch. A recovery key made in Settings also stops working, and the confirmation says so.

A forced handover is refused before it seals anything, unless one of these holds at the entry it continues from:

- The space has no key epoch yet.
- The log names this desktop's encryption key.
- For a kit handover, the log names the kit's recovery encryption key.

So a printed kit that a newer recovery key replaced cannot leave an anchor that opens no epoch. The user is told to use the newer code or to sync the desktop first.

The follow-up entries are the recovery key, the removals, and the promotion. The desktop queues them before the handover seals, so a crash does not lose them, and a refused handover withdraws them. Each is sequenced on its own, so a rejected one does not stop the rest. The confirmation says when follow-ups still wait.

## Handover authority and contests

Every replica computes handover authority from every stored entry before it selects a chain. Nothing read from the selected chain changes validity, enrollment, removal, holds, pins, or contests afterwards. So every replica selects the same head in any arrival order.

Who may hand over and change roles:

- A handover is a take: its target signs it with the admin key it holds.
- Only the printed kit's key may hand the anchor to any live enrolled desktop or server. This key is the kit lineage key, and only a rotation it signs itself replaces it.
- An installed recovery key may do the same only while its installer is the anchor, or in the epoch its own handover opened.
- Only the anchor or the kit installs a recovery key. A recovery key never replaces the kit lineage key.
- Only the anchor's own key, the kit, or an admitted recovery key changes the anchor's admin role. So another admin cannot strip the anchor of its authority.
- A kit or recovery handover demotes every other admin to member. This disarms admins that a thief planted.

Contests follow the pure rules in [Sync merge rules](../../algorithms/sync/README.md#authorization-and-exclusion). On top of those rules:

- An objection removes or demotes the take's signer or target.
- A single take without an objection stands, even beside a writer fork of the old anchor.
- A contest resolves when a contestant signs a `yield` that names the other handover. The anchor can withdraw its objection the same way. With crossed yields, the lowest hash wins.
- A kit handover wins every contest on its ancestry. A kit rotation that a leaked older kit contests is refused.
- When a writer fork of the anchor lies below a contest, the anchor stops sequencing. Only a yield or the kit continues.
- A writer with fork evidence, or a writer of a removed device, is retired. A successor that its device key certifies replaces it before it seals again.

Held devices:

- A device that any branch of a frozen epoch removes is held. Its row changes are stored, but neither applied nor dropped.
- A held device gets authorization records only, and no managed assets. About other writers, the hub only echoes what the device claimed, so the device learns nothing new from it.
- Once the contest resolves, the removal cutoff of the winning branch decides its held changes.

The record store:

- Authority reads only the record store: every authorization record, writer certificate, and fork twin a replica ever received. The store keeps them by content hash and never deletes them.
- A record counts only when its writer's certificate names the anchor device under the key that the log enrolled for it. A writer certified under any other key carries no authority.
- A device id is enrolled once for the life of the log, so its key never changes. A returning device enrolls under a new id.

## Known limits of anchor handover

- Any former admin or former anchor can force one freeze per kit cycle. This is a denial of service, never a takeover. A kit use disarms every key whose forks fall into its ancestry.
- A planted admin's take while the anchor is offline stands until the anchor returns and objects.
- Planted members stay enrolled, with no authority, until removed.
- The printed kit is the only key that rotates the kit, and the only tiebreaker. Losing the paper loses kit recovery for good.
- A recovery key made in Settings recovers a lost single admin only when uncontested. It never settles a contest.
- A leaked kit can race its owner's rotation. On one chain, the first rotation the anchor sequences wins. On forked branches, neither moves the lineage. If the thief's rotation wins, the remedy is founding a new space.
- Removed and held devices get authorization records, which carry the discovery keys in plaintext. So a held device can recognize the vault's LAN advertisements until a later rotation. Its data sessions stay closed.
- Row changes that a replica applied before a contest became known stay applied until the contest resolves.
- A frozen contest blocks enrollment, removal, and role changes for the whole vault until a yield or the kit.
- Any holder of a once-valid admin key, a removed admin included, can enroll puppets on its own fabricated branches. This grows the record store without bound but does not affect authority. Only founding the space again reclaims the storage.
- A planted live member, or an admin before its removal, can push every replica to the storage backstop in about 45 minutes per connection. Recovery then needs the kit and a user action before data sync resumes.
- Junk records can delay honest records but not reorder them. Chain walk CPU grows with the store up to the backstop.
- Junk never stops chain selection, because a record that no valid chain reaches never raises what operations wait for.
- An attacker can plant record hashes that no peer can satisfy. Peers keep requesting them, and they count toward the backstop.
- The anchor key at the local head, for example a puppet admin of a stolen anchor, can send one kit record per kit proposal ahead of the honest one. This only delays the honest record.
- An honest kit record that the selected head passed loses its kit priority, which only delays it.
- A writer can store two data operations at one sequence as fork evidence, at ever lower sequences. This grows the store only within the ingress budgets and the backstop.

## Restored anchor

The anchor's writer record names the last entry it reserved. The anchor compares that record with the selected head. A record one revision ahead is a rolled back seal. A record further ahead, or in a later epoch, means the database was restored.

A restored anchor, the coordinator or an enrolled desktop, acts as follows:

1. It moves to a successor writer before it seals anything. So no operation reuses a sequence that members still hold.
2. It answers proposals `not_anchor`.
3. It waits up to ten minutes for members to push back the log. Restarts do not extend the wait. It does not wait without other enrolled devices.
4. It seals a handover to itself that records nothing of the old state. So entries that only it had seen lose to the new epoch, and their proposals return from outboxes.

A log that holds only its charter cannot be continued. Content keeps syncing, and adding the devices again founds anew.

A database with no charter, whose writer record names an earlier log, lost the log. A backup from before founding or Reset local data causes this. The coordinator then refuses to found a new charter over it. Restoring a database that holds the log, or Reset sync state, ends the refusal.

## Recovery kit

A kit code derives two keys: the recovery admin key, and the recovery encryption key that key epochs seal to. The seed stays only in memory while a kit flow runs. Rust wipes kit code text on drop. Copies in JavaScript strings, input elements, and Tauri IPC buffers are not wiped.

Creating and confirming the kit:

- A desktop vault that does not sync yet can create its kit from the devices panel. Otherwise founding generates one.
- The seed waits in the credential store until the user confirms saving the kit by typing its last group. The seed is then deleted. Until then, its code and QR stay readable.
- A kit that the log does not name yet cannot be confirmed on a synced vault.

Recovery key from Settings:

- Only the anchor desktop makes a recovery key. Other desktops tell the user that an admin computer must.
- A recovery key does not retire the printed kit. The kit keeps the lineage, and still forces a handover, enrolls, and settles a contest.
- The new recovery key replaces the old one for later epochs. The replaced key opens no later epoch.
- A waiting key that the log names, or whose proposal still waits, is never overwritten.

Kit rotation:

- Replacing the printed kit is a kit rotation. It needs the kit code and works on any enrolled desktop.
- The old kit signs a `set role` that names the new kit's admin key, which moves the lineage. The new kit then signs the `recovery key` entry for its encryption key. So racing rotations with copies of one code never mix the keys of two kits.
- After the anchor sequences both entries, the old code signs nothing and opens no later epoch.

Using the kit on an enrolled desktop derives the key in memory and proposes making that desktop an admin. The desktop can then take the anchor.

## Quarantine

Quarantine is a device-local list that survives Reset sync state.

- Hub and client store nothing from writers of a quarantined device.
- The listener refuses a quarantined device after the TLS handshake.
- A device never exchanges with a coordinator that it quarantined.
- When the list is unreadable, the device reports it and keeps the last list it read. So a damaged file never locks out every device.
- On an admin desktop, quarantining also proposes removing the device.
- Lifting the quarantine lets the operations arrive again. Quarantine never excludes anything.
