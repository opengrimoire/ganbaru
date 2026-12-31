# People and shared spaces in sync

**Status: Partial.** People, shared spaces, write rules, and contacts are implemented. The anchor does not yet remove an admitted person who never enrolls a device, adopted spaces cannot be found through the relay, and person key rotation is not implemented.

This document defines how the authorization log admits, narrows, and removes people in a space, how their devices join and leave, and which writes every replica accepts from them. It also defines the person identity, contacts, and contact requests. [Sync](../sync.md) gives the overview, and [Sync authority](authority.md) owns writers, device keys, the anchor, and the recovery kit.

Related owners:

- [Access control](../access-control.md#access-levels) owns the access presets and what each person may do in each domain.
- [Collaboration security](../security/collaboration.md) owns the threat model and the known limits.
- [Spaces and binds](../../algorithms/sync/spaces.md) owns binds, containment, and the baseline, with worked examples.
- [Contacts and invitations](../../features/collaboration/README.md) owns the user-facing behavior.

## People and capabilities

A release build shares Notes pages, projects, Chat channels, and Chat conversations. Notes folders stay closed.

The founder in the charter owns the space and holds every capability, including bits that a build does not know. Every other person holds the union of a direct grant and a grant that the anchor mirrors from the parent of an inheriting child space. So the broadest grant wins.

A live device of a person signs each person entry. The person must hold what the entry needs:

- Admitting a person needs `invite`.
- These need `manage_members`: admitting a person the log already names, changing or removing another person, and removing another person's device. A person the log already names is one that a removal took away, or one with only an inherited grant.
- A person may always leave by removing their own direct grant.
- A grant never exceeds the signer's own capabilities or end date.
- `manage_space` comes only with `manage_members`.
- Nobody changes a person who holds more than they do.
- Nobody admits themselves or changes their own access. So an inherited or ending grant never becomes a lasting direct one.
- No entry names the owner. The owner's devices leave only by an admin removal.

## Space ownership

Only the owner's devices hold an admin role and anchor the space. The log, not the charter, names the owner from each revision. The judge of an operation reads the owner and the writer's capabilities as of the operation's authorization revision. The personal space never transfers.

A transfer of a shared space is the exception. [Ownership transfer](../security/collaboration.md#ownership-transfer) owns the offer and its checks. In the log, a transfer works like this:

- The anchor offers a new admin key to a device of a person whose direct Full access never ends.
- That device takes the anchor with a handover signed by the offered key. Its person becomes the owner from that revision.
- The offered key signs nothing else.
- An entry that narrows, ends, or gives an end date to that person's direct grant contests a concurrent take, as a removal of its target does.

The transfer has these effects:

- It demotes the previous owner's other admin devices and retires their admin keys.
- It retires the previous recovery kit and refuses every handover that this kit signs outside its ancestry. The offered key acts as the kit until the new owner rotates the kit.
- It leaves the previous owner a direct Full access grant that never ends.
- It lists no cutoffs, so the previous owner's earlier operations keep their judgment.

A private Chat channel moves its anchor between its admins instead. A channel can have several admins. [Private channels](../access-control.md#private-channels-and-direct-conversations) owns who is an admin and when the anchor moves. These rules apply in the log:

- An admin holds `manage_channels`, `invite`, `manage_members`, and `manage_space` from a current admin. The project never bounds this grant.
- Only an admin whose grant never ends takes the anchor. Every desktop in the channel offers its own admin key, so that admin's desktop takes the anchor without an offer from the current anchor.
- An admin takes the anchor when the owner names them on leaving. When the owner left the project without naming anyone, the first such admin in key order with a live desktop that offered a key takes it.
- The last admin who could take over cannot leave the channel, or the project, without naming another. Nobody else takes the anchor, so a channel whose admins all lost their desktops stays frozen.
- The project's bind then follows the anchor. After a step-down, a device of the previous admin repoints the bind. When the previous admin left the project, the new anchor repoints it at itself. See [Spaces and binds](../../algorithms/sync/spaces.md#model).

## Person device entries

The device key of a device signs its person device entry. The entry carries the device's TLS certificate and a proof made with that certificate's key, and every replica verifies it. So a TLS fingerprint enters the log only together with proof of its key.

- The log refuses, for its whole life, a device id, device key, or TLS fingerprint that it ever held. The one exception is a device that left together with its person: it enrolls again under the same keys [once the person is back](../security/collaboration.md#invitations-devices-and-stopping).
- Every replica refuses a charter, an enrollment, or a person device entry whose device id does not derive from its TLS fingerprint.
- A charter and an enrollment carry no key proof. So a space's owner can still name another installation's id there. See the [known limits](../security/collaboration.md#anchor-and-authority).
- Pairing and member admission hold a peer's claimed id to the certificate it presents in the same way.

## Joining shared and child spaces

A person's own devices join a shared space through the personal space's enrollments. This applies to a space the person founded, joined by invitation, or holds as a child of a shared space:

1. A device that holds the person key and is live in the space certifies each live device of the personal log that the space does not yet name. It gives each one the space's charter.
2. The certified device installs the charter once a parent log binds the space, and proposes its own person device entry.
3. A device live in the space forwards that proposal to the anchor.

For a space that the person joined by invitation, the device fetches the checkpoint from the anchor that the invitation named, after the anchor enrolls it. [Joining](../security/collaboration.md#joining) owns the checkpoint rules. A refused or lapsed fetch never ends the person's join on a device that holds it.

The device must be live in the personal log and in the space's parent log, with the certified device key and TLS fingerprint. The anchor checks this again when it sequences, so a device that the personal log removed never joins. In a transferred space, the owner's personal log vouches instead of the parent. A server enrolls the same way.

A device live in a shared parent joins each child space that the parent binds, without an invitation. It certifies itself with the person key and sends its proposal to the child's anchor. The anchor sequences it only when all of these hold:

- The device is live in the parent's selected log, with the certified keys, fingerprint, and kind.
- No removal of the device waits for its key rotation.
- The certificate names the requesting device, and its device key signed the proposal.
- The person is a parent member, and the parent's log binds the child under that charter.
- The child counts the person as a member. An inheriting child counts every parent member. A restricted child counts only the people it lists.

The device then fetches the child's checkpoint from that anchor and imports it against the charter digest of the bind. The anchor refuses the checkpoint to a device that the parent removed or is removing.

A device that cannot reach the child's anchor on the LAN asks through the parent's relay. This needs a desktop anchor, and the requester must be a contact of the person whose device anchors the child. The anchor applies the same gate, and grants a one-time checkpoint download only when both spaces name the same relay. It drops replayed requests. It answers a refusal only to a live device of a parent member whom the child does not list, so that device can [drop a channel made private](../../algorithms/sync/spaces.md#kept-base). It answers nothing to any other request it refuses. A space whose sharer has no relay moves changes between people only over direct links to its anchor. An anchor server counts as a relay here only while its [companion relay](../sync.md#companion-relay) is on.

A device without the person key, or one the parent's anchor enrolled, does not ask on its own. It reaches a child through the personal enrollments, once another device of its person that holds the key is live there.

## Removing people and devices

- When the personal log removes a device, the anchor of each of the owner's shared spaces removes that device there too.
- The anchor of a child removes there any device, of any person, that its parent removed.
- In a space that another person owns, a member's live device proposes removing each device that the member's personal log removed.
- Removing a person's last grant removes all of their devices in one entry, with cutoffs and a rotated discovery key, as a device removal does.
- Mirrored grants have no end date. A parent removal ends them through the next mirror.
- The anchor of a child also ends the direct grant there of a person that its parent removed. So admitting the person to the parent again restores only what the child inherits.

Only the anchor reads the clock. It ends a direct grant whose end date passed with an ordinary person removal. So a replica with a wrong clock changes nothing. The anchor runs these removals on its sync passes for every space it anchors, also when it does not coordinate.

Implementation gap: the engine lets the anchor remove a person admitted directly who enrolled no device by a deadline, as [Joining](../security/collaboration.md#joining) describes. The anchor does not run this removal yet. So an accepted invitation that never joins keeps its grant until a member removes it.

## Closing, adopting, and leaving spaces

Stop sharing removes every person who was admitted directly, other than the owner, and rotates the key. The space stays open with its owner, so sharing again is one admission. People who hold access through a parent space keep it.

A space close is a separate log entry, signed by a device of a person who holds `manage_space`. It is valid only when the owner is the only person left. No command writes one today.

The log refuses every entry after a close. The closed space keeps its rows with the owner, seals and applies nothing, and exchanges authorization records only. Content never merges back into the personal space.

A space parent entry makes a top-level shared space the child of another shared space, once. A device of a person who holds `manage_space` signs it.

- The anchor sequences the entry only when it holds the parent's log, the parent has the same owner and is open, and the parent does not descend from the space.
- With `inherit`, the anchor mirrors the parent's people. The space keeps its own direct grants.
- The anchor repeats those checks on every mirror pass, because the parent can change hands or close later. A parent that fails them gives no inherited grants.
- The entry changes only whose people the space follows, not where its rows live.

A space membership entry changes who belongs to a private Chat channel. `inherit` opens the channel to its whole project, and `explicit` closes it again. A device of a channel admin signs it.

- It is valid only in a channel that a bind of its project made private, and only when it changes who belongs. A direct conversation, a page, a project, and an adopted space refuse it.
- The anchor sequences `inherit` only while it holds the project's log, the bind is still there, and the project is open.
- The entry changes only whose people the channel follows, not its rows, its log, its key history, or its anchor.
- While the channel is open, its anchor mirrors the project's people, without `invite`, `manage_members`, and `manage_space`. So only the channel's own admins run it, before and after it opens.
- An opened channel admits no person from outside the project.
- After the channel closes, the next mirror pass removes every inherited grant, and the channel gets a new key.

A device live in the parent enrolls in an adopted space through the same child enrollment, after it asks the parent's anchor over the LAN. Asking through the relay is planned.

An adopted space has two parents: the one its charter names and the one its parent entry names. Its anchor removes any device that the charter's parent removed. It removes a device that the entry's parent removed only when that person holds no direct grant in the space. So a guest of the earlier share keeps their own grant when the project removes them. The anchor serves its checkpoint to no device that either parent lets go by these rules. A device of the owner enrolls only when both parents vouch for it.

A device purges a shared space when it leaves the space, or when a child's log removes it. In one transaction, the purge deletes every row homed in the space and the space's sync records. It writes no operation, so the remaining members keep every row.

- Leaving a parent first purges every space under it, deepest first. A child that an open join of its own names stays, and so does its parent.
- The device never purges the personal space, a space it anchors, or a space that still parents another.
- When a row of another space references a purged row, the purge fails and keeps the space whole.
- Files outside the database, such as a project's working folder, stay.

## Write rules

Every replica judges each change of an operation before it merges it. It judges the change against two things, both read only from the log:

- The manifest's write rule for the change's table.
- The capabilities that the writer's person held at the operation's authorization revision.

A refused change makes the whole operation invalid and blocks that writer's lane, so every honest replica converges without it. A writer's person is the person its device enrolled under. [Access control](../access-control.md#write-rules) gives the rules per domain.

A write rule names these:

- **Capability:** what its table needs. A table without one is owner only.
- **Root only:** only the space's root row needs the capability, apart from groups the rule leaves open. So an editor renames, restyles, and edits inside a shared Notes page or folder. Moving, archiving, trashing, or deleting the root needs `manage_space`.
- **Decision:** writes only the decided state of a row that someone else created, and records the decider. For example, accepting a Notes suggestion needs `edit_notes`.
- **Append only:** the table accepts only creates.
- **Author column:** a create must set it to the writer's person, and only the creator changes the row afterward. Another person deletes the row only with the table's deletion capability, or with `manage_space` on a table without one.
- **Deletion capability:** a tombstone needs it besides the write capability. Tables that other people's rows cascade from have one, such as Notes comments and Chat messages. So a commenter who deletes their own comment never deletes another person's reply with it.
- **Editor column:** a write may only set it to the writer's person or clear it. It grants no ownership.
- **Local references:** columns that must name a row of the operation's space. A recorded row keeps its home, whatever an operation carries for it.
- **Ancestor references:** columns that may also name a row of an ancestor space, never of a child, sibling, or unrelated space. So a link in a private channel reaches its project's channels, never the reverse.
- **Personal columns:** columns that stay empty in a shared space, because they hold one person's values. Sharing clears them, and a received non-empty value is refused.

A scope rule may also keep a row personal by an immutable column value. For example, an external working folder stays personal under a shared project.

Creators:

- The creator is fixed at creation. Every replica derives it alike, in any arrival order.
- Creator-bound tables key each row with a tag of the creator's contact id. [Author-bound row keys](../security/collaboration.md#author-bound-row-keys) owns the format and the tables.
- In a shared space, a create of such a row passes only from a writer of the person its key names. A restatement is a create too. So a share carries only its sharer's creator-bound rows.
- A participant id that is not a contact id, such as an agent's, names no person. So no member writes a row in an agent's name in a shared space.

Cascading deletions:

- A tombstone that an author or editor rule refuses passes only when it follows the deletion of a real parent, which this writer may delete.
- The cause that a tombstone names proves nothing, because the writer chooses it.
- A receiver judges a cascade over a bounded window of the writer's later operations, so every replica judges it alike.

The owner is exempt from the rules in the personal space, whose rows predate contact ids. An unknown capability bit grants nothing to anyone but the owner.

A device applies the same judgment when it seals its own changes. It seals no denied change, nor any change that depends on one. A recovery entry lists a denied edit, which stays on this device only.

## Narrowing cutoffs

Narrowing uses cutoffs, as a removal does. These events list a cutoff for each writer of the person's devices:

- An access change that drops any capability.
- An end date passing.
- A removal that leaves another grant standing.
- A mirrored narrowing.

Every operation past the cutoff becomes a late change. Someone who still holds the capability restores or discards it. A widening needs no cutoff.

- Each enrolled device has a floor: its enrollment revision, raised to the latest narrowing of its person. A writer that claims a revision below its floor is cut there, so stamping an old revision gains nothing.
- A cascade split across a cutoff becomes late changes as a whole, on every replica.
- A floor never cuts an operation held for a newer format or manifest, because only a build that reads it may judge it.
- The narrowed device keeps its own operations past the cutoff, so each edit stays recoverable. It continues with a fresh writer, judged at the new level.
- Edits that an honest device sealed offline before it learned of the narrowing also become late changes.

## Authorization log entries

An authorization log entry is a signed operation for the [anchored authority](../sync.md#topology-and-authority). It holds a signed proposal and what the anchor adds when it orders it. Entries chain by hash from a space charter that the person key signs, and every replica verifies and applies the chain.

- Admin proposals enroll, remove, set a role, resolve late rows, and hand over the anchor. [Sync authority](authority.md) owns them.
- Person and space entries admit, change access, remove, add or remove a person's device, set a space parent, change who belongs to a channel, and close a space. The proposing device signs them.
- Entry kinds that a build does not know pass through unchanged.

## Contacts and contact requests

The vault has one person identity, an Ed25519 key pair. The device without a coordinator pin creates it, on its first sync pass after enrollment or the first Contacts action that needs it. Other devices receive the identity row through sync. The private key lives in native credential storage on desktop, and under an Android Keystore key on Android.

An enrolled device that holds the identity row but not the key asks the coordinator for it over mutual TLS. The coordinator releases the key only under these conditions:

- The key is for the vault open on the coordinator.
- The device is enrolled for that vault, and the selected log has not removed it.
- The log does not hold the device in an anchor handover contest.

The device stores the key only when it matches the public key in its identity row. Removing a device does not erase the copy it already received. Person key rotation is not implemented.

Every message that the person key signs starts with its own signature domain, so a signature for one kind never verifies as another. Keys that encode a weak Ed25519 point are refused, because anyone could forge signatures under them.

Contact requests are the only messages that the coordinator accepts without a client certificate. A request carries the signed requester card and the recipient's current card nonce. A signed status poll lets only the requester learn the outcome. The coordinator follows these rules:

- It verifies signatures before it writes anything.
- It rejects a stale nonce as a revoked card.
- It keeps one pending request per key, and caps how many it holds.
- It answers a blocked requester exactly as it answers an accepted write.

On the requester, a status answer applies only to a request that is still pending. So a cancel or block made during a poll wins. Only an explicit unblock clears a block.

A desktop that finds no LAN path leaves the same request in the mailbox that the card names. A copy that arrives both ways is one request. An answer by mailbox goes only to a request that arrived by mailbox. The requester counts it once, and only for a pending, unexpired request that it sent to the key that signed the answer. [Network and privacy](../security/network-and-privacy.md#current-network-surfaces) records the bounds.

Contacts, contact requests, and the card replicate concurrently, and every device may write them. The identity row does not replicate this way. Contacts changes resolve without a visible conflict or recovery entry.

Contact merge rules:

- The person public key keys a contact row. So removing a person on one device and adding them on another settle on one row.
- Removing or unblocking a contact keeps the row with a `removed` standing and no trust. Readers treat it as no contact, and a later add revives it.
- Concurrent standing changes rank blocked above removed above active. Only an explicit unblock undoes a block.
- Within one standing, the narrower trust wins, summed over both scopes. So a concurrent revocation is never widened back, at the cost that a widening of one scope can lose to a narrowing of the other.

Contact request merge rules:

- An answer outranks a pending state, and acceptance outranks every other answer.
- A request deleted on one device while another answers it stays deleted.
- Duplicate pending requests from two devices both survive. Lists show the newest per person and direction, and an answer to one closes the others.
- Accepting a request verifies its stored card signature again, because the row may come from another device.

Concurrent card regenerations keep the higher card revision, so every device signs the same card afterward.

Admission refuses invalid keys and times, and a request that expires more than its 7 day lifetime plus 1 day past its creation. Only a device that does not follow a coordinator closes an expired request or one dated ahead of its clock. So a follower with a bad clock never closes requests for the vault.
