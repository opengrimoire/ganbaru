//! Portable music-assignment contracts shared by desktop and mobile planning.

use crate::error::{MusicLibraryError, MusicLibraryResult};
use crate::sync_keys::assignment_key;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use sqlx::{Sqlite, Transaction};
use std::collections::HashSet;

macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
        pub enum $name {
            $(#[serde(rename = $value)] $variant),+
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }

        impl TryFrom<&str> for $name {
            type Error = String;

            fn try_from(value: &str) -> Result<Self, Self::Error> {
                match value {
                    $($value => Ok(Self::$variant),)+
                    _ => Err(format!("unknown {} '{value}'", stringify!($name))),
                }
            }
        }
    };
}

string_enum!(MusicActivityPhase {
    Focus => "focus",
    ShortBreak => "short-break",
    LongBreak => "long-break",
});
string_enum!(MusicAssignmentBehavior {
    Inherit => "inherit",
    PlayAutomatically => "play-automatically",
    PrepareSilently => "prepare-silently",
    PauseMusic => "pause-music",
    KeepCurrentMusic => "keep-current-music",
});
string_enum!(MusicSoundscapeBehavior {
    Inherit => "inherit",
    PlaySelected => "play-selected",
    PauseSoundscape => "pause-soundscape",
    KeepCurrentSoundscape => "keep-current-soundscape",
});
string_enum!(
    /// The kind of device that plays the music and the soundscape of a Calendar event.
    ///
    /// An event that names no kind plays on a desktop.
    MusicOutputDevice {
        Desktop => "desktop",
        Mobile => "mobile",
    }
);
string_enum!(MusicAssignmentOwnerKind {
    ProjectDefault => "project-default",
    EventDefault => "event-default",
    EventSnapshot => "event-snapshot",
    EventOverride => "event-override",
    WorkEnvironment => "work-environment",
});
string_enum!(MusicAssignmentProvenanceKind {
    Explicit => "explicit",
    CopiedProject => "copied-project",
    WorkEnvironment => "work-environment",
});

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicContextAssignment {
    pub owner_kind: MusicAssignmentOwnerKind,
    pub owner_id: String,
    pub phase: MusicActivityPhase,
    pub behavior: MusicAssignmentBehavior,
    pub playlist_id: Option<String>,
    pub soundscape_preset_id: Option<String>,
    pub soundscape_behavior: MusicSoundscapeBehavior,
    pub provenance_kind: MusicAssignmentProvenanceKind,
    pub provenance_id: Option<String>,
    pub updated_at_ms: i64,
    pub version: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicContextAssignmentDraft {
    pub phase: MusicActivityPhase,
    pub behavior: MusicAssignmentBehavior,
    pub playlist_id: Option<String>,
    pub soundscape_preset_id: Option<String>,
    pub soundscape_behavior: MusicSoundscapeBehavior,
    pub provenance_kind: MusicAssignmentProvenanceKind,
    pub provenance_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicContextAssignmentSet {
    pub owner_kind: MusicAssignmentOwnerKind,
    pub owner_id: String,
    pub assignments: Vec<MusicContextAssignmentDraft>,
    pub updated_at_ms: i64,
}

/// Canonical assignment fields shared by context reads and bounded transfers.
pub type AssignmentRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    i64,
    i64,
);

/// The assignments of one owner, ordered by phase.
pub async fn load_assignments(
    pool: &SqlitePool,
    owner_kind: MusicAssignmentOwnerKind,
    owner_id: &str,
) -> MusicLibraryResult<Vec<MusicContextAssignment>> {
    validate_id(owner_id, "ownerId")?;
    let rows = sqlx::query_as::<_, AssignmentRow>(
        "SELECT owner_kind, owner_id, phase, behavior, playlist_id, soundscape_preset_id, soundscape_behavior,
                provenance_kind, provenance_id, updated_at_ms, version
         FROM music_context_assignments
         WHERE owner_kind = ? AND owner_id = ?
         ORDER BY CASE phase WHEN 'focus' THEN 0 WHEN 'short-break' THEN 1 ELSE 2 END",
    )
    .bind(owner_kind.as_ref())
    .bind(owner_id)
    .fetch_all(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load music context assignments", error))?;
    rows.into_iter().map(decode).collect()
}

#[cfg(test)]
async fn replace_assignments(
    pool: &SqlitePool,
    request: MusicContextAssignmentSet,
) -> MusicLibraryResult<Vec<MusicContextAssignment>> {
    validate_set(&request)?;
    let mut transaction = pool.begin().await.map_err(|error| {
        MusicLibraryError::database("begin music context assignment update", error)
    })?;
    replace_assignments_in_transaction(
        &mut transaction,
        request.owner_kind,
        &request.owner_id,
        request.assignments,
        request.updated_at_ms,
    )
    .await?;
    transaction.commit().await.map_err(|error| {
        MusicLibraryError::database("commit music context assignment update", error)
    })?;
    load_assignments(pool, request.owner_kind, &request.owner_id).await
}

/// Replaces the phase assignments of one owner inside the caller's transaction: removes absent
/// phases and advances the version of each phase whose values changed.
pub async fn replace_assignments_in_transaction(
    transaction: &mut Transaction<'_, Sqlite>,
    owner_kind: MusicAssignmentOwnerKind,
    owner_id: &str,
    assignments: Vec<MusicContextAssignmentDraft>,
    updated_at_ms: i64,
) -> MusicLibraryResult<()> {
    validate_set(&MusicContextAssignmentSet {
        owner_kind,
        owner_id: owner_id.to_string(),
        assignments: assignments.clone(),
        updated_at_ms,
    })?;
    let kept_phases = assignments
        .iter()
        .map(|assignment| assignment.phase.as_ref())
        .collect::<HashSet<_>>();
    let prior_phases = sqlx::query_scalar::<_, String>(
        "SELECT phase FROM music_context_assignments
         WHERE owner_kind = ? AND owner_id = ?",
    )
    .bind(owner_kind.as_ref())
    .bind(owner_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load music context assignment phases", error))?;
    for phase in prior_phases
        .iter()
        .filter(|phase| !kept_phases.contains(phase.as_str()))
    {
        sqlx::query(
            "DELETE FROM music_context_assignments
             WHERE owner_kind = ? AND owner_id = ? AND phase = ?",
        )
        .bind(owner_kind.as_ref())
        .bind(owner_id)
        .bind(phase)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("remove music context assignment", error))?;
    }
    for assignment in assignments {
        upsert_assignment(transaction, owner_kind, owner_id, assignment, updated_at_ms).await?;
    }
    Ok(())
}

/// Inserts one phase assignment, or updates it and advances its version only when a value
/// changed, so an unchanged phase keeps its timestamp and version.
async fn upsert_assignment(
    transaction: &mut Transaction<'_, Sqlite>,
    owner_kind: MusicAssignmentOwnerKind,
    owner_id: &str,
    assignment: MusicContextAssignmentDraft,
    updated_at_ms: i64,
) -> MusicLibraryResult<()> {
    let sync_key = assignment_key(owner_kind.as_ref(), owner_id, assignment.phase.as_ref())?;
    sqlx::query(
        "INSERT INTO music_context_assignments
            (owner_kind, owner_id, phase, behavior, playlist_id, soundscape_preset_id, soundscape_behavior,
             provenance_kind, provenance_id, updated_at_ms, version, sync_key)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?)
         ON CONFLICT (owner_kind, owner_id, phase) DO UPDATE SET
            behavior = excluded.behavior,
            playlist_id = excluded.playlist_id,
            soundscape_preset_id = excluded.soundscape_preset_id,
            soundscape_behavior = excluded.soundscape_behavior,
            provenance_kind = excluded.provenance_kind,
            provenance_id = excluded.provenance_id,
            updated_at_ms = excluded.updated_at_ms,
            version = music_context_assignments.version + 1
         WHERE (music_context_assignments.behavior, music_context_assignments.playlist_id,
                music_context_assignments.soundscape_preset_id,
                music_context_assignments.soundscape_behavior,
                music_context_assignments.provenance_kind, music_context_assignments.provenance_id)
            IS NOT (excluded.behavior, excluded.playlist_id, excluded.soundscape_preset_id,
                    excluded.soundscape_behavior, excluded.provenance_kind, excluded.provenance_id)",
    )
    .bind(owner_kind.as_ref())
    .bind(owner_id)
    .bind(assignment.phase.as_ref())
    .bind(assignment.behavior.as_ref())
    .bind(assignment.playlist_id)
    .bind(assignment.soundscape_preset_id)
    .bind(assignment.soundscape_behavior.as_ref())
    .bind(assignment.provenance_kind.as_ref())
    .bind(assignment.provenance_id)
    .bind(updated_at_ms)
    .bind(sync_key)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("write music context assignment", error))?;
    Ok(())
}

