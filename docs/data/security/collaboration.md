# Collaboration security

Status: Partial. The invitation, acceptance, invitation code, and mailbox contact message formats and checks, the join state machine, checkpoint transfer, and the desktop mailbox pass are implemented in source, with physical two-person acceptance pending. This document owns the collaboration threat model, invariants, and [known limits](#known-limits). A release build shares Notes pages, projects, Chat channels, and Chat conversations; Notes folders stay closed, because a folder needs its project and no space carries one. [Contacts and invitations](../../features/collaboration/README.md) owns the intended behavior, and [access control](../access-control.md) and [Synchronization](../sync.md) own authority.

## Threat model

| Adversary | Can try | Answer |
| --- | --- | --- |
| Member with Can edit | Write rows outside the space, forge another author, flood, plant content for an agent | Invariants 2, 3, 4, and 10, operation and space bounds, and quarantine on any device; vandalism within their rights is attributed and reversible through history and recovery |
| Member with Can view or Can comment | Write beyond their level with a modified client | Invariant 3 on every replica: the operation is invalid and their writer stops being accepted |
| Removed person | Keep reading, keep writing, rejoin with an old invitation | Invariant 8, key rotation, cutoffs and late changes, and single-use invitations; what they already hold cannot be recalled |
| Relay operator or thief of its disk | Read, forge, replay, or drop records and mailbox messages | Records, assets, and mailbox messages are sealed and signed; the relay sees the metadata [Network and privacy](network-and-privacy.md#relay-encryption) lists and can withhold delivery |
| Stranger who breaks into the relay beside an anchor server | Reach the vault, its keys, or the home network from there | The relay runs as a separate confined process that starts only with its [confinement](network-and-privacy.md#companion-process); it then has the powers of a relay operator |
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
10. **Agent ceiling:** no turn starts for another person's message without the owner's grant for that person and space and an API key that may serve other people, and such a turn never exceeds Ask, uses remembered approvals, or runs a command without the owner's approval.
11. **Hostile bytes:** every decoder of remote bytes is bounded, and every surface reachable before authentication is rate limited and capped.
12. **No leaked labels:** a shared row carries no title, name, or path of a row outside its space.
13. **Deny by default:** unknown capability bits, levels, and entry kinds grant nothing.
14. **Device state stays home:** nothing device-local, no path, provider setting, credential reference, or approval, enters any space.
15. **Determinism:** an authorization decision depends only on the operation, the log up to its revision, and merge state, never on a local clock or setting.

## Author-bound row keys

Notes comment threads, comments, and suggestions, Chat items, messages, revisions, and mention references, and Projects task history rows take row keys that commit to their creating person. In a shared space, the write rules hold a Create whose key names another person. So a modified client cannot rewrite another person's row with a forged Create.

Task history written before the vault had a person identity names no actor. Before a share, the sharer's device records the sharer as the actor and rekeys those rows to commit to the sharer. This is safe because only the sharer's own writes exist outside every shared space.

## Hostile input

Invitations, acceptances, codes, redemptions, and mailbox contact messages come from another person or through an untrusted relay. The desktop mailbox pass admits them only through these checks:

- Every format decodes under a fixed bound and refuses trailing bytes and unknown versions.
- An invitation must verify against the inviting device's key, which the inviter's person key certified.
- An acceptance or a redemption must verify against the person key that its card or device certificate names.
- A code must verify against the card it carries.
- The same person must also sign the mailbox message, so nobody can forward another person's invitation, acceptance, or contact message as their own.

A mailbox message from a newer build counts as newer, not malformed, only after its sender signature verifies. The device keeps it sealed in a bounded local store and opens it again after an update. Meanwhile Sync says this device needs an update.

## No grant without the space log

Nothing in these formats admits a person or reveals a space key. Issuing an invitation produces a `PersonAdmit` proposal that the inviter's device signs. Accepting it produces the invitee's `PersonDevice` proposal with a TLS proof. Only the anchor admits a person, when it sequences the proposal under the space log's rules. Key envelopes follow that log.

The issuing side refuses a doomed invitation early, but the log stays the authority. It requires:

- Invite, or manage members for a person that the log names.
- Manage members for a grant of management capabilities.
- No grant above the inviter's own capabilities or access end.

An invitation names exactly one invitee, who cannot be the inviter or the space's founder. The inviter's ledger accepts each invitation at most once and refuses a revoked or expired one. Withdrawing an invitation yields a `PersonRemove`, which needs manage members. So an inviter with only invite cannot withdraw a proposed admission.

### Endpoints and checkpoint grants

The anchor endpoints and relay settings in an invitation are unverified claims. They cannot give the joiner a false space:

- The joiner dials the anchor address with the pinned member dial path, so a hostile address yields at most a checkpoint that the import refuses.
- The space becomes usable only after the anchor that the imported log names confirms the log head. So the anchor's identity comes from the verified log, not from the invitation.
- The joiner reads a checkpoint from the invitation's relay only under a one-time grant. The bytes must match the grant's digest and size, so a hostile relay can withhold or corrupt a checkpoint but cannot forge one.
- A joined device reads relay settings from the log, not from the invitation.

The grant travels in a sealed `CheckpointGrant` mailbox message from the invitation's inviter. It names the invitation, the space, and the joining device key, and never a relay. The fetch secret never enters collaboration records or logs, and the relay keeps only its digest. A join refuses a spent grant and one older than the grant it holds.

### Join confirmation

After the import, the space stays in the joining state: the device seals nothing in it and moves no operations, keys, or files. The join becomes joined only when the anchor that the held log names reports a log head that this device selects, no lower than the imported head. This blocks a stale or forked checkpoint.

When the anchor is unreachable, a signed head can come over the relay. The current anchor signs it over the space, the epochs, the joining device, and a fresh nonce from the joiner, valid for 24 hours. So a relay or member can withhold an answer, but cannot replay one from another request, space, or superseded anchor.

A removal that the records bring ends the join. An ended, left, or refused join purges the space, and until the purge succeeds the device seals, exchanges, and serves nothing for it. A refused or lapsed join leaves the space in place while the device holds its parent space and the space's own log names the device. An invitation to a space that the person owns cannot be accepted.

After the join, the device dials the invitation's anchor endpoints only while the log's anchor still has the device id and fingerprint that the invitation names.

## Joining

A device builds a checkpoint only for a device that the selected log enrolls, with no removal pending and no anchor contest. The builder seals the checkpoint to the encryption key that the log certifies for that device, never to a key the request names. A device whose removal is pending cannot import either.

The checkpoint carries the current epoch's space key, so a joiner that no direct link reaches can use the relay. The joiner accepts that key only while the selected chain announces its relay access key for that epoch, so a builder cannot hand over a key of its own choice.

A join moves through one state type: awaiting enrollment, importing, confirming, joined, or ended. A device that restarts resumes at confirmation instead of importing again. An enrollment not seen by the invitation's expiry ends the join and purges what it holds.

After the invitation's expiry, the inviter's ledger refuses the invitation and its acceptance, and the joiner ends its own join. Expiry does not withdraw a `PersonAdmit` already proposed: the invitee stays admitted until a member who manages members removes them. For that reason, the issuing side refuses a second invitation to that person.

The engine lets the anchor remove a person admitted directly who enrolled no device by a deadline. The anchor reads the deadline against its own clock, because log entries carry no anchor time. Each deadline names the revision of its `PersonAdmit`, so it never removes a person admitted again. The anchor's pass does not run this removal yet ([known limits](#membership-and-joining)).

## Codes

A code carries the inviter's card and a 128-bit one-time token, matched in constant time. A code takes one redemption, and a wrong token leaves it unchanged. A redemption only waits for the inviter's approval, which yields the redeemer's verified card. Admission then needs an ordinary invitation, so a leaked code cannot admit anyone.

These counts are capped:

- Open codes.
- Pending invitations per space and per invitee.
- Received invitations per sender and in total. Senders that are not contacts share a smaller pool, so keys that anyone can mint cannot crowd out contacts.

### Issuing and approval

A code has the same issue checks as an invitation, except the access end ([known limits](#membership-and-joining)). Only the desktop that polls the person mailbox and anchors the space issues it. That device keeps the code's offer locally, because the code itself names no scope.

Redeeming makes the inviter a contact allowed one invitation. An existing contact keeps its trust, and a blocked person is refused. The redeemer sends the signed redemption to the mailbox that the code's card names, sealed to the card's key. Redemptions travel by mailbox only.

Only the issuing device takes a redemption, while it holds the offer, and never from a blocked sender. Approval checks invite in the offer's space again. It makes the redeemer a contact with no message or invitation trust, then issues the invitation. A repeated approval delivers the same invitation again and never issues a second admission.

### Refusals and expiry

The issuing device sends a refusal to the redeemer when the code was revoked or expired, so the redeemer stops waiting. It answers only a signed redemption that carried the token, so a person who never held the code learns nothing. The redeemer accepts a refusal only from that code's inviter.

Every code is signed for the longest lifetime, a week, and the issuing device keeps the shorter expiry the person chose. Expiry uses the time the relay stored the redemption, because the redeemer's clock is not trusted. The relay is the sharer's own server, and its time never passes the signed week, so trusting it widens nothing.

## Ownership transfer

Ownership transfer is an offer and an answer over the person mailbox.

- Only the owner offers, on the desktop that anchors the space, and only when the space has no child space.
- The candidate is an active member who is not the owner.
- An offer lasts at most seven days, and a newer offer replaces an open one.
- The candidate keeps an offer only from the active owner in the selected log. The owner counts an answer only from the named candidate.
- A declined offer never comes back through a replay.

While an accepted offer is current, the owner's anchor checks in the log that the candidate still has full access with no expiry, and that the taking desktop is a live enrolled desktop of theirs. Then it sequences that desktop's admin role. The taking desktop seals a handover to itself, which makes the candidate the owner and the desktop the anchor. The former owner keeps full access as a member.

The anchor withdraws a granted admin role when the offer expires untaken or the candidate no longer qualifies. So a stored offer never moves ownership by itself.

## Receipt and trust

A block is a contact row in the blocked state, so it also covers a person met only in a shared space. In a direct conversation with a blocked person, the device hides what they and their agents post after the block. That time is the sender's claim, so this boundary is advisory.

An invitation from a blocked sender is dropped before decoding. One from a contact with an active invitation permission is presented, and a once permission is consumed. Any other is held for review. Nothing is accepted on receipt.

Mailbox contact requests pass the same signature checks and admission as LAN requests:

- No automatic trust.
- A blocked requester is dropped with the same outcome as an admitted one.
- One pending request per person.
- A cap on received pending requests. Strangers never displace a contact or a person this person sent a request to.

The relay inbox caps messages per unknown sender key ([known limits](#relay-and-metadata)). Contacts and people whose answer is pending have their own share.

A mailbox contact response is accepted once, only for a pending, unexpired request that this person sent to that sender. It grants only the trust chosen when sending. A request signature names the recipient's card nonce and the request id, so moving a request between LAN and mailbox gains nothing.

A contact keeps the verified card it handed over, which is the source of its mailbox and encryption key. A later card that names a different encryption key is refused.

## Member directory

`collaboration_space_members` holds the display name, optional full name, and color that a person publishes in a shared space, so people who are not contacts still show a name.

- The row lives in the space its `space_id` names. An unresolved value is never treated as personal.
- A person admitted at the operation's revision writes only their own row, whatever their capabilities. So a view-only member can publish a name.
- Membership is judged as of the operation's revision, so a later removal or transfer never changes the verdict.
- Names pass the same display text rules as every other person's name.
- A contact name wins over a directory name.

The row also carries the person's signed contact card, so members can send each other contact requests. A reader uses a card only when its signature verifies, its key is the row's person, and it comes from an active member. So a card copied into another row is ignored. Avatars are not replicated yet.

## Scope context

`collaboration_scope_context` holds the kind, title, and color of up to four nearest ancestors of a space's shared root, as its managers choose to show them. So a member who cannot see those ancestors still gets a shell to open the root from.

- Writing or deleting a row needs `manage_space`. Every receiver holds a forged change as invalid and never applies it.
- The values carry only what the manager publishes, never an ancestor id.
- The values are bounded like the shell they fill.

For a shared Chat channel, the context is its project. Notes roots show nothing above the root.

## Scoped commands

Every command that acts on a shared scope first resolves the scope's space and the caller's standing, through one capability check that fails closed. An unshared or pending scope is refused as not shared. A caller who is not an active member, or lacks the capability, is refused as not permitted.

Member changes mirror the anchor's rules: manage members to change others, never the owner or oneself, and never above the caller's own access. Anyone may remove themselves. These commands only queue a device-signed entry, so the anchor stays the authority.

A build refuses to share a kind it does not open before it writes anything.

### Child spaces

A scope whose root lies in a shared space founds a child space, which the parent's anchor signs into the parent's log. A shared child inherits membership, and a restricted child has explicit membership. Each parent member's device enrolls into the child through the child's anchor.

A removal from the parent also ends the person's direct grant in the child, and a later readmission to the parent does not restore it. When the person also inherits a grant there, the direct grant ends a few passes after the inherited one.

Founding rules:

- A page or folder child needs the parent's owner on the anchoring device.
- Any active member founds a private Chat channel, with `manage_channels`, or a direct conversation, from their desktop, which anchors it.
- A child keeps the membership kind it was founded with. A private Chat channel is the exception, as [Opening a private channel](#opening-a-private-channel) describes.
- A scope that holds rows another person or an agent created is refused, because the founder cannot restate them. An open Chat channel that becomes private is the exception. Its child [keeps the rows as the project's log signed them](../../algorithms/sync/spaces.md#kept-base).
- Only the project's owner makes an open channel private, on the desktop that anchors the project.
- The people who stay are recorded on that desktop before the child exists. Until each is admitted, their devices hear that the channel is catching up, never that it does not list them.
- A device drops a channel only when the person who anchors it answers that it does not list the device's person. The answer names the project, the channel, and the device. A device ignores an answer from anyone it did not ask.

The share dialog shows the reason a scope cannot be shared, from the same checks the command runs. The command still refuses on its own.

The remaining child gaps limit availability only, and none shows a row to a person the child does not count. A device that lacks a relay path or the person key in the child holds none of its rows until the gap closes.

### Opening a private channel

A private channel can open to its whole project, and close again. The entry is signed into the channel's own log.

- Only an admin of the channel opens it. The project's owner and managers cannot, because opening shows the channel's whole history to everyone in the project.
- The project's people get no authority over the opened channel through the project. The channel's admins keep it.
- An agent grant that covers everyone in the channel also covers the people who arrive with the project. The confirmation says so.
- Only the channel's owner closes it, on the desktop that anchors it. That desktop first grants the people who stay access of their own, and ends the direct grants of the others. The closing entry comes last, so an interrupted change leaves the channel open and never keeps a person nobody chose.
- A device purges the channel when its person does not stay. It enrolls again when the channel lists the person again, as after a new invitation.

### Invitations, devices, and stopping

Only the device that polls the person mailbox and anchors the space issues an invitation. It sends the invitation to the invitee's mailbox when their card names one, and otherwise returns it for a code or QR.

A person's other devices, including later ones, join the person's shared spaces through personal device enrollments ([Synchronization](../sync.md)).

A person who lost their access can be invited again, and comes back on the devices they used before:

- Each device enrolls again under the same keys, with a fresh writer. Its operations from before the removal keep their cutoff.
- Only a device that left together with its person returns. A device that was removed by itself never does.
- A device that was offline for the removal still holds its earlier copy. The new join takes that copy over only when the log enrolls the device again, and only against a head that the anchor reports directly.
- A new invitation never deletes a copy by itself. Only a log that no longer lists the device does.

Stopping sharing needs the owner on the anchoring device. Transferring ownership refuses a space that parents other spaces. Withdrawing an invitation queues the removal before it saves the revoked record, so a restart never leaves the invitation revoked with the invitee still admitted. A command that reports a failure cancels its queued entry, so the failure never takes effect later.

## Collaboration records

The personal `collaboration_records` table keeps issued invitations, issued codes, received invitations, and joins. So replay and revocation hold across restarts and on every device of the person. A device verifies each row's signatures again, and sets aside a row that fails.

States only move forward, so concurrent writes on two devices never move a record back. Only the issuing device honors an acceptance or a redemption, so one writer consumes a single-use item. A proposal, grant, or approval goes out only after its state is written, so a stale copy never answers twice.

### Acceptances and resends

The issuing device answers a repeat of the same acceptance for seven days: it forwards the enrollment, or sends a fresh relay checkpoint grant when the device is enrolled but cannot reach the anchor. Fresh grants have a small, persistent budget. Any other acceptance, such as one from a second device of the invitee, is a replay.

The accepting device resends its acceptance until a grant answers it or the join ends.

### Person mailbox polling

On desktop, one device creates the person mailbox, names it in the cards it signs, and alone polls it. The polling device:

- Never admits a message twice, also across restarts.
- Gives each sender a bounded share of its seen messages, so no sender fills it.
- Files invitations under the sender's contact standing.
- Answers acceptances only for invitations it issued, and only while the invitee holds access in the space's selected log.

### Accepting, leaving, and purges

Accepting, declining, and leaving are desktop commands on the person's own records and need no space capability. Only the device that accepted an invitation drives its join. A joined record never makes a space usable by itself: the device must hold the space and be enrolled by its log.

A join ends on a person removal, a removal of the accepting device, or a leave. A person removal or leave purges the space on every device of the person. A device removal purges that device only, so the person's other devices keep the space. A removed accepting device is not replaced, so the person joins again from a new invitation.

A device that left purges the space locally without writing an operation, so the remaining members keep every row. The anchor never purges.

## Known limits

These hold in the current build and keep every invariant above unless a line says otherwise.

### Removal and copies

- A removed person keeps every row, file, and message their devices received before the removal. Removal stops future delivery only, and the interface says so.
- A device that leaves purges its own copy, but nothing can make another person's device purge.

### Private channel anchors

- After the previous channel admin left the project, a former channel admin who is still a member can send an old channel log before the real successor does.
- A repoint through a relay lapses after about 8 days. If the project's anchor stays offline that long after the previous admin left the channel, the repoint waits until that person leaves the project.

### Relay and metadata

- The relay cannot read records, assets, or mailbox messages, but it sees the unpadded metadata that [Network and privacy](network-and-privacy.md#relay-encryption) lists.
- A relay can withhold or replay authorization records but not forge them. A member may act on an older log until it meets another member directly.
- A relay, an admin, or a member with many addresses can delay proposals through the relay until a direct link. Nobody gains authority, because only the anchor reads proposals, under the usual checks. The relay authenticates no device, so the anchor refuses a proposal when the author's device is quarantined or not live. It also refuses a relayed device enrollment while any device of that person is quarantined.
- A proposal stays valid for 8 days after signing, so one withdrawn after its deposit can still be sequenced in that time.
- An ownership move to another desktop completes only while the two desktops reach each other directly.
- A join confirmed through the relay is as current as a head at most 24 hours old. A relay that withholds a later removal shows the new member that older state.
- A relay join can stall until a direct link, for example when a key epoch predates the new device's published key.
- A removed person reads nothing new through the relay once the next key epoch is registered there. Before that, they can read what an unaware device pushes. [Network and privacy](network-and-privacy.md#relay-encryption) owns the details.
- A relay restored from a backup accepts an older key epoch, and its credential, until an up-to-date device registers the newer one.
- A removed or demoted admin keeps relay authority until a live admin completes a relay pass. On a companion relay, this ends when the server learns of the removal. A malicious current admin can lock the others out of the relay.
- The relay beside an anchor server shows that server's public address to everyone who shares with the person. [Companion process](network-and-privacy.md#companion-process) lists what its confinement leaves open.
- Another user of the same relay who knows a space id can claim it first, which leaves that space on direct links only.
- Answering a contact request that arrived by mailbox shows this device's IP address to the requester's relay.
- The mailbox caps messages per unknown sender key, not per source. One source with many keys can block new contact requests for up to 8 days. A new mailbox and card is the mitigation.
- Every project member sees that a private channel or direct conversation exists, its kind, and when it was founded, but never its name, people, or rows.

### Anchor and authority

- Each space has a single anchor as its root of trust. A compromised anchor can admit or remove anyone there, and the recovery kit and handover are the only remedy. A multi-anchor quorum is not built.
- A stolen person key acts as that person. Person key rotation is not built.
- A charter and an enrollment carry no proof of the TLS key. A space owner can name another installation's id and fingerprint, which locks that installation out of the space. Quarantining that id drops the real device in every space. Other members cannot do this.
- After a forced handover, the relay gets no new key epoch until the new anchor's first relay pass. Until the replaced anchor learns of the handover, it can still confirm a joiner.
- A narrowing contested by a concurrent ownership take freezes sharing changes in that space until the candidate yields. The recovery kit does not settle it, because a previous owner could then undo any transfer.
- A transfer keeps no cutoffs for the previous owner, so their earlier operations are still judged as the owner's.
- A member can found a private channel or direct conversation after a transfer is offered. The founder keeps owning and anchoring it after the take.
- A member-founded private channel or direct conversation is anchored on the founder's desktop, and every project member learns its listener addresses. It uses the relay only when the founder's relay is the project's relay.
- A private channel's anchor moves only between its admins, never to the project's owner by that role. The last admin names another before leaving. When the anchor's person leaves the project, another admin's desktop takes the anchor.
- The project's log keeps only a pointer to a channel's anchor, never its keys or rows. Only a verified channel handover moves the pointer.
- A channel whose admins all lost their desktops, or a direct conversation whose founder did, stays readable. Nobody can be admitted or removed there, and its key never rotates again.
- A phone founds no private channel or direct conversation, because founding needs the person key. A desktop of the same person carries out the founding.

### Membership and joining

- An expired invitation keeps its admission in the log until a member who manages members removes it.
- A join lapses at the invitation's expiry only while it waits for enrollment, so a join stuck importing or confirming does not end by itself.
- After a restart, a join refuses only grants older than the one it holds, not every spent one.
- A code does not check the offered access end against the issuer's own. The log refuses it when the invitation follows.
- A restricted channel narrows with its project: when the project narrows a person, a grant raised in that channel is narrowed too.

### Shared content

- Sharing a channel or conversation shares every earlier revision of edited messages.
- Making a channel private protects what is written afterwards. Messages from before stay in the project's log, which every project member's device holds, people who join later included. The app does not show them there, but a modified client can read them.
- A device of a person left out keeps showing the channel until it reaches the channel's anchor or relay.
- A channel that closes again keeps only later messages from the people left out. Their devices received the earlier history while it was open.
- A device learns that a channel opened when it next asks the channel's anchor, at most 10 minutes after both are online.
- Agent work items in a shared channel show members the kind and timing of the owner's agent work, though not its content.
- A channel reference keeps its label when it names a channel outside the space, so the message carries that channel's name (invariant 12).
- A conversation whose project the invitee does not hold lands on their devices with no project and no channel.
- Inline comment anchors in Notes carry no author binding.

### Agents

- Granted work for another person can run in the folder or environment of earlier work in the same reply thread, not always the project's primary folder. Channel access still bounds it.
- The owner's agents already in a channel read invitees' messages as context, marked untrusted.
- A person whose membership has an end date is never served by another person's agent, because grant checks read no clock.
- A mention seen before a concurrent revoke can start a run. The run stops after its current provider turn.
- Remote requests ignore references, the explicit target, channel sources, and model changes. Delegation is refused in shared conversations, and standing and remembered approvals lapse there.
- When the executing desktop's provider is not ready, no device runs the granted work.
