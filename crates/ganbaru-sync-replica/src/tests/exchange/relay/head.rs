//! Log heads over a relay: a joining device's request reaches the anchor and its signed head
//! confirms the join, a head bound to anything but this join at this moment confirms nothing,
//! the anchor answers only devices it may, and a repeated ask is bounded (security invariants
//! 5, 7, 8, 11, and 13).

use super::proposal::keyed_phone;
use super::*;
use crate::now_ms;
use crate::records::MIN_REREAD_WAIT;
use crate::relay::head::{Confirming, ReportedHead, answers, attests, confirm_reported};
use crate::tests::exchange::flood::ManualClock;
use ganbaru_sync::{JOIN_NONCE_LIFETIME_MS, JoinConfirmation, SelectedHead};
use ganbaru_sync_contracts::{
    HeadNonce, HeadRequest, LogHead, RelayHeadRecord, RelayProposalBody, RelayProposalRecord,
    SignedHeadRequest, SignedLogHead, SpaceId,
};

fn now() -> i64 {
    i64::try_from(now_ms().expect("clock")).expect("clock range")
}

impl Keyed {
    /// Runs `use_session` on a session of this device that quarantined `quarantined`.
    pub(super) fn session<'a>(
        &'a self,
        quarantined: &'a BTreeSet<String>,
        own_writers: &'a BTreeSet<WriterId>,
    ) -> RelaySession<'a> {
        RelaySession {
            engine: &self.replica.engine,
            pool: &self.replica.pool,
            ctx: &self.replica.ctx,
            own_device_id: &self.replica.device_id,
            records: &self.records,
            holder: self.keys.as_ref(),
            admin: None,
            own_writers,
            quarantined,
            assets: None,
            proposals: ProposalRole::Idle,
            limits: RelayLimits {
                max_bytes: MAX_EXCHANGE_BYTES,
                max_asset_bytes: 0,
                loopback: LoopbackPolicy::Allow,
            },
        }
    }

    /// Leaves the space joining from the head this device selects, as an import does.
    async fn set_joining(&self) {
        let head = self.selected().await;
        let mut conn = acquire(&self.replica.pool).await;
        sqlx::query(
            "INSERT INTO sync_space_joins (space_id, revision, entry_hash) VALUES (?, ?, ?)",
        )
        .bind(self.replica.ctx.space.as_bytes().as_slice())
        .bind(i64::try_from(head.revision).expect("revision"))
        .bind(head.entry_hash.as_slice())
        .execute(&mut *conn)
        .await
        .expect("leave the space joining");
    }

    async fn selected(&self) -> SelectedHead {
        let mut conn = acquire(&self.replica.pool).await;
        self.replica
            .engine
            .selected_head(&mut conn, self.replica.ctx.space)
            .await
            .expect("selected head")
            .expect("a log")
    }

    async fn nonce(&self) -> Option<HeadNonce> {
        let mut conn = acquire(&self.replica.pool).await;
        self.replica
            .engine
            .join_nonce(&mut conn, self.replica.ctx.space, now())
            .await
            .expect("join nonce")
    }

    async fn ask(&self, relay: &TestRelay) -> Option<SignedLogHead> {
        self.session(&BTreeSet::new(), &BTreeSet::new())
            .ask_head(&relay.target)
            .await
            .expect("ask for a head")
    }

    async fn answer(&self, relay: &TestRelay) -> usize {
        let limits = (MAX_EXCHANGE_BYTES, UNMETERED_MAX_ASSET_BYTES);
        self.pass_with(relay, true, limits, ProposalRole::Sequence)
            .await
            .expect("anchor pass")
            .heads
    }

    /// What confirming `head` at `at` finds, kept only when `keep`.
    async fn confirms(&self, head: &SignedLogHead, at: i64, keep: bool) -> JoinConfirmation {
        let quarantined = BTreeSet::new();
        let by = Confirming {
            engine: &self.replica.engine,
            ctx: &self.replica.ctx,
            own_device_id: &self.replica.device_id,
            quarantined: &quarantined,
        };
        let reported = ReportedHead::Attested(Box::new(head.clone()));
        let mut tx = self.replica.pool.begin().await.expect("transaction");
        let found = confirm_reported(by, &mut tx, &reported, at)
            .await
            .expect("confirm");
        if keep {
            tx.commit().await.expect("commit");
        } else {
            tx.rollback().await.expect("rollback");
        }
        found
    }

    /// A request for `nonce` by this device, signed with `signer`.
    async fn request(&self, signer: &DeviceKeyPair, nonce: HeadNonce) -> SignedHeadRequest {
        HeadRequest {
            space: self.replica.ctx.space,
            charter: self.view().await.charter,
            device_id: self.replica.device_id.clone(),
            nonce,
        }
        .sign(signer)
        .expect("sign a request")
    }

    /// The heads this device answers `requests` with on a session at `epoch`.
    async fn attested(
        &self,
        epoch: u32,
        requests: &[SignedHeadRequest],
        quarantined: &BTreeSet<String>,
    ) -> Vec<SignedLogHead> {
        let keys = self.relay_keys().await;
        self.session(quarantined, &BTreeSet::new())
            .attest(&keys, epoch, requests)
            .await
            .expect("attest")
            .iter()
            .map(|frame| {
                let (key, first) = (keys.key(epoch), keys.key(1));
                RelayHeadRecord::decode(frame)
                    .expect("decode")
                    .open(key.expect("key"), first.expect("epoch 1 key"))
                    .expect("open")
            })
            .collect()
    }
}

