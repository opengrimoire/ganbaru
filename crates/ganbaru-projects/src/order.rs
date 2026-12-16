//! Order keys for ordered Projects rows.
//!
//! Rows of one ordered group sort by `(order_key, id)`. Commands name a placement relative to a sibling, and the
//! keys are computed here with the shared placement in `ganbaru-sync-contracts`, so a move usually writes one key.

use ganbaru_sync_contracts::{OrderKey, order_placement};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

/// Where a created or moved row goes within its ordered group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum OrderPlacement {
    /// Directly before the sibling with this id.
    Before { id: String },
    /// Directly after the sibling with this id.
    After { id: String },
    /// After every sibling.
    #[default]
    End,
}

/// Rows read past a placement's lower neighbour. Longer runs of tied keys, which only concurrent placements on
/// several devices leave behind, fall back to reading the whole group.
const GAP_READ_ROWS: i64 = 32;

/// Direction of a neighbour read from a bound `(order_key, id)`.
#[derive(Clone, Copy)]
enum Seek {
    /// Rows before the bound, nearest first.
    Backward,
    /// Rows after the bound, nearest first.
    Forward,
    /// The bound row and the rows after it, nearest first.
    FromInclusive,
}

impl Seek {
    fn operator(self) -> &'static str {
        match self {
            Self::Backward => "<",
            Self::Forward => ">",
            Self::FromInclusive => ">=",
        }
    }

    fn direction(self) -> &'static str {
        match self {
            Self::Backward => "DESC",
            Self::Forward | Self::FromInclusive => "ASC",
        }
    }
}

/// One ordered group: the rows of `table` whose `conditions` columns equal the given values, sorted by `column`.
pub(crate) struct OrderGroup<'a> {
    pub table: &'static str,
    pub column: &'static str,
    /// Column and value pairs compared with `IS`, so `None` selects rows where the column is null.
    pub conditions: Vec<(&'static str, Option<&'a str>)>,
    /// A table whose row with the same id must exist for a row of the group to count, so a row left behind by a
    /// deleted owner never takes a place.
    pub alive_in: Option<&'static str>,
}

impl<'a> OrderGroup<'a> {
    pub fn new(table: &'static str, column: &'static str) -> Self {
        Self {
            table,
            column,
            conditions: Vec::new(),
            alive_in: None,
        }
    }

    pub fn filter(mut self, column: &'static str, value: Option<&'a str>) -> Self {
        self.conditions.push((column, value));
        self
    }

    /// Counts a row only while the row of `owner` with the same id exists.
    pub fn alive_in(mut self, owner: &'static str) -> Self {
        self.alive_in = Some(owner);
        self
    }

    /// Starts a `SELECT id, key` over the rows of the group.
    fn select_rows(&self) -> QueryBuilder<Sqlite> {
        let mut query = QueryBuilder::<Sqlite>::new(format!(
            "SELECT id, {} FROM {} WHERE 1 = 1",
            self.column, self.table
        ));
        for (column, value) in &self.conditions {
            query.push(format!(" AND {column} IS ")).push_bind(*value);
        }
        if let Some(owner) = self.alive_in {
            query.push(format!(
                " AND EXISTS (SELECT 1 FROM {owner} WHERE {owner}.id = {}.id)",
                self.table
            ));
        }
        query
    }

    /// Every row of the group as `(id, order_key)`, sorted by `(order_key, id)`.
    pub async fn rows(&self, conn: &mut SqliteConnection) -> Result<Vec<(String, String)>, String> {
        let mut query = self.select_rows();
        query.push(format!(" ORDER BY {}, id", self.column));
        query
            .build_query_as::<(String, String)>()
            .fetch_all(conn)
            .await
            .map_err(|error| format!("load {} order: {error}", self.table))
    }

    /// Up to `limit` rows of the group other than `excluded`, walking from `bound` in `seek` direction, nearest
    /// first. Without a bound the walk starts at the matching end of the group.
    async fn seek_rows(
        &self,
        conn: &mut SqliteConnection,
        excluded: &str,
        bound: Option<(&str, &str)>,
        seek: Seek,
        limit: i64,
    ) -> Result<Vec<(String, String)>, String> {
        self.seek_query(excluded, bound, seek, limit)
            .build_query_as::<(String, String)>()
            .fetch_all(conn)
            .await
            .map_err(|error| format!("load {} order neighbours: {error}", self.table))
    }

