//! Semantic adjacent moves over canonical siblings, committed with durable retry receipts.
//!
//! A move places the item directly before or after its visible neighbour, so it usually writes one order key.
//! Order-only writes change neither the revision nor `updated_at`.

use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Sqlite, SqlitePool, Transaction};

use super::custom_fields::{custom_field_option_order, custom_field_order};
use super::models::{
    ProjectCustomFieldOptionRow, ProjectCustomFieldRow, ProjectTaskRow, ProjectsMutationRows,
};
use super::mutations::{task_section_order, task_status_order};
use super::order::{OrderGroup, OrderPlacement};
use super::validation::require_non_empty;

const MAX_SIBLINGS: i64 = 10_000;
const MAX_RECEIPT_BYTES: usize = 32 * 1024 * 1024;
const MAX_ID_BYTES: i64 = 256;
const MAX_REQUEST_BYTES: usize = 4_096;
const TASK_TEXT_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "section_id",
    "status_id",
    "parent_task_id",
    "title",
    "description",
    "priority",
    "task_type",
    "section_order_key",
    "status_order_key",
    "due_date",
    "due_time",
    "start_date",
    "start_time",
    "target_end_date",
    "completed_at",
    "archived_at",
    "blocker_reason",
    "created_at",
    "updated_at",
];

/// The ordering lane, independent of view filters and pagination.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskOrderAxis {
    Section,
    Status,
}

impl TaskOrderAxis {
    fn columns(self) -> (&'static str, &'static str) {
        match self {
            Self::Section => ("section_id", "section_order_key"),
            Self::Status => ("status_id", "status_order_key"),
        }
    }
}

/// Preconditions describe only placement, so concurrent unrelated edits are preserved.
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ReorderItem {
    Task {
        id: String,
        axis: TaskOrderAxis,
        group_id: String,
        parent_task_id: Option<String>,
        expected_order_key: String,
    },
    CustomField {
        id: String,
        expected_order_key: String,
    },
    CustomFieldOption {
        id: String,
        field_id: String,
        expected_order_key: String,
    },
}

/// An adjacent move retains its operation identity across uncertain responses.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectReorderRequest {
    pub operation_id: String,
    pub project_id: String,
    pub direction: i8,
    pub item: ReorderItem,
}

#[derive(Default, Deserialize, Serialize)]
struct ReorderReceipt {
    tasks: Vec<ProjectTaskRow>,
    custom_fields: Vec<ProjectCustomFieldRow>,
    custom_field_options: Vec<ProjectCustomFieldOptionRow>,
}

impl From<ReorderReceipt> for ProjectsMutationRows {
    fn from(receipt: ReorderReceipt) -> Self {
        Self {
            tasks: receipt.tasks,
            custom_fields: receipt.custom_fields,
            custom_field_options: receipt.custom_field_options,
            ..Self::default()
        }
    }
}