/// Validates an owner, its timestamp, and its phase assignments before a replacement.
pub fn validate_set(request: &MusicContextAssignmentSet) -> MusicLibraryResult<()> {
    validate_id(&request.owner_id, "ownerId")?;
    if request.updated_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "updatedAt",
            "must be positive",
        ));
    }
    validate_drafts(request.owner_kind, &request.assignments)
}

/// Validate portable assignment intent before an owner or timestamp is allocated.
pub fn validate_drafts(
    owner_kind: MusicAssignmentOwnerKind,
    assignments: &[MusicContextAssignmentDraft],
) -> MusicLibraryResult<()> {
    if assignments.len() > 3 {
        return Err(MusicLibraryError::validation(
            "assignments",
            "cannot contain more than three phases",
        ));
    }
    let mut phases = HashSet::new();
    for assignment in assignments {
        if !phases.insert(assignment.phase) {
            return Err(MusicLibraryError::validation(
                "assignments",
                "cannot contain a phase more than once",
            ));
        }
        validate_optional_id(&assignment.playlist_id, "playlistId")?;
        validate_optional_id(&assignment.soundscape_preset_id, "soundscapePresetId")?;
        validate_optional_id(&assignment.provenance_id, "provenanceId")?;
        validate_soundscape_choice(assignment)?;
        let expected_provenance = match owner_kind {
            MusicAssignmentOwnerKind::EventSnapshot => MusicAssignmentProvenanceKind::CopiedProject,
            MusicAssignmentOwnerKind::WorkEnvironment => {
                MusicAssignmentProvenanceKind::WorkEnvironment
            }
            MusicAssignmentOwnerKind::ProjectDefault
            | MusicAssignmentOwnerKind::EventDefault
            | MusicAssignmentOwnerKind::EventOverride => MusicAssignmentProvenanceKind::Explicit,
        };
        if assignment.provenance_kind != expected_provenance {
            return Err(MusicLibraryError::validation(
                "provenanceKind",
                format!(
                    "{} assignments require {} provenance",
                    owner_kind.as_ref(),
                    expected_provenance.as_ref()
                ),
            ));
        }
    }
    Ok(())
}