    /// The statement [`Self::seek_rows`] runs.
    fn seek_query(
        &self,
        excluded: &str,
        bound: Option<(&str, &str)>,
        seek: Seek,
        limit: i64,
    ) -> QueryBuilder<Sqlite> {
        let mut query = self.select_rows();
        query
            .push(" AND id IS NOT ")
            .push_bind(excluded.to_string());
        if let Some((key, id)) = bound {
            query
                .push(format!(" AND ({}, id) {} (", self.column, seek.operator()))
                .push_bind(key.to_string())
                .push(", ")
                .push_bind(id.to_string())
                .push(")");
        }
        let direction = seek.direction();
        query
            .push(format!(
                " ORDER BY {} {direction}, id {direction} LIMIT ",
                self.column
            ))
            .push_bind(limit);
        query
    }

    /// The key of the group row `id`, or `None` when the row is not in the group.
    async fn key_of(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
    ) -> Result<Option<String>, String> {
        let mut query = self.select_rows();
        query.push(" AND id = ").push_bind(id.to_string());
        query
            .build_query_as::<(String, String)>()
            .fetch_optional(conn)
            .await
            .map(|row| row.map(|(_, key)| key))
            .map_err(|error| format!("load {} order key: {error}", self.table))
    }

    /// The placement computed from the rows around the gap, or `None` when the whole group is needed: the gap has
    /// no room, or a run of tied keys is longer than one read.
    async fn gap_updates(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        placement: &OrderPlacement,
    ) -> Result<Option<Vec<(String, OrderKey)>>, String> {
        let (around, index) = match placement {
            OrderPlacement::End => {
                let last = self.seek_rows(conn, id, None, Seek::Backward, 1).await?;
                let index = last.len();
                (last, index)
            }
            OrderPlacement::Before { id: sibling } | OrderPlacement::After { id: sibling } => {
                let sibling = sibling.trim();
                if sibling == id {
                    return Err("an item cannot be placed relative to itself".to_string());
                }
                let key = self
                    .key_of(conn, sibling)
                    .await?
                    .ok_or_else(|| "placement sibling is not in the same group".to_string())?;
                let bound = Some((key.as_str(), sibling));
                let mut around = if matches!(placement, OrderPlacement::Before { .. }) {
                    self.seek_rows(conn, id, bound, Seek::Backward, 1).await?
                } else {
                    vec![(sibling.to_string(), key.clone())]
                };
                let index = around.len();
                let seek = if matches!(placement, OrderPlacement::Before { .. }) {
                    Seek::FromInclusive
                } else {
                    Seek::Forward
                };
                let following = self.seek_rows(conn, id, bound, seek, GAP_READ_ROWS).await?;
                let lower_key = index.checked_sub(1).map(|lower| around[lower].1.clone());
                let read_whole_run = following.len() < GAP_READ_ROWS as usize
                    || following
                        .iter()
                        .any(|(_, key)| Some(key) != lower_key.as_ref());
                if !read_whole_run {
                    return Ok(None);
                }
                around.extend(following);
                (around, index)
            }
        };
        order_placement::gap_placement(&around, index, id)
            .map_err(|error| format!("place {} order key: {error}", self.table))
    }

    /// Computes the key that puts `id` at `placement` and writes any sibling keys the placement rewrites. The
    /// caller writes the returned key on `id`.
    pub async fn place(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        placement: &OrderPlacement,
    ) -> Result<OrderKey, String> {
        let (key, rewritten) = self.placement_updates(conn, id, placement).await?;
        self.write(conn, &rewritten).await?;
        Ok(key)
    }

    /// Moves the existing row `id` to `placement`, writing its key and any sibling keys the move rewrites.
    pub async fn move_row(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        placement: &OrderPlacement,
    ) -> Result<OrderKey, String> {
        let key = self.place(conn, id, placement).await?;
        self.write(conn, &[(id.to_string(), key.clone())]).await?;
        Ok(key)
    }

    /// Moves the existing row `id` to `placement` and returns the ids of every row whose key was written.
    pub async fn move_row_reporting(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        placement: &OrderPlacement,
    ) -> Result<Vec<String>, String> {
        let (key, mut rewritten) = self.placement_updates(conn, id, placement).await?;
        rewritten.push((id.to_string(), key));
        self.write(conn, &rewritten).await?;
        Ok(rewritten.into_iter().map(|(row_id, _)| row_id).collect())
    }

    /// The key that puts `id` at `placement`, and the sibling keys the placement rewrites. Reads only the rows around
    /// the gap, and the whole group only when the gap has no room and every row is re-keyed.
    async fn placement_updates(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        placement: &OrderPlacement,
    ) -> Result<(OrderKey, Vec<(String, OrderKey)>), String> {
        if let Some(updates) = self.gap_updates(conn, id, placement).await? {
            return order_placement::take_key(updates, id)
                .map_err(|error| format!("place {} order key: {error}", self.table));
        }
        self.group_placement_updates(conn, id, placement).await
    }

