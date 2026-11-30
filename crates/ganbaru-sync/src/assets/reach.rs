//! Asset reach: which spaces may serve an asset.
//!
//! Every retained version of an asset group lists the references its value holds in
//! `sync_version_assets`, written with the version and removed with it. A space reaches an
//! asset while a row homed in the space retains a version that references it and the row is
//! live or offered for recovery, and never through a row the space's baseline excluded or a
//! recovery the space's own log does not carry. A plain tombstone, a late change, and a
//! displaced version reach nothing, so an asset stops being served once its row is deleted,
//! and a row a bind moves takes its assets' reach with it to the bound space.
//!
//! The index records a fingerprint of the asset groups it was built for. An engine write
//! rebuilds it from the retained versions whenever the stored fingerprint differs or is
//! missing, as after a reset or on a vault from before the index; until then nothing is
//! reachable, so a stale index fails closed.

use ganbaru_sync_contracts::signing::{Digest32, domain_digest};
use ganbaru_sync_contracts::{GroupId, SpaceId, Value, WriterId};
use sqlx::{AssertSqlSafe, Row, SqliteConnection};

use super::{AssetClass, AssetRef};
use crate::Engine;
use crate::error::{SyncResult, corrupt};
use crate::hydrate;
use crate::log;
use crate::manifest::TableSpec;
use crate::merge::table_param;

/// Domain of the asset group fingerprint. Its version changes with the shape of the index, so a
/// changed shape rebuilds it.
const ASSET_RULES_DOMAIN: &[u8] = b"ganbaru-sync/version-asset-rules/v1";

/// Whether the row `r` homed in a space lets the indexed reference `a` reach that space: the
/// row is not one the space's baseline excluded, and it is live, or offered for recovery
/// through a version a writer of the space sealed. A row a bind moved in already deleted
/// offers its recovery in the log it came from, which the space's members never read.
const REACHES: &str = "NOT EXISTS (SELECT 1 FROM sync_baseline_verdicts b
        WHERE b.space_id = r.space_id AND b.table_id = r.table_id AND b.row_key = r.row_key
            AND b.reason IS NOT NULL)
    AND (r.state = 'live' OR (r.recovery = 1 AND a.writer_id IN
        (SELECT w.writer_id FROM sync_writers w WHERE w.space_id = r.space_id)))";

/// Most references one statement inserts.
const INSERT_CHUNK: usize = 64;

