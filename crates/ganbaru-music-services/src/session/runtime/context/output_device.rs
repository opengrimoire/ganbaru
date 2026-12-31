//! Decides what a soundtrack assignment may do on this device.
//!
//! An event names one kind of device that plays its music, so two devices never start it together.
//! Playback that a person starts does not pass through this decision.

use super::*;
use ganbaru_music::assignments::{MusicOutputDevice, MusicSoundscapeBehavior};

/// The kind of this device as a Music output, or `None` for a device that never plays music.
pub(super) const fn local_output_device() -> Option<MusicOutputDevice> {
    #[cfg(desktop)]
    {
        Some(MusicOutputDevice::Desktop)
    }
    #[cfg(mobile)]
    {
        Some(MusicOutputDevice::Mobile)
    }
}

/// What an event's assignment may do on one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OutputAdmission {
    /// The assignment applies as it is.
    Apply,
    /// The playlist becomes the selected queue, and nothing starts.
    SelectOnly,
    /// The session stays as it is, as if the event had no assignment.
    LeaveAlone,
}

/// Admits an assignment on the device `local` for an event whose music plays on `chosen`.
/// `playing` tells whether the session of this device plays now or is about to.
pub(super) fn admit_output(
    local: Option<MusicOutputDevice>,
    chosen: MusicOutputDevice,
    behavior: MusicAssignmentBehavior,
    playing: bool,
) -> OutputAdmission {
    if local == Some(chosen) {
        return OutputAdmission::Apply;
    }
    let selects = matches!(
        behavior,
        MusicAssignmentBehavior::PlayAutomatically | MusicAssignmentBehavior::PrepareSilently
    );
    if selects && !playing {
        OutputAdmission::SelectOnly
    } else {
        OutputAdmission::LeaveAlone
    }
}

/// Whether the session plays now or is about to play a selected track.
pub(super) fn session_plays(state: &SessionPolicy) -> bool {
    state.current.is_some()
        && (state.autoplay_requested
            || matches!(
                state.status,
                SessionStatus::Playing | SessionStatus::Loading
            ))
}

/// The kind of device that plays the music of an event. An event without a choice plays on a
/// desktop.
pub(super) async fn event_output_device(
    connection: &mut sqlx::SqliteConnection,
    event_id: &str,
) -> MusicLibraryResult<MusicOutputDevice> {
    let chosen: Option<Option<String>> =
        sqlx::query_scalar("SELECT music_output_device FROM calendar_events WHERE id = ?")
            .bind(event_id)
            .fetch_optional(connection)
            .await
            .map_err(|error| MusicLibraryError::database("read event Music output", error))?;
    chosen
        .flatten()
        .map_or(Ok(MusicOutputDevice::Desktop), |device| {
            MusicOutputDevice::try_from(device.as_str())
                .map_err(|error| MusicLibraryError::validation("event.musicOutputDevice", error))
        })
}

/// Narrows a resolved assignment to what the device `local` may do with it.
pub(super) async fn admit_assignment(
    connection: &mut sqlx::SqliteConnection,
    event_id: &str,
    assignment: AssignmentRow,
    local: Option<MusicOutputDevice>,
    playing: bool,
) -> MusicLibraryResult<Option<AssignmentRow>> {
    let chosen = event_output_device(connection, event_id).await?;
    let behavior = MusicAssignmentBehavior::try_from(assignment.behavior.as_str())
        .map_err(|error| MusicLibraryError::validation("assignment.behavior", error))?;
    Ok(match admit_output(local, chosen, behavior, playing) {
        OutputAdmission::Apply => Some(assignment),
        OutputAdmission::SelectOnly => Some(AssignmentRow {
            behavior: MusicAssignmentBehavior::PrepareSilently.as_ref().into(),
            soundscape_behavior: MusicSoundscapeBehavior::Inherit.as_ref().into(),
            soundscape_preset_id: None,
            ..assignment
        }),
        OutputAdmission::LeaveAlone => None,
    })
}

#[cfg(test)]
mod tests;
