#[cfg(test)]
use sqlx::Row;

#[cfg(test)]
use super::ids::{date_part, split_synthetic_id};
#[cfg(test)]
use super::time::current_utc_iso;
#[cfg(test)]
use super::types::CalendarEventMutationTarget;

#[cfg(test)]
pub(super) async fn restore_archived_calendar_event_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    target: &CalendarEventMutationTarget,
) -> Result<(), String> {
    let row = sqlx::query(
        "SELECT source_event_id, calendar_id, start_time, original_occurrence_id, recurrence_date
         FROM calendar_event_archives
         WHERE id = ?",
    )
    .bind(&target.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load archived calendar event: {e}"))?;
    let Some(row) = row else {
        return Err(format!("archived calendar event '{}' not found", target.id));
    };

    let source_event_id: String = row
        .try_get("source_event_id")
        .map_err(|e| format!("read archived source_event_id: {e}"))?;
    let calendar_id: String = row
        .try_get("calendar_id")
        .map_err(|e| format!("read archived calendar_id: {e}"))?;
    let start_time: String = row
        .try_get("start_time")
        .map_err(|e| format!("read archived start_time: {e}"))?;
    let original_id: Option<String> = row
        .try_get("original_occurrence_id")
        .map_err(|error| format!("read archived original identity: {error}"))?;
    let original_id = original_id.as_deref().ok_or_else(|| {
        format!(
            "archived calendar event '{}' has no original occurrence identity",
            target.id
        )
    })?;
    let recurrence_date: Option<String> = row
        .try_get("recurrence_date")
        .map_err(|error| format!("read archived recurrence date: {error}"))?;

    if original_id == source_event_id && recurrence_date.is_none() {
        restore_archived_event_row(tx, &target.id, &source_event_id, &calendar_id).await?;
        restore_archived_event_children(tx, &target.id, &source_event_id).await?;
        relink_pomodoro_refs_for_restored_event(tx, &source_event_id, original_id, &target.id)
            .await?;
    } else {
        restore_archived_synthetic_occurrence(
            tx,
            original_id,
            &source_event_id,
            &start_time,
            recurrence_date.as_deref(),
            &target.id,
        )
        .await?;
    }

    remove_restored_archive(tx, &target.id).await?;
    Ok(())
}

/// Release only independent objects owned by this archive and no longer used by
/// a live or archived projection. Shared import graphs remain owned by their
/// current projections. Scope Undo can then archive the same ID again.
pub(super) async fn remove_restored_archive(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
) -> Result<(), String> {
    let objects = super::occurrence::ReadBudget::default()
        .read::<(String,)>(
            tx,
            id,
            "SELECT object_id FROM calendar_event_archive_import_objects WHERE archive_event_id=?1",
            &["object_id"],
        )
        .await?;
    let objects = serde_json::to_string(&objects.into_iter().map(|row| row.0).collect::<Vec<_>>())
        .map_err(|error| format!("encode restored archive objects: {error}"))?;
    sqlx::query("DELETE FROM calendar_event_archives WHERE id=?")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("delete restored archive row: {error}"))?;
    sqlx::query("DELETE FROM icalendar_objects WHERE id IN (SELECT value FROM json_each(?1))
        AND NOT EXISTS(SELECT 1 FROM calendar_event_archive_import_objects owner WHERE owner.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_events owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_alarms owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_attendees owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_overrides owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_archives owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_archive_alarms owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_archive_attendees owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)
        AND NOT EXISTS(SELECT 1 FROM calendar_event_archive_overrides owner JOIN icalendar_components component ON component.id=owner.icalendar_component_id WHERE component.object_id=icalendar_objects.id)")
        .bind(objects).execute(&mut **tx).await.map_err(|error| format!("release restored archive import objects: {error}"))?;
    Ok(())
}
#[cfg(test)]
pub(super) async fn restore_archived_event_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    archive_event_id: &str,
    source_event_id: &str,
    calendar_id: &str,
) -> Result<(), String> {
    let calendar_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calendars WHERE id = ?")
        .bind(calendar_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("check archived calendar: {e}"))?;
    if calendar_exists == 0 {
        return Err(format!(
            "calendar '{}' no longer exists; cannot restore archived event",
            calendar_id
        ));
    }

    let live_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calendar_events WHERE id = ?")
        .bind(source_event_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("check restored event conflict: {e}"))?;
    if live_exists > 0 {
        return Err(format!(
            "calendar event '{}' already exists; cannot restore archive",
            source_event_id
        ));
    }

    sqlx::query(
        "INSERT INTO calendar_events (
            id, title, start_time, end_time, timezone, calendar_id,
            project_id, project_group_id, color, description, rrule, repeat_until, environment_id, playlist_id,
            all_day, location, url, transparency, status, source_uid, visibility,
            priority, geo_lat, geo_lng, sequence, guest_can_modify,
            guest_can_invite_others, guest_can_see_other_guests, created_at, updated_at,
            icalendar_component_id, local_rsvp_status, meeting_enabled, music_output_device
         )
         SELECT
            source_event_id, title, start_time, end_time, timezone, calendar_id,
            project_id, project_group_id, color, description, rrule, repeat_until, environment_id, playlist_id,
            all_day, location, url, transparency, status, source_uid, visibility,
            priority, geo_lat, geo_lng, sequence, guest_can_modify,
            guest_can_invite_others, guest_can_see_other_guests, created_at, updated_at,
            icalendar_component_id, local_rsvp_status, meeting_enabled, music_output_device
         FROM calendar_event_archives
         WHERE id = ?",
    )
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived calendar event: {e}"))?;
    Ok(())
}
#[cfg(test)]
pub(super) async fn restore_archived_event_children(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    archive_event_id: &str,
    source_event_id: &str,
) -> Result<(), String> {
    let missing_task: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM calendar_event_archive_task_links archive LEFT JOIN project_tasks task ON task.id=archive.task_id JOIN calendar_events event ON event.id=?2 WHERE archive.archive_event_id=?1 AND (task.id IS NULL OR task.project_id IS NOT event.project_id))")
        .bind(archive_event_id).bind(source_event_id).fetch_one(&mut **tx).await.map_err(|error| format!("check archived task references: {error}"))?;
    if missing_task {
        return Err(
            "An archived Calendar task is missing or belongs to another project; its link cannot be restored".into(),
        );
    }
    let task_links: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT task_id, link_kind, created_at FROM calendar_event_archive_task_links WHERE archive_event_id = ?",
    )
    .bind(archive_event_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("read archived task links: {error}"))?;
    for (task_id, link_kind, created_at) in task_links {
        let sync_key = ganbaru_projects::keys::task_event_key(&task_id, source_event_id)
            .map_err(|error| format!("restore archived task links: {error}"))?;
        sqlx::query("INSERT INTO project_task_event_links (task_id, event_id, link_kind, created_at, sync_key) VALUES (?, ?, ?, ?, ?)")
            .bind(task_id).bind(source_event_id).bind(link_kind).bind(created_at).bind(sync_key)
            .execute(&mut **tx).await.map_err(|error| format!("restore archived task links: {error}"))?;
    }
    let assignment_keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT owner_kind, phase FROM calendar_event_archive_music_assignments WHERE archive_event_id = ?",
    )
    .bind(archive_event_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("read archived Music assignments: {error}"))?;
    for (owner_kind, phase) in assignment_keys {
        let sync_key =
            ganbaru_music::sync_keys::assignment_key(&owner_kind, source_event_id, &phase)
                .map_err(|error| format!("restore archived Music assignments: {error}"))?;
        sqlx::query("INSERT INTO music_context_assignments (owner_kind, owner_id, phase, behavior, playlist_id, provenance_kind, provenance_id, updated_at_ms, version, soundscape_behavior, soundscape_preset_id, sync_key)
            SELECT owner_kind, ?1, phase, behavior, playlist_id, provenance_kind, provenance_id, updated_at_ms, version, soundscape_behavior, soundscape_preset_id, ?4 FROM calendar_event_archive_music_assignments WHERE archive_event_id = ?2 AND owner_kind = ?3 AND phase = ?5")
            .bind(source_event_id).bind(archive_event_id).bind(&owner_kind).bind(&sync_key).bind(&phase)
            .execute(&mut **tx).await.map_err(|error| format!("restore archived Music assignments: {error}"))?;
    }
    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_configs
            (event_id, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes)
         SELECT ?, rhythm_kind, rhythm_source, preset_key, idle_timeout_minutes
         FROM calendar_event_archive_pomodoro_configs
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived pomodoro config: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_config_count_rhythms
            (event_id, focus_duration_minutes, short_break_minutes, long_break_minutes,
             long_break_after_focus_count)
         SELECT ?, focus_duration_minutes, short_break_minutes, long_break_minutes,
                long_break_after_focus_count
         FROM calendar_event_archive_pomodoro_config_count_rhythms
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived count pomodoro rhythm: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_pomodoro_config_sequence_steps
            (event_id, step_index, focus_duration_minutes, break_phase, break_duration_minutes)
         SELECT ?, step_index, focus_duration_minutes, break_phase, break_duration_minutes
         FROM calendar_event_archive_pomodoro_config_sequence_steps
         WHERE archive_event_id = ?
         ORDER BY step_index ASC",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived sequence pomodoro rhythm: {e}"))?;

    for (archive_table, live_table, column) in [
        (
            "calendar_event_archive_notifications",
            "calendar_event_notifications",
            "offset_minutes",
        ),
        (
            "calendar_event_archive_exdates",
            "calendar_event_exdates",
            "occurrence_date",
        ),
        (
            "calendar_event_archive_rdates",
            "calendar_event_rdates",
            "occurrence_start",
        ),
        (
            "calendar_event_archive_categories",
            "calendar_event_categories",
            "category",
        ),
    ] {
        let query = if crate::import::is_date_set(live_table) {
            format!(
                "INSERT INTO {live_table} (id, event_id, {column})
                 SELECT lower(hex(randomblob(16))), ?, {column}
                 FROM {archive_table}
                 WHERE archive_event_id = ?
                 ON CONFLICT DO NOTHING"
            )
        } else {
            format!(
                "INSERT INTO {live_table} (id, event_id, {column}, sort_order)
                 SELECT lower(hex(randomblob(16))), ?, {column}, sort_order
                 FROM {archive_table}
                 WHERE archive_event_id = ?"
            )
        };
        sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(source_event_id)
            .bind(archive_event_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("restore archived {live_table}: {e}"))?;
    }

    sqlx::query(
        "INSERT INTO calendar_event_extended_properties
            (id, event_id, property_key, property_value, sort_order)
         SELECT lower(hex(randomblob(16))), ?, property_key, property_value, sort_order
         FROM calendar_event_archive_extended_properties
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived extended properties: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_organizers (event_id, name, email)
         SELECT ?, name, email
         FROM calendar_event_archive_organizers
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived organizer: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_attendees
            (id, event_id, name, email, role, status, rsvp, sort_order,
             icalendar_component_id, icalendar_property_index)
         SELECT source_attendee_id, ?, name, email, role, status, rsvp, sort_order,
                icalendar_component_id, icalendar_property_index
         FROM calendar_event_archive_attendees
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived attendees: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_alarms
            (id, event_id, action, trigger_type, trigger_value, description,
             sort_order, icalendar_component_id)
         SELECT source_alarm_id, ?, action, trigger_type, trigger_value, description,
                sort_order, icalendar_component_id
         FROM calendar_event_archive_alarms
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived alarms: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_overrides
            (id, parent_event_id, recurrence_id, title, start_time, end_time,
             description, location, url, color, status, transparency, visibility,
             created_at, updated_at, icalendar_component_id, recurrence_range)
         SELECT source_override_id, ?, recurrence_id, title, start_time, end_time,
                description, location, url, color, status, transparency, visibility,
                created_at, updated_at, icalendar_component_id, recurrence_range
         FROM calendar_event_archive_overrides
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived overrides: {e}"))?;

    sqlx::query(
        "INSERT INTO calendar_event_override_extended_properties
            (id, event_id, override_id, property_key, property_value, sort_order)
         SELECT lower(hex(randomblob(16))), ?, source_override_id,
                property_key, property_value, sort_order
         FROM calendar_event_archive_override_extended_properties
         WHERE archive_event_id = ?",
    )
    .bind(source_event_id)
    .bind(archive_event_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived override extended properties: {e}"))?;

    Ok(())
}
#[cfg(test)]
pub(super) async fn restore_archived_synthetic_occurrence(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    archive_event_id: &str,
    source_event_id: &str,
    start_time: &str,
    recurrence_date: Option<&str>,
    archive_id: &str,
) -> Result<(), String> {
    let parent_exists: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM calendar_events WHERE id = ?")
            .bind(source_event_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| format!("check recurring parent: {e}"))?;
    if parent_exists == 0 {
        return Err(format!(
            "calendar event '{}' no longer exists; cannot restore archived occurrence",
            source_event_id
        ));
    }

    let occurrence_date = recurrence_date
        .map(str::to_string)
        .or_else(|| split_synthetic_id(archive_event_id).1.map(str::to_string))
        .or_else(|| date_part(start_time))
        .ok_or_else(|| "archived occurrence date is required".to_string())?;
    crate::recurrence::canonical::parse_date(&occurrence_date)?;

    sqlx::query(
        "DELETE FROM calendar_event_exdates
         WHERE event_id = ? AND occurrence_date = ?",
    )
    .bind(source_event_id)
    .bind(&occurrence_date)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore recurring exception date: {e}"))?;

    let restored_at = current_utc_iso(tx).await?;
    sqlx::query("UPDATE calendar_events SET updated_at = ? WHERE id = ?")
        .bind(restored_at)
        .bind(source_event_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("touch restored recurring parent: {e}"))?;

    // A later cap or recurrence edit may prevent the excluded identity from
    // existing. Never consume its archive after merely deleting an exception.
    super::occurrence::load_context(tx, &format!("{source_event_id}::{occurrence_date}")).await?;

    relink_pomodoro_refs_for_restored_synthetic(
        tx,
        source_event_id,
        archive_event_id,
        &occurrence_date,
        archive_id,
    )
    .await
}
#[cfg(test)]
pub(super) async fn relink_pomodoro_refs_for_restored_event(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    event_id: &str,
    original_event_id: &str,
    archive_id: &str,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE pomodoro_runs
         SET event_id = ?
         WHERE event_id IS NULL AND (calendar_archive_id = ?3 OR (calendar_archive_id IS NULL AND (COALESCE(current_occurrence_id, original_event_id) = ?2
             OR (COALESCE(current_occurrence_id, original_event_id) >= ?2 || '::'
                 AND COALESCE(current_occurrence_id, original_event_id) < ?2 || ':;'))))",
    )
    .bind(event_id)
    .bind(original_event_id)
    .bind(archive_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived run references: {e}"))?;

    sqlx::query(
        "UPDATE pomodoro_segments
         SET event_id = ?
         WHERE event_id IS NULL
           AND run_id IN (
                SELECT id FROM pomodoro_runs
                WHERE event_id = ? AND (calendar_archive_id = ?4 OR (calendar_archive_id IS NULL AND (COALESCE(current_occurrence_id, original_event_id) = ?3
                    OR (COALESCE(current_occurrence_id, original_event_id) >= ?3 || '::'
                        AND COALESCE(current_occurrence_id, original_event_id) < ?3 || ':;'))))
           )",
    )
    .bind(event_id)
    .bind(event_id)
    .bind(original_event_id)
    .bind(archive_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived segment references: {e}"))?;
    Ok(())
}
#[cfg(test)]
pub(super) async fn relink_pomodoro_refs_for_restored_synthetic(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    source_event_id: &str,
    exact_event_id: &str,
    occurrence_date: &str,
    archive_id: &str,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE pomodoro_runs
         SET event_id = ?
         WHERE event_id IS NULL
           AND (calendar_archive_id = ?5 OR (calendar_archive_id IS NULL AND (
                COALESCE(current_occurrence_id, original_event_id) = ?2
                OR (current_occurrence_id IS NULL AND original_event_id = ?3 AND event_date = ?4)
           )))",
    )
    .bind(source_event_id)
    .bind(exact_event_id)
    .bind(source_event_id)
    .bind(occurrence_date)
    .bind(archive_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived synthetic run references: {e}"))?;

    sqlx::query(
        "UPDATE pomodoro_segments
         SET event_id = ?
         WHERE event_id IS NULL
           AND run_id IN (
                SELECT id FROM pomodoro_runs
                WHERE event_id = ?
                  AND (calendar_archive_id = ?6 OR (calendar_archive_id IS NULL AND (
                    COALESCE(current_occurrence_id, original_event_id) = ?3
                    OR (current_occurrence_id IS NULL AND original_event_id = ?4 AND event_date = ?5)
                  )))
           )",
    )
    .bind(source_event_id)
    .bind(source_event_id)
    .bind(exact_event_id)
    .bind(source_event_id)
    .bind(occurrence_date)
    .bind(archive_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("restore archived synthetic segment references: {e}"))?;
    Ok(())
}