/// A selected soundscape names one preset; other behaviors name none.
fn validate_soundscape_choice(assignment: &MusicContextAssignmentDraft) -> MusicLibraryResult<()> {
    match (
        assignment.soundscape_behavior,
        assignment.soundscape_preset_id.is_some(),
    ) {
        (MusicSoundscapeBehavior::PlaySelected, false) => Err(MusicLibraryError::validation(
            "soundscapePresetId",
            "play-selected requires a preset",
        )),
        (MusicSoundscapeBehavior::PlaySelected, true) | (_, false) => Ok(()),
        (_, true) => Err(MusicLibraryError::validation(
            "soundscapePresetId",
            "only play-selected may name a preset",
        )),
    }
}

fn validate_id(value: &str, field: &str) -> MusicLibraryResult<()> {
    const MAX_ID_BYTES: usize = 200;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(MusicLibraryError::validation(field, "is required"));
    }
    if trimmed.len() > MAX_ID_BYTES {
        return Err(MusicLibraryError::validation(
            field,
            format!("exceeds the {MAX_ID_BYTES} byte limit"),
        ));
    }
    Ok(())
}

fn validate_optional_id(value: &Option<String>, field: &str) -> MusicLibraryResult<()> {
    if let Some(value) = value {
        validate_id(value, field)?;
    }
    Ok(())
}

/// Decode persisted assignment variants consistently at both native boundaries.
pub fn decode(row: AssignmentRow) -> MusicLibraryResult<MusicContextAssignment> {
    Ok(MusicContextAssignment {
        owner_kind: MusicAssignmentOwnerKind::try_from(row.0.as_str())
            .map_err(|message| MusicLibraryError::runtime("decode assignment owner", message))?,
        owner_id: row.1,
        phase: MusicActivityPhase::try_from(row.2.as_str())
            .map_err(|message| MusicLibraryError::runtime("decode assignment phase", message))?,
        behavior: MusicAssignmentBehavior::try_from(row.3.as_str())
            .map_err(|message| MusicLibraryError::runtime("decode assignment behavior", message))?,
        playlist_id: row.4,
        soundscape_preset_id: row.5,
        soundscape_behavior: MusicSoundscapeBehavior::try_from(row.6.as_str())
            .map_err(|message| MusicLibraryError::runtime("decode soundscape behavior", message))?,
        provenance_kind: MusicAssignmentProvenanceKind::try_from(row.7.as_str()).map_err(
            |message| MusicLibraryError::runtime("decode assignment provenance", message),
        )?,
        provenance_id: row.8,
        updated_at_ms: row.9,
        version: row.10,
    })
}

#[cfg(test)]
mod tests;