/// Moves against the current complete sibling order, without replaying cached row contents.
pub async fn reorder_item(
    pool: &SqlitePool,
    request: &ProjectReorderRequest,
) -> Result<ProjectsMutationRows, String> {
    for (name, value) in [
        ("operation_id", &request.operation_id),
        ("project_id", &request.project_id),
    ] {
        require_non_empty(value, name)?;
        if value.len() > MAX_ID_BYTES as usize {
            return Err(format!("{name} exceeds the reorder identity limit"));
        }
    }
    if request.direction != -1 && request.direction != 1 {
        return Err("reorder direction must be previous or next".to_string());
    }
    let encoded = serde_json::to_string(request)
        .map_err(|error| format!("encode reorder intent: {error}"))?;
    if encoded.len() > MAX_REQUEST_BYTES {
        return Err("reorder intent exceeds the request limit".to_string());
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin project reorder: {error}"))?;
    sqlx::query("INSERT INTO project_reorder_receipts (operation_id, project_id, request_json) VALUES (?, ?, ?) ON CONFLICT(operation_id) DO NOTHING")
        .bind(&request.operation_id).bind(&request.project_id).bind(&encoded).execute(&mut *tx).await
        .map_err(|error| format!("reserve project reorder: {error}"))?;
    let (saved_request, saved_response): (String, Option<String>) = sqlx::query_as(
        "SELECT request_json, response_json FROM project_reorder_receipts WHERE operation_id = ?",
    )
    .bind(&request.operation_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| format!("read project reorder receipt: {error}"))?;
    if saved_request != encoded {
        return Err("project reorder identity was reused for different intent".to_string());
    }
    if let Some(saved) = saved_response {
        let receipt: ReorderReceipt = serde_json::from_str(&saved)
            .map_err(|error| format!("decode project reorder receipt: {error}"))?;
        tx.commit()
            .await
            .map_err(|error| format!("finish project reorder retry: {error}"))?;
        return Ok(receipt.into());
    }
    let receipt = match &request.item {
        ReorderItem::Task {
            id,
            axis,
            group_id,
            parent_task_id,
            expected_order_key,
        } => {
            let changed = move_task(
                &mut tx,
                request,
                id,
                *axis,
                group_id,
                parent_task_id.as_deref(),
                expected_order_key,
            )
            .await?;
            ReorderReceipt {
                tasks: read_reordered_tasks(&mut tx, &changed).await?,
                ..ReorderReceipt::default()
            }
        }
        ReorderItem::CustomField {
            id,
            expected_order_key,
        } => {
            check_schema_sibling_ids(
                &mut tx,
                "project_custom_fields",
                "project_id",
                &request.project_id,
            )
            .await?;
            let order = custom_field_order(&request.project_id);
            let changed =
                move_schema_row(&mut tx, &order, id, expected_order_key, request.direction).await?;
            check_schema_result_size(&mut tx, "project_custom_fields", &changed).await?;
            let mut fields = Vec::new();
            for id in changed {
                fields.push(
                    sqlx::query_as::<_, ProjectCustomFieldRow>(
                        "SELECT * FROM project_custom_fields WHERE id = ?",
                    )
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|error| format!("read reordered custom field: {error}"))?,
                );
            }
            ReorderReceipt {
                custom_fields: fields,
                ..ReorderReceipt::default()
            }
        }
        ReorderItem::CustomFieldOption {
            id,
            field_id,
            expected_order_key,
        } => {
            let owned: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM project_custom_fields WHERE id = ? AND project_id = ?",
            )
            .bind(field_id)
            .bind(&request.project_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| format!("read custom field option owner: {error}"))?;
            if owned == 0 {
                return Err("reordered item no longer belongs to the selected group".to_string());
            }
            check_schema_sibling_ids(
                &mut tx,
                "project_custom_field_options",
                "field_id",
                field_id,
            )
            .await?;
            let order = custom_field_option_order(field_id);
            let changed =
                move_schema_row(&mut tx, &order, id, expected_order_key, request.direction).await?;
            check_schema_result_size(&mut tx, "project_custom_field_options", &changed).await?;
            let mut options = Vec::new();
            for id in changed {
                options.push(
                    sqlx::query_as::<_, ProjectCustomFieldOptionRow>(
                        "SELECT * FROM project_custom_field_options WHERE id = ?",
                    )
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|error| format!("read reordered custom field option: {error}"))?,
                );
            }
            ReorderReceipt {
                custom_field_options: options,
                ..ReorderReceipt::default()
            }
        }
    };
    let response = serde_json::to_string(&receipt)
        .map_err(|error| format!("encode project reorder receipt: {error}"))?;
    if response.len() > MAX_RECEIPT_BYTES {
        return Err("project reorder result exceeds the byte limit".to_string());
    }
    sqlx::query("UPDATE project_reorder_receipts SET response_json = ? WHERE operation_id = ?")
        .bind(response)
        .bind(&request.operation_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("save project reorder receipt: {error}"))?;
    tx.commit()
        .await
        .map_err(|error| format!("commit project reorder: {error}"))?;
    Ok(receipt.into())
}

