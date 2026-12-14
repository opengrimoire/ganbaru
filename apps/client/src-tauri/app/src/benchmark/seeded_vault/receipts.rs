//! Device-local receipts and Notes undo state, at the growth a vault reaches today: none of
//! these tables is pruned, so every day of the profile leaves its rows behind.
//!
//! Every receipt holds the request identity and the result in the exact shape its domain write
//! stores: requests and results are the crates' own types, hashed and serialized as the write
//! paths do, and results hold rows read back from the seeded vault through the crates' reads.
//! Receipts go in through bulk SQL with bound timestamps, because the write paths that keep them
//! stamp the wall clock and change the rows they answer for. Undo state holds the editor's
//! serialized stack for each page edited in the profile, with snapshots of real seeded blocks.

use super::rng::{SplitMix64, millis, stamp};
use super::{SEEDED_VAULT_ID, Seed, names};
use chrono::{DateTime, Duration, Utc};
use ganbaru_calendar::events::commit::{CommitReceipt, CommitRequest};
use ganbaru_music_library::session::models::{SessionCommand, SessionIntent};
use ganbaru_music_library::{
    MusicImportPlaylistConflict, MusicInterchangeImportResult, MusicTransferCommit,
    MusicTransferSource,
};
use ganbaru_notes::models::{NoteBlockDto, NoteParent};
use ganbaru_notes::writes::compound::{
    NoteCompoundEdit, NoteCompoundEditResult, NoteEditPlacement,
};
use ganbaru_pomodoro::{
    FocusCommand, FocusExecutionSnapshot, FocusIntent, FocusModeState,
    focus_read_execution_snapshot,
};
use ganbaru_projects::dependency_cascade::DependencyCascadeApply;
use ganbaru_projects::reorder::ProjectReorderRequest;
use ganbaru_projects::task_bulk::TaskBulkRequest;
use ganbaru_projects::{ProjectOptionalDataKind, ProjectTaskRow};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, Transaction};

/// Receipts one heavy day leaves in each table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DailyReceipts {
    pub calendar_edits: u32,
    pub notes_edits: u32,
    pub music_session_actions: u32,
    pub focus_commands: u32,
    pub task_bulk_edits: u32,
    pub task_reorders: u32,
    pub dependency_cascades: u32,
}

/// The day the profiles assume.
pub(super) const DAILY: DailyReceipts = DailyReceipts {
    calendar_edits: 8,
    notes_edits: 40,
    music_session_actions: 20,
    focus_commands: 30,
    task_bulk_edits: 2,
    task_reorders: 6,
    dependency_cascades: 1,
};

/// Days between two Music library transfers.
pub(super) const MUSIC_TRANSFER_EVERY_DAYS: u32 = 7;
/// Pages whose undo state one day leaves behind.
pub(super) const UNDO_PAGES_PER_DAY: u32 = 3;
/// Entries in each saved undo stack.
const UNDO_ENTRIES: usize = 8;
/// Version of the editor's serialized undo state.
const UNDO_SCHEMA_VERSION: u32 = 1;
/// Undo entry kinds the editor records most.
const UNDO_KINDS: [&str; 4] = ["typing", "formatting", "paste", "move"];
/// Rows of each kind read back once and answered from by every receipt of the profile.
const SAMPLES: usize = 64;
/// Tasks one bulk edit or cascade answers for.
const TASKS_PER_RECEIPT: usize = 4;

