# Collaboration security

Status: Partial. The invitation, acceptance, invitation code, and mailbox contact message formats and checks, the join state machine, checkpoint transfer, and the desktop mailbox pass are implemented in source, with physical two-person acceptance pending. This document owns the collaboration threat model, invariants, and [known limits](#known-limits). A release build shares Notes pages, projects, Chat channels, and Chat conversations; Notes folders stay closed, because a folder needs its project and no space carries one. [Contacts and invitations](../../features/collaboration/README.md) owns the intended behavior, and [access control](../access-control.md) and [Synchronization](../sync.md) own authority.

## Threat model

| Adversary | Can try | Answer |
| --- | --- | --- |
| Member with Can edit | Write rows outside the space, forge another author, flood, plant content for an agent | Invariants 2, 3, 4, and 10, operation and space bounds, and quarantine on any device; vandalism within their rights is attributed and reversible through history and recovery |
| Member with Can view or Can comment | Write beyond their level with a modified client | Invariant 3 on every replica: the operation is invalid and their writer stops being accepted |
| Removed person | Keep reading, keep writing, rejoin with an old invitation | Invariant 8, key rotation, cutoffs and late changes, and single-use invitations; what they already hold cannot be recalled |
| Relay operator or thief of its disk | Read, forge, replay, or drop records and mailbox messages | Records, assets, and mailbox messages are sealed and signed; the relay sees the metadata [Network and privacy](network-and-privacy.md#relay-encryption) lists and can withhold delivery |
| Attacker on the same LAN | Impersonate a peer, probe listeners | Pinned mutual TLS, hourly discovery tags, and bounded, rate-limited frames before authentication |
| Stranger with a leaked invitation code | Join | Invariant 9: the inviter sees the redeemer's name and verification code and must approve |
| Contact who spams or phishes with invitations | Flood the inbox, pose as someone else | Invite trust enforced on receipt, caps, expiry, and the sender's verification code beside each invitation |
| Stolen or cloned member device | Act as that member | Device removal by its person, fork evidence, and quarantine; a stolen person key is that person |
| Compromised anchor | Admit or remove anyone in its spaces | The anchor is a space's root of trust; the recovery kit and handover are the only remedy |

## Invariants

Every collaboration change keeps these, and every replica enforces them on its own:

1. **Seal firewall:** a change seals into a space only when its row's home resolves to that space, checked again on the finished operation.
2. **Containment:** an operation of a space creates, changes, or deletes only rows homed in that space, and a key that exists in another space is never accepted from it.
3. **Capability:** every change is allowed by the writer's person's capabilities at the operation's authorization revision.
4. **Author binding:** a column that names an author equals the writer's person, and a person-bound row is written only by that person.
5. **Serve only to members:** operations, checkpoints, records, and assets of a space go only to a device its log enrolls and has not removed, or leave sealed under the space's key.
6. **Asset reach:** an asset is served for a space only while a live row of that space, or one it offers for recovery, references it.
7. **Membership authority:** membership and binds change only through anchor-sequenced entries signed by an admin key whose person held the capability.
8. **Removal:** after a removal applies, a replica refuses the removed writers past their cutoffs, stops serving them, and seals nothing more for the space until it holds the new epoch.
9. **Admission:** a person is admitted only through an invitation naming their key, which follows an approved code redemption when they were not a contact.
10. **Agent ceiling:** no turn starts for another person's message without the owner's grant for that person and space, and such a turn never exceeds Ask, uses remembered approvals, or runs a command without the owner's approval.
11. **Hostile bytes:** every decoder of remote bytes is bounded, and every surface reachable before authentication is rate limited and capped.
12. **No leaked labels:** a shared row carries no title, name, or path of a row outside its space.
13. **Deny by default:** unknown capability bits, levels, and entry kinds grant nothing.
14. **Device state stays home:** nothing device-local, no path, provider setting, credential reference, or approval, enters any space.
15. **Determinism:** an authorization decision depends only on the operation, the log up to its revision, and merge state, never on a local clock or setting.

## Author-bound row keys

These rows take row keys that commit to their creating person: Notes comment threads, comments, and suggestions; Chat items, messages, revisions, and mention references; and Projects task history rows.

- In a shared space, the write rules hold a Create whose key names another person. So a modified client cannot rewrite another person's row with a forged Create that leaves the row's creation out of its context, whatever clock it claims.
- Thread anchors follow their thread's creator. Reactions and reply threads keep keys derived from their content.
- Task history written before the vault had a person identity names no actor. Before the share is asked, the sharer's device records the sharer as the actor of each such row. It also rekeys rows that name the sharer under a key that does not commit to them. The new key commits to the sharer and derives from the old key, and the row keeps its values and time. This is safe because only the sharer's own writes exist outside every shared space. The sharer's devices that adopt the same row converge on one row.

## Hostile input

Invitations, acceptances, codes, redemptions, and mailbox contact messages come from another person or through an untrusted relay. The desktop mailbox pass admits contact requests, invitations, acceptances, code redemptions, ownership answers, and checkpoint grants only through these checks.

Every format decodes under a fixed bound and refuses trailing bytes and unknown versions. Its signature must verify against the key that must have made it:

- An invitation: the inviting device's key, whose certificate the inviter's person key signed.
- An acceptance or a redemption: the person key that its card or device certificate names.
- A code: the card it carries.

That same person must also sign the mailbox message. So a relay or a third person cannot forward someone else's invitation, acceptance, contact request, or contact response as their own.

A mailbox message whose signed plaintext, kind, or body version is newer than this build counts as newer, not malformed, only after its sender signature verifies. The polling device admits it under the same replay and sender shares. Before it acknowledges the message, it keeps it sealed in the local `collaboration_mailbox_deferred` table, at most 256 messages, each until its own expiry. It opens the message again on each start, so an update reads it instead of losing it. While any deferred message waits, Sync says this device needs an update. When the table is full, the message stays unacknowledged on the relay. The sealing in the clear header is frozen, because a recipient cannot authenticate a sealing it cannot open.

## No grant without the space log

Nothing in these formats admits a person or reveals a space key. Issuing an invitation produces a `PersonAdmit` proposal that the inviter's device signs. Accepting it produces the invitee's `PersonDevice` proposal with a TLS proof. Only the anchor admits a person, when it sequences the proposal under the space log's rules for the signer's capabilities. Key envelopes follow that log.

The issuing side mirrors the log's rules to refuse a doomed invitation early, but the log stays the authority. The issuing side requires:

- Invite, or manage members for a person that the log names.
- Manage members for a grant of management capabilities.
- No grant above the inviter's own bits or access end.

An invitation names exactly one invitee, who cannot be the inviter or the space's founder. The inviter's ledger accepts each invitation at most once and refuses a revoked or expired one. A revoked invitation yields a `PersonRemove`, which needs manage members, so an inviter with only invite cannot withdraw a proposed admission. For expiry, see [Joining](#joining).

### Endpoints and checkpoint grants

The anchor endpoints and relay settings in an invitation are claims, checked only for shape and bounds.

- The anchor address only reaches a device that can build the checkpoint, over the member dial path. That path applies the LAN sync dial policy and pins the TLS fingerprint. A hostile address yields at most a checkpoint that the import refuses.
- The space becomes usable only after an exchange with the anchor that the imported log names by device id and certificate fingerprint, or from a head that anchor signed. So the anchor's identity comes from the verified log.
- Invitation relay settings are dialed only to read a checkpoint under a one-time grant, before any space authentication. The bytes must match the grant's SHA-256 and size, so a hostile relay can withhold or corrupt a checkpoint but cannot supply one the import accepts.
- A joined device reads relay settings from the log's server configuration.

The grant travels in a sealed `CheckpointGrant` mailbox message. Its sender must be the invitation's inviter, and its body must name the invitation, the space, and the joining device key. It never names a relay, so a sender cannot point the joiner at a server that the signed invitation does not name. The fetch secret never enters collaboration records or logs, and the relay keeps only its digest. A device keeps a grant only from the inviter of an open join. A join never accepts a grant whose locator it already spent, or one older than the grant it holds.

### Join confirmation

While the join waits for enrollment, it fetches the checkpoint from the invited anchor and keeps only endpoints of a dialable shape. Any failure before that fetch succeeds counts as still waiting, until the invitation expires.

After the import, the engine keeps the space joining: the device seals nothing in it and moves no operations, keys, or files, and its hub serves the space for record exchange only. The gate clears only in the transaction that records the join as joined, and only when the anchor that the held log names, after any handover that the exchanged records bring, reports a log head that this device selects. That head must be no lower than the imported head, and the imported entry must stay selected.

When the anchor is unreachable, its head can come over the space's relay. It must carry the signature of the device that the held log names as anchor now. The signature covers the space, the charter, both epochs, the joining device, and a random nonce that the joining device drew for this join within the last 24 hours. The confirming transaction checks all of it and uses the nonce up. The anchor answers only a request signed by the device it names, while that device is live, unheld, and unquarantined, and while the anchor would seal for the space. So a relay or member can withhold or replace an answer, but cannot reuse one from before the request, from another space, or from a superseded anchor. No relay failure ends a join.

A removal that the records bring ends the join. An ended, left, or refused join purges the space with its installation writer files. Until the purge succeeds, every pass retries it, and the device seals, exchanges, and serves nothing for the space. A refused purge reports its reason in the space status.

After the join, the space's pass dials the invitation's anchor endpoints only while the selected log's anchor has the device id and certificate fingerprint that the invitation names. So a handover to another device stops those dials, and every dial stays pinned to the fingerprint that the log enrolled.

## Joining

A device builds a checkpoint only for a device that the selected log enrolls, with no removal pending at the head and no anchor contest holding it. The builder seals the checkpoint to the encryption key that the log certifies for that device. The request names no key. A device whose person or device removal is pending cannot import either.

The checkpoint carries the current epoch's space key when the builder holds it, because a joiner that no direct link reaches needs it to use the relay. It carries no key of another epoch. The joiner accepts the key, at the import and at every later use, only while the selected chain announces its relay access key for that epoch. So a builder cannot hand over a key of its own choice. An envelope of the joiner's own takes precedence.

A join moves through one state type: awaiting enrollment, importing, confirming, joined, or ended. The in-flight phases carry an attempt number, so a late result cannot move a retry. An enrollment not seen by the invitation's expiry ends the join, and an ended join that may hold rows asks for a purge. The in-flight phases record as waiting. So a device that restarts while it holds the space resumes at the confirming exchange with the anchor its held log names, instead of importing again. A lapsed join of a held space also asks for a purge.

After the invitation's expiry, neither the invitation nor its acceptance is received, accepted, or admitted by the inviter's ledger, and the joiner ends its own join. Expiry does not withdraw a `PersonAdmit` already proposed. The invitee stays admitted until a device holding manage members removes them or the anchor ends the admission. For that reason, the issuing side refuses a second invitation to that person.

The engine lets the anchor remove a person admitted directly who enrolled no device by a deadline. The anchor takes the deadline from its own issued records and reads it against its own clock, because log entries carry no anchor time. Each deadline names the revision of its `PersonAdmit`, so it never removes a person admitted again, or one who enrolled a device under that admission and later removed it. The anchor's pass does not run this removal yet ([known limits](#membership-and-joining)).

## Codes

A code carries the inviter's card and a 128-bit one-time token, matched in constant time. A code takes one redemption, and a wrong token leaves it unchanged. A redemption only waits for the inviter's approval, which yields the redeemer's verified card. Admission then needs an ordinary invitation, so a leaked code cannot admit anyone.

These counts are capped:

- Open codes. A redemption left unanswered past an invitation lifetime stops counting.
- Pending invitations per space and per invitee.
- Received invitations per sender and in total. Invitations from senders that are not contacts share a smaller pool, so keys that anyone can mint cannot fill the room that contacts need.

### Issuing and approval

A code has the same issue checks as an invitation. Only the desktop that polls the person mailbox and anchors the space issues it, for a person who holds invite and offers no more than their own access. The access end is checked only when the invitation follows ([known limits](#membership-and-joining)).

A code names no scope, so the issuing device keeps its offer in the local `collaboration_code_offers` table, written before the code record. The offer lasts until one of these happens:

- The invitation that follows an approval reaches the redeemer's mailbox.
- The redemption is declined or dismissed.
- The offer lapses at the code's expiry plus an invitation lifetime. An issued invitation moves the lapse to its own expiry.

Redeeming first makes the inviter a contact allowed one invitation. An existing contact keeps its trust, and a blocked person is refused. Then the redeemer sends the signed redemption to the mailbox that the code's card names, sealed to the card's encryption key. Redemptions travel by mailbox only; there is no LAN path for them.

The pass takes a redemption only on the device that issued the code and still holds its offer, and never from a blocked sender. Approval needs invite in the offer's space again. It makes the redeemer a contact with no message or invitation trust, saves the approved state, and only then issues the invitation. So an approval whose issue failed is retried while its offer lasts.

The offer row records the issued invitation's id before delivery starts. A repeated approval delivers that same invitation again and never issues a second admission. If a restart lost the id, it takes the open ledger invitation to the redeemer with exactly the offered title, capabilities, and access end. The approvals list returns the pasteable text until delivery succeeds, and the mailbox pass retries delivery on each pass. An accepted, withdrawn, or expired invitation ends the offer. Dismissing an approved code forgets the offer, while its invitation stays pending until withdrawn from the scope's access view.

### Refusals and expiry

The issuing device sends a code refusal to the redeemer's mailbox in these cases:

- A redemption of a code that the issuing device revoked.
- A redemption of a code that had expired when the relay stored it.
- The revocation of a code that someone redeemed.

The refusal says whether the code was revoked or expired, so the redeemer stops waiting. A code revoked because it expired counts as expired. The device answers only a signed redemption that carried the token, so a person who never held the code learns nothing and cannot draw more refusals than the redemptions they send. The redeemer marks a waiting code revoked or expired only when the refusal comes from that code's inviter. Sending is best effort, and an undelivered refusal leaves the code waiting until it lapses.

Every code is signed for the longest lifetime, a week. The issuing device keeps the expiry the person chose, never later than that, in its offer row, and drops a redemption that reached the relay at or after it. Expiry uses the time the relay reports it stored the redemption, because the redeemer's clock is not trusted. That time is never later than the issuing device's clock and never past the signed week. A redemption stored in time counts even when the desktop polls it later. The relay is the sharer's own server, so trusting its storage time widens nothing beyond the signed bound. A code past its kept expiry stops counting toward the open code limit, and the device revokes it when the next code is made.

## Ownership transfer

Ownership transfer is an offer and an answer over the person mailbox. Each is a bounded message kind that names the offer id and the space.

Only the owner may offer, on the desktop that anchors the space and polls the person mailbox, and only when the space has no child space. The candidate must be an active member who is not the owner. A new offer replaces an earlier open one for the space, and is refused while an accepted one is still being carried out. An offer lasts at most seven days. An expired offer, or an answer after the offer's expiry, is dropped.

The candidate keeps a received offer only when the sender is the active owner in the space's selected log and the offer names the candidate. An answer counts only from the named candidate, for an offer that the owner still holds open.

Both sides keep offers in the local `collaboration_transfer_offers` table:

- The candidate keeps at most one open offer per space. Only a newer offer replaces it, and never while an accepted one is being carried out.
- A decline forgets the offer. The candidate keeps the newest declined offer time per space in the local `collaboration_declined_transfer_offers` table until every offer made at or before it has expired, so a replayed offer never comes back.
- An acceptance stores the taking desktop, its admin key for the space, and its member listener endpoints.

While an accepted offer is current, the owner's anchor checks in the space log that the candidate is still an active member with full access and no expiry, and that the taking desktop is a live enrolled desktop of theirs. Then it sequences that desktop's admin role with the named key. The taking desktop seals a handover to itself, which makes the candidate the owner and the desktop the anchor. The former owner keeps full access as a member.

The anchor never offers the admin role for an expired offer or a narrowed or removed candidate. It withdraws a granted admin role once the offer's expiry plus a ten-minute take grace has passed, or when the candidate no longer qualifies. So a stored row never moves ownership by itself. The owner keeps an accepted offer until the take or that withdrawal is reported, and the candidate forgets one twenty minutes past its expiry.

The owner's anchor keeps dialing the taking desktop at its answered endpoints, held in a device-local hint per space, until the take reaches it. Other members learn the new anchor's endpoints only through their existing peer and invitation paths.

## Receipt and trust

A block is a contact row in the blocked state, so it covers a person met only in a shared space the same way as a former contact. A block made by key alone takes the name and color that the person publishes in the space. In a direct conversation with a blocked person, the device hides what they and their published agents post after the block, judged by the creation time the sender claims. So this boundary is advisory, not proven.

An invitation from a blocked sender is dropped before decoding. One from a contact with an active invitation permission is presented, and a once permission is consumed. Any other is held for review. Nothing is accepted on receipt.

Mailbox contact requests pass the LAN request checks: card and request signatures, the current card nonce, and not from this person. Then they go through the same admission as LAN requests in the contacts store:

- No automatic trust.
- A blocked requester is dropped with the same outcome as an admitted one.
- One pending request per person.
- The received pending cap. Strangers never displace a contact or a person this person sent a request to.

The relay inbox caps messages per unknown sender key, not per source ([known limits](#known-limits)). Contacts and people whose answer is pending have their own share, so strangers cannot crowd them out.

A mailbox contact response is accepted once, only for a pending, unexpired request that this person sent to the message's sender. It grants only the trust chosen when sending. These rules keep both sides in agreement:

- A request goes by mailbox only when the sender's card names a mailbox for the answer.
- The request row is stored before the message leaves, and removed only when the relay certainly did not take it. A retry is the same request.
- A request lapses on the recipient's side no later than on the sender's.

An acceptance is sent only while its requester is an active contact. A request signature names the recipient's card nonce and the request id, and is the same over the LAN and the mailbox. Moving a request between the paths gains nothing, because both store a request once by that id.

## Member directory

`collaboration_space_members` (sync table 450) holds the display name, optional full name, and color that a person publishes in a shared space. It has one row per space and person, so people who are not contacts still show a name.

- The row lives in the space its `space_id` column names, in canonical lowercase hex. A missing, null, or malformed value is unresolved and is never treated as personal. A vault without a shared space still resolves a member row instead of sealing it as personal.
- The write rule needs the `member` requirement bound to the `person_id` author. A person admitted at the operation's revision writes only their own row, whatever their capabilities, so a view-only member can publish a name.
- Membership is judged as of the operation's revision, from the access history of the selected chain. The owner at that revision counts, and so does each person whose latest grant change at or below it left them admitted. So a later removal, readmission, or ownership transfer never changes the verdict. A removed or never admitted person is denied.
- Names and full names pass the same display text rules that every client applies before it shows another person's name.
- The people projection shows a contact name first, then the directory name, then an unknown placeholder with a stable color. The directory entry of the space being viewed comes first, otherwise the lowest space id.

The row also carries the person's current signed contact card, so members can send each other contact requests. Sync checks only its shape, the card prefix and at most 944 characters, because a replicated row cannot tell which person signed it. A reader uses a card only when its signature verifies, its key is the row's person, and it comes from an active member of an active shared space. So a card copied into another row is ignored. A device republishes its person's card on join and profile change, never for a new signing time alone. A device without the person key or the person mailbox keeps the card another device published while its nonce and profile still match. Avatars are not replicated yet.

## Scope context

`collaboration_scope_context` (sync table 451) holds the kind, title, icon, and color of up to four nearest ancestors of a space's shared root, as its managers choose to show them. So a member who cannot see those ancestors still gets a shell to open the root from.

- The rows live in the space that their `space_id` names, with the same unresolved rule as the member directory.
- Writing or deleting a row needs `manage_space`. An honest member without it drops the change at seal, and every receiver holds a forged one.
- The values carry only what the manager publishes, never an ancestor id.
- The values have the bounds of the device shell they fill: a known kind, a displayable title of at most 200 characters, an icon of at most 128 characters, and a palette slot from 0 to 31.

On desktop, the device that shares a Chat channel writes the channel's project as the one ancestor. Every device whose person manages the space refreshes the context on each mailbox pass and join change. It uses rows it holds only; a root or project it lacks leaves the context as it is. A title past its bound is cut. The icon is always omitted, because a project has none and a member does not hold its image. Notes roots show nothing above the root and write nothing. A member device fills its device-local shell for each joined folder, page, or channel whose project it does not hold. It does this after a join change, on each mailbox pass, and after a sync pass that applied context rows.

## Scoped commands

Every command that acts on a shared scope first resolves the scope's space and the caller's standing there, through one capability check that fails closed. An unshared or pending scope is refused as not shared. A caller who is not an active member, or lacks the capability, is refused as not permitted.

Member changes mirror the anchor's person rules: manage members to change others, never the owner or oneself, and never above or past the caller's own access. Anyone may remove themselves. These commands only queue a device-signed entry for the space's pass, so the anchor's sequencing stays the authority.

A build refuses to share a kind it does not open, with a typed not shareable error, before it writes anything. For an open kind, the coordinator's sync pass founds the space and refuses a root whose rows its baseline cannot restate.

### Child spaces

A scope whose root the merge state homes in a shared space founds a child space. The parent's anchor signs the child into the parent's log. For a private Chat channel or direct conversation, the founding member's desktop proposes the child, and the parent's anchor sequences it. A shared child uses `inherit` membership, and a child made restricted uses `explicit`.

Child founding has its own switch, separate from the shareable kinds and open in a release build. When the switch is closed, sharing such a scope or making it restricted fails with a typed child spaces closed error, before any key is derived or anything is written. The sync runtime refuses a child founding request the same way. The scope access view reports `childSpacesOpen`, so the interface can explain it.

For a private scope, the access view also reports one typed share block, computed by the same checks as the share command: not shareable, desktop only, child spaces closed, not the parent's owner, parent anchored elsewhere, and holds rows of others. A private Chat channel or direct conversation reports only the first three. So the dialog states the reason before it asks for anything, and the command still refuses on its own.

The bind re-homes the child's rows on every parent member's device. Each member's device then enrolls into the child through the child's anchor, over the parent's channel or the relay ([Synchronization](../sync.md)). The remaining gaps limit availability only, and none shows a row to a person the child does not count:

- A member whose relay path lacks what it needs holds none of the child's rows until the gap closes.
- So does a device whose person has no device holding the person key in the child yet: one without the key, or one enrolled with the parent's anchor after a handover outside the founder's personal log.
- When the parent removes a person who holds a direct and an inherited grant in the child, the direct grant ends a bounded number of passes later, once the mirror has removed the inherited one.

Founding rules:

- Founding a page or folder child needs the parent's owner on the anchoring device.
- Any active member founds a private Chat channel, with `manage_channels`, or a direct conversation, from their desktop, which anchors it.
- A child keeps the membership it was founded with: a change is refused as membership fixed. The same change on a top-level space is refused as not a child space.
- A scope that holds a row its baseline cannot restate is refused as holding rows of others. Such a row is one another person or an agent created, or one that names such a row. Restating those rows into the child is not built, and they would otherwise stay behind in the parent.

### Invitations, devices, and stopping

Issuing an invitation is refused on a device that does not poll the person mailbox or does not anchor the space. The device queues the admission in the space's outbox before it saves the issued record. Then it sends the invitation to the invitee's mailbox when their card names one, and otherwise returns it for a code or QR.

A person's other devices, including those added later, join the person's shared and child spaces through the personal device enrollments that [Synchronization](../sync.md) owns.

Stopping sharing needs the owner on the anchoring device. Stopping sharing and transferring ownership both refuse a space that parents other spaces. Withdrawing an invitation queues the removal in the space's outbox before it saves the revoked record. So a restart in between leaves the invitation pending with its removal queued, never revoked with the invitee still admitted. A command that stops waiting for the pass cancels its queued admission or removal before it reports the failure, so a reported failure never takes effect later. Each active member publishes their own directory row, with the key-derived color, on join and after a profile change, within one pass interval.

## Collaboration records

The personal `collaboration_records` table keeps issued invitations, issued codes, received invitations, and joins. So replay and revocation hold across restarts, and every device of the person sees them. A row comes from one of the person's own devices, yet the device decodes it under the same bounds as a message, verifies its signatures again, and requires its key to name the id it holds. A row that fails is set aside and never reopens anything, because an unknown invitation or code is refused when answered.

Each state starts with a rank that merges ahead of the clock, so concurrent writes on two devices never move a record back. Invitations go pending, then accepted or revoked. Codes go issued, then redeemed, then answered. Joins go waiting, then joined, then ended.

Only the issuing device honors an acceptance or a redemption: the invitation names it in its device certificate, and the code record names it. So one writer consumes a single-use item, and the person's other devices see it and may revoke it. A save writes a state only over a lower rank and reports what it wrote. The proposal, grant, or approval that a state stands for goes out only after its row is written, so a stale copy never answers twice.

### Acceptances and resends

An accepted invitation keeps the hash of the enrollment it honored. The issuing device answers the same acceptance again when it arrives within seven days:

- While the log lacks the device, it forwards the enrollment.
- Once the log enrolls the device, it sends a relay checkpoint grant, at most five more times, ten minutes apart. The local `collaboration_regrants` table counts them, so a restart never resets the budget.

Any other acceptance, such as one from a second device of the invitee, is a replay.

An invitee resends until its join confirms, so a repeat that finds the device enrolled means it could not reach the anchor. The issuing device then has its sync service build the device's checkpoint and upload it to the relay that the space log names, and sends the grant sealed to the invitee's card. The ten-minute spacing runs from each attempt, so a failing delivery never uploads more often. Only a delivered grant counts against the five.

When two devices of the invitee accept before their records sync, each drives the join while it keeps its own acceptance or holds the space, so the enrolled one always imports. The other waits, and a lapse it reaches never ends a join that a sibling already recorded as joined.

The accepting device keeps its signed acceptance in the local `collaboration_acceptances` table. It resends it in a fresh mailbox message, with a backoff from thirty seconds to six hours, until a grant answers it or the join ends.

### Person mailbox polling

On desktop, the device that created the person mailbox keeps it in the local `collaboration_mailbox` row, names it in the cards it signs, and alone polls it. The polling device:

- Acknowledges each page after it routes it, refused entries included.
- Keeps the seen message ids in the row, so a restart never admits a message twice. When the set is full, it leaves the rest unacknowledged on the relay until ids lapse.
- Gives each contact at most a sixteenth of the id set and an unknown sender four ids, so no one sender fills it. A message past a sender's share is refused and acknowledged, so it is dropped, not delayed.
- Routes again a resent acceptance whose body repeats one admitted from the same sender, without taking a share or an id.
- Files invitations under the sender's contact standing.
- Answers acceptances only for invitations it issued, and only while the invitee holds access in the space's selected log.
- Sends and resends kept acceptances.

### Accepting, leaving, and purges

Accepting, declining, and leaving are desktop commands on the person's own records and need no space capability. Accepting signs a certificate for this device with the person key and keeps the acceptance for the pass to send. Leaving is refused unless this device drives a join that has not ended; a person may still leave by removing their own direct grant ([Synchronization](../sync.md)).

Only the device that accepted an invitation drives its join. A joined record never makes a space usable by itself: the device must hold the space and be enrolled by its log. A join ends on a person removal, a removal of the accepting device, or a leave. A removal of any one device purges that device only, so the person's other enrolled devices keep the space.

A join record names the device of the person that last drove it. A removal or leave it records purges the space on every device of the person, while a refusal or lapse purges only the device it names.

A device that the personal log removes leaves each joined space through a `PersonDeviceRemove` that another live device of the person in that space proposes. A removed accepting device is not replaced, because only it was enrolled, so the person joins again from a new invitation.

A device that left purges the space locally without writing an operation, so the remaining members keep every row and see only the removal. The anchor never purges. A space that parents another is purged after its child.

A contact keeps the verified card it handed over, which is the source of the contact's mailbox and encryption key. A later card that names a different encryption key is refused.

## Known limits

These hold in the current build and keep every invariant above unless a line says otherwise.

### Removal and copies

- A removed person keeps every row, file, and message their devices received before the removal; removal stops future delivery and cannot recall copies, and the interface says so.
- A device that leaves purges its own copy, but nothing can make another person's device purge.

### Relay and metadata

- The relay cannot read records, assets, or mailbox messages, but it sees the sizes, timing, source addresses, opaque ids, and mailbox ids that [Network and privacy](network-and-privacy.md#relay-encryption) lists, and nothing pads them.
- A relay can withhold or replay sealed authorization records, so a member may act on an older log until it meets another member. It cannot add or change one: members apply them only through the chain verification of a direct link.
- A relay or a space admin can drop or withhold sealed proposals, and a member with many source addresses can fill the lane part that holds unsigned ones. So a proposal may wait for a direct link. Nobody gains authority there: only the anchor reads proposals, under the checks of a direct proposal, and it bounds how many it takes at a time.
- The relay authenticates no device, so the anchor maps the author's key to the devices the log gives it. It refuses when one is quarantined or none is live, which also keeps recovery keys off this path, and refuses a device enrollment when any device of that person is quarantined.
- A proposal travels for 8 days after its signed time, so a withheld one never applies later, but one withdrawn after its deposit can still be sequenced inside that time.
- A self-nomination is answered only over the link the nominee authenticated, so a space follows its owner's anchor to another desktop only while those two desktops reach each other directly.
- A join confirmed over a relay is as current as the head the anchor signed for it, at most 24 hours earlier, so a relay that withholds a later removal shows the new member the space as of that head.
- A member that fills the unsigned lane, or an admin that replaces the answer, delays a relay join until the devices meet. So does a key epoch sealed before the new device published its encryption key, because the log delivers that epoch to published keys only. A device confirmed before that epoch with no published key cannot open it through the relay either, and needs a direct link.
- A removed person keeps what they already fetched and reads nothing new through the relay once the space's next key epoch is registered there; before that they can read what a device unaware of the removal pushes, but nothing from a device that stored it. A member that colludes can stop the relay until the anchor's next pass but cannot restore the credential; [Network and privacy](network-and-privacy.md#relay-encryption) lists what an old credential still sees.
- A relay restored from a backup takes the key epoch it held then as current, so a removed device's credential of that epoch works again until an up-to-date device registers the newer one.
- A removed or demoted admin's key keeps its relay authority until a live admin device that learned of the change completes a relay pass, and a malicious current admin can lock the others out of the relay ([Network and privacy](network-and-privacy.md#relay-encryption)).
- Another user of the same relay with the right to claim there, who knows a space id, can claim it before the sharer does, which leaves that space on direct links only.
- After the relay refuses to be named on a space, the anchor waits an hour before it asks the same relay again, and the space uses direct links meanwhile.
- Answering a contact request that arrived by mailbox shows this device's IP address to the relay on the requester's card.
- The mailbox caps messages per unknown sender key, not per source, so one source with many keys can block new contact requests for up to 8 days, the message lifetime with clock tolerance; moving to a new mailbox and handing out a new card is the mitigation.
- A private channel or direct conversation is a child space in the project's log, so every project member sees that one exists, its kind, how many there are, and when each was founded, though never its name, people, or rows.

### Anchor and authority

- Each space has a single anchor, which is its root of trust: a compromised anchor can admit or remove anyone there, the recovery kit and handover are the only remedy, and a multi-anchor quorum is not built.
- A stolen person key acts as that person; person key rotation is not built.
- A charter and an enrollment carry no proof of the TLS key, only a device id that derives from the fingerprint beside it. A space owner who saw another installation's id and fingerprint can name both there with a device key of their own, which refuses that installation in the space for the life of its log without lending its keys or TLS identity. Quarantine covers the whole vault, so quarantining that id drops the real device in every space. A person device entry proves the TLS key, so other members cannot do this.
- After a forced handover members register no key epoch on the relay until the new anchor's first relay pass, and a joiner whose log does not hold the handover yet can still be confirmed by the replaced anchor while that desktop has not learned of it.
- A narrowing contested by a concurrent ownership take freezes sharing changes in that space until the candidate yields, with no bounded resolution, because letting the recovery kit settle it would let a previous owner undo any transfer.
- A transfer keeps no cutoffs for the previous owner, so their operations at revisions before the transfer are still judged as the owner's.
- A transfer checks for child spaces only when it is offered, so a member can found a private channel or direct conversation under the project before the candidate takes it, and the founder keeps owning and anchoring it afterwards.
- A private channel or direct conversation a member founds is anchored on the founder's desktop, whose listener addresses the project's anchor reports to every project member, listed or not. Its people exchange it through a relay only when the founder's personal relay is the one the project names, and directly otherwise.
- A private channel's anchor moves only between its admins: people a current admin made admin with an entry the anchor sequenced, never the project's owner by that role. The last admin names another before leaving the channel or the project. When the anchor's person leaves the project, the first admin in key order whose admin grant never ends takes the anchor, from a desktop that offered its key.
- The new channel anchor then proposes a child anchor entry in the project's log, with the channel's charter and records. The project's anchor sequences it only when those records verify and end in a sequenced handover to the device it names, at a higher epoch than the pointer it replaces. It keeps only the pointer, never the channel's keys or rows. The project's owner and non-admins cannot repoint a channel, and every project member's desktop reaches the channel through the newest pointer. A pointer whose proof exceeds the relay's record size moves only over the LAN.
- An admin who leaves with nobody else in the channel either names a project member, whom their desktop admits as admin before leaving, or deletes the channel, which stops sharing and archives it. A channel whose admins all lost their desktops, and a direct conversation whose founder did, stays readable, but nobody can be admitted or removed there and its key never rotates again. The project's owner can still remove its only admin from the project, which leaves the channel in that state.
- A phone founds no private channel or direct conversation, because founding signs a charter with the person key and names the founding device as anchor. It records a start in the person's own space, and only a desktop of that person that holds the person key acts on it. The always-on server never acts on a start, because it never holds the person key.
- A start's ids derive from the start, so the project's log refuses a second bind of its root and exactly one founding holds. A desktop whose claim lapsed while it founded can still have its own held rows of that start refused there, and it discards them on that desktop only.

### Membership and joining

- An expired invitation keeps its admission in the log until a member who manages members removes it, because the anchor's pass does not yet remove people admitted directly who never enrolled.
- A join lapses at the invitation's expiry only while it waits for enrollment, so one stuck importing or confirming does not end by itself.
- The checkpoint locators a join spent live in memory, so after a restart a join refuses only grants older than the one it holds.
- A checkpoint can be an honest but stale prefix of the log, so an imported one stays unused (nothing is written or exchanged but authorization records) until the anchor confirms the log head, over a direct link or with a signed head through the relay.
- A code checks the offered capabilities against the issuer's but not the offered access end, so a code can offer an end past the issuer's own, which the log refuses when the invitation follows.
- A restricted channel is an explicit child like a private channel, so when the project narrows a person, a grant raised in that channel is narrowed too.

### Shared content

- Editing a message input adds a revision and leaves the earlier one as a row, so sharing a channel or conversation restates every revision row it holds.
- Work update, approval request, question, and review packet items in a shared channel show members the kind and timing of the owner's agent work, though not its content.
- A channel reference keeps its label snapshot when it names a channel outside the space, so the message seals that channel's name (invariant 12).
- A conversation root whose project the invitee does not hold lands on their devices with no project and no channel.
- Inline comment anchors in Notes carry no author binding.

### Agents

- Granted work for another person runs in the folder or execution environment of earlier work in the same reply thread when there is some, not always the project's primary folder; channel access still bounds it.
- The owner's agents already in a channel at their own level read invitees' messages as context, marked untrusted.
- A person whose membership has an end date is never served by another person's agent, since grant checks read no clock.
- A mention seen before a concurrent revoke can start a run, and the gate before each provider turn lets at most its current turn finish.
- Remote requests ignore references, the explicit target, channel sources, and model changes, delegation is refused in shared conversations, and standing and remembered approvals lapse there.
- When the executing desktop's provider is not ready, no device runs the granted work.
