//! Bounds on lifetimes, sizes, and pending counts.

use ganbaru_contacts::{CLOCK_TOLERANCE_DAYS, REQUEST_TTL_DAYS};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Longest lifetime an invitation or invitation code may have, matching a contact request.
pub const MAX_INVITATION_LIFETIME_MS: i64 = REQUEST_TTL_DAYS * DAY_MS;
/// How far ahead of the local clock a creation time may sit.
pub const CLOCK_TOLERANCE_MS: i64 = CLOCK_TOLERANCE_DAYS * DAY_MS;
/// Longest space title an invitation carries, in UTF-8 bytes.
pub const MAX_TITLE_BYTES: usize = 160;
/// The longest display name a member publishes in a space, in bytes: 40 characters of up to four bytes.
pub const MAX_DISPLAY_NAME_BYTES: usize = 160;
/// Most anchor endpoints an invitation carries.
pub const MAX_ANCHOR_ENDPOINTS: usize = 4;
/// Largest DER TLS certificate an acceptance carries, so the acceptance fits one mailbox
/// message. Pairing certificates are a few hundred bytes.
pub const MAX_ACCEPTANCE_TLS_CERTIFICATE_BYTES: usize = 4 * 1024;
/// Most pending invitations one device has issued for one space.
pub const MAX_PENDING_PER_SPACE: usize = 64;
/// Most pending invitations one device has issued to one person, across spaces.
pub const MAX_PENDING_PER_INVITEE: usize = 8;
/// Most pending invitations one device holds from one sender.
pub const MAX_RECEIVED_PER_SENDER: usize = 8;
/// Most pending invitations one device holds in all.
pub const MAX_RECEIVED: usize = 64;
/// Most pending invitations one device holds from senders that are not contacts, so person keys
/// anyone can mint cannot take the room contacts' invitations need.
pub const MAX_RECEIVED_FROM_UNKNOWN: usize = 16;
/// Most invitation codes one device keeps open at once, issued or awaiting approval.
pub const MAX_OPEN_CODES: usize = 16;
/// Longest time an ownership offer stays open for its candidate to answer.
pub const MAX_TRANSFER_OFFER_LIFETIME_MS: i64 = 7 * DAY_MS;
/// How long after honoring an acceptance the inviter still answers the same acceptance again
/// with a checkpoint grant, covering a grant lost to a crash or an offline invitee.
pub const REGRANT_WINDOW_MS: i64 = 7 * DAY_MS;
/// Most checkpoint grants the inviter sends again for one accepted invitation.
pub const MAX_REGRANTS: u32 = 5;
/// Shortest spacing between two grants for one accepted invitation.
pub const MIN_REGRANT_SPACING_MS: i64 = 10 * 60 * 1000;
/// First wait before the invitee resends an acceptance that no grant answered. The repeat tells
/// the inviter that the anchor cannot be reached directly, so a person who can only join through
/// the relay waits at least this long; a direct join gets this long to arrive first.
pub const FIRST_ACCEPTANCE_RESEND_MS: i64 = 30 * 1000;
/// Longest wait between two resends of one acceptance.
pub const MAX_ACCEPTANCE_RESEND_MS: i64 = 6 * 60 * 60 * 1000;