/// Seeds every receipt table and the undo state.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("receipts");
    let pages = seeded_page_ids(seed).await?;
    let projects = seeded_project_ids(seed).await?;
    if pages.is_empty() || projects.is_empty() {
        return Err("receipts need seeded Notes pages and projects".to_string());
    }
    // The pool holds one connection, so every read finishes before the write opens.
    let samples = Samples::read(seed, &pages, &projects).await?;
    let days = i64::from(seed.counts.receipt_days);
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let mut focus_revision = 0_i64;
    for day in 0..days {
        let day_start = seed.anchor() - Duration::days(days - day);
        let context = DayContext {
            day,
            start: day_start,
            samples: &samples,
        };
        seed_calendar(&mut tx, &mut rng, &context).await?;
        seed_notes(&mut tx, &mut rng, &context).await?;
        seed_music(&mut tx, &mut rng, &context).await?;
        seed_focus(&mut tx, &mut rng, &context, &mut focus_revision).await?;
        seed_projects(&mut tx, &mut rng, &context).await?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    seed_undo_state(seed, &pages).await
}

/// Pages that receive edits, oldest first.
async fn seeded_page_ids(seed: &Seed<'_>) -> Result<Vec<String>, String> {
    sqlx::query_scalar(
        "SELECT id FROM notes_pages WHERE in_trash = 0 AND archived = 0
         ORDER BY created_time, id",
    )
    .fetch_all(seed.pool)
    .await
    .map_err(|e| format!("read seeded Notes pages: {e}"))
}

async fn seeded_project_ids(seed: &Seed<'_>) -> Result<Vec<String>, String> {
    sqlx::query_scalar("SELECT id FROM projects WHERE id LIKE ?1 || '%' ORDER BY id")
        .bind(names::PROJECT_ID_PREFIX)
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read seeded projects: {e}"))
}

/// A Calendar event an edit receipt names.
struct CalendarSample {
    id: String,
    date: String,
}

/// A Notes block an edit receipt changes, with its canonical form and sibling anchors.
struct NoteSample {
    page_id: String,
    block: Value,
    next_sibling: Option<String>,
}

/// One project's tasks and task history as the Projects reads serialize them.
struct ProjectSample {
    project_id: String,
    tasks: Vec<Value>,
    events: Vec<Value>,
    statuses: Vec<String>,
}

/// Rows the receipts answer for, read once through the domain reads.
struct Samples {
    events: Vec<CalendarSample>,
    blocks: Vec<NoteSample>,
    focus: FocusExecutionSnapshot,
    music_session_id: String,
    projects: Vec<ProjectSample>,
}

impl Samples {
    async fn read(seed: &Seed<'_>, pages: &[String], projects: &[String]) -> Result<Self, String> {
        let events = sqlx::query_as::<_, (String, String)>(
            "SELECT id, substr(start_time, 1, 10) FROM calendar_events ORDER BY id LIMIT ?",
        )
        .bind(i64::try_from(SAMPLES).unwrap_or(i64::MAX))
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read Calendar events for receipts: {e}"))?
        .into_iter()
        .map(|(id, date)| CalendarSample { id, date })
        .collect::<Vec<_>>();
        if events.is_empty() {
            return Err("receipts need seeded Calendar events".to_string());
        }
        let blocks = read_note_samples(seed, pages).await?;
        let focus = focus_read_execution_snapshot(seed.pool, millis(seed.anchor()))
            .await
            .map_err(|e| format!("read the Focus execution snapshot: {e}"))?;
        let mut sampled = Vec::new();
        for project_id in projects.iter().take(SAMPLES) {
            if let Some(sample) = read_project_sample(seed, project_id).await? {
                sampled.push(sample);
            }
        }
        if sampled.is_empty() {
            return Err("receipts need seeded project tasks".to_string());
        }
        Ok(Self {
            events,
            blocks,
            focus,
            music_session_id: seed.rng("music-session").uuid(),
            projects: sampled,
        })
    }
}