/// Moves a task past its visible neighbour on one axis and returns the ids whose key was written. Archived
/// siblings stay in the order group but are not neighbours.
async fn move_task(
    tx: &mut Transaction<'_, Sqlite>,
    request: &ProjectReorderRequest,
    id: &str,
    axis: TaskOrderAxis,
    group_id: &str,
    parent_task_id: Option<&str>,
    expected_order_key: &str,
) -> Result<Vec<String>, String> {
    let (group_column, order_column) = axis.columns();
    if matches!(axis, TaskOrderAxis::Status) && parent_task_id.is_some() {
        return Err("subtasks use their parent ordering lane".to_string());
    }
    let current_key: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {order_column} FROM project_tasks WHERE id = ? AND project_id = ?
         AND {group_column} = ? AND parent_task_id IS ? AND archived_at IS NULL",
    )))
    .bind(id)
    .bind(&request.project_id)
    .bind(group_id)
    .bind(parent_task_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("validate selected task placement: {error}"))?;
    let current_key =
        current_key.ok_or("reordered item no longer belongs to the selected group")?;
    if current_key != expected_order_key {
        return Err("item order changed since selection".to_string());
    }
    let neighbour: Option<String> = sqlx::query_scalar(AssertSqlSafe(neighbour_sql(
        axis,
        parent_task_id.is_some(),
        request.direction,
    )))
    .bind(&request.project_id)
    .bind(parent_task_id.unwrap_or(group_id))
    .bind(&current_key)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("read the neighbouring task: {error}"))?;
    let Some(neighbour) = neighbour else {
        return Ok(Vec::new());
    };
    let placement = if request.direction < 0 {
        OrderPlacement::Before { id: neighbour }
    } else {
        OrderPlacement::After { id: neighbour }
    };
    let order = match axis {
        TaskOrderAxis::Section => task_section_order(&request.project_id, group_id, parent_task_id),
        TaskOrderAxis::Status => task_status_order(&request.project_id, group_id, None),
    };
    order.move_row_reporting(tx, id, &placement).await
}

/// The read of the nearest unarchived sibling past a task's `(order_key, id)` in `direction`. It binds the project,
/// the parent task or group id, the task's order key, and its id. Subtasks share one lane across sections, and
/// top-level tasks are ordered within their group; the unary plus keeps the planner on the lane's order index.
pub(crate) fn neighbour_sql(axis: TaskOrderAxis, has_parent: bool, direction: i8) -> String {
    let (group_column, order_column) = axis.columns();
    let (operator, order) = if direction < 0 {
        ("<", "DESC")
    } else {
        (">", "ASC")
    };
    let lane = if has_parent {
        "+project_id = ? AND parent_task_id = ?".to_string()
    } else {
        format!("project_id = ? AND {group_column} = ? AND parent_task_id IS NULL")
    };
    format!(
        "SELECT id FROM project_tasks WHERE {lane} AND +archived_at IS NULL
         AND ({order_column}, id) {operator} (?, ?) ORDER BY {order_column} {order}, id {order} LIMIT 1"
    )
}

/// Reads the moved tasks after bounding the size of their variable-length columns.
async fn read_reordered_tasks(
    tx: &mut Transaction<'_, Sqlite>,
    changed: &[String],
) -> Result<Vec<ProjectTaskRow>, String> {
    let ids = serde_json::to_string(changed)
        .map_err(|error| format!("encode reordered tasks: {error}"))?;
    let text_bytes = TASK_TEXT_COLUMNS
        .iter()
        .map(|column| format!("coalesce(length(CAST({column} AS BLOB)), 0)"))
        .collect::<Vec<_>>()
        .join(" + ");
    let bytes: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT coalesce(sum({text_bytes}), 0) FROM project_tasks WHERE id IN (SELECT value FROM json_each(?))")))
        .bind(&ids).fetch_one(&mut **tx).await.map_err(|error| format!("measure reordered task result: {error}"))?;
    if bytes > (MAX_RECEIPT_BYTES / 6) as i64 {
        return Err("project reorder result exceeds the byte limit".to_string());
    }
    sqlx::query_as::<_, ProjectTaskRow>(
        "SELECT * FROM project_tasks WHERE id IN (SELECT value FROM json_each(?)) ORDER BY id",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("read reordered tasks: {error}"))
}

/// Moves a custom field or option past its neighbour and returns the ids whose key was written.
async fn move_schema_row(
    tx: &mut Transaction<'_, Sqlite>,
    order: &OrderGroup<'_>,
    id: &str,
    expected_order_key: &str,
    direction: i8,
) -> Result<Vec<String>, String> {
    let rows = order.rows(tx).await?;
    let Some(placement) = adjacent_placement(&rows, id, expected_order_key, direction)? else {
        return Ok(Vec::new());
    };
    order.move_row_reporting(tx, id, &placement).await
}

