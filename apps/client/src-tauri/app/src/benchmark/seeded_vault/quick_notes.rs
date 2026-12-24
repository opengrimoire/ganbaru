//! Quick notes: tags, notes with formatted text runs, and image references (20 percent).
//!
//! Rows go in through bulk SQL because the domain insert reorders its whole group on every
//! note. Image rows name content hashes whose files are not written: the vault folder carries
//! no assets, so the app shows those images as missing.

use super::Seed;
use super::rng::{rank_key, stamp};

const TAGS: &[&str] = &["Work", "Home", "Ideas", "Reading", "Errands", "Health"];
const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp"];

/// Seeds the profile's Quick notes.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("quick-notes");
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let created = stamp(seed.history_start());
    let mut tag_ids = Vec::with_capacity(TAGS.len());
    for (index, name) in TAGS.iter().enumerate() {
        let id = rng.uuid();
        sqlx::query(
            "INSERT INTO quick_note_tags (id, name, order_key, created_at, updated_at, color)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(rank_key(index)?)
        .bind(&created)
        .bind(&created)
        .bind(i64::try_from(index * 4).unwrap_or(0))
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("seed Quick note tag: {e}"))?;
        tag_ids.push(id);
    }
    let total = u64::from(seed.counts.quick_notes);
    for index in 0..total {
        let id = rng.uuid();
        let at = seed.at_fraction(index, total);
        let updated = super::rng::plus_minutes(at, rng.range(0, 600));
        let title = rng.sentence(2, 6);
        let body = format!("{} {}", rng.sentence(8, 30), rng.sentence(4, 12));
        let state = rng.below(100);
        let (archived, trashed_at, pinned) = match state {
            0..=4 => (0, Some(stamp(updated)), 0),
            5..=14 => (1, None, 0),
            15..=17 => (0, None, 1),
            _ => (0, None, 0),
        };
        let tag = rng.chance(60).then(|| rng.pick(&tag_ids).clone());
        // Newest notes first, as the app places a new note at the top of its group.
        let order = rank_key(usize::try_from(total - 1 - index).unwrap_or(0))?;
        sqlx::query(
            "INSERT INTO quick_notes
                (id, title, body_plain_text, color, tag_id, pinned, archived, trashed_at,
                 revision, created_at, updated_at, order_key)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&title)
        .bind(&body)
        .bind(i64::try_from(rng.below(32)).unwrap_or(0))
        .bind(&tag)
        .bind(pinned)
        .bind(archived)
        .bind(&trashed_at)
        .bind(rng.range(1, 6))
        .bind(stamp(at))
        .bind(stamp(updated))
        .bind(&order)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("seed Quick note: {e}"))?;
        let (first, rest) = body.split_at(body.find(' ').unwrap_or(body.len()));
        for (sort_order, (content, bold)) in [(first, 1), (rest, 0)].into_iter().enumerate() {
            if content.is_empty() {
                continue;
            }
            sqlx::query(
                "INSERT INTO quick_note_text_runs (note_id, sort_order, content, bold)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(&id)
            .bind(i64::try_from(sort_order).unwrap_or(0))
            .bind(content)
            .bind(bold)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("seed Quick note text: {e}"))?;
        }
        if index % 5 == 0 {
            sqlx::query(
                "INSERT INTO quick_note_images
                    (note_id, sort_order, sha256, content_type, byte_size, width, height)
                 VALUES (?, 0, ?, ?, ?, ?, ?)",
            )
            .bind(&id)
            .bind(rng.hex(32))
            .bind(*rng.pick(IMAGE_TYPES))
            .bind(rng.range(20_000, 900_000))
            .bind(rng.range(320, 2_400))
            .bind(rng.range(240, 1_800))
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("seed Quick note image: {e}"))?;
        }
    }
    tx.commit().await.map_err(|e| e.to_string())
}
