//! Projects: the profile's projects through the domain create path, then their tasks in bulk
//! with extra sections, custom fields and values, subtasks, dependencies, and change history.
//!
//! Two add-on projects sit outside the profile counts: [`names::LARGE_PROJECT_ID`] with the
//! large task list, mostly open, and [`names::COMPLETED_PROJECT_ID`] whose tasks are all done.

use super::rng::{SplitMix64, date, rank_key, stamp};
use super::{Seed, names, unique_temp_dir};
use chrono::{DateTime, Duration, Utc};
use ganbaru_db::test_support::TEST_LOCAL_PARTICIPANT_ID;
use ganbaru_projects::keys;
use sqlx::{Sqlite, Transaction};

/// Sections every ordinary project holds after General.
const EXTRA_SECTIONS: [&str; 3] = ["Planning", "Build", "Follow up"];
/// Sections of the large project after General.
const LARGE_EXTRA_SECTIONS: [&str; 7] = [
    "Inbox", "Research", "Design", "Build", "Review", "Release", "Someday",
];
/// Custom fields every project holds: name and type.
const CUSTOM_FIELDS: [(&str, &str); 4] = [
    ("Notes", "text"),
    ("Points", "number"),
    ("Review date", "date"),
    ("Reviewed", "checkbox"),
];
/// Priority ids every project starts with.
const PRIORITIES: [&str; 4] = ["urgent", "high", "normal", "low"];
/// Open status slugs every project starts with; `done` is the terminal one.
const OPEN_STATUSES: [&str; 5] = ["backlog", "todo", "in-progress", "in-review", "blocked"];

/// One project to create and fill.
struct ProjectPlan {
    id: String,
    name: String,
    tasks: u64,
    /// Percent of the tasks that are completed.
    completed_percent: u64,
    sections: &'static [&'static str],
}

/// Seeds every project and its tasks.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("projects");
    let plans = project_plans(seed);
    let vault_root = unique_temp_dir("seeded-project-folders")?;
    let created = create_projects(seed, &vault_root, &plans).await;
    let _ = std::fs::remove_dir_all(&vault_root);
    created?;
    for (index, plan) in plans.iter().enumerate() {
        let created_at = project_created_at(seed, index, plans.len());
        fill_project(seed, &mut rng, plan, created_at).await?;
    }
    Ok(())
}

/// The ordinary projects, with the profile's tasks spread evenly, then the two add-ons.
fn project_plans(seed: &Seed<'_>) -> Vec<ProjectPlan> {
    let projects = u64::from(seed.counts.projects);
    let tasks = u64::from(seed.counts.tasks);
    let mut plans: Vec<ProjectPlan> = (0..projects)
        .map(|index| ProjectPlan {
            id: format!("{}{index:03}", names::PROJECT_ID_PREFIX),
            name: format!("Project {:03}", index + 1),
            tasks: tasks / projects + u64::from(index < tasks % projects),
            completed_percent: 80,
            sections: &EXTRA_SECTIONS,
        })
        .collect();
    plans.push(ProjectPlan {
        id: names::LARGE_PROJECT_ID.to_string(),
        name: "Large project".to_string(),
        tasks: u64::from(seed.add_ons.large_project_tasks),
        completed_percent: 20,
        sections: &LARGE_EXTRA_SECTIONS,
    });
    plans.push(ProjectPlan {
        id: names::COMPLETED_PROJECT_ID.to_string(),
        name: "Completed project".to_string(),
        tasks: u64::from(seed.add_ons.completed_project_tasks),
        completed_percent: 100,
        sections: &EXTRA_SECTIONS,
    });
    plans
}

/// Projects start in the first tenth of the history, in order.
fn project_created_at(seed: &Seed<'_>, index: usize, total: usize) -> DateTime<Utc> {
    let index = u64::try_from(index).unwrap_or(0);
    let total = u64::try_from(total).unwrap_or(1);
    seed.at_fraction(index, total * 10)
}

/// Creates every project through the domain path, then moves the stamps its defaults took
/// from the wall clock to the seeded creation time.
async fn create_projects(
    seed: &Seed<'_>,
    vault_root: &std::path::Path,
    plans: &[ProjectPlan],
) -> Result<(), String> {
    for (index, plan) in plans.iter().enumerate() {
        let create: ganbaru_projects::ProjectCreate = serde_json::from_value(serde_json::json!({
            "id": plan.id,
            "groupId": null,
            "name": plan.name,
            "color": i64::try_from(index % 32).unwrap_or(0),
            "placement": { "kind": "end" },
            "defaultEventName": null,
            "defaultEventTimeMode": "timed",
            "defaultEventDurationMinutes": null,
            "defaultPomodoroMode": "preset",
            "defaultPomodoroPresetKey": "adaptive",
            "defaultPomodoroFocusMinutes": null,
            "defaultPomodoroShortBreakMinutes": null,
            "defaultPomodoroLongBreakMinutes": null,
            "defaultPomodoroLongBreakAfterFocusCount": null,
            "defaultIdleSettingsSource": "global",
            "defaultIdlePauseEnabled": true,
            "defaultIdleThresholdMinutes": 3,
        }))
        .map_err(|e| format!("describe seeded project: {e}"))?;
        ganbaru_projects::project_commands::create_project(seed.pool, vault_root, create)
            .await
            .map_err(|e| format!("create seeded project {}: {e}", plan.id))?;
        let at = stamp(project_created_at(seed, index, plans.len()));
        restamp_project(seed, &plan.id, &at).await?;
    }
    Ok(())
}

