//! The bounded reference scan of the asset sweep names the same files as a read of every
//! reference. [`Replica::domain_dump`] runs [`check`] too, so the domain tests compare both
//! reads over their own rows, conflicts, tombstones, and compacted versions.

use std::collections::BTreeSet;

use sqlx::SqliteConnection;

use super::block_on;
use super::replica::{Replica, converge};
use crate::Engine;
use crate::assets::{AssetDigest, AssetReferenceScan};
use crate::manifest::vault::quick_notes::IMAGES_CLASS;

/// Batch sizes the scan is compared at: every page boundary, and the whole vault in one page.
const BATCHES: [usize; 3] = [1, 3, 1024];

/// Which of `listed` the scan finds no reference to, and how many batches it took.
async fn unnamed(
    engine: &Engine,
    conn: &mut SqliteConnection,
    listed: &BTreeSet<AssetDigest>,
    batch: usize,
) -> (BTreeSet<AssetDigest>, usize) {
    let mut scan = AssetReferenceScan::with_batch(engine, listed.clone(), batch).unwrap();
    let mut batches = 1;
    while scan.next_batch(conn).await.unwrap() {
        batches += 1;
    }
    (scan.into_unnamed(), batches)
}

/// Asserts that the scan finds every file the full read keeps and no other.
pub(super) async fn check(engine: &Engine, conn: &mut SqliteConnection) {
    let Ok(kept) = engine.kept_asset_digests(conn).await else {
        // A value that stops the full read stops the sweep as well, which removes nothing.
        let listed = decoys(engine);
        let mut scan = AssetReferenceScan::new(engine, listed).unwrap();
        loop {
            match scan.next_batch(conn).await {
                Ok(true) => {}
                Ok(false) => panic!("the scan passed a value the full read refuses"),
                Err(_) => return,
            }
        }
    };
    let decoys = decoys(engine);
    let listed = kept.union(&decoys).cloned().collect();
    for batch in BATCHES {
        assert_eq!(
            unnamed(engine, conn, &listed, batch).await.0,
            decoys.difference(&kept).cloned().collect(),
            "at {batch} rows per batch"
        );
    }
}

/// One file of each class that no test references.
fn decoys(engine: &Engine) -> BTreeSet<AssetDigest> {
    engine
        .manifest()
        .asset_classes()
        .map(|class| (class.name, "0123456789abcdef".repeat(4)))
        .collect()
}

/// Adds notes `from..to`, each with one image of its own digest.
async fn add_notes(replica: &mut Replica, from: usize, to: usize) {
    for note in from..to {
        replica
            .exec(&format!(
                "INSERT INTO quick_notes (id, order_key) VALUES ('note-{note:04}', 'a0{note:04}V');
                 INSERT INTO quick_note_images
                     (note_id, sort_order, sha256, content_type, byte_size, width, height)
                     VALUES ('note-{note:04}', 0, '{note:064x}', 'image/png', 10, 1, 1);"
            ))
            .await;
    }
}

#[test]
fn the_scan_names_what_a_full_read_keeps_in_batches_that_do_not_grow_with_the_rows() {
    block_on(async {
        let mut replica = Replica::new(0, 1).await;
        add_notes(&mut replica, 0, 4).await;
        replica.seal().await.unwrap();
        // The removed image stays referenced by its version while the edit waits to be sealed.
        replica
            .exec("DELETE FROM quick_note_images WHERE note_id = 'note-0002'")
            .await;
        check(&replica.engine, &mut replica.conn).await;

        let listed = BTreeSet::from([
            (IMAGES_CLASS.name, format!("{:064x}", 2)),
            (IMAGES_CLASS.name, format!("{:064x}", 999)),
        ]);
        let few = unnamed(&replica.engine, &mut replica.conn, &listed, 1024).await;
        assert_eq!(
            few.0,
            BTreeSet::from([(IMAGES_CLASS.name, format!("{:064x}", 999))])
        );
        add_notes(&mut replica, 4, 200).await;
        replica.seal().await.unwrap();
        let many = unnamed(&replica.engine, &mut replica.conn, &listed, 1024).await;
        assert_eq!(many.1, few.1, "fifty times the rows take the same batches");
    });
}

#[test]
fn a_scan_whose_files_are_all_named_stops_early() {
    block_on(async {
        let mut replica = Replica::new(0, 1).await;
        add_notes(&mut replica, 0, 2).await;
        let engine = &replica.engine;
        let nothing = AssetReferenceScan::new(engine, BTreeSet::new())
            .unwrap()
            .next_batch(&mut replica.conn)
            .await;
        assert!(!nothing.unwrap(), "no listed file needs no read");
        let listed = BTreeSet::from([(IMAGES_CLASS.name, format!("{:064x}", 0))]);
        let all = unnamed(engine, &mut replica.conn, &decoys(engine), 1024).await;
        let named = unnamed(engine, &mut replica.conn, &listed, 1024).await;
        assert!(named.0.is_empty());
        assert!(named.1 < all.1, "{} of {} batches", named.1, all.1);
    });
}

#[test]
fn a_removed_image_of_either_side_of_a_conflict_stays_named() {
    block_on(async {
        let mut replicas = vec![Replica::new(0, 1).await, Replica::new(1, 1).await];
        add_notes(&mut replicas[0], 0, 3).await;
        converge(&mut replicas).await;
        for (replica, digest) in replicas.iter_mut().zip([77, 88]) {
            replica
                .exec(&format!(
                    "UPDATE quick_note_images SET sha256 = '{digest:064x}'
                     WHERE note_id = 'note-0001'"
                ))
                .await;
        }
        converge(&mut replicas).await;
        for replica in &mut replicas {
            check(&replica.engine, &mut replica.conn).await;
            let listed = [1, 77, 88]
                .map(|digest| (IMAGES_CLASS.name, format!("{digest:064x}")))
                .into();
            let (gone, _) = unnamed(&replica.engine, &mut replica.conn, &listed, 1).await;
            // The replaced image may stay named by a retained version; neither side may go.
            assert!(
                gone.iter()
                    .all(|(_, digest)| *digest == format!("{:064x}", 1)),
                "{gone:?}"
            );
        }
    });
}
