use super::soundscapes::{MAX_SOUNDSCAPE_LAYERS, is_retired_sound};
use super::*;
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};

const MAX_PRESET_NAME_CHARS: usize = 80;
/// Preset level in thousandths of the Music volume; the top doubles it before output clamping.
const PRESET_LEVEL_MILLI: std::ops::RangeInclusive<i64> = 0..=2_000;
/// Sound level in thousandths of the preset level.
const PRESET_SOUND_LEVEL_MILLI: std::ops::RangeInclusive<i64> = 0..=1_000;
/// Natural variation of a sound in thousandths of the widest one.
const PRESET_SOUND_VARIATION_MILLI: std::ops::RangeInclusive<i64> = 0..=1_000;
/// Average rest of a sound that comes now and then, in seconds.
const PRESET_SOUND_PAUSE_SECONDS: std::ops::RangeInclusive<i64> = 15..=1_800;

/// Every preset with its sounds in playback order, sorted by name.
pub async fn presets(pool: &SqlitePool) -> MusicLibraryResult<Vec<MusicSoundscapePreset>> {
    let rows = sqlx::query_as::<_, (String, String, String, i64, i64, i64, i64)>(
        "SELECT id, name, icon, level_milli, created_at_ms, updated_at_ms, version
         FROM music_soundscape_presets ORDER BY lower(name), id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load soundscape presets", error))?;
    let mut sounds = HashMap::<String, Vec<MusicSoundscapePresetSound>>::new();
    for (
        preset_id,
        soundscape_id,
        level_milli,
        variation_milli,
        pause_seconds,
        source_kind,
        generated_kind,
    ) in sqlx::query_as::<_, (String, String, i64, i64, i64, String, Option<String>)>(
        "SELECT ps.preset_id, ps.soundscape_id, ps.level_milli, ps.variation_milli,
                ps.pause_seconds, s.source_kind, s.generated_kind
         FROM music_soundscape_preset_sounds ps
         JOIN music_soundscapes s ON s.id = ps.soundscape_id
         ORDER BY ps.preset_id, ps.order_key, ps.soundscape_id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load soundscape preset sounds", error))?
    {
        if is_retired_sound(&source_kind, generated_kind.as_deref()) {
            continue;
        }
        sounds
            .entry(preset_id)
            .or_default()
            .push(MusicSoundscapePresetSound {
                soundscape_id,
                level_milli,
                variation_milli,
                pause_seconds,
            });
    }
    Ok(rows
        .into_iter()
        .map(|row| MusicSoundscapePreset {
            sounds: sounds.remove(&row.0).unwrap_or_default(),
            id: row.0,
            name: row.1,
            icon: row.2,
            level_milli: row.3,
            created_at_ms: row.4,
            updated_at_ms: row.5,
            version: row.6,
        })
        .collect())
}

/// One preset with its sounds.
pub async fn preset(
    pool: &SqlitePool,
    preset_id: &str,
) -> MusicLibraryResult<MusicSoundscapePreset> {
    presets(pool)
        .await?
        .into_iter()
        .find(|preset| preset.id == preset_id)
        .ok_or_else(|| MusicLibraryError::not_found("soundscape preset", preset_id))
}

/// Creates or replaces a preset, including its ordered sounds with their levels and variation, under optimistic versioning.
pub async fn upsert(
    pool: &SqlitePool,
    request: MusicSoundscapePresetWrite,
) -> MusicLibraryResult<MusicSoundscapePreset> {
    validate_write(&request)?;
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| MusicLibraryError::database("begin soundscape preset update", error))?;
    check_layer_cap(&mut transaction, &request).await?;
    for sound in &request.sounds {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM music_soundscapes WHERE id = ?)")
                .bind(&sound.soundscape_id)
                .fetch_one(&mut *transaction)
                .await
                .map_err(|error| {
                    MusicLibraryError::database("check soundscape preset sound", error)
                })?;
        if !exists {
            return Err(MusicLibraryError::not_found(
                "soundscape sound",
                &sound.soundscape_id,
            ));
        }
    }
    let existing =
        sqlx::query_scalar::<_, i64>("SELECT version FROM music_soundscape_presets WHERE id = ?")
            .bind(&request.id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|error| {
                MusicLibraryError::database("load soundscape preset version", error)
            })?;
    if let Some(version) = existing {
        if request.expected_version != Some(version) {
            return Err(MusicLibraryError::conflict(
                "the soundscape preset changed before this update",
            ));
        }
    } else if request.expected_version.is_some() {
        return Err(MusicLibraryError::not_found(
            "soundscape preset",
            &request.id,
        ));
    }
    let name = request.name.trim().to_owned();
    let changed = if existing.is_some() {
        let fields_changed = sqlx::query(
            "UPDATE music_soundscape_presets
             SET name = ?, icon = ?, level_milli = ?
             WHERE id = ? AND (name, icon, level_milli) IS NOT (?, ?, ?)",
        )
        .bind(&name)
        .bind(&request.icon)
        .bind(request.level_milli)
        .bind(&request.id)
        .bind(&name)
        .bind(&request.icon)
        .bind(request.level_milli)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save soundscape preset", error))?
        .rows_affected()
            > 0;
        let sounds_changed =
            replace_preset_sounds(&mut transaction, &request.id, &request.sounds).await?;
        fields_changed || sounds_changed
    } else {
        sqlx::query(
            "INSERT INTO music_soundscape_presets (id, name, icon, level_milli, created_at_ms, updated_at_ms, version)
             VALUES (?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(&request.id)
        .bind(&name)
        .bind(&request.icon)
        .bind(request.level_milli)
        .bind(request.updated_at_ms)
        .bind(request.updated_at_ms)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save soundscape preset", error))?;
        replace_preset_sounds(&mut transaction, &request.id, &request.sounds).await?;
        false
    };
    if changed {
        sqlx::query(
            "UPDATE music_soundscape_presets
             SET updated_at_ms = ?, version = version + 1
             WHERE id = ?",
        )
        .bind(request.updated_at_ms)
        .bind(&request.id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("advance soundscape preset version", error))?;
    }
    super::writes::commit(transaction, "commit soundscape preset update").await?;
    preset(pool, &request.id).await
}

/// Diffs a preset's ordered sounds against the stored rows and returns whether any row changed.
///
/// Rows are matched by sound, so a kept sound keeps its row. Added sounds append after the stored keys,
/// then only the sounds whose relative order changed receive new keys.
async fn replace_preset_sounds(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    preset_id: &str,
    sounds: &[MusicSoundscapePresetSound],
) -> MusicLibraryResult<bool> {
    let stored = sqlx::query_as::<_, (String, String, i64, i64, i64)>(
        "SELECT soundscape_id, order_key, level_milli, variation_milli, pause_seconds
         FROM music_soundscape_preset_sounds
         WHERE preset_id = ? ORDER BY order_key, soundscape_id",
    )
    .bind(preset_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load soundscape preset sounds", error))?;
    let wanted = sounds
        .iter()
        .map(|sound| sound.soundscape_id.as_str())
        .collect::<HashSet<_>>();
    let stored_settings = stored
        .iter()
        .map(
            |(soundscape_id, _, level_milli, variation_milli, pause_seconds)| {
                (
                    soundscape_id.as_str(),
                    (*level_milli, *variation_milli, *pause_seconds),
                )
            },
        )
        .collect::<HashMap<_, _>>();
    let mut changed = false;
    for (soundscape_id, ..) in stored
        .iter()
        .filter(|(soundscape_id, ..)| !wanted.contains(soundscape_id.as_str()))
    {
        sqlx::query(
            "DELETE FROM music_soundscape_preset_sounds WHERE preset_id = ? AND soundscape_id = ?",
        )
        .bind(preset_id)
        .bind(soundscape_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("remove soundscape preset sound", error))?;
        changed = true;
    }
    let mut current = stored
        .iter()
        .filter(|(soundscape_id, ..)| wanted.contains(soundscape_id.as_str()))
        .map(|(soundscape_id, order_key, ..)| (soundscape_id.clone(), order_key.clone()))
        .collect::<Vec<_>>();
    let added = sounds
        .iter()
        .filter(|sound| !stored_settings.contains_key(sound.soundscape_id.as_str()))
        .collect::<Vec<_>>();
    let tail = stored.last().map(|(_, order_key, ..)| order_key.as_str());
    for (sound, key) in added
        .iter()
        .zip(super::order::keys_after(tail, added.len())?)
    {
        sqlx::query(
            "INSERT INTO music_soundscape_preset_sounds
                (preset_id, soundscape_id, order_key, level_milli, variation_milli,
                 pause_seconds, sync_key)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(preset_id)
        .bind(&sound.soundscape_id)
        .bind(key.as_str())
        .bind(sound.level_milli)
        .bind(sound.variation_milli)
        .bind(sound.pause_seconds)
        .bind(ganbaru_music::sync_keys::preset_sound_key(
            preset_id,
            &sound.soundscape_id,
        )?)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save soundscape preset sound", error))?;
        current.push((sound.soundscape_id.clone(), key.as_str().to_owned()));
        changed = true;
    }
    let desired = sounds
        .iter()
        .map(|sound| sound.soundscape_id.as_str())
        .collect::<Vec<_>>();
    for (soundscape_id, key) in super::order::reorder(&current, &desired)? {
        sqlx::query(
            "UPDATE music_soundscape_preset_sounds SET order_key = ?
             WHERE preset_id = ? AND soundscape_id = ?",
        )
        .bind(key.as_str())
        .bind(preset_id)
        .bind(&soundscape_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("move soundscape preset sound", error))?;
        changed = true;
    }
    for sound in sounds {
        if stored_settings
            .get(sound.soundscape_id.as_str())
            .is_none_or(|settings| {
                *settings
                    == (
                        sound.level_milli,
                        sound.variation_milli,
                        sound.pause_seconds,
                    )
            })
        {
            continue;
        }
        sqlx::query(
            "UPDATE music_soundscape_preset_sounds
             SET level_milli = ?, variation_milli = ?, pause_seconds = ?
             WHERE preset_id = ? AND soundscape_id = ?",
        )
        .bind(sound.level_milli)
        .bind(sound.variation_milli)
        .bind(sound.pause_seconds)
        .bind(preset_id)
        .bind(&sound.soundscape_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save soundscape preset sound", error))?;
        changed = true;
    }
    Ok(changed)
}

/// Saves only a preset's level, the setting the soundscape controls adjust while it plays.
///
/// The latest level wins without a version check, so a slider never conflicts with itself; a changed level
/// still advances the version so a concurrent full edit notices it, and an unchanged level writes nothing.
pub async fn set_level(
    pool: &SqlitePool,
    preset_id: &str,
    level_milli: i64,
    updated_at_ms: i64,
) -> MusicLibraryResult<MusicSoundscapePreset> {
    validate_id(preset_id, "presetId")?;
    validate_preset_level(level_milli)?;
    if updated_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "updatedAt",
            "must be positive",
        ));
    }
    sqlx::query(
        "UPDATE music_soundscape_presets
         SET level_milli = ?, updated_at_ms = MAX(updated_at_ms + 1, ?), version = version + 1
         WHERE id = ? AND level_milli IS NOT ?",
    )
    .bind(level_milli)
    .bind(updated_at_ms)
    .bind(preset_id)
    .bind(level_milli)
    .execute(pool)
    .await
    .map_err(|error| MusicLibraryError::database("save soundscape preset level", error))?;
    preset(pool, preset_id).await
}

/// Removes a preset; assignments that still name it report it as unavailable when they activate.
pub async fn remove(
    pool: &SqlitePool,
    preset_id: &str,
    expected_version: i64,
) -> MusicLibraryResult<()> {
    validate_id(preset_id, "presetId")?;
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| MusicLibraryError::database("begin soundscape preset removal", error))?;
    let result = sqlx::query("DELETE FROM music_soundscape_presets WHERE id = ? AND version = ?")
        .bind(preset_id)
        .bind(expected_version)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("remove soundscape preset", error))?;
    if result.rows_affected() == 0 {
        return Err(MusicLibraryError::conflict(
            "the soundscape preset changed before removal",
        ));
    }
    // The foreign key clears the active preset; nothing is left to play, so playback stops too.
    sqlx::query(
        "UPDATE music_soundscape_state
         SET active_preset_id = NULL, desired_playing = 0, updated_at_ms = updated_at_ms + 1,
             version = version + 1
         WHERE singleton = 1 AND desired_playing = 1 AND active_preset_id IS NULL",
    )
    .execute(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("stop the removed soundscape preset", error))?;
    super::writes::commit(transaction, "commit soundscape preset removal").await
}

