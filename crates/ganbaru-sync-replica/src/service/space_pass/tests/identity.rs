//! A lost TLS key means a new device id: which vaults let their installation take one, a vault
//! founded alone that goes on under the new id, and a member that resets and enrolls again.

use super::*;
use crate::service::identity::release_identity;
use ganbaru_sync::local;
use ganbaru_sync_contracts::SignedCertificate;

/// The installation of `device` after it replaced its identity: the same vault, sync files, and
/// key store under a new id, removed, as after a restart.
async fn replaced(device: &Device, dialer: Arc<dyn SyncDialer>) -> Device {
    let parts = &device.host.0;
    let pairing = PairingManager::default();
    let pairing_dir = parts.root.join("replaced-pairing");
    std::fs::create_dir_all(&pairing_dir).expect("create pairing directory");
    let device_id = pairing.initialize(pairing_dir).expect("replace identity");
    let host = TestHost(Arc::new(HostParts {
        root: parts.root.clone(),
        device_id,
        pairing,
        pools: parts.pools.clone(),
        keys: parts.keys.clone(),
        dialer,
        holds_person_key: parts.holds_person_key,
        person_seed: parts.person_seed,
        vault_id: parts.vault_id.clone(),
        applied: std::sync::Mutex::default(),
        listening: std::sync::Mutex::default(),
    }));
    let pool = host.connect_for_sync().await.expect("open vault");
    let runtime = SyncRuntime::default();
    Device {
        state: Arc::new(tokio::sync::Mutex::new(ServiceState::for_runtime(&runtime))),
        host,
        runtime,
        gate: Arc::default(),
        pool,
        commits: device.commits.clone(),
    }
}

async fn release(device: &Device) -> Result<(), String> {
    let files = device
        .host
        .sync_files(&device.host.0.vault_id)
        .expect("sync files");
    let mut conn = acquire(&device.pool).await.expect("connection");
    release_identity(&Engine::vault(), &mut conn, &files).await
}

/// The anchor the personal log of `device` names and the ids of its enrolled devices.
async fn membership(device: &Device) -> (String, Vec<String>) {
    let mut conn = acquire(&device.pool).await.expect("connection");
    let ctx = local::space_context(&mut conn, VAULT_ID)
        .await
        .expect("space context")
        .expect("personal space");
    let view = Engine::vault()
        .authorization(&mut conn, &ctx)
        .await
        .expect("read authorization")
        .expect("authorization log");
    let devices = view
        .devices
        .into_iter()
        .map(|device| device.device_id)
        .collect();
    (view.anchor_device_id, devices)
}

/// The device the current personal writer of `device` is certified for.
fn writing_device(device: &Device) -> String {
    use base64::Engine as _;
    let files = device.host.sync_files(VAULT_ID).expect("sync files");
    let record =
        crate::writer::read_record(&files.space(&SpaceId::personal(VAULT_ID)).record_path())
            .expect("read writer record")
            .expect("writer record");
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&record.certificate)
        .expect("certificate encoding");
    SignedCertificate::decode(&bytes)
        .expect("writer certificate")
        .certificate
        .device_id
}

/// A device that founded its personal space alone and holds one project.
async fn lone_device() -> Device {
    let device = Device::new(COORDINATOR, Arc::new(NoDialer)).await;
    device
        .host
        .sync_files(VAULT_ID)
        .expect("sync files")
        .mark_server_sync()
        .expect("sync without a link");
    device.add_project("one", 0).await;
    device.pass().await;
    device.pass().await;
    device
}

#[test]
fn a_vault_without_a_space_releases_the_identity() {
    block_on(|| async {
        let device = Device::new(COORDINATOR, Arc::new(NoDialer)).await;
        release(&device).await.expect("nothing names the identity");
    });
}

