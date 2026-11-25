# Collaboration security

Status: Partial. The invitation, acceptance, invitation code, and mailbox contact message formats and their checks, and the join state machine, are implemented in source in `ganbaru-collaboration`, and checkpoint transfer in `ganbaru-sync-replica`; the app contacts store admits mailbox contact requests through them and uses no other format yet. No scope kind is shareable in a release build. The intended behavior is owned by [Contacts and invitations](../../features/collaboration/README.md); authority is owned by [access control](../access-control.md) and [Synchronization](../sync.md).

## Hostile input

Invitations, acceptances, codes, redemptions, and mailbox contact messages come from another person or through an untrusted relay. Every format decodes under a fixed bound, refuses trailing bytes and unknown versions, and checks its signature against the key that must have made it: an invitation against the inviting device's key, whose certificate the inviter's person key signed; an acceptance and a redemption against the person key their card or device certificate names; a code against the card it carries. A mailbox message must also have been signed by that same person, so a relay or a third person cannot forward someone else's invitation, acceptance, contact request, or contact response as their own.

## No grant without the space log

Nothing in these formats admits a person or reveals a space key. Issuing an invitation produces the `PersonAdmit` proposal the inviter's device signs, and accepting it produces the invitee's `PersonDevice` proposal with a TLS proof; only the anchor's sequencing under the space log's rules for the signer's capabilities admits anyone, and key envelopes follow that log. The issuing side mirrors those rules (invite, or manage members for a person the log names; management grants need manage members; no grant above the inviter's own bits or access end) so a doomed invitation is refused early, but the log stays the authority. An invitation names exactly one invitee, who cannot be the inviter or the space's founder, and the inviter's ledger accepts each invitation at most once and refuses a revoked or expired one. A revoked invitation yields a `PersonRemove`, which needs manage members, so an inviter with only invite cannot withdraw an admission once proposed; an expired one keeps its admission in the log until removed.

The anchor endpoints and relay settings an invitation carries are claims, checked only for shape and bounds. The invitation's anchor address only reaches a device that can build the checkpoint, over the member dial path, which applies the handoff dial policy (`authorize_dial_target`) and pins the TLS fingerprint; a hostile address yields at most a checkpoint the import refuses. The join state machine makes the space usable only after an exchange with the anchor the imported log names, by device id and certificate fingerprint, so the anchor's identity comes from the verified log. Relay settings from an invitation are never dialed: the relay carries no checkpoints, and a joined device reads relay settings from the log's server configuration. The service that drives a join over these pieces is not wired yet.

## Joining

A checkpoint is built only for a device the selected log enrolls, with no removal pending at the head, not held by an anchor contest, and sealed to the encryption key the log certifies for it; the request names no key. A device whose person or device removal is pending cannot import either. A join moves through one state type (awaiting enrollment, importing, confirming, joined, or ended) whose in-flight phases carry an attempt number, so a late result cannot move a retry. An enrollment unseen by the invitation's expiry ends the join, and an ended join that may hold rows asks for a purge.

Expiry is enforced on the invitation and its acceptance: neither is received, accepted, or admitted by the inviter's ledger after the invitation's expiry, and the joiner ends its own join at expiry. The `PersonAdmit` already proposed is not withdrawn by expiry in the log: a lapsed admission keeps the invitee admitted until a device holding manage members removes it, which is why a second invitation to that person is refused at issue.

## Codes

A code carries the inviter's card and a 128-bit one-time token, matched in constant time. A code takes one redemption, a wrong token leaves it unchanged, and a redemption only waits for the inviter's approval, which yields the redeemer's verified card; admission then needs an ordinary invitation, so a leaked code cannot admit anyone. Open codes (a redemption left unanswered past an invitation lifetime stops counting), pending invitations per space and per invitee, and received invitations per sender and in total are capped; invitations from senders that are not contacts share a smaller pool, so keys anyone can mint cannot fill the room contacts need.

## Receipt and trust

An invitation from a blocked sender is dropped before it is decoded. One from a contact with an active invitation permission is presented, with a once permission consumed; any other is held for review. Nothing is accepted on receipt. Mailbox contact requests pass the LAN request checks (card and request signatures, the current card nonce, not from this person). They then go through the same admission as LAN requests in the contacts store: no automatic trust, a blocked requester dropped with the same outcome as an admitted one, one pending request per person, and the received pending cap. The relay poll that delivers them is not wired yet.

The relay inbox caps messages per unknown sender key, not per source, so one source with many keys can fill the unknown-sender set and block new contact requests for up to 8 days, the mailbox message lifetime with clock tolerance. Rotating the mailbox by issuing a new card is the mitigation.

## Limits of this step

The ledgers and the inbox keep no storage of their own: replay and revocation hold across restarts only once the caller persists their records. A contact keeps the verified card it handed over, which is where a contact's mailbox and encryption key come from; a later card that names a different encryption key is refused.

A narrowing contested by a concurrent ownership take freezes sharing changes in that space until the candidate yields. There is no bounded resolution: letting the recovery kit settle it would let a previous owner undo any transfer, so a candidate that never yields stalls sharing changes there, and the interface must show that state.

A person device certificate names a device id the person chooses, and the log refuses an id another device already holds, so another person can enroll an unused id first and block that installation in the space. Binding the id to the proven device key closes this before cross-person membership ships.
