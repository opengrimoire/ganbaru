//! The collaboration commands Android answers with [`CollaborationError::DesktopOnly`].
//!
//! Each command keeps its desktop name, so the interface calls one command on every platform
//! and branches on the typed refusal. They refuse before anything is read or written:
//!
//! - Creating the mailbox, issuing, delivering, and approving invitations and codes need the
//!   desktop mailbox pass, which this build does not run.
//! - Accepting signs a desktop certificate whose acceptance the desktop pass delivers, and only
//!   the accepting device drives or leaves the join.
//! - Access changes, removal, withdrawal, sharing, stopping, and ownership transfer queue a
//!   space proposal, and only the desktop sync service takes space proposals.
//! - Creating a private channel or opening a direct conversation directly founds a child space
//!   and signs admissions with a desktop device key, and finishing or discarding a setup acts on
//!   rows held on that desktop. A phone records a start instead, which one of the person's
//!   desktops founds.
//! - Invitation notices are claimed and shown only on a desktop. The phone receives no
//!   invitation itself, and claiming here would mark invitations announced that no
//!   notification showed.
//!
//! The registration test in `runtime/tests.rs` checks that every desktop collaboration command
//! is either registered on Android or refused here.

use ganbaru_peers::collaboration::CollaborationError;

/// Declares Tauri commands that refuse with [`CollaborationError::DesktopOnly`].
macro_rules! desktop_only {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {
        $(
            $(#[$meta])*
            #[tauri::command]
            pub async fn $name() -> Result<(), CollaborationError> {
                Err(refusal(stringify!($name)))
            }
        )+
    };
}

/// The refusal one desktop-only command returns.
fn refusal(command: &str) -> CollaborationError {
    CollaborationError::DesktopOnly(format!("{command} runs on a desktop"))
}

desktop_only!(
    /// Creating the person mailbox.
    collaboration_create_mailbox,
    /// Creating the person mailbox on the vault's relay.
    collaboration_create_mailbox_on_vault_relay,
    /// Reading whether the vault's relay can hold the person mailbox, which only the desktop
    /// mailbox setup asks.
    collaboration_vault_relay,
    /// Accepting a received invitation.
    collaboration_accept,
    /// Leaving a joined space.
    collaboration_leave,
    /// Sending a lapsed people change again.
    collaboration_send_lapsed_again,
    /// Changing a member's access.
    collaboration_set_access,
    /// Founding a restricted child space.
    collaboration_set_restricted,
    /// Removing a person from a scope.
    collaboration_remove_person,
    /// Withdrawing an issued invitation.
    collaboration_withdraw_invitation,
    /// Sharing a scope.
    collaboration_share,
    /// Bringing an earlier share into its shared project.
    collaboration_adopt_earlier_share,
    /// Issuing an invitation.
    collaboration_issue_invitation,
    /// Stopping sharing.
    collaboration_stop_sharing,
    /// Creating a private channel, which founds a child space and signs admissions.
    collaboration_create_private_channel,
    /// Making an open channel private, which founds a child space and signs admissions.
    collaboration_make_channel_private,
    /// Opening a private channel to its project, which signs an entry of the channel's log.
    collaboration_make_channel_open,
    /// Making a person of a private channel an admin or taking admin away.
    collaboration_set_channel_admin,
    /// Leaving a private channel, which may name its next admin.
    collaboration_leave_private_channel,
    /// Listing the private channels whose last admin leaving the project would leave without
    /// one, which only matters to a leave this build refuses.
    collaboration_leave_blockers,
    /// Opening a direct conversation, which may found a child space and sign an admission.
    collaboration_open_direct_conversation,
    /// Finishing a private conversation's setup, which may found a child space and sign admissions.
    collaboration_finish_private_conversation,
    /// Discarding a private conversation whose founding did not finish.
    collaboration_discard_private_conversation,
    /// Offering ownership to another member.
    collaboration_transfer_ownership,
    /// Listing ownership offers.
    collaboration_transfer_offers,
    /// Answering an ownership offer.
    collaboration_answer_transfer,
    /// Creating an invitation code.
    collaboration_create_code,
    /// Redeeming an invitation code.
    collaboration_redeem_code,
    /// Listing redemptions that wait for approval.
    collaboration_pending_approvals,
    /// Approving or declining a redemption.
    collaboration_approve,
    /// Listing a scope's outstanding codes, whose offers only the issuing desktop keeps.
    collaboration_scope_codes,
    /// Revoking a code, which only the issuing desktop may do.
    collaboration_revoke_code,
    /// Changing what a code offers, which only the issuing desktop keeps.
    collaboration_set_code_access,
    /// Changing when a code stops working, which only the issuing desktop keeps.
    collaboration_set_code_expiry,
    /// Withdrawing an ownership offer, which only a desktop sends.
    collaboration_withdraw_transfer,
    /// Listing redeemed codes that wait, which only a desktop redeems.
    collaboration_waiting_codes,
    /// Forgetting a waiting code, which only a desktop keeps.
    collaboration_forget_waiting_code,
    /// Claiming invitation notices, which only a desktop shows.
    collaboration_claim_invitation_notices,
    /// Showing an invitation notice: the Android notifications plugin has no collaboration
    /// channel or open target yet.
    show_collaboration_notification,
);