#[test]
fn a_lone_vault_releases_the_identity_and_keeps_syncing_under_the_new_one() {
    block_on(|| async {
        let old = lone_device().await;
        release(&old).await.expect("a lone vault loses nothing");

        // Edits made after the last pass are captures no writer sealed yet.
        old.add_project("two", 1).await;
        let new = replaced(&old, Arc::new(NoDialer)).await;
        assert_ne!(new.id(), old.id());
        let link = Link::new();
        let member = Device::new(MEMBER, link.dialer(&new)).await;
        link_to(&new, &member, "Laptop").await;
        let pair = Pair {
            coordinator: new,
            member,
            dialed: link.dialed,
            unreachable: link.unreachable,
            offline: link.offline,
        };
        pair.settle().await;
        let (anchor, devices) = membership(&pair.coordinator).await;
        assert_eq!(anchor, pair.coordinator.id());
        assert!(devices.iter().any(|device| device == pair.member.id()));
        assert!(!devices.iter().any(|device| device == old.id()));
        assert_eq!(writing_device(&pair.coordinator), pair.coordinator.id());
        for project in ["one", "two"] {
            assert_eq!(pair.member.count("projects", project).await, 1, "{project}");
        }
        pair.share("one").await;
        let (after_share, _) = membership(&pair.coordinator).await;
        assert_eq!(after_share, anchor, "the space is founded again only once");
    });
}

#[test]
fn an_anchor_with_a_member_or_a_shared_space_keeps_its_identity() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        release(&pair.coordinator)
            .await
            .expect_err("a member is enrolled");
        release(&pair.member)
            .await
            .expect_err("another device anchors the space");

        // Without the link the log still names both.
        pair.coordinator
            .host
            .pairing()
            .leave()
            .expect("leave the coordinator");
        release(&pair.coordinator)
            .await
            .expect_err("the member stays in the log");
    });
    block_on(|| async {
        let device = lone_device().await;
        let answer = device
            .runtime
            .request_shared_space(project_root("one"))
            .expect("request shared space");
        device.pass().await;
        answer
            .await
            .expect("founding answered")
            .expect("found shared space");
        release(&device)
            .await
            .expect_err("a shared space names the identity");
        assert!(
            crate::service::identity::keeps_writers(
                &device.host.sync_files(VAULT_ID).expect("sync files")
            )
            .expect("stored writers")
        );
    });
}

#[test]
fn a_vault_whose_log_is_gone_keeps_the_identity() {
    block_on(|| async {
        let device = lone_device().await;
        sqlx::query("UPDATE sync_spaces SET charter = NULL")
            .execute(&device.pool)
            .await
            .expect("lose the charter");
        release(&device)
            .await
            .expect_err("the writer record remembers a space");
    });
}

#[test]
fn a_member_that_lost_its_identity_resets_and_enrolls_again_under_the_new_one() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.member.add_project("kept", 0).await;
        pair.member
            .host
            .pairing()
            .leave()
            .expect("remove the member");
        release(&pair.member)
            .await
            .expect_err("the log names the member");

        let answer = pair.member.runtime.request_reset().expect("request reset");
        pair.member.pass().await;
        answer
            .await
            .expect("reset answered")
            .expect("a removed device resets");
        release(&pair.member)
            .await
            .expect("nothing is left to lose");
        assert_eq!(
            pair.member.count("projects", "kept").await,
            1,
            "the rows stay"
        );

        let link = Link::new();
        let member = replaced(&pair.member, link.dialer(&pair.coordinator)).await;
        link_to(&pair.coordinator, &member, "Laptop again").await;
        let re_enrolled = Pair {
            coordinator: pair.coordinator.clone(),
            member,
            dialed: link.dialed,
            unreachable: link.unreachable,
            offline: link.offline,
        };
        re_enrolled.settle().await;
        let (anchor, devices) = membership(&re_enrolled.coordinator).await;
        assert_eq!(anchor, re_enrolled.coordinator.id());
        assert!(
            devices
                .iter()
                .any(|device| device == re_enrolled.member.id())
        );
        assert!(devices.iter().any(|device| device == pair.member.id()));
        assert_eq!(writing_device(&re_enrolled.member), re_enrolled.member.id());
        re_enrolled.member.add_project("edited", 1).await;
        re_enrolled.settle().await;
        assert_eq!(re_enrolled.coordinator.count("projects", "edited").await, 1);
    });
}
