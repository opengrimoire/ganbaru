# Collaboration security

Status: Partial. The invitation, acceptance, invitation code, and mailbox contact message formats and their checks are implemented in source in `ganbaru-collaboration`; the app does not use them yet. No scope kind is shareable in a release build. The intended behavior is owned by [Contacts and invitations](../../features/collaboration/README.md); authority is owned by [access control](../access-control.md) and [Synchronization](../sync.md).

## Hostile input

Invitations, acceptances, codes, redemptions, and mailbox contact messages come from another person or through an untrusted relay. Every format decodes under a fixed bound, refuses trailing bytes and unknown versions, and checks its signature against the key that must have made it: an invitation against the inviting device's key, whose certificate the inviter's person key signed; an acceptance and a redemption against the person key their card or device certificate names; a code against the card it carries. A mailbox message must also have been signed by that same person, so a relay or a third person cannot forward someone else's invitation, acceptance, contact request, or contact response as their own.

## No grant without the space log

Nothing in these formats admits a person or reveals a space key. Issuing an invitation produces the `PersonAdmit` proposal the inviter's device signs, and accepting it produces the invitee's `PersonDevice` proposal with a TLS proof; only the anchor's sequencing under the space log's rules for the signer's capabilities admits anyone, and key envelopes follow that log. The issuing side mirrors those rules (invite, or manage members for a person the log names; management grants need manage members; no grant above the inviter's own bits or access end) so a doomed invitation is refused early, but the log stays the authority. An invitation names exactly one invitee, who cannot be the inviter or the space's founder, and the inviter's ledger accepts each invitation at most once and refuses a revoked or expired one. A revoked invitation yields a `PersonRemove`, which needs manage members, so an inviter with only invite cannot withdraw an admission once proposed; an expired one keeps its admission in the log until removed.

The anchor endpoints and relay settings an invitation carries are claims. Anchor endpoints are dialed only as LAN targets under the handoff dial policy and pinned by the anchor's TLS fingerprint; the relay settings are dialed only after the joined space log confirms them.

## Codes

A code carries the inviter's card and a 128-bit one-time token, matched in constant time. A code takes one redemption, a wrong token leaves it unchanged, and a redemption only waits for the inviter's approval, which yields the redeemer's verified card; admission then needs an ordinary invitation, so a leaked code cannot admit anyone. Open codes, pending invitations per space and per invitee, and received invitations per sender and in total are capped.

## Receipt and trust

An invitation from a blocked sender is dropped before it is decoded. One from a contact with an active invitation permission is presented, with a once permission consumed; any other is held for review. Nothing is accepted on receipt. Mailbox contact requests pass the LAN request checks (card and request signatures, the current card nonce, not from this person). They must then go through the same admission as LAN requests in the contacts store (no automatic trust, a blocked requester dropped, one pending request per person, and the received pending cap); that routing is not wired yet.

The relay inbox caps messages per unknown sender key, not per source, so one source with many keys can fill the unknown-sender set and block new contact requests for up to 8 days, the mailbox message lifetime with clock tolerance. Rotating the mailbox by issuing a new card is the mitigation.

## Limits of this step

The ledgers and the inbox keep no storage of their own: replay and revocation hold across restarts only once the caller persists their records. Contact cards are not yet stored durably, so the caller supplies a verified card when it needs a contact's mailbox.