/// The first top-level block of pages spread over `pages`, read through the Notes reads.
async fn read_note_samples(seed: &Seed<'_>, pages: &[String]) -> Result<Vec<NoteSample>, String> {
    let step = (pages.len() / SAMPLES).max(1);
    let mut samples = Vec::new();
    for page_id in pages.iter().step_by(step).take(SAMPLES) {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM notes_blocks
             WHERE parent_type = 'page_id' AND parent_page_id = ? AND in_trash = 0
             ORDER BY order_key, id LIMIT 2",
        )
        .bind(page_id)
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read blocks for receipts: {e}"))?;
        let Some(first) = ids.first() else {
            continue;
        };
        let block = ganbaru_notes::reads::get_block(seed.pool, first, false).await?;
        samples.push(NoteSample {
            page_id: page_id.clone(),
            block: serde_json::to_value(block).map_err(|e| e.to_string())?,
            next_sibling: ids.get(1).cloned(),
        });
    }
    if samples.is_empty() {
        return Err("receipts need seeded Notes blocks".to_string());
    }
    Ok(samples)
}

/// A project's first tasks and their history, as the workspace and history reads return them.
async fn read_project_sample(
    seed: &Seed<'_>,
    project_id: &str,
) -> Result<Option<ProjectSample>, String> {
    // The workspace snapshot leaves tasks to the paged task view, so the sample reads the rows
    // through the domain row type and keeps its serialized shape.
    let tasks = sqlx::query_as::<_, ProjectTaskRow>(
        "SELECT * FROM project_tasks WHERE project_id = ? ORDER BY id LIMIT ?",
    )
    .bind(project_id)
    .bind(i64::try_from(SAMPLES).unwrap_or(i64::MAX))
    .fetch_all(seed.pool)
    .await
    .map_err(|e| format!("read project tasks for receipts: {e}"))?
    .into_iter()
    .map(|task| serde_json::to_value(task).map_err(|e| e.to_string()))
    .collect::<Result<Vec<Value>, String>>()?;
    let workspace =
        ganbaru_projects::workspace::load_workspace(seed.pool, Some(project_id)).await?;
    let workspace = serde_json::to_value(workspace).map_err(|e| e.to_string())?;
    if tasks.is_empty() {
        return Ok(None);
    }
    let statuses: Vec<String> = workspace["snapshot"]["statuses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|status| status["project_id"] == project_id)
        .filter_map(|status| status["id"].as_str().map(str::to_string))
        .collect();
    let history = ganbaru_projects::workspace::load_optional_data(
        seed.pool,
        Some(project_id),
        ProjectOptionalDataKind::History,
    )
    .await?;
    let history = serde_json::to_value(history).map_err(|e| e.to_string())?;
    let events = history["task_change_events"]
        .as_array()
        .into_iter()
        .flatten()
        .take(SAMPLES)
        .cloned()
        .collect();
    Ok(Some(ProjectSample {
        project_id: project_id.to_string(),
        tasks,
        events,
        statuses,
    }))
}

/// One day of receipts.
struct DayContext<'a> {
    day: i64,
    start: DateTime<Utc>,
    samples: &'a Samples,
}

impl DayContext<'_> {
    /// The time of the `index`th of `count` receipts of the day, spread over working hours.
    fn at(&self, index: u32, count: u32) -> DateTime<Utc> {
        let minutes = 8 * 60 + i64::from(index) * 10 * 60 / i64::from(count.max(1));
        self.start + Duration::minutes(minutes)
    }
}

/// `value` read as the domain type `T`, so every receipt passes the type's own checks.
fn typed<T: DeserializeOwned>(value: Value, what: &str) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("build a {what}: {e}"))
}

fn encode<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

/// Lowercase hexadecimal SHA-256 of `bytes`, the request hash Notes and Music transfers keep.
fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

