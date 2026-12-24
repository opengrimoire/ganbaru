//! Mailbox sessions. A connection names one mailbox; anyone may then deposit sealed messages,
//! a holder of a setup token or an admin of a space claimed with one may create it, and its owner
//! may authenticate to poll, acknowledge, and remove. Every mailbox request except the hello is
//! charged to the source's rate limit before any store work, failed ones included, and a rate
//! refusal closes the connection. The relay checks only a message's clear framing; its contents
//! are sealed to the owner.

use super::{Next, Phase, Session, bad_request, refused, store_failure, unix_time_ms};
use ganbaru_sync_contracts::MailboxOwnerPublicKey;
use ganbaru_sync_contracts::mailbox::{MAX_MAILBOX_MESSAGE_BYTES, MailboxId, SealedMailboxMessage};
use ganbaru_sync_network::protocol::relay::{
    MailboxBinding, RELAY_MAILBOX_AUTH_DOMAIN, RELAY_MAILBOX_CLAIM_DOMAIN,
    RELAY_MAILBOX_CREATE_DOMAIN, RELAY_PROTOCOL_VERSION, RelayMailboxEntry, RelayRefusalCode,
    RelayRequest, RelayResponse, check_relay_version, decode_relay_admin_key, decode_relay_bytes,
    decode_relay_mailbox, decode_relay_mailbox_owner_key, decode_relay_signature,
    decode_relay_space, encode_relay_bytes,
};

impl Session {
    fn mailbox_binding(&self, mailbox: MailboxId) -> MailboxBinding {
        MailboxBinding {
            exporter: self.exporter,
            mailbox,
        }
    }

    /// Charges one mailbox request to this connection's source.
    fn charge_mailbox_rate(&self) -> Result<(), (RelayResponse, Next)> {
        if self
            .shared
            .mailbox_rate
            .try_take(self.source, std::time::Instant::now())
        {
            Ok(())
        } else {
            Err(refused(
                RelayRefusalCode::RateLimited,
                "too many mailbox requests; try again later",
            ))
        }
    }

    pub(super) fn mailbox_hello(
        &mut self,
        protocol_version: u16,
        mailbox: &str,
    ) -> (RelayResponse, Next) {
        if let Err(gap) = check_relay_version(protocol_version) {
            return (RelayResponse::version_refused(&gap), Next::Close);
        }
        // A relay with no mailbox capacity serves no mailbox, including ones created before the
        // operator turned mailboxes off.
        if self.shared.store.mailbox_policy().max_mailboxes == 0 {
            return (
                RelayResponse::refused(
                    RelayRefusalCode::UnknownMailbox,
                    "this relay does not hold mailboxes",
                ),
                Next::Close,
            );
        }
        match decode_relay_mailbox(mailbox) {
            Ok(mailbox) => {
                self.phase = Phase::Mailbox(mailbox);
                (
                    RelayResponse::Welcome {
                        protocol_version: RELAY_PROTOCOL_VERSION,
                    },
                    Next::Continue,
                )
            }
            Err(error) => bad_request(&error),
        }
    }

    /// Serves a request on a mailbox connection before the owner authenticates.
    pub(super) async fn mailbox_pending(
        &mut self,
        mailbox: MailboxId,
        request: RelayRequest,
    ) -> (RelayResponse, Next) {
        match request {
            RelayRequest::MailboxCreate {
                token,
                owner_key,
                signature,
            } => {
                if let Err(refusal) = self.charge_mailbox_rate() {
                    return refusal;
                }
                let (owner, signature) = match (
                    decode_relay_mailbox_owner_key(&owner_key),
                    decode_relay_signature(&signature),
                ) {
                    (Ok(owner), Ok(signature)) => (owner, signature),
                    (Err(error), _) | (_, Err(error)) => return bad_request(&error),
                };
                // The signature proves the creator holds the owner key, so no one can create a
                // mailbox whose owner key they cannot use.
                let payload = self.mailbox_binding(mailbox).payload();
                if !owner.verify(RELAY_MAILBOX_CREATE_DOMAIN, &payload, &signature) {
                    return refused(
                        RelayRefusalCode::Authentication,
                        "mailbox owner signature is invalid",
                    );
                }
                match self
                    .shared
                    .store
                    .create_mailbox(&mailbox, &owner, &token, unix_time_ms())
                    .await
                {
                    Ok(()) => (RelayResponse::MailboxCreated, Next::Continue),
                    Err(error) => store_failure(error),
                }
            }
            RelayRequest::MailboxCreateAuthorized {
                claimant,
                claimant_signer,
                claimant_signature,
                owner_key,
                signature,
            } => {
                if let Err(refusal) = self.charge_mailbox_rate() {
                    return refusal;
                }
                self.create_authorized(
                    mailbox,
                    &claimant,
                    &claimant_signer,
                    &claimant_signature,
                    &owner_key,
                    &signature,
                )
                .await
            }
            RelayRequest::MailboxDeposit { message } => {
                if let Err(refusal) = self.charge_mailbox_rate() {
                    return refusal;
                }
                let bytes = match decode_relay_bytes(
                    "relay mailbox message",
                    &message,
                    MAX_MAILBOX_MESSAGE_BYTES,
                ) {
                    Ok(bytes) => bytes,
                    Err(error) => return bad_request(&error),
                };
                if let Err(error) = SealedMailboxMessage::decode(&bytes) {
                    return bad_request(&format!("relay mailbox message is invalid: {error}"));
                }
                match self
                    .shared
                    .store
                    .deposit(&mailbox, &bytes, self.source, unix_time_ms())
                    .await
                {
                    Ok(outcome) => (RelayResponse::MailboxDeposited { outcome }, Next::Continue),
                    Err(error) => store_failure(error),
                }
            }
            RelayRequest::MailboxAuth { signature } => {
                if let Err(refusal) = self.charge_mailbox_rate() {
                    return refusal;
                }
                self.authenticate_owner(mailbox, &signature).await
            }
            RelayRequest::MailboxPoll { .. }
            | RelayRequest::MailboxAck { .. }
            | RelayRequest::MailboxRemove => refused(
                RelayRefusalCode::Unauthenticated,
                "authenticate as the mailbox owner first",
            ),
            _ => bad_request("this request is not for a mailbox connection"),
        }
    }