fn validate_preset_level(level_milli: i64) -> MusicLibraryResult<()> {
    if !PRESET_LEVEL_MILLI.contains(&level_milli) {
        return Err(MusicLibraryError::validation(
            "levelMilli",
            format!(
                "must be between {} and {}",
                PRESET_LEVEL_MILLI.start(),
                PRESET_LEVEL_MILLI.end()
            ),
        ));
    }
    Ok(())
}

fn layer_count_error() -> MusicLibraryError {
    MusicLibraryError::validation(
        "sounds",
        format!("must contain between one and {MAX_SOUNDSCAPE_LAYERS} sounds"),
    )
}

/// Refuses a write that grows a preset past [`MAX_SOUNDSCAPE_LAYERS`]. Concurrent edits on
/// linked devices can merge a preset past the cap; such a preset stays editable and can be
/// trimmed, so a write may name more sounds only when every one of them is already stored.
async fn check_layer_cap(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    request: &MusicSoundscapePresetWrite,
) -> MusicLibraryResult<()> {
    if request.sounds.len() <= MAX_SOUNDSCAPE_LAYERS {
        return Ok(());
    }
    let stored = sqlx::query_scalar::<_, String>(
        "SELECT soundscape_id FROM music_soundscape_preset_sounds WHERE preset_id = ?",
    )
    .bind(&request.id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load soundscape preset sounds", error))?
    .into_iter()
    .collect::<HashSet<_>>();
    if request
        .sounds
        .iter()
        .all(|sound| stored.contains(&sound.soundscape_id))
    {
        Ok(())
    } else {
        Err(layer_count_error())
    }
}

fn validate_write(request: &MusicSoundscapePresetWrite) -> MusicLibraryResult<()> {
    validate_id(&request.id, "id")?;
    let name_chars = request.name.trim().chars().count();
    if name_chars == 0 || name_chars > MAX_PRESET_NAME_CHARS {
        return Err(MusicLibraryError::validation(
            "name",
            format!("must contain between one and {MAX_PRESET_NAME_CHARS} characters"),
        ));
    }
    validate_icon(&request.icon)?;
    validate_preset_level(request.level_milli)?;
    if request.updated_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "updatedAt",
            "must be positive",
        ));
    }
    if request.sounds.is_empty() {
        return Err(layer_count_error());
    }
    let mut seen = HashSet::new();
    for sound in &request.sounds {
        validate_id(&sound.soundscape_id, "sounds")?;
        if !seen.insert(sound.soundscape_id.as_str()) {
            return Err(MusicLibraryError::validation(
                "sounds",
                "must not contain duplicates",
            ));
        }
        if !PRESET_SOUND_LEVEL_MILLI.contains(&sound.level_milli) {
            return Err(MusicLibraryError::validation(
                "sounds",
                format!(
                    "levels must be between {} and {}",
                    PRESET_SOUND_LEVEL_MILLI.start(),
                    PRESET_SOUND_LEVEL_MILLI.end()
                ),
            ));
        }
        if !PRESET_SOUND_VARIATION_MILLI.contains(&sound.variation_milli) {
            return Err(MusicLibraryError::validation(
                "sounds",
                format!(
                    "variation must be between {} and {}",
                    PRESET_SOUND_VARIATION_MILLI.start(),
                    PRESET_SOUND_VARIATION_MILLI.end()
                ),
            ));
        }
        if !PRESET_SOUND_PAUSE_SECONDS.contains(&sound.pause_seconds) {
            return Err(MusicLibraryError::validation(
                "sounds",
                format!(
                    "pauses must be between {} and {} seconds",
                    PRESET_SOUND_PAUSE_SECONDS.start(),
                    PRESET_SOUND_PAUSE_SECONDS.end()
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::pool;

    fn sounds(entries: &[(&str, i64)]) -> Vec<MusicSoundscapePresetSound> {
        entries
            .iter()
            .map(|(id, level)| MusicSoundscapePresetSound {
                soundscape_id: (*id).to_owned(),
                level_milli: *level,
                variation_milli: 0,
                pause_seconds: 30,
            })
            .collect()
    }

    fn write(
        id: &str,
        entries: &[(&str, i64)],
        expected_version: Option<i64>,
    ) -> MusicSoundscapePresetWrite {
        MusicSoundscapePresetWrite {
            id: id.into(),
            name: " Rainy desk ".into(),
            icon: "lucide:cloud-rain".into(),
            level_milli: 500,
            sounds: sounds(entries),
            expected_version,
            updated_at_ms: 1_700_000_000_000,
        }
    }

    /// The presets that no vault is seeded with.
    async fn custom_presets(pool: &SqlitePool) -> Vec<MusicSoundscapePreset> {
        presets(pool)
            .await
            .unwrap()
            .into_iter()
            .filter(|preset| !preset.id.starts_with("preset-generated-"))
            .collect()
    }

    #[test]
    fn fresh_vaults_offer_layered_soundscapes_with_natural_variation() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let seeded = presets(&pool).await.unwrap();
            assert_eq!(seeded.len(), 15);
            for preset in &seeded {
                assert!(preset.id.starts_with("preset-generated-"));
                assert!(!preset.sounds.is_empty(), "{}", preset.name);
                assert!(
                    preset.sounds.iter().all(|sound| sound.variation_milli > 0),
                    "{}",
                    preset.name
                );
            }
            let soft = seeded
                .iter()
                .find(|preset| preset.name == "Rain (soft)")
                .unwrap();
            assert_eq!(soft.sounds[0].soundscape_id, "generated-rain-distant-noise");
        });
    }

    #[test]
    fn variation_is_stored_per_sound_and_stays_in_range() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let varied = |variation_milli: i64, expected_version: Option<i64>| {
                let mut request = write(
                    "desk",
                    &[("generated-wind-noise", 400), ("generated-pink-noise", 800)],
                    expected_version,
                );
                request.sounds[0].variation_milli = variation_milli;
                request
            };
            let created = upsert(&pool, varied(300, None)).await.unwrap();
            assert_eq!(
                created
                    .sounds
                    .iter()
                    .map(|sound| sound.variation_milli)
                    .collect::<Vec<_>>(),
                [300, 0]
            );
            let changed = upsert(&pool, varied(700, Some(1))).await.unwrap();
            assert_eq!(changed.version, 2);
            assert_eq!(changed.sounds[0].variation_milli, 700);
            assert_eq!(changed.sounds[0].level_milli, 400);
            assert_eq!(upsert(&pool, varied(700, Some(2))).await.unwrap(), changed);
            for variation in [-1, 1_001] {
                assert!(upsert(&pool, varied(variation, Some(2))).await.is_err());
            }
        });
    }

    #[test]
    fn pauses_are_stored_per_sound_and_stay_in_range() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let paused = |pause_seconds: i64, expected_version: Option<i64>| {
                let mut request = write(
                    "desk",
                    &[
                        ("generated-thunder-noise", 400),
                        ("generated-pink-noise", 800),
                    ],
                    expected_version,
                );
                request.sounds[0].pause_seconds = pause_seconds;
                request
            };
            let created = upsert(&pool, paused(600, None)).await.unwrap();
            assert_eq!(
                created
                    .sounds
                    .iter()
                    .map(|sound| sound.pause_seconds)
                    .collect::<Vec<_>>(),
                [600, 30]
            );
            let changed = upsert(&pool, paused(900, Some(1))).await.unwrap();
            assert_eq!((changed.version, changed.sounds[0].pause_seconds), (2, 900));
            assert_eq!(upsert(&pool, paused(900, Some(2))).await.unwrap(), changed);
            for pause_seconds in [14, 1_801] {
                assert!(upsert(&pool, paused(pause_seconds, Some(2))).await.is_err());
            }
        });
    }

    #[test]
    fn retired_sounds_from_an_older_device_stay_out_of_every_list() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            upsert(&pool, write("desk", &[("generated-pink-noise", 800)], None))
                .await
                .unwrap();
            for sql in [
                "INSERT INTO music_soundscapes
                    (id, source_kind, generated_kind, name, availability, created_at_ms, updated_at_ms)
                 VALUES ('generated-rain-roof-noise', 'generated-noise', 'rain-roof', 'Roof', 'available', 1, 1)",
                "INSERT INTO music_soundscapes
                    (id, source_kind, bundled_identity, name, availability, created_at_ms, updated_at_ms)
                 VALUES ('bundled-cafe', 'bundled-loop', 'cafe', 'Café', 'available', 1, 1)",
                "INSERT INTO music_soundscape_preset_sounds
                    (preset_id, soundscape_id, order_key, level_milli, sync_key)
                 SELECT preset_id, column1, order_key || column2, 1000, column1
                 FROM music_soundscape_preset_sounds,
                     (VALUES ('generated-rain-roof-noise', '5'), ('bundled-cafe', '6'))
                 WHERE preset_id = 'desk'",
            ] {
                sqlx::query(sql).execute(&pool).await.unwrap();
            }
            let listed =
                super::super::soundscapes::definitions(&pool, &std::collections::BTreeMap::new())
                    .await
                    .unwrap();
            assert!(
                listed
                    .iter()
                    .all(|sound| !["Roof", "Café"].contains(&sound.name.as_str()))
            );
            let desk = presets(&pool)
                .await
                .unwrap()
                .into_iter()
                .find(|preset| preset.id == "desk")
                .unwrap();
            assert_eq!(
                desk.sounds
                    .iter()
                    .map(|sound| sound.soundscape_id.as_str())
                    .collect::<Vec<_>>(),
                ["generated-pink-noise"]
            );
        });
    }

    #[test]
    fn presets_keep_sound_order_and_levels_and_require_the_current_version() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let created = upsert(
                &pool,
                write(
                    "desk",
                    &[
                        ("generated-brown-noise", 250),
                        ("generated-white-noise", 1000),
                    ],
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(created.name, "Rainy desk");
            assert_eq!(created.version, 1);
            assert_eq!(custom_presets(&pool).await, vec![created.clone()]);
            assert!(
                upsert(
                    &pool,
                    write("desk", &[("generated-pink-noise", 1000)], None)
                )
                .await
                .is_err()
            );
            let updated = upsert(
                &pool,
                write(
                    "desk",
                    &[("generated-white-noise", 500), ("generated-pink-noise", 0)],
                    Some(1),
                ),
            )
            .await
            .unwrap();
            assert_eq!(updated.version, 2);
            assert_eq!(
                preset(&pool, "desk").await.unwrap().sounds,
                sounds(&[("generated-white-noise", 500), ("generated-pink-noise", 0)])
            );
            assert!(remove(&pool, "desk", 1).await.is_err());
            remove(&pool, "desk", 2).await.unwrap();
            assert!(custom_presets(&pool).await.is_empty());
        });
    }

    #[test]
    fn unchanged_presets_and_levels_write_nothing_and_reorders_keep_one_row_per_sound() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let entries = [
                ("generated-brown-noise", 250),
                ("generated-white-noise", 1000),
                ("generated-pink-noise", 500),
            ];
            let created = upsert(&pool, write("desk", &entries, None)).await.unwrap();
            let mut again = write("desk", &entries, Some(1));
            again.updated_at_ms += 100;
            assert_eq!(upsert(&pool, again).await.unwrap(), created);
            assert_eq!(
                set_level(&pool, "desk", created.level_milli, 1_700_000_000_500)
                    .await
                    .unwrap(),
                created
            );

            let reordered = [
                ("generated-pink-noise", 500),
                ("generated-brown-noise", 250),
            ];
            let updated = upsert(&pool, write("desk", &reordered, Some(1)))
                .await
                .unwrap();
            assert_eq!(updated.version, 2);
            assert_eq!(updated.sounds, sounds(&reordered));
        });
    }

    #[test]
    fn moving_one_sound_rekeys_only_that_sound() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let entries = [
                ("generated-brown-noise", 250),
                ("generated-white-noise", 1000),
                ("generated-pink-noise", 500),
            ];
            upsert(&pool, write("desk", &entries, None)).await.unwrap();
            let keys = |pool: SqlitePool| async move {
                sqlx::query_as::<_, (String, String)>(
                    "SELECT soundscape_id, order_key FROM music_soundscape_preset_sounds
                     WHERE preset_id = 'desk'",
                )
                .fetch_all(&pool)
                .await
                .unwrap()
                .into_iter()
                .collect::<HashMap<_, _>>()
            };
            let before = keys(pool.clone()).await;
            let moved = [entries[2], entries[0], entries[1]];
            let updated = upsert(&pool, write("desk", &moved, Some(1))).await.unwrap();
            assert_eq!(updated.sounds, sounds(&moved));
            let after = keys(pool.clone()).await;
            assert_eq!(
                after["generated-brown-noise"],
                before["generated-brown-noise"]
            );
            assert_eq!(
                after["generated-white-noise"],
                before["generated-white-noise"]
            );
            assert_ne!(
                after["generated-pink-noise"],
                before["generated-pink-noise"]
            );
        });
    }

    #[test]
    fn preset_levels_save_alone_and_stay_in_range() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let created = upsert(&pool, write("desk", &[("generated-pink-noise", 800)], None))
                .await
                .unwrap();
            let louder = set_level(&pool, "desk", 1500, 1_700_000_000_001)
                .await
                .unwrap();
            assert_eq!(louder.level_milli, 1500);
            assert_eq!(louder.version, created.version + 1);
            assert_eq!(louder.sounds, created.sounds);
            for level in [-1, 2_001] {
                assert!(
                    set_level(&pool, "desk", level, 1_700_000_000_002)
                        .await
                        .is_err()
                );
                let mut invalid = write("other", &[("generated-pink-noise", 1000)], None);
                invalid.level_milli = level;
                assert!(upsert(&pool, invalid).await.is_err());
            }
            assert!(
                set_level(&pool, "removed", 1000, 1_700_000_000_002)
                    .await
                    .is_err()
            );
        });
    }

    #[test]
    fn presets_reject_empty_duplicate_unknown_and_out_of_range_sounds() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            assert!(upsert(&pool, write("empty", &[], None)).await.is_err());
            assert!(
                upsert(
                    &pool,
                    write(
                        "twice",
                        &[
                            ("generated-brown-noise", 1000),
                            ("generated-brown-noise", 500)
                        ],
                        None
                    )
                )
                .await
                .is_err()
            );
            assert!(
                upsert(&pool, write("unknown", &[("removed-sound", 1000)], None))
                    .await
                    .is_err()
            );
            for level in [-1, 1_001] {
                assert!(
                    upsert(
                        &pool,
                        write("loud", &[("generated-brown-noise", level)], None)
                    )
                    .await
                    .is_err()
                );
            }
            assert!(custom_presets(&pool).await.is_empty());
        });
    }

    #[test]
    fn a_preset_merged_past_the_layer_cap_stays_editable_but_never_grows() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let ids = (0..=MAX_SOUNDSCAPE_LAYERS + 1)
                .map(|index| format!("local-layer-{index:02}"))
                .collect::<Vec<_>>();
            for id in &ids {
                sqlx::query(
                    "INSERT INTO music_soundscapes
                        (id, source_kind, name, availability, created_at_ms, updated_at_ms, version)
                     VALUES (?, 'local-loop', ?, 'available', 1, 1, 1)",
                )
                .bind(id)
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
            }
            let entries = |count: usize| {
                ids[..count]
                    .iter()
                    .map(|id| (id.as_str(), 500))
                    .collect::<Vec<_>>()
            };
            let saved = upsert(
                &pool,
                write("merged", &entries(MAX_SOUNDSCAPE_LAYERS), None),
            )
            .await
            .unwrap();
            assert!(
                upsert(
                    &pool,
                    write(
                        "merged",
                        &entries(MAX_SOUNDSCAPE_LAYERS + 1),
                        Some(saved.version)
                    )
                )
                .await
                .is_err()
            );

            // A layer another device added, merged in by sync.
            let merged = &ids[MAX_SOUNDSCAPE_LAYERS];
            let tail: String = sqlx::query_scalar(
                "SELECT max(order_key) FROM music_soundscape_preset_sounds WHERE preset_id = 'merged'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            let order_key = crate::order::keys_after(Some(&tail), 1).unwrap().remove(0);
            sqlx::query(
                "INSERT INTO music_soundscape_preset_sounds
                    (preset_id, soundscape_id, order_key, level_milli, sync_key)
                 VALUES ('merged', ?, ?, 500, ?)",
            )
            .bind(merged)
            .bind(order_key.as_str())
            .bind(ganbaru_music::sync_keys::preset_sound_key("merged", merged).unwrap())
            .execute(&pool)
            .await
            .unwrap();
            let merged_preset = preset(&pool, "merged").await.unwrap();
            assert_eq!(merged_preset.sounds.len(), MAX_SOUNDSCAPE_LAYERS + 1);

            let mut louder = entries(MAX_SOUNDSCAPE_LAYERS + 1);
            louder[0].1 = 900;
            let edited = upsert(&pool, write("merged", &louder, Some(merged_preset.version)))
                .await
                .unwrap();
            assert_eq!(edited.sounds.len(), MAX_SOUNDSCAPE_LAYERS + 1);
            let mut grown = entries(MAX_SOUNDSCAPE_LAYERS + 2);
            grown[0].1 = 900;
            assert!(
                upsert(&pool, write("merged", &grown, Some(edited.version)))
                    .await
                    .is_err()
            );
            let trimmed = upsert(
                &pool,
                write(
                    "merged",
                    &entries(MAX_SOUNDSCAPE_LAYERS),
                    Some(edited.version),
                ),
            )
            .await
            .unwrap();
            assert_eq!(trimmed.sounds.len(), MAX_SOUNDSCAPE_LAYERS);
        });
    }

    #[test]
    fn removing_the_active_preset_stops_the_soundscape() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let created = upsert(
                &pool,
                write("desk", &[("generated-pink-noise", 1000)], None),
            )
            .await
            .unwrap();
            let initial = crate::soundscapes::state(&pool).await.unwrap();
            crate::soundscapes::update_state(
                &pool,
                MusicSoundscapeStateWrite {
                    active_preset_id: Some("desk".into()),
                    desired_playing: true,
                    expected_version: initial.version,
                    updated_at_ms: 1_700_000_000_001,
                },
            )
            .await
            .unwrap();
            remove(&pool, "desk", created.version).await.unwrap();
            let state = crate::soundscapes::state(&pool).await.unwrap();
            assert_eq!(state.active_preset_id, None);
            assert!(!state.desired_playing);
        });
    }

    #[test]
    fn removing_a_sound_drops_it_from_presets() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            sqlx::query("INSERT INTO music_soundscapes (id, source_kind, name, availability, created_at_ms, updated_at_ms, version) VALUES ('local-storm', 'local-loop', 'Storm', 'missing', 1, 1, 1)")
                .execute(&pool).await.unwrap();
            upsert(
                &pool,
                write(
                    "storm",
                    &[("local-storm", 1000), ("generated-pink-noise", 400)],
                    None,
                ),
            )
            .await
            .unwrap();
            crate::soundscapes::remove(&pool, "local-storm", 1)
                .await
                .unwrap();
            assert_eq!(
                preset(&pool, "storm").await.unwrap().sounds,
                sounds(&[("generated-pink-noise", 400)])
            );
        });
    }
}