/// Sets the creation and update stamps of a new project's rows to `at`.
async fn restamp_project(seed: &Seed<'_>, project_id: &str, at: &str) -> Result<(), String> {
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    super::set_applying(&mut tx, true).await?;
    for statement in [
        "UPDATE projects SET created_at = ?1, updated_at = ?1 WHERE id = ?2",
        "UPDATE collab_placements SET created_at = ?1, updated_at = ?1 WHERE id = ?2",
        "UPDATE project_sections SET created_at = ?1, updated_at = ?1 WHERE project_id = ?2",
        "UPDATE project_statuses SET created_at = ?1, updated_at = ?1 WHERE project_id = ?2",
        "UPDATE project_priorities SET created_at = ?1, updated_at = ?1 WHERE project_id = ?2",
        "UPDATE project_views SET created_at = ?1, updated_at = ?1 WHERE project_id = ?2",
        "UPDATE project_working_folders SET created_at = ?1, updated_at = ?1 WHERE project_id = ?2",
        "UPDATE project_primary_working_folders SET created_at = ?1, updated_at = ?1
         WHERE project_id = ?2",
    ] {
        sqlx::query(statement)
            .bind(at)
            .bind(project_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("restamp seeded project {project_id}: {e}"))?;
    }
    super::set_applying(&mut tx, false).await?;
    tx.commit().await.map_err(|e| e.to_string())
}

/// Adds the extra sections, custom fields, and tasks of one project in one transaction.
async fn fill_project(
    seed: &Seed<'_>,
    rng: &mut SplitMix64,
    plan: &ProjectPlan,
    created_at: DateTime<Utc>,
) -> Result<(), String> {
    let at = stamp(created_at);
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let mut sections = vec![format!("section-{}-general", plan.id)];
    for (index, name) in plan.sections.iter().enumerate() {
        let id = format!("section-{}-{}", plan.id, index + 1);
        sqlx::query(
            "INSERT INTO project_sections (id, project_id, name, order_key, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&plan.id)
        .bind(name)
        .bind(rank_key(index + 1)?)
        .bind(&at)
        .bind(&at)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("seed project section: {e}"))?;
        sections.push(id);
    }
    let mut fields = Vec::new();
    for (index, (name, field_type)) in CUSTOM_FIELDS.iter().enumerate() {
        let id = format!("field-{}-{}", plan.id, index);
        sqlx::query(
            "INSERT INTO project_custom_fields
                (id, project_id, name, field_type, order_key, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&plan.id)
        .bind(name)
        .bind(field_type)
        .bind(rank_key(index)?)
        .bind(&at)
        .bind(&at)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("seed custom field: {e}"))?;
        fields.push((id, *field_type));
    }
    let mut writer = TaskWriter {
        seed,
        plan,
        sections: &sections,
        fields: &fields,
        project_start: created_at,
        status_counts: [0; OPEN_STATUSES.len() + 1],
        section_counts: vec![0; sections.len()],
        recent: Vec::new(),
    };
    for index in 0..plan.tasks {
        writer.write_task(&mut tx, rng, index).await?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// Writes the tasks of one project, keeping the order keys of each section and status.
struct TaskWriter<'a, 'b> {
    seed: &'a Seed<'b>,
    plan: &'a ProjectPlan,
    sections: &'a [String],
    fields: &'a [(String, &'static str)],
    project_start: DateTime<Utc>,
    status_counts: [usize; OPEN_STATUSES.len() + 1],
    section_counts: Vec<usize>,
    /// The last few top-level tasks, as parents and blockers of later ones.
    recent: Vec<String>,
}