impl Engine {
    /// Whether `space` reaches `asset`: a live row homed in the space, or a deleted row it
    /// offers for recovery through a version a writer of the space sealed, retains a version
    /// that references exactly this asset, and the space's baseline did not exclude the row.
    /// The hub serves an asset for a space only while this holds.
    pub async fn asset_reachable(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
        asset: &AssetRef,
    ) -> SyncResult<bool> {
        if !self.asset_index_current(conn).await? {
            return Ok(false);
        }
        let size = i64::from(asset.byte_size());
        let reached: bool = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT EXISTS (
                SELECT 1 FROM sync_version_assets a
                JOIN sync_rows r ON r.table_id = a.table_id AND r.row_key = a.row_key
                WHERE a.class = ? AND a.sha256 = ? AND a.content_type = ? AND a.byte_size = ?
                    AND r.space_id = ? AND {REACHES}
             )"
        )))
        .bind(asset.class().name)
        .bind(asset.sha256())
        .bind(asset.content_type())
        .bind(size)
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?;
        Ok(reached)
    }

    /// Every asset `space` reaches, see [`Engine::asset_reachable`], ordered by class name,
    /// digest, content type, and size.
    pub async fn space_assets(
        &self,
        conn: &mut SqliteConnection,
        space: SpaceId,
    ) -> SyncResult<Vec<AssetRef>> {
        if !self.asset_index_current(conn).await? {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(AssertSqlSafe(format!(
            "SELECT DISTINCT a.class, a.sha256, a.content_type, a.byte_size
             FROM sync_version_assets a
             JOIN sync_rows r ON r.table_id = a.table_id AND r.row_key = a.row_key
             WHERE r.space_id = ? AND {REACHES}
             ORDER BY a.class, a.sha256, a.content_type, a.byte_size"
        )))
        .bind(space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
        let mut assets = Vec::with_capacity(rows.len());
        for row in rows {
            assets.push(self.indexed_asset(&row)?);
        }
        Ok(assets)
    }

    /// Every distinct asset the live versions of `rows`, as table id and key, reference,
    /// ordered by class name, digest, content type, and size. One query reads the references of
    /// every row, which it takes as one JSON array. Empty unless the reach index was built under
    /// the engine's asset groups.
    pub(crate) async fn row_assets(
        &self,
        conn: &mut SqliteConnection,
        rows: &[(i64, String)],
    ) -> SyncResult<Vec<AssetRef>> {
        if rows.is_empty() || !self.asset_index_current(conn).await? {
            return Ok(Vec::new());
        }
        let wanted = serde_json::to_string(rows)
            .map_err(|error| corrupt(format!("encode the rows to read assets of: {error}")))?;
        let indexed = sqlx::query(
            "SELECT DISTINCT a.class, a.sha256, a.content_type, a.byte_size
             FROM json_each(?) w
             JOIN sync_version_assets a ON a.table_id = json_extract(w.value, '$[0]')
                 AND a.row_key = json_extract(w.value, '$[1]')
             JOIN sync_rows r ON r.table_id = a.table_id AND r.row_key = a.row_key
             WHERE r.state = 'live'",
        )
        .bind(wanted)
        .fetch_all(&mut *conn)
        .await?;
        let mut found = std::collections::BTreeMap::new();
        for row in indexed {
            let asset = self.indexed_asset(&row)?;
            let order = (
                asset.class.name,
                asset.sha256.clone(),
                asset.content_type.clone(),
                asset.byte_size,
            );
            found.insert(order, asset);
        }
        Ok(found.into_values().collect())
    }

    /// One row of the reach index as an asset reference.
    fn indexed_asset(&self, row: &sqlx::sqlite::SqliteRow) -> SyncResult<AssetRef> {
        let name: String = row.try_get(0)?;
        let class = self
            .asset_class(&name)
            .ok_or_else(|| corrupt("an indexed asset of an unknown class"))?;
        let size = u32::try_from(row.try_get::<i64, _>(3)?)
            .map_err(|_| corrupt("an indexed asset size out of range"))?;
        AssetRef::new(class, row.try_get(1)?, row.try_get(2)?, size)
            .map_err(|error| corrupt(format!("an indexed asset: {error}")))
    }

    /// The registered class named `name`.
    fn asset_class(&self, name: &str) -> Option<&'static AssetClass> {
        self.manifest()
            .domains
            .iter()
            .flat_map(|domain| domain.assets.iter())
            .find(|class| class.name == name)
    }

    /// A digest of every asset group the adapters declare and every class the domains register.
    fn asset_rule_fingerprint(&self) -> Digest32 {
        let mut bytes = Vec::new();
        for domain in self.manifest().domains {
            for class in domain.assets {
                bytes.extend_from_slice(&(class.name.len() as u64).to_be_bytes());
                bytes.extend_from_slice(class.name.as_bytes());
                bytes.extend_from_slice(&class.max_bytes.to_be_bytes());
            }
            for table in domain.tables {
                let Some(adapter) = self.adapter(table) else {
                    continue;
                };
                for group in adapter.asset_groups(table.id) {
                    bytes.extend_from_slice(&table.id.0.to_be_bytes());
                    bytes.push(group.get());
                }
            }
        }
        domain_digest(ASSET_RULES_DOMAIN, &[&bytes])
    }

    /// Whether the reach index was built under the engine's asset groups.
    async fn asset_index_current(&self, conn: &mut SqliteConnection) -> SyncResult<bool> {
        let stored: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT fingerprint FROM sync_version_asset_rules WHERE singleton = 1",
        )
        .fetch_optional(&mut *conn)
        .await?;
        Ok(stored.as_deref() == Some(self.asset_rule_fingerprint().as_slice()))
    }

    /// Rebuilds the reach index from every retained version unless it was built under the
    /// engine's asset groups. Runs inside an engine write.
    pub(crate) async fn ensure_asset_index(&self, conn: &mut SqliteConnection) -> SyncResult<()> {
        if self.asset_index_current(conn).await? {
            return Ok(());
        }
        sqlx::query("DELETE FROM sync_version_assets")
            .execute(&mut *conn)
            .await?;
        for domain in self.manifest().domains {
            for table in domain.tables {
                let Some(adapter) = self.adapter(table) else {
                    continue;
                };
                for group in adapter.asset_groups(table.id) {
                    self.rebuild_group(conn, table, *group).await?;
                }
            }
        }
        let fingerprint = self.asset_rule_fingerprint();
        sqlx::query(
            "INSERT INTO sync_version_asset_rules (singleton, fingerprint) VALUES (1, ?)
             ON CONFLICT (singleton) DO UPDATE SET fingerprint = excluded.fingerprint",
        )
        .bind(fingerprint.as_slice())
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Indexes every retained version of one asset group, hydrating elided values.
    async fn rebuild_group(
        &self,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        group: GroupId,
    ) -> SyncResult<()> {
        let rows = sqlx::query(
            "SELECT row_key, writer_id, seq, value_hash, value FROM sync_register_versions
             WHERE table_id = ? AND group_id = ?",
        )
        .bind(table_param(table.id))
        .bind(i64::from(group.get()))
        .fetch_all(&mut *conn)
        .await?;
        for row in &rows {
            let key: String = row.try_get(0)?;
            let writer = log::writer_id(&row.try_get::<Vec<u8>, _>(1)?)?;
            let value = match row.try_get::<Option<Vec<u8>>, _>(4)? {
                Some(value) => {
                    Value::decode(&value).map_err(|_| corrupt("stored value does not decode"))?
                }
                None => {
                    let seq = log::stored_u64(row.try_get(2)?, "version sequence")?;
                    let hash = log::digest(&row.try_get::<Vec<u8>, _>(3)?)?;
                    hydrate::elided_value(self, conn, table, &key, group, writer, seq, &hash)
                        .await?
                }
            };
            self.insert_version_assets(conn, table, &key, writer, &[(group, &value)])
                .await?;
        }
        Ok(())
    }

    /// Replaces the indexed references of the versions `writer` holds of row `key` for each
    /// listed group with the references of its value. A `fresh` row has none to replace. A value
    /// whose references do not parse names no file, as sealing would refuse it.
    pub(crate) async fn index_version_assets(
        &self,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        key: &str,
        writer: WriterId,
        groups: &[(GroupId, &Value)],
        fresh: bool,
    ) -> SyncResult<()> {
        let Some(adapter) = self.adapter(table) else {
            return Ok(());
        };
        let declared = adapter.asset_groups(table.id);
        let groups: Vec<(GroupId, &Value)> = groups
            .iter()
            .filter(|(group, _)| declared.contains(group))
            .copied()
            .collect();
        if groups.is_empty() {
            return Ok(());
        }
        if !fresh {
            let marks = vec!["?"; groups.len()].join(", ");
            let query = format!(
                "DELETE FROM sync_version_assets
                 WHERE table_id = ? AND row_key = ? AND writer_id = ? AND group_id IN ({marks})"
            );
            let mut query = sqlx::query(AssertSqlSafe(query))
                .bind(table_param(table.id))
                .bind(key)
                .bind(writer.as_bytes().as_slice());
            for (group, _) in &groups {
                query = query.bind(i64::from(group.get()));
            }
            query.execute(&mut *conn).await?;
        }
        self.insert_version_assets(conn, table, key, writer, &groups)
            .await
    }

    /// Inserts the references the listed values of one version per group hold.
    async fn insert_version_assets(
        &self,
        conn: &mut SqliteConnection,
        table: &TableSpec,
        key: &str,
        writer: WriterId,
        groups: &[(GroupId, &Value)],
    ) -> SyncResult<()> {
        let Some(domain) = self
            .manifest()
            .domains
            .iter()
            .find(|domain| domain.tables.iter().any(|spec| spec.id == table.id))
        else {
            return Ok(());
        };
        let mut found = std::collections::BTreeSet::new();
        for (group, value) in groups {
            let Ok(assets) = self.asset_refs(domain, table, *group, value) else {
                continue;
            };
            for asset in assets {
                found.insert((
                    *group,
                    asset.class.name,
                    asset.sha256,
                    asset.content_type,
                    asset.byte_size,
                ));
            }
        }
        let found: Vec<_> = found.into_iter().collect();
        for chunk in found.chunks(INSERT_CHUNK) {
            let rows = vec!["(?, ?, ?, ?, ?, ?, ?, ?)"; chunk.len()].join(", ");
            let query = format!(
                "INSERT INTO sync_version_assets
                    (table_id, row_key, group_id, writer_id, class, sha256, content_type,
                     byte_size)
                 VALUES {rows}"
            );
            let mut query = sqlx::query(AssertSqlSafe(query));
            for (group, class, sha256, content_type, size) in chunk {
                query = query
                    .bind(table_param(table.id))
                    .bind(key)
                    .bind(i64::from(group.get()))
                    .bind(writer.as_bytes().as_slice())
                    .bind(*class)
                    .bind(sha256.as_str())
                    .bind(content_type.as_str())
                    .bind(i64::from(*size));
            }
            query.execute(&mut *conn).await?;
        }
        Ok(())
    }
}