fn nonce() -> HeadNonce {
    HeadNonce::generate().expect("nonce")
}

/// `head` with `change` made to it, signed by the device `signer`.
fn resigned(
    head: &SignedLogHead,
    signer: &str,
    change: impl FnOnce(&mut LogHead),
) -> SignedLogHead {
    let mut changed = head.head.clone();
    change(&mut changed);
    changed.sign(&device_key(signer)).expect("sign a head")
}

#[test]
fn a_relayed_head_the_anchor_signed_confirms_the_join_once() {
    block_on(async {
        let relay = start_relay("relay-head").await;
        let (hub_device, phone) = keyed_phone(&relay, "head").await;
        // A device that is not joining asks for nothing.
        assert_eq!(phone.ask(&relay).await, None);
        assert_eq!(hub_device.answer(&relay).await, 0);

        phone.set_joining().await;
        assert_eq!(phone.ask(&relay).await, None);
        assert_eq!(hub_device.answer(&relay).await, 1);
        // The request left the lane, so a further pass answers nothing.
        assert_eq!(hub_device.answer(&relay).await, 0);
        let head = phone.ask(&relay).await.expect("the answer");
        assert_eq!(head.head.revision, phone.selected().await.revision);
        // A crash before the confirmation commits changes nothing, and both paths may carry it.
        for keep in [false, true] {
            assert_eq!(
                phone.confirms(&head, now(), keep).await,
                JoinConfirmation::Confirmed
            );
        }
        assert_ne!(
            phone.confirms(&head, now(), true).await,
            JoinConfirmation::Confirmed,
            "a head confirms one join"
        );
        // Joining again draws another nonce, so the same head confirms nothing.
        phone.set_joining().await;
        assert_eq!(phone.ask(&relay).await, None);
        assert_eq!(
            phone.confirms(&head, now(), false).await,
            JoinConfirmation::NotExtended
        );
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_7_a_stale_or_other_space_log_head_does_not_confirm_a_join() {
    block_on(async {
        let relay = start_relay("relay-head-bound").await;
        let (hub_device, phone) = keyed_phone(&relay, "head-bound").await;
        phone.set_joining().await;
        phone.ask(&relay).await;
        hub_device.answer(&relay).await;
        let head = phone.ask(&relay).await.expect("the answer");
        let at = now();
        assert_eq!(
            phone.confirms(&head, at, false).await,
            JoinConfirmation::Confirmed
        );
        let hub = |change: &dyn Fn(&mut LogHead)| resigned(&head, HUB_DEVICE, change);
        let refused = [
            ("space", hub(&|h| h.space = SpaceId::from_bytes([9; 16]))),
            ("charter", hub(&|h| h.charter[0] ^= 1)),
            ("epoch", hub(&|h| h.epoch += 1)),
            ("key epoch", hub(&|h| h.key_epoch += 1)),
            ("anchor", hub(&|h| h.anchor = PHONE_DEVICE.to_string())),
            ("device", hub(&|h| h.device_id = HUB_DEVICE.to_string())),
            ("nonce", hub(&|h| h.nonce = nonce())),
            ("behind", hub(&|h| h.revision -= 1)),
            ("not held", hub(&|h| h.revision += 1)),
            ("another chain", hub(&|h| h.entry_hash[0] ^= 1)),
            (
                "a member's signature",
                resigned(&head, PHONE_DEVICE, |_| ()),
            ),
        ];
        for (what, changed) in &refused {
            assert_eq!(
                phone.confirms(changed, at, false).await,
                JoinConfirmation::NotExtended,
                "{what}"
            );
        }
        for stale in [at + JOIN_NONCE_LIFETIME_MS, at - JOIN_NONCE_LIFETIME_MS] {
            assert_eq!(
                phone.confirms(&head, stale, false).await,
                JoinConfirmation::NotExtended
            );
        }
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_8_a_head_confirms_nothing_once_the_log_moved_past_who_signed_or_asked() {
    block_on(async {
        let relay = start_relay("relay-head-view").await;
        let (hub_device, phone) = keyed_phone(&relay, "head-view").await;
        phone.set_joining().await;
        phone.ask(&relay).await;
        hub_device.answer(&relay).await;
        let head = phone.ask(&relay).await.expect("the answer");
        let nonce = phone.nonce().await.expect("nonce");
        let view = phone.view().await;
        let holds = |view: &AuthorizationView, quarantined: &[&str]| {
            let quarantined = quarantined.iter().map(ToString::to_string).collect();
            let by = Confirming {
                engine: &phone.replica.engine,
                ctx: &phone.replica.ctx,
                own_device_id: PHONE_DEVICE,
                quarantined: &quarantined,
            };
            attests(by, view, &nonce, &head)
        };
        assert!(holds(&view, &[]));
        assert!(!holds(&view, &[HUB_DEVICE]), "a quarantined anchor");
        let moved = |change: &dyn Fn(&mut AuthorizationView)| {
            let mut view = view.clone();
            change(&mut view);
            view
        };
        let remove = |view: &mut AuthorizationView, id: &str| {
            for device in &mut view.devices {
                if device.device_id == id {
                    device.removed_revision = Some(1);
                }
            }
        };
        for (what, changed) in [
            ("closed", moved(&|v| v.closed_revision = Some(1))),
            ("frozen", moved(&|v| v.frozen_at = Some(1))),
            (
                "a removal waits for its key epoch",
                moved(&|v| v.pending_removal = Some(MADE_UP_DEVICE.to_string())),
            ),
            (
                "handed over",
                moved(&|v| v.anchor_device_id = PHONE_DEVICE.to_string()),
            ),
            ("a later epoch", moved(&|v| v.epoch += 1)),
            ("the anchor removed", moved(&|v| remove(v, HUB_DEVICE))),
            ("the joiner removed", moved(&|v| remove(v, PHONE_DEVICE))),
            (
                "another key of the anchor",
                moved(&|v| {
                    for device in &mut v.devices {
                        device.device_key = device_key(PHONE_DEVICE).public_key();
                    }
                }),
            ),
        ] {
            assert!(!holds(&changed, &[]), "{what}");
        }
        hub_device.close().await;
        phone.close().await;
    });
}

/// The anchor answers one head for a device's last request that it signed for this space, and
/// none to whom it would serve nothing.
#[test]
fn invariant_5_the_anchor_attests_only_for_a_member_that_asked() {
    block_on(async {
        let relay = start_relay("relay-head-who").await;
        let (mut hub_device, phone) = keyed_phone(&relay, "head-who").await;
        let none = BTreeSet::new();
        let (key, last) = (device_key(PHONE_DEVICE), nonce());
        let ask = phone.request(&key, last).await;
        let earlier = phone.request(&key, nonce()).await;
        let heads = hub_device.attested(1, &[earlier, ask.clone()], &none).await;
        assert_eq!(heads.len(), 1);
        assert_eq!(heads[0].head.nonce, last);
        assert_eq!(heads[0].head.device_id, PHONE_DEVICE);

        let unsigned = phone.request(&device_key(HUB_DEVICE), last).await;
        let other_space = HeadRequest {
            space: SpaceId::from_bytes([9; 16]),
            ..ask.request.clone()
        };
        let other_charter = HeadRequest {
            charter: [0x42; 32],
            ..ask.request.clone()
        };
        let stranger = HeadRequest {
            device_id: MADE_UP_DEVICE.to_string(),
            ..ask.request.clone()
        };
        let refused = [
            unsigned,
            other_space.sign(&key).expect("sign"),
            other_charter.sign(&key).expect("sign"),
            stranger.sign(&device_key(MADE_UP_DEVICE)).expect("sign"),
        ];
        for request in refused {
            assert!(
                hub_device
                    .attested(1, std::slice::from_ref(&request), &none)
                    .await
                    .is_empty(),
                "{request:?}"
            );
        }
        let one = std::slice::from_ref(&ask);
        let quarantined = BTreeSet::from([PHONE_DEVICE.to_string()]);
        assert!(hub_device.attested(1, one, &quarantined).await.is_empty());
        // Only the anchor answers.
        assert!(phone.attested(1, one, &none).await.is_empty());

        let space = hub_device.replica.ctx.space;
        for (held, removed) in [(false, false), (true, false), (false, true)] {
            let mut view = hub_device.view().await;
            for device in &mut view.devices {
                device.held = held;
                device.removed_revision = removed.then_some(1);
            }
            assert_eq!(answers(space, &view, &none, &ask), !held && !removed);
        }

        // Nothing is sealed while a removal waits for its key epoch, nor to the removed device.
        hub_device
            .replica
            .remove(PHONE_DEVICE)
            .await
            .expect("remove");
        assert!(hub_device.attested(1, one, &none).await.is_empty());
        {
            let mut conn = acquire(&hub_device.replica.pool).await;
            authority::complete_rotation(
                &hub_device.replica.engine,
                &mut conn,
                &hub_device.replica.ctx,
                &mut hub_device.replica.writer.local(),
                NOW_MS,
            )
            .await
            .expect("seal the key epoch")
            .expect("the anchor seals it");
        }
        commit_sequenced(&mut hub_device.replica).await;
        assert!(hub_device.attested(2, one, &none).await.is_empty());
        hub_device.close().await;
        phone.close().await;
    });
}

/// A head that does not confirm yet is asked for again, after a wait, and the answer names the
/// log as it is then.
#[test]
fn invariant_11_a_joining_device_asks_again_only_after_a_wait() {
    block_on(async {
        let relay = start_relay("relay-head-wait").await;
        let (mut hub_device, mut phone) = keyed_phone(&relay, "head-wait").await;
        let clock = ManualClock::new();
        phone.records = RecordExchange::default().with_clock(clock.clock());
        phone.set_joining().await;
        phone.ask(&relay).await;
        assert_eq!(hub_device.answer(&relay).await, 1);
        // Planted over the answer: a head sealed to open, of a revision this device lacks.
        let keys = hub_device.relay_keys().await;
        let key = keys.key(1).expect("key");
        let asked = phone.nonce().await.expect("nonce");
        let ask = phone.request(&device_key(PHONE_DEVICE), asked).await;
        let honest = hub_device.attested(1, &[ask], &BTreeSet::new()).await;
        let planted = resigned(&honest[0], HUB_DEVICE, |head| head.revision += 5);
        let record = RelayHeadRecord::seal(key, key, &planted).expect("seal");
        let pool = relay_database(&relay).await;
        sqlx::query("UPDATE relay_heads SET record = ?")
            .bind(record.encode())
            .execute(&pool)
            .await
            .expect("plant a head");
        for _ in 0..2 {
            assert_eq!(phone.ask(&relay).await, None);
            assert_eq!(hub_device.answer(&relay).await, 0, "asked again too soon");
        }
        clock.advance(MIN_REREAD_WAIT);
        assert_eq!(phone.ask(&relay).await, None);
        // An entry the anchor sequenced since reaches the device with the head that names it.
        let proposal = crate::tests::exchange::handover::enroll_mobile(
            hub_device.replica.ctx.space,
            hub_device.replica.charter().await,
            64,
        );
        sequence_here(&mut hub_device.replica, &proposal).await;
        assert_eq!(hub_device.answer(&relay).await, 1);
        // The first ask reads the record, and the apply after it selects it.
        assert_eq!(phone.ask(&relay).await, None);
        phone.replica.apply().await;
        let head = phone.ask(&relay).await.expect("the replacement");
        assert_eq!(head.head.revision, hub_device.selected().await.revision);
        assert_eq!(
            phone.confirms(&head, now(), true).await,
            JoinConfirmation::Confirmed
        );
        // Bytes that are no head at all, and a request that is none, cost a wait and no more.
        sqlx::query("UPDATE relay_heads SET record = x'00'")
            .execute(&pool)
            .await
            .expect("alter a head");
        pool.close().await;
        phone.set_joining().await;
        phone.records = RecordExchange::default();
        assert_eq!(phone.ask(&relay).await, None);
        hub_device.close().await;
        phone.close().await;
    });
}

/// A member that asks in another device's name reaches the anchor's lane and gets no answer.
#[test]
fn invariant_7_a_head_request_in_anothers_name_is_dropped() {
    block_on(async {
        let relay = start_relay("relay-head-forged").await;
        let (hub_device, phone) = keyed_phone(&relay, "head-forged").await;
        let keys = phone.relay_keys().await;
        let key = keys.key(1).expect("key");
        let mut request = phone.request(&device_key(PHONE_DEVICE), nonce()).await;
        request.request.device_id = HUB_DEVICE.to_string();
        let record = RelayProposalRecord::seal(key, key, &RelayProposalBody::HeadRequest(request))
            .expect("seal");
        let source = ganbaru_server::store::ProposalDepositor::Source(
            ganbaru_server::limits::SourceKey::of(std::net::IpAddr::from([192, 0, 2, 1])),
        );
        relay
            .store
            .deposit_proposals(
                &phone.replica.ctx.space,
                1,
                &source,
                &[(*record.header(), record.encode())],
            )
            .await
            .expect("deposit");
        assert_eq!(hub_device.answer(&relay).await, 0);
        hub_device.answer(&relay).await;
        let pool = relay_database(&relay).await;
        for count in [
            "SELECT COUNT(*) FROM relay_heads",
            "SELECT COUNT(*) FROM relay_proposals",
        ] {
            let kept: i64 = sqlx::query_scalar(count)
                .fetch_one(&pool)
                .await
                .expect("count");
            assert_eq!(kept, 0, "{count}");
        }
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
    });
}
