//! Asset reach: a space reaches the assets its live rows reference and no other, a deleted row
//! stops reaching its assets, and a missing or stale index answers nothing until it is rebuilt.

use super::block_on;
use super::projects::{PROJECT, project_sql};
use super::replica::Replica;
use super::seal_firewall::{NOTE_SQL, Shared};
use crate::assets::AssetRef;
use crate::domains::projects::parse_icon_path;
use crate::manifest::vault::quick_notes::IMAGES_CLASS;

const IMAGE_BYTES: u32 = 10;
const ICON_BYTES: u32 = 20;

fn digest(character: char) -> String {
    character.to_string().repeat(64)
}

/// The image `note-1` of [`NOTE_SQL`] references.
fn image() -> AssetRef {
    AssetRef::new(&IMAGES_CLASS, digest('a'), "image/png".into(), IMAGE_BYTES).unwrap()
}

/// The icon path [`PROJECT`] names.
fn icon_path() -> String {
    crate::domains::projects::icon_path(&digest('b'), "image/webp").unwrap()
}

fn icon() -> AssetRef {
    parse_icon_path(&icon_path())
        .unwrap()
        .asset(ICON_BYTES)
        .unwrap()
}

/// A replica whose personal space holds a note with an image and whose shared space holds
/// [`PROJECT`] with an icon, both sealed.
async fn vault(salt: u8) -> (Replica, Shared) {
    let mut replica = Replica::new(0, u64::from(salt)).await;
    let mut shared = Shared::found(&mut replica, PROJECT, salt).await;
    shared.root(&mut replica, PROJECT, "active").await;
    replica
        .exec(&format!(
            "{NOTE_SQL}{}
             INSERT INTO quick_note_images
                 (note_id, sort_order, sha256, content_type, byte_size, width, height)
             VALUES ('note-1', 0, '{}', 'image/png', {IMAGE_BYTES}, 1, 1);
             UPDATE projects SET image_path = '{}', image_byte_size = {ICON_BYTES}
             WHERE id = '{PROJECT}';",
            project_sql(),
            digest('a'),
            icon_path(),
        ))
        .await;
    let personal = replica.seal().await.unwrap();
    assert!(personal.invalid_rows.is_empty(), "{personal:?}");
    let sealed = shared.seal(&mut replica).await;
    assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
    (replica, shared)
}

async fn reaches(
    replica: &mut Replica,
    space: ganbaru_sync_contracts::SpaceId,
    asset: &AssetRef,
) -> bool {
    replica
        .engine
        .asset_reachable(&mut replica.conn, space, asset)
        .await
        .unwrap()
}

#[test]
fn space_assets_reach_only_the_assets_rows_of_the_space_reference() {
    block_on(async {
        let (mut replica, shared) = vault(91).await;
        let personal = replica.ctx.space;
        assert!(reaches(&mut replica, personal, &image()).await);
        assert!(!reaches(&mut replica, shared.ctx.space, &image()).await);
        assert!(reaches(&mut replica, shared.ctx.space, &icon()).await);
        assert!(!reaches(&mut replica, personal, &icon()).await);
        // A reference must match exactly, size included.
        let resized = AssetRef::new(&IMAGES_CLASS, digest('a'), "image/png".into(), 11).unwrap();
        assert!(!reaches(&mut replica, personal, &resized).await);
        let listed = replica
            .engine
            .space_assets(&mut replica.conn, shared.ctx.space)
            .await
            .unwrap();
        assert_eq!(listed, [icon()]);
    });
}

#[test]
fn space_assets_stop_reaching_the_assets_of_a_deleted_row() {
    block_on(async {
        let (mut replica, _) = vault(92).await;
        let personal = replica.ctx.space;
        replica
            .exec("DELETE FROM quick_notes WHERE id = 'note-1'")
            .await;
        replica.seal().await.unwrap();
        assert!(!reaches(&mut replica, personal, &image()).await);
        let listed = replica
            .engine
            .space_assets(&mut replica.conn, personal)
            .await
            .unwrap();
        assert!(listed.is_empty(), "{listed:?}");
    });
}

#[test]
fn space_assets_answer_nothing_from_a_stale_index_until_it_is_rebuilt() {
    block_on(async {
        let (mut replica, shared) = vault(93).await;
        let personal = replica.ctx.space;
        replica
            .exec("DELETE FROM sync_version_assets; DELETE FROM sync_version_asset_rules;")
            .await;
        assert!(!reaches(&mut replica, shared.ctx.space, &icon()).await);
        replica
            .engine
            .ensure_asset_index(&mut replica.conn)
            .await
            .unwrap();
        assert!(reaches(&mut replica, shared.ctx.space, &icon()).await);
        assert!(reaches(&mut replica, personal, &image()).await);
        // A fingerprint of other rules is stale too, so the index rebuilds.
        replica
            .exec("UPDATE sync_version_asset_rules SET fingerprint = zeroblob(32)")
            .await;
        assert!(!reaches(&mut replica, shared.ctx.space, &icon()).await);
        replica
            .engine
            .ensure_asset_index(&mut replica.conn)
            .await
            .unwrap();
        assert!(reaches(&mut replica, shared.ctx.space, &icon()).await);
    });
}

/// A scope's contents name the assets its rows reference, and a walk stopped at its limit says
/// so instead of counting short silently.
#[test]
fn scope_contents_read_the_root_assets_and_flag_a_capped_walk() {
    block_on(async {
        let (mut replica, _) = vault(94).await;
        let root = ganbaru_sync_contracts::ScopeRoot {
            kind: ganbaru_sync_contracts::ScopeKind::Project,
            key: ganbaru_sync_contracts::RowKey::new(PROJECT).unwrap(),
        };
        let whole = replica
            .engine
            .scope_contents(&mut replica.conn, &root)
            .await
            .unwrap()
            .expect("the project is homed");
        assert!(!whole.capped);
        assert!(
            whole.rows.contains(&("projects", PROJECT.to_string())),
            "{whole:?}"
        );
        assert_eq!(whole.assets, [icon()]);

        let walked = whole.rows.len();
        let capped = replica
            .engine
            .scope_contents_within(&mut replica.conn, &root, 0)
            .await
            .unwrap()
            .expect("the project is homed");
        assert!(capped.capped);
        assert!(
            capped.rows.is_empty() && capped.assets.is_empty(),
            "{capped:?}"
        );
        let exact = replica
            .engine
            .scope_contents_within(&mut replica.conn, &root, walked)
            .await
            .unwrap()
            .expect("the project is homed");
        assert_eq!(
            exact, whole,
            "a limit the space's rows fit in reads everything"
        );
    });
}