impl TaskWriter<'_, '_> {
    async fn write_task(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        rng: &mut SplitMix64,
        index: u64,
    ) -> Result<(), String> {
        let plan = self.plan;
        let span = (self.seed.anchor() - self.project_start)
            .num_minutes()
            .max(1);
        let offset =
            i64::try_from(u128::from(index) * span as u128 / u128::from(plan.tasks)).unwrap_or(0);
        let created = self.project_start + Duration::minutes(offset);
        let completed = rng.below(100) < plan.completed_percent;
        let status_slot = if completed {
            OPEN_STATUSES.len()
        } else {
            usize::try_from(rng.below(OPEN_STATUSES.len() as u64)).unwrap_or(0)
        };
        let status_slug = OPEN_STATUSES.get(status_slot).copied().unwrap_or("done");
        let section_slot = usize::try_from(rng.below(self.sections.len() as u64)).unwrap_or(0);
        let id = rng.uuid();
        let completed_at = completed.then(|| created + Duration::minutes(rng.range(30, 20_160)));
        let completed_at = completed_at.map(|at| at.min(self.seed.anchor()));
        let updated = completed_at.unwrap_or(created);
        let parent =
            (!self.recent.is_empty() && rng.chance(10)).then(|| rng.pick(&self.recent).clone());
        let due = rng
            .chance(40)
            .then(|| created + Duration::days(rng.range(1, 30)));
        let priority = *rng.pick(&PRIORITIES);
        let task_type = if rng.chance(5) { "bug" } else { "task" };
        sqlx::query(
            "INSERT INTO project_tasks
                (id, project_id, section_id, status_id, parent_task_id, title, description,
                 priority, task_type, estimate_minutes, due_date, completed_at, created_at,
                 updated_at, section_order_key, status_order_key)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&plan.id)
        .bind(&self.sections[section_slot])
        .bind(format!("status-{}-{status_slug}", plan.id))
        .bind(&parent)
        .bind(rng.sentence(2, 8))
        .bind(if rng.chance(30) {
            rng.sentence(8, 40)
        } else {
            String::new()
        })
        .bind(priority)
        .bind(task_type)
        .bind(rng.chance(50).then(|| 15 * rng.range(1, 16)))
        .bind(due.map(date))
        .bind(completed_at.map(stamp))
        .bind(stamp(created))
        .bind(stamp(updated))
        .bind(rank_key(self.section_counts[section_slot])?)
        .bind(rank_key(self.status_counts[status_slot])?)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed project task: {e}"))?;
        self.section_counts[section_slot] += 1;
        self.status_counts[status_slot] += 1;
        self.write_history(tx, &id, created, completed_at).await?;
        if rng.chance(50) {
            self.write_field_value(tx, rng, &id, updated).await?;
        }
        if parent.is_none() {
            if !self.recent.is_empty() && rng.chance(10) {
                let blocking = rng.pick(&self.recent).clone();
                let key = keys::dependency_key(&blocking, &id)?;
                sqlx::query(
                    "INSERT INTO project_task_dependencies
                        (id, blocking_task_id, blocked_task_id, created_at, sync_key)
                     VALUES (?, ?, ?, ?, ?)",
                )
                .bind(&key)
                .bind(&blocking)
                .bind(&id)
                .bind(stamp(created))
                .bind(&key)
                .execute(&mut **tx)
                .await
                .map_err(|e| format!("seed task dependency: {e}"))?;
            }
            if self.recent.len() == 8 {
                self.recent.remove(0);
            }
            self.recent.push(id);
        }
        Ok(())
    }

    /// A `created` change event, and a `completed` one for a completed task.
    async fn write_history(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        task_id: &str,
        created: DateTime<Utc>,
        completed_at: Option<DateTime<Utc>>,
    ) -> Result<(), String> {
        let mut events = vec![("created", created, None)];
        if let Some(at) = completed_at {
            events.push(("completed", at, Some("done")));
        }
        for (event_type, at, new_value) in events {
            let key = keys::adopted_change_event_key(
                TEST_LOCAL_PARTICIPANT_ID,
                &format!("seeded-{task_id}-{event_type}"),
            )?;
            sqlx::query(
                "INSERT INTO project_task_change_events
                    (id, task_id, event_type, field_name, new_value, occurred_at,
                     actor_person_id)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(key)
            .bind(task_id)
            .bind(event_type)
            .bind(new_value.map(|_| "status"))
            .bind(new_value)
            .bind(stamp(at))
            .bind(TEST_LOCAL_PARTICIPANT_ID)
            .execute(&mut **tx)
            .await
            .map_err(|e| format!("seed task history: {e}"))?;
        }
        Ok(())
    }

    /// A value for one of the project's custom fields.
    async fn write_field_value(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        rng: &mut SplitMix64,
        task_id: &str,
        at: DateTime<Utc>,
    ) -> Result<(), String> {
        let (field_id, field_type) = rng.pick(self.fields);
        let (text, number, day, checkbox) = match *field_type {
            "text" => (Some(rng.sentence(1, 6)), None, None, None),
            "number" => (None, Some(rng.range(1, 13)), None, None),
            "date" => (
                None,
                None,
                Some(date(at + Duration::days(rng.range(1, 60)))),
                None,
            ),
            _ => (None, None, None, Some(i64::from(rng.chance(50)))),
        };
        sqlx::query(
            "INSERT INTO project_custom_field_values
                (task_id, field_id, sync_key, text_value, number_value, date_value,
                 checkbox_value, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(task_id)
        .bind(field_id)
        .bind(keys::custom_field_value_key(task_id, field_id)?)
        .bind(text)
        .bind(number)
        .bind(day)
        .bind(checkbox)
        .bind(stamp(at))
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| format!("seed custom field value: {e}"))
    }
}