/// Check variable-size values before reading complete rows into the receipt.
async fn check_schema_result_size(
    tx: &mut Transaction<'_, Sqlite>,
    table: &'static str,
    changed: &[String],
) -> Result<(), String> {
    let ids = serde_json::to_string(changed)
        .map_err(|error| format!("encode reordered schema identities: {error}"))?;
    let owner_bytes = if table == "project_custom_fields" {
        "length(CAST(project_id AS BLOB)) + length(CAST(field_type AS BLOB))"
    } else {
        "length(CAST(field_id AS BLOB))"
    };
    let bytes: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT coalesce(sum(length(CAST(name AS BLOB)) + length(CAST(id AS BLOB)) + length(CAST(order_key AS BLOB)) + length(CAST(created_at AS BLOB)) + length(CAST(updated_at AS BLOB)) + {owner_bytes}), 0) FROM {table} WHERE id IN (SELECT value FROM json_each(?))")))
        .bind(ids).fetch_one(&mut **tx).await.map_err(|error| format!("measure reordered schema result: {error}"))?;
    if bytes > (MAX_RECEIPT_BYTES / 6) as i64 {
        return Err("project reorder result exceeds the byte limit".to_string());
    }
    Ok(())
}

/// Bound identity materialization before collecting a complete schema sibling order.
async fn check_schema_sibling_ids(
    tx: &mut Transaction<'_, Sqlite>,
    table: &'static str,
    parent_column: &'static str,
    parent_id: &str,
) -> Result<(), String> {
    let (records, maximum_id_bytes): (i64, i64) = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT count(*), coalesce(max(length(CAST(id AS BLOB))), 0) FROM (
            SELECT id FROM {table} WHERE {parent_column} = ? LIMIT ?)",
    )))
    .bind(parent_id)
    .bind(MAX_SIBLINGS + 1)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| format!("measure canonical schema siblings: {error}"))?;
    if records > MAX_SIBLINGS || maximum_id_bytes > MAX_ID_BYTES {
        return Err("project reorder exceeds the sibling identity limit".to_string());
    }
    Ok(())
}

/// The placement that moves `id` one step in `direction` among `rows`, sorted by `(order_key, id)`, or `None` at
/// either end.
fn adjacent_placement(
    rows: &[(String, String)],
    id: &str,
    expected_order_key: &str,
    direction: i8,
) -> Result<Option<OrderPlacement>, String> {
    if rows.len() > MAX_SIBLINGS as usize {
        return Err("project reorder exceeds the sibling limit".to_string());
    }
    let index = rows
        .iter()
        .position(|(row_id, _)| row_id == id)
        .ok_or("reordered item no longer belongs to the selected group")?;
    if rows[index].1 != expected_order_key {
        return Err("item order changed since selection".to_string());
    }
    Ok(index
        .checked_add_signed(isize::from(direction))
        .and_then(|target| rows.get(target))
        .map(|(target_id, _)| {
            let id = target_id.clone();
            if direction < 0 {
                OrderPlacement::Before { id }
            } else {
                OrderPlacement::After { id }
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<(String, String)> {
        ["a", "b", "c"]
            .iter()
            .enumerate()
            .map(|(index, id)| (id.to_string(), format!("k{index}")))
            .collect()
    }

    #[test]
    fn order_key_adjacent_placement_names_the_neighbour() {
        assert_eq!(
            adjacent_placement(&rows(), "b", "k1", -1).unwrap(),
            Some(OrderPlacement::Before { id: "a".into() })
        );
        assert_eq!(
            adjacent_placement(&rows(), "b", "k1", 1).unwrap(),
            Some(OrderPlacement::After { id: "c".into() })
        );
        assert_eq!(adjacent_placement(&rows(), "a", "k0", -1).unwrap(), None);
        assert_eq!(adjacent_placement(&rows(), "c", "k2", 1).unwrap(), None);
    }

    #[test]
    fn order_key_adjacent_placement_refuses_a_stale_or_missing_item() {
        assert!(adjacent_placement(&rows(), "b", "k0", 1).is_err());
        assert!(adjacent_placement(&rows(), "z", "k0", 1).is_err());
    }
}