async fn seed_calendar(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    for index in 0..DAILY.calendar_edits {
        let event = rng.pick(&context.samples.events);
        let command_id = rng.uuid();
        let request: CommitRequest = typed(
            json!({
                "vaultId": SEEDED_VAULT_ID,
                "vaultGeneration": 1,
                "commandId": command_id,
                "reviewRevision": rng.hex(32),
                "edit": {
                    "selection": {
                        "templateId": event.id,
                        "recurrenceDate": event.date,
                        "scope": "this",
                    },
                    "draft": { "fields": [{ "field": "title", "value": rng.sentence(2, 6) }] },
                },
            }),
            "Calendar edit request",
        )?;
        let receipt: CommitReceipt = typed(
            json!({
                "commandId": command_id,
                "editedId": event.id,
                "changed": true,
                "preservedIds": [],
            }),
            "Calendar edit receipt",
        )?;
        sqlx::query(
            "INSERT INTO calendar_edit_receipts
                (command_id, intent_hash, result_json, created_at_ms)
             VALUES (?, ?, ?, ?)",
        )
        .bind(&command_id)
        .bind(request.receipt_identity()?)
        .bind(encode(&receipt)?)
        .bind(millis(context.at(index, DAILY.calendar_edits)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Calendar edit receipt: {e}"))?;
    }
    Ok(())
}

async fn seed_notes(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    for index in 0..DAILY.notes_edits {
        let sample = rng.pick(&context.samples.blocks);
        let (request, result) = notes_edit(rng, sample)?;
        let encoded = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO notes_edit_receipts
                (operation_id, page_id, request_hash, result_json, created_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&request.operation_id)
        .bind(&request.page_id)
        .bind(sha256_hex(&encoded))
        .bind(encode(&result)?)
        .bind(stamp(context.at(index, DAILY.notes_edits)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Notes edit receipt: {e}"))?;
    }
    Ok(())
}

/// A text replacement in `sample`'s block and the result the compound edit stores for it.
fn notes_edit(
    rng: &mut SplitMix64,
    sample: &NoteSample,
) -> Result<(NoteCompoundEdit, NoteCompoundEditResult), String> {
    let block_id = sample.block["id"].as_str().unwrap_or_default().to_string();
    let block_type = sample.block["type"]
        .as_str()
        .unwrap_or("paragraph")
        .to_string();
    let content = json!({
        "rich_text": [{
            "type": "text",
            "text": { "content": rng.sentence(4, 14), "link": null },
        }],
    });
    let request: NoteCompoundEdit = typed(
        json!({
            "operation_id": rng.uuid(),
            "page_id": sample.page_id,
            "kind": "replace_selection",
            "expected_blocks": { block_id.clone(): sample.block["edit_revision"] },
            "operations": [{
                "type": "update",
                "block_id": block_id,
                "update": { "type": block_type, block_type.clone(): content },
            }],
        }),
        "Notes edit request",
    )?;
    let placement = || NoteEditPlacement {
        block_id: block_id.clone(),
        parent: NoteParent::PageId {
            page_id: sample.page_id.clone(),
        },
        after: None,
        before: sample.next_sibling.clone(),
    };
    let block = || typed::<NoteBlockDto>(sample.block.clone(), "Notes block");
    let result = NoteCompoundEditResult {
        operation_id: request.operation_id.clone(),
        page_id: sample.page_id.clone(),
        blocks: vec![block()?],
        databases: Vec::new(),
        placements: vec![placement()],
        before_blocks: vec![block()?],
        before_placements: vec![placement()],
    };
    Ok((request, result))
}

async fn seed_music(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    let session_id = &context.samples.music_session_id;
    for index in 0..DAILY.music_session_actions {
        let intent = match rng.below(5) {
            0 => SessionIntent::Play,
            1 => SessionIntent::Pause,
            2 => SessionIntent::Next,
            3 => SessionIntent::Volume {
                volume: f64::from(u32::try_from(rng.range(20, 100)).unwrap_or(50)) / 100.0,
            },
            _ => SessionIntent::Seek {
                position_ms: u64::try_from(rng.range(0, 240_000)).unwrap_or(0),
            },
        };
        let command = SessionCommand {
            action_id: rng.uuid(),
            session_id: Some(session_id.clone()),
            intent,
        };
        let revision = context.day * i64::from(DAILY.music_session_actions) + i64::from(index) + 1;
        let result = json!({ "sessionId": session_id, "revision": revision });
        sqlx::query(
            "INSERT INTO music_session_receipts
                (device_id, action_id, request_hash, result_json, committed_at_ms)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(names::SEEDED_DEVICE_ID)
        .bind(&command.action_id)
        .bind(
            ganbaru_music_library::session::persistence::request_hash(&command)
                .map_err(|e| e.to_string())?,
        )
        .bind(result.to_string())
        .bind(millis(context.at(index, DAILY.music_session_actions)))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Music session receipt: {e}"))?;
    }
    if context.day % i64::from(MUSIC_TRANSFER_EVERY_DAYS) == 0 {
        let at = context.at(0, 1);
        let playlist_name = rng.sentence(1, 3);
        let request = MusicTransferCommit {
            action_id: rng.uuid(),
            source: MusicTransferSource {
                contents: json!({ "playlist": playlist_name, "items": [] }).to_string(),
                playlist_name,
                relative_root_id: None,
                selected_at_ms: millis(at) - 60_000,
            },
            expected_revision: rng.hex(32),
            playlist_conflict: MusicImportPlaylistConflict::ImportCopy,
            replace_item_descriptions: false,
            import_context_assignments: false,
        };
        let items = rng.range(1, 40);
        let result = MusicInterchangeImportResult {
            playlist_count: 1,
            item_count: items,
            membership_count: items,
            assignment_count: 0,
        };
        sqlx::query(
            "INSERT INTO music_transfer_receipts
                (action_id, request_hash, result_json, committed_at_ms)
             VALUES (?, ?, ?, ?)",
        )
        .bind(&request.action_id)
        .bind(sha256_hex(encode(&request)?.as_bytes()))
        .bind(encode(&result)?)
        .bind(millis(at))
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Music transfer receipt: {e}"))?;
    }
    Ok(())
}

async fn seed_focus(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
    revision: &mut i64,
) -> Result<(), String> {
    for index in 0..DAILY.focus_commands {
        *revision += 1;
        let (intent, mode) = match rng.below(4) {
            0 => (
                FocusIntent::Pause,
                FocusModeState::ManualPause {
                    paused_prompts_dismissed: false,
                },
            ),
            1 => (FocusIntent::Resume, FocusModeState::Running),
            2 => (FocusIntent::Advance, FocusModeState::Running),
            _ => (FocusIntent::Stop, FocusModeState::Stopped),
        };
        let command = FocusCommand {
            command_id: rng.uuid(),
            expected_revision: *revision - 1,
            intent,
        };
        let observed_at_ms = millis(context.at(index, DAILY.focus_commands));
        let mut snapshot = context.samples.focus.clone();
        snapshot.revision = *revision;
        snapshot.observed_at_ms = observed_at_ms;
        snapshot.mode = mode;
        sqlx::query(
            "INSERT INTO pomodoro_execution_receipts
                (command_id, request_json, result_json, revision, committed_at_ms)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&command.command_id)
        .bind(encode(&command)?)
        .bind(encode(&snapshot)?)
        .bind(snapshot.revision)
        .bind(snapshot.observed_at_ms)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed a Focus execution receipt: {e}"))?;
    }
    Ok(())
}

/// The tasks one receipt answers for, starting at a random task of `project`.
fn some_tasks(rng: &mut SplitMix64, project: &ProjectSample) -> Vec<Value> {
    let start = usize::try_from(rng.below(project.tasks.len() as u64)).unwrap_or(0);
    project
        .tasks
        .iter()
        .cycle()
        .skip(start)
        .take(TASKS_PER_RECEIPT.min(project.tasks.len()))
        .cloned()
        .collect()
}

/// The task history rows one receipt answers with, as many as tasks when the project has any.
fn some_events(project: &ProjectSample, tasks: usize) -> Vec<Value> {
    project.events.iter().take(tasks).cloned().collect()
}

async fn seed_projects(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    context: &DayContext<'_>,
) -> Result<(), String> {
    for index in 0..DAILY.task_bulk_edits {
        let project = rng.pick(&context.samples.projects);
        let tasks = some_tasks(rng, project);
        let status = project
            .statuses
            .get(usize::try_from(rng.below(project.statuses.len().max(1) as u64)).unwrap_or(0))
            .cloned()
            .unwrap_or_default();
        let request: TaskBulkRequest = typed(
            json!({
                "operationId": rng.uuid(),
                "projectId": project.project_id,
                "tasks": tasks
                    .iter()
                    .map(|task| json!({ "id": task["id"], "value": task["status_id"] }))
                    .collect::<Vec<_>>(),
                "change": { "kind": "status", "statusId": status },
            }),
            "bulk task request",
        )?;
        let response = json!({
            "tasks": tasks,
            "task_change_events": some_events(project, tasks.len()),
        });
        insert_project_receipt(
            tx,
            "project_task_bulk_receipts",
            &request.operation_id,
            &request.project_id,
            encode(&request)?,
            response,
            context.at(index, DAILY.task_bulk_edits),
        )
        .await?;
    }
    for index in 0..DAILY.task_reorders {
        let project = rng.pick(&context.samples.projects);
        let task = rng.pick(&project.tasks).clone();
        let request: ProjectReorderRequest = typed(
            json!({
                "operationId": rng.uuid(),
                "projectId": project.project_id,
                "direction": if rng.chance(50) { -1 } else { 1 },
                "item": {
                    "kind": "task",
                    "id": task["id"],
                    "axis": "section",
                    "groupId": task["section_id"],
                    "parentTaskId": task["parent_task_id"],
                    "expectedOrderKey": task["section_order_key"],
                },
            }),
            "task reorder request",
        )?;
        let response = json!({
            "tasks": [task],
            "custom_fields": [],
            "custom_field_options": [],
        });
        insert_project_receipt(
            tx,
            "project_reorder_receipts",
            &request.operation_id,
            &request.project_id,
            encode(&request)?,
            response,
            context.at(index, DAILY.task_reorders),
        )
        .await?;
    }
    for index in 0..DAILY.dependency_cascades {
        let project = rng.pick(&context.samples.projects);
        let tasks = some_tasks(rng, project);
        let request = DependencyCascadeApply {
            operation_id: rng.uuid(),
            project_id: project.project_id.clone(),
            reviewed_digest: rng.hex(32),
        };
        let response = json!({
            "tasks": tasks,
            "task_change_events": some_events(project, tasks.len()),
        });
        insert_project_receipt(
            tx,
            "project_dependency_cascade_receipts",
            &request.operation_id,
            &request.project_id,
            encode(&request)?,
            response,
            context.at(index, DAILY.dependency_cascades),
        )
        .await?;
    }
    Ok(())
}

async fn insert_project_receipt(
    tx: &mut Transaction<'_, Sqlite>,
    table: &str,
    operation_id: &str,
    project_id: &str,
    request_json: String,
    response: Value,
    at: DateTime<Utc>,
) -> Result<(), String> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {table}
            (operation_id, project_id, request_json, response_json, created_at)
         VALUES (?, ?, ?, ?, ?)"
    )))
    .bind(operation_id)
    .bind(project_id)
    .bind(request_json)
    .bind(response.to_string())
    .bind(stamp(at))
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| format!("seed a {table} row: {e}"))
}