    /// [`Self::placement_updates`] computed from every row of the group.
    async fn group_placement_updates(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        placement: &OrderPlacement,
    ) -> Result<(OrderKey, Vec<(String, OrderKey)>), String> {
        let others: Vec<(String, String)> = self
            .rows(conn)
            .await?
            .into_iter()
            .filter(|(row_id, _)| row_id != id)
            .collect();
        let index = placement_index(&others, id, placement)?;
        let updates = order_placement::placement(&others, index, id)
            .map_err(|error| format!("place {} order key: {error}", self.table))?;
        order_placement::take_key(updates, id)
            .map_err(|error| format!("place {} order key: {error}", self.table))
    }

    /// Writes keys so the group sorts as `desired`, which must list every row once, and returns the changed rows.
    pub async fn reorder(
        &self,
        conn: &mut SqliteConnection,
        desired: &[&str],
    ) -> Result<Vec<(String, OrderKey)>, String> {
        let current = self.rows(conn).await?;
        let updates = order_placement::reorder(&current, desired)
            .map_err(|error| format!("reorder {}: {error}", self.table))?;
        self.write(conn, &updates).await?;
        Ok(updates)
    }

    /// Writes order keys of rows in the group without touching any other column. The group conditions are part of
    /// the match, since some ids, such as priority ids, are only unique within their project.
    pub async fn write(
        &self,
        conn: &mut SqliteConnection,
        updates: &[(String, OrderKey)],
    ) -> Result<(), String> {
        for (id, key) in updates {
            let mut query = QueryBuilder::<Sqlite>::new(format!(
                "UPDATE {} SET {} = ",
                self.table, self.column
            ));
            query
                .push_bind(key.as_str())
                .push(" WHERE id = ")
                .push_bind(id);
            for (column, value) in &self.conditions {
                query.push(format!(" AND {column} IS ")).push_bind(*value);
            }
            query
                .build()
                .execute(&mut *conn)
                .await
                .map_err(|error| format!("write {} order key: {error}", self.table))?;
        }
        Ok(())
    }
}

/// Index among `others` that `placement` names. A sibling outside the group is refused.
fn placement_index(
    others: &[(String, String)],
    id: &str,
    placement: &OrderPlacement,
) -> Result<usize, String> {
    let position = |sibling: &str| {
        if sibling.trim() == id {
            return Err("an item cannot be placed relative to itself".to_string());
        }
        others
            .iter()
            .position(|(row_id, _)| row_id == sibling.trim())
            .ok_or_else(|| "placement sibling is not in the same group".to_string())
    };
    match placement {
        OrderPlacement::End => Ok(others.len()),
        OrderPlacement::Before { id: sibling } => position(sibling),
        OrderPlacement::After { id: sibling } => position(sibling).map(|index| index + 1),
    }
}