    /// Creates `mailbox` on the authority of an admin of `claimant`. Both signatures verify
    /// before the store is read, and the store decides whether the signer is an admin of a
    /// space that may claim.
    async fn create_authorized(
        &mut self,
        mailbox: MailboxId,
        claimant: &str,
        claimant_signer: &str,
        claimant_signature: &str,
        owner_key: &str,
        signature: &str,
    ) -> (RelayResponse, Next) {
        let parsed = (|| -> Result<_, String> {
            Ok((
                decode_relay_space(claimant)?,
                decode_relay_admin_key(claimant_signer)?,
                decode_relay_signature(claimant_signature)?,
                decode_relay_mailbox_owner_key(owner_key)?,
                decode_relay_signature(signature)?,
            ))
        })();
        let (claimant, claimant_signer, claimant_signature, owner, signature) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return bad_request(&error),
        };
        let binding = self.mailbox_binding(mailbox);
        if !owner.verify(RELAY_MAILBOX_CREATE_DOMAIN, &binding.payload(), &signature) {
            return refused(
                RelayRefusalCode::Authentication,
                "mailbox owner signature is invalid",
            );
        }
        let payload = binding.claim_payload(&claimant, &owner);
        if !claimant_signer.verify(RELAY_MAILBOX_CLAIM_DOMAIN, &payload, &claimant_signature) {
            return refused(
                RelayRefusalCode::AdminSignature,
                "claimant signature is invalid",
            );
        }
        match self
            .shared
            .store
            .create_mailbox_authorized(
                &mailbox,
                &owner,
                &claimant,
                &claimant_signer,
                unix_time_ms(),
            )
            .await
        {
            Ok(()) => (RelayResponse::MailboxCreated, Next::Continue),
            Err(error) => store_failure(error),
        }
    }

    async fn authenticate_owner(
        &mut self,
        mailbox: MailboxId,
        signature: &str,
    ) -> (RelayResponse, Next) {
        let signature = match decode_relay_signature(signature) {
            Ok(signature) => signature,
            Err(error) => return bad_request(&error),
        };
        let owner = match self.shared.store.mailbox_owner(&mailbox).await {
            Ok(owner) => owner,
            Err(error) => return store_failure(error),
        };
        let payload = self.mailbox_binding(mailbox).payload();
        if !owner.verify(RELAY_MAILBOX_AUTH_DOMAIN, &payload, &signature) {
            return refused(
                RelayRefusalCode::Authentication,
                "mailbox owner signature is invalid",
            );
        }
        let Some(permit) = self.shared.authenticated.try_acquire(self.source) else {
            return refused(RelayRefusalCode::Busy, "relay is at its connection limit");
        };
        // Replacing the pending permit releases its slot.
        self.permit = permit;
        self.phase = Phase::MailboxOwner { mailbox, owner };
        (RelayResponse::MailboxAuthenticated, Next::Continue)
    }

    /// Serves a request from the authenticated mailbox owner.
    pub(super) async fn mailbox_owner(
        &mut self,
        mailbox: MailboxId,
        owner: MailboxOwnerPublicKey,
        request: RelayRequest,
    ) -> (RelayResponse, Next) {
        if let Err(refusal) = self.charge_mailbox_rate() {
            return refusal;
        }
        let store = &self.shared.store;
        let result = match request {
            RelayRequest::MailboxPoll { after } => store
                .poll_mailbox(&mailbox, &owner, after)
                .await
                .map(|page| RelayResponse::MailboxMessages {
                    messages: page
                        .messages
                        .into_iter()
                        .map(|stored| RelayMailboxEntry {
                            seq: stored.seq,
                            message: encode_relay_bytes(&stored.message),
                            stored_at_ms: stored.stored_at_ms,
                        })
                        .collect(),
                    more: page.more,
                }),
            RelayRequest::MailboxAck { through } => store
                .acknowledge_mailbox(&mailbox, &owner, through)
                .await
                .map(|()| RelayResponse::MailboxAcknowledged { through }),
            RelayRequest::MailboxRemove => {
                return match store.remove_mailbox(&mailbox, &owner).await {
                    Ok(()) => (RelayResponse::MailboxRemoved, Next::Close),
                    Err(error) => store_failure(error),
                };
            }
            _ => return bad_request("the mailbox connection is already authenticated"),
        };
        match result {
            Ok(response) => (response, Next::Continue),
            Err(error) => store_failure(error),
        }
    }
}