/// Pages with saved undo state: as many as the days leave behind, at most every page.
pub(super) fn undo_pages(receipt_days: u32, pages: usize) -> usize {
    (receipt_days as usize * UNDO_PAGES_PER_DAY as usize).min(pages)
}

/// Saves an undo stack for the most recently created pages, each built from the page's own
/// first blocks as the editor snapshots them.
async fn seed_undo_state(seed: &Seed<'_>, pages: &[String]) -> Result<(), String> {
    let count = undo_pages(seed.counts.receipt_days, pages.len());
    let edited = &pages[pages.len() - count..];
    let days = i64::from(seed.counts.receipt_days);
    // The pool holds one connection, so the block reads finish before the write opens.
    let mut rows = Vec::with_capacity(count);
    for (index, page_id) in edited.iter().enumerate() {
        let block_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM notes_blocks WHERE page_id = ? AND in_trash = 0
             ORDER BY order_key, id LIMIT 2",
        )
        .bind(page_id)
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read blocks for undo state: {e}"))?;
        let mut blocks = Vec::with_capacity(block_ids.len());
        for block_id in &block_ids {
            let block = ganbaru_notes::reads::get_block(seed.pool, block_id, false).await?;
            blocks.push(serde_json::to_value(block).map_err(|e| e.to_string())?);
        }
        let day = i64::try_from(index).unwrap_or(0) * days / i64::try_from(count).unwrap_or(1);
        let at = seed.anchor() - Duration::days(days - day) + Duration::hours(12);
        rows.push((page_id, undo_payload(page_id, &blocks, millis(at)), at));
    }
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    for (page_id, payload, at) in rows {
        sqlx::query(
            "INSERT INTO notes_undo_state (page_id, state_payload, updated_at) VALUES (?, ?, ?)",
        )
        .bind(page_id)
        .bind(payload)
        .bind(stamp(at))
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("seed Notes undo state: {e}"))?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// The editor's serialized undo state: [`UNDO_ENTRIES`] entries whose before and after
/// snapshots hold `blocks`, ending at `updated_ms`.
fn undo_payload(page_id: &str, blocks: &[Value], updated_ms: i64) -> String {
    let ids: Vec<&str> = blocks
        .iter()
        .filter_map(|block| block.get("id").and_then(Value::as_str))
        .collect();
    let snapshot = json!({
        "pageId": page_id,
        "blocks": blocks,
        "childIdsByParentId": { page_id: ids },
        "focusBlockId": ids.first(),
        "focusSelection": null,
    });
    let entries: Vec<Value> = (0..UNDO_ENTRIES)
        .map(|index| {
            let at = updated_ms - i64::try_from(UNDO_ENTRIES - index).unwrap_or(0) * 5_000;
            json!({
                "id": format!("undo-{page_id}-{index}"),
                "kind": UNDO_KINDS[index % UNDO_KINDS.len()],
                "groupKey": null,
                "before": snapshot,
                "after": snapshot,
                "createdAt": at,
                "updatedAt": at,
            })
        })
        .collect();
    json!({ "schema_version": UNDO_SCHEMA_VERSION, "undo": entries, "redo": [] }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_pages_never_exceed_the_pages_there_are() {
        assert_eq!(undo_pages(3, 100), 9);
        assert_eq!(undo_pages(365, 10), 10);
        assert_eq!(undo_pages(0, 10), 0);
    }

    #[test]
    fn undo_payload_is_the_editor_shape_and_fits_the_storage_limit() {
        let block = json!({ "object": "block", "id": "block-1", "type": "paragraph" });
        let payload = undo_payload("page-1", &[block], 1_000_000);
        assert!(payload.len() <= 512 * 1024);
        let value: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(value["schema_version"], 1);
        let undo = value["undo"].as_array().unwrap();
        assert_eq!(undo.len(), UNDO_ENTRIES);
        assert!(
            undo.windows(2)
                .all(|pair| pair[0]["updatedAt"].as_i64() < pair[1]["updatedAt"].as_i64())
        );
        assert_eq!(
            undo[0]["before"]["childIdsByParentId"]["page-1"][0],
            "block-1"
        );
    }

    #[test]
    fn sha256_hex_is_lowercase_and_full_length() {
        let hash = sha256_hex(b"seeded");
        assert_eq!(hash.len(), 64);
        assert!(
            hash.bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
    }
}