/// Rank keys for rows created together in a fixed order, such as seeded defaults.
pub(crate) fn rank_key(index: usize) -> Result<OrderKey, String> {
    u32::try_from(index)
        .map_err(|_| "too many seeded rows".to_string())
        .and_then(|index| OrderKey::rank(index).map_err(|error| format!("rank order key: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(ids: &[&str]) -> Vec<(String, String)> {
        ids.iter()
            .enumerate()
            .map(|(index, id)| (id.to_string(), rank_key(index).unwrap().into_string()))
            .collect()
    }

    #[test]
    fn order_key_placement_index_resolves_siblings() {
        let others = rows(&["a", "b", "c"]);
        assert_eq!(
            placement_index(&others, "x", &OrderPlacement::End).unwrap(),
            3
        );
        assert_eq!(
            placement_index(&others, "x", &OrderPlacement::Before { id: "b".into() }).unwrap(),
            1
        );
        assert_eq!(
            placement_index(&others, "x", &OrderPlacement::After { id: "c".into() }).unwrap(),
            3
        );
        assert!(placement_index(&others, "x", &OrderPlacement::After { id: "z".into() }).is_err());
        assert!(placement_index(&others, "a", &OrderPlacement::After { id: "a".into() }).is_err());
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create order test runtime")
            .block_on(future)
    }

    /// Replaces the fixture tasks with `tasks` as `(id, status order key, archived)` in one status.
    async fn status_group(pool: &sqlx::SqlitePool, tasks: &[(String, String, bool)]) {
        crate::tests::insert_project_graph_fixture(pool).await;
        sqlx::query("DELETE FROM project_tasks")
            .execute(pool)
            .await
            .unwrap();
        for (id, key, archived) in tasks {
            sqlx::query(
                "INSERT INTO project_tasks
                    (id, project_id, section_id, status_id, title, section_order_key, status_order_key, archived_at)
                 VALUES (?, 'project-a', 'section-a', 'status-a', ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(id)
            .bind(key)
            .bind(key)
            .bind(archived.then_some("2026-01-01T00:00:00Z"))
            .execute(pool)
            .await
            .unwrap();
        }
    }

    fn group() -> OrderGroup<'static> {
        OrderGroup::new("project_tasks", "status_order_key")
            .filter("project_id", Some("project-a"))
            .filter("status_id", Some("status-a"))
            .filter("parent_task_id", None)
    }

    #[test]
    fn order_key_gap_placement_matches_the_whole_group_placement() {
        block_on(async {
            let pool = crate::tests::migrated_memory_pool().await;
            let key = |index| rank_key(index).unwrap().into_string();
            let tasks = [
                ("t0", key(1), false),
                ("t1", key(2), false),
                ("t2", key(2), false),
                ("t3", key(2), false),
                ("t4", key(3), true),
                ("t5", key(4), false),
            ]
            .map(|(id, key, archived)| (id.to_string(), key, archived));
            status_group(&pool, &tasks).await;
            let mut conn = pool.acquire().await.unwrap();
            let order = group();
            for moving in ["t0", "t2", "t5", "new"] {
                let mut placements = vec![OrderPlacement::End];
                for (sibling, _, _) in tasks.iter().filter(|(id, _, _)| id != moving) {
                    placements.push(OrderPlacement::Before {
                        id: sibling.clone(),
                    });
                    placements.push(OrderPlacement::After {
                        id: sibling.clone(),
                    });
                }
                for placement in placements {
                    let gap = order
                        .gap_updates(&mut conn, moving, &placement)
                        .await
                        .unwrap()
                        .expect("a short run is placed from the rows around the gap");
                    let gap = order_placement::take_key(gap, moving).unwrap();
                    let whole = order
                        .group_placement_updates(&mut conn, moving, &placement)
                        .await
                        .unwrap();
                    assert_eq!(gap, whole, "{moving} {placement:?}");
                }
            }
            for placement in [
                OrderPlacement::Before { id: "t2".into() },
                OrderPlacement::After {
                    id: "missing".into(),
                },
            ] {
                assert_eq!(
                    order
                        .gap_updates(&mut conn, "t2", &placement)
                        .await
                        .is_err(),
                    order
                        .group_placement_updates(&mut conn, "t2", &placement)
                        .await
                        .is_err()
                );
            }
        });
    }

    #[test]
    fn order_key_neighbour_reads_seek_the_task_order_indexes() {
        block_on(async {
            let pool = crate::tests::migrated_memory_pool().await;
            let section = crate::mutations::task_section_order("project-a", "section-a", None);
            let subtasks =
                crate::mutations::task_section_order("project-a", "section-a", Some("p"));
            for order in [group(), section, subtasks] {
                for (bound, seek) in [
                    (None, Seek::Backward),
                    (Some(("k", "id")), Seek::Backward),
                    (Some(("k", "id")), Seek::Forward),
                    (Some(("k", "id")), Seek::FromInclusive),
                ] {
                    let query = order.seek_query("moving", bound, seek, 1);
                    let sql = query.sql().as_str().to_string();
                    let plan = ganbaru_db::test_support::plan_guard::explain(&pool, &sql)
                        .await
                        .unwrap();
                    assert!(
                        plan.iter().all(|row| !row.detail.starts_with("SCAN")
                            && !row.detail.contains("TEMP B-TREE")),
                        "{sql}: {plan:?}"
                    );
                }
            }
        });
    }

    #[test]
    fn order_key_gap_placement_reads_the_whole_group_for_a_long_tied_run() {
        block_on(async {
            let pool = crate::tests::migrated_memory_pool().await;
            let tied = rank_key(2).unwrap().into_string();
            let mut tasks = vec![(
                "first".to_string(),
                rank_key(1).unwrap().into_string(),
                false,
            )];
            tasks.extend(
                (0..=GAP_READ_ROWS).map(|index| (format!("tied-{index:03}"), tied.clone(), false)),
            );
            status_group(&pool, &tasks).await;
            let mut conn = pool.acquire().await.unwrap();
            let after = OrderPlacement::After {
                id: "tied-000".into(),
            };
            assert!(
                group()
                    .gap_updates(&mut conn, "new", &after)
                    .await
                    .unwrap()
                    .is_none()
            );
            let (_, rewritten) = group()
                .placement_updates(&mut conn, "new", &after)
                .await
                .unwrap();
            assert_eq!(rewritten.len(), GAP_READ_ROWS as usize);
        });
    }

    #[test]
    fn order_key_placement_deserializes_tagged_kinds() {
        let before: OrderPlacement = serde_json::from_str(r#"{"kind":"before","id":"a"}"#).unwrap();
        assert_eq!(before, OrderPlacement::Before { id: "a".into() });
        let end: OrderPlacement = serde_json::from_str(r#"{"kind":"end"}"#).unwrap();
        assert_eq!(end, OrderPlacement::End);
        assert!(serde_json::from_str::<OrderPlacement>(r#"{"kind":"middle"}"#).is_err());
    }
}
