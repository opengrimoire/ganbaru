# Collaboration security

Status: Partial. The invitation, acceptance, invitation code, and mailbox contact message formats and their checks are implemented in source in `ganbaru-collaboration`; the app contacts store admits mailbox contact requests through them and uses no other format yet. No scope kind is shareable in a release build. The intended behavior is owned by [Contacts and invitations](../../features/collaboration/README.md); authority is owned by [access control](../access-control.md) and [Synchronization](../sync.md).

## Hostile input

Invitations, acceptances, codes, redemptions, and mailbox contact messages come from another person or through an untrusted relay. Every format decodes under a fixed bound, refuses trailing bytes and unknown versions, and checks its signature against the key that must have made it: an invitation against the inviting device's key, whose certificate the inviter's person key signed; an acceptance and a redemption against the person key their card or device certificate names; a code against the card it carries. A mailbox message must also have been signed by that same person, so a relay or a third person cannot forward someone else's invitation, acceptance, contact request, or contact response as their own.

## No grant without the space log

Nothing in these formats admits a person or reveals a space key. Issuing an invitation produces the `PersonAdmit` proposal the inviter's device signs, and accepting it produces the invitee's `PersonDevice` proposal with a TLS proof; only the anchor's sequencing under the space log's rules for the signer's capabilities admits anyone, and key envelopes follow that log. The issuing side mirrors those rules (invite, or manage members for a person the log names; management grants need manage members; no grant above the inviter's own bits or access end) so a doomed invitation is refused early, but the log stays the authority. An invitation names exactly one invitee, who cannot be the inviter or the space's founder, and the inviter's ledger accepts each invitation at most once and refuses a revoked or expired one. A revoked invitation yields a `PersonRemove`, which needs manage members, so an inviter with only invite cannot withdraw an admission once proposed; an expired one keeps its admission in the log until removed.

The anchor endpoints and relay settings an invitation carries are claims, checked only for shape and bounds. The join step is to dial them through the handoff dial policy and take the anchor's identity from the verified log rather than from the invitation; until it lands nothing dials them.

Expiry is enforced on the invitation and its acceptance: neither is received, accepted, or admitted by the inviter's ledger after the invitation's expiry. The `PersonAdmit` already proposed is not withdrawn by expiry in the log; withdrawing it for a lapsed invitation belongs to the join step, and until then a lapsed admission keeps the invitee admitted, which is why a second invitation to that person is refused at issue.

## Codes

A code carries the inviter's card and a 128-bit one-time token, matched in constant time. A code takes one redemption, a wrong token leaves it unchanged, and a redemption only waits for the inviter's approval, which yields the redeemer's verified card; admission then needs an ordinary invitation, so a leaked code cannot admit anyone. Open codes (a redemption left unanswered past an invitation lifetime stops counting), pending invitations per space and per invitee, and received invitations per sender and in total are capped; invitations from senders that are not contacts share a smaller pool, so keys anyone can mint cannot fill the room contacts need.

## Receipt and trust

An invitation from a blocked sender is dropped before it is decoded. One from a contact with an active invitation permission is presented, with a once permission consumed; any other is held for review. Nothing is accepted on receipt. Mailbox contact requests pass the LAN request checks (card and request signatures, the current card nonce, not from this person). They then go through the same admission as LAN requests in the contacts store: no automatic trust, a blocked requester dropped with the same outcome as an admitted one, one pending request per person, and the received pending cap. The relay poll that delivers them belongs to the join step.

The relay inbox caps messages per unknown sender key, not per source, so one source with many keys can fill the unknown-sender set and block new contact requests for up to 8 days, the mailbox message lifetime with clock tolerance. Rotating the mailbox by issuing a new card is the mitigation.

## Limits of this step

The ledgers and the inbox keep no storage of their own: replay and revocation hold across restarts only once the caller persists their records. A contact keeps the verified card it handed over, which is where a contact's mailbox and encryption key come from; a later card that names a different encryption key is refused.
