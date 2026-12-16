//! The references that keep listed asset files, read in bounded batches.
//!
//! The asset sweep lists its directories first and asks this scan which of the listed files no
//! value names. The scan reads every place [`Engine::kept_asset_digests`] reads, through the
//! same adapters, but a page of rows per statement and only for the listed digests, so it
//! neither holds the only vault connection for the whole vault nor keeps the vault's references
//! in memory.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ganbaru_sync_contracts::{Digest32, GroupId, Seq, Value, WriterId};
use sqlx::{AssertSqlSafe, Connection, Row, SqliteConnection};

use super::{LocalAssetColumn, held_group_values, local_asset_values};
use crate::Engine;
use crate::error::{SyncResult, corrupt};
use crate::hydrate;
use crate::log;
use crate::manifest::{DomainManifest, GroupSpec, TableSpec};
use crate::merge::table_param;
use crate::seal::read_group_values;
use crate::sql::ident;

/// The class name and digest of an asset file.
pub type AssetDigest = (&'static str, String);

/// Rows or stored versions one batch reads.
const ROWS_PER_BATCH: usize = 1024;

/// One place that names asset files.
enum Source {
    /// Live rows of a group, read after the key `after`.
    Live {
        group: AssetGroup,
        after: Option<String>,
    },
    /// Retained versions of a group, read after the row and writer `after`.
    Retained {
        group: AssetGroup,
        after: Option<(String, Vec<u8>)>,
    },
    /// An asset column of a `Local` or unconverted table.
    Local {
        domain: &'static DomainManifest,
        table: &'static str,
        column: &'static LocalAssetColumn,
    },
    /// Undecided late changes and displaced versions.
    Held,
}

/// A group whose values name asset files.
#[derive(Clone, Copy)]
struct AssetGroup {
    domain: &'static DomainManifest,
    table: &'static TableSpec,
    group: &'static GroupSpec,
}

/// A stored version of one group of one row.
struct RetainedVersion {
    key: String,
    writer: WriterId,
    seq: Seq,
    hash: Digest32,
    /// `None` for an elided value.
    value: Option<Value>,
}

/// Which of a set of listed asset files no value of the vault names.
///
/// The caller runs [`AssetReferenceScan::next_batch`] until it returns false and may release the
/// connection between batches. A row that moves a reference between two batches can hide it from
/// both, so the result only holds when no row changed from the first batch to the last, which
/// [`crate::ChangeMark`] tells.
pub struct AssetReferenceScan<'e> {
    engine: &'e Engine,
    sources: VecDeque<Source>,
    /// Listed files no batch found a reference to.
    unnamed: BTreeSet<AssetDigest>,
    rows_per_batch: usize,
}

impl<'e> AssetReferenceScan<'e> {
    /// A scan for the files of `listed`.
    pub fn new(engine: &'e Engine, listed: BTreeSet<AssetDigest>) -> SyncResult<Self> {
        Self::with_batch(engine, listed, ROWS_PER_BATCH)
    }

    pub(crate) fn with_batch(
        engine: &'e Engine,
        listed: BTreeSet<AssetDigest>,
        rows_per_batch: usize,
    ) -> SyncResult<Self> {
        let mut sources = VecDeque::new();
        for domain in engine.manifest().domains {
            for table in domain.tables {
                let Some(adapter) = engine.adapter(table) else {
                    continue;
                };
                for group_id in adapter.asset_groups(table.id) {
                    let group = table
                        .group(*group_id)
                        .ok_or_else(|| corrupt("an adapter names an unknown asset group"))?;
                    let group = AssetGroup {
                        domain,
                        table,
                        group,
                    };
                    sources.push_back(Source::Live { group, after: None });
                    sources.push_back(Source::Retained { group, after: None });
                }
            }
            for table in domain.local.iter().chain(domain.unconverted) {
                for column in table.assets {
                    sources.push_back(Source::Local {
                        domain,
                        table: table.name,
                        column,
                    });
                }
            }
        }
        sources.push_back(Source::Held);
        Ok(Self {
            engine,
            sources,
            unnamed: listed,
            rows_per_batch,
        })
    }

    /// Reads the next page of references in one transaction and returns whether more remain. The
    /// scan ends early once every listed file is named.
    pub async fn next_batch(&mut self, conn: &mut SqliteConnection) -> SyncResult<bool> {
        if self.unnamed.is_empty() {
            return Ok(false);
        }
        let Some(source) = self.sources.pop_front() else {
            return Ok(false);
        };
        let mut tx = conn.begin().await?;
        let rest = match source {
            Source::Live { group, after } => {
                self.live_batch(&mut tx, group, after)
                    .await?
                    .map(|key| Source::Live {
                        group,
                        after: Some(key),
                    })
            }
            Source::Retained { group, after } => self
                .retained_batch(&mut tx, group, after)
                .await?
                .map(|position| Source::Retained {
                    group,
                    after: Some(position),
                }),
            Source::Local {
                domain,
                table,
                column,
            } => {
                for value in local_asset_values(&mut tx, table, column).await? {
                    if let Some((class, digest)) = column.digest.resolve(domain, &value) {
                        self.unnamed.remove(&(class.name, digest));
                    }
                }
                None
            }
            Source::Held => {
                self.held_batch(&mut tx).await?;
                None
            }
        };
        tx.commit().await?;
        if let Some(rest) = rest {
            self.sources.push_front(rest);
        }
        Ok(!self.sources.is_empty() && !self.unnamed.is_empty())
    }

    /// The listed files no batch found a reference to, once every batch ran.
    pub fn into_unnamed(self) -> BTreeSet<AssetDigest> {
        self.unnamed
    }

    /// Reads one page of live rows and returns the key to continue after, if the page was full.
    /// Rows with invalid values are skipped, as sealing skips them.
    async fn live_batch(
        &mut self,
        conn: &mut SqliteConnection,
        group: AssetGroup,
        after: Option<String>,
    ) -> SyncResult<Option<String>> {
        let mut keys = self.live_keys(conn, group, after.as_deref()).await?;
        let values = read_group_values(self.engine, conn, group.table, group.group, &keys).await?;
        for value in values.values().flatten() {
            self.name_assets(group, value)?;
        }
        Ok(if keys.len() < self.rows_per_batch {
            None
        } else {
            keys.pop()
        })
    }

    /// The next page of row keys that may hold a value of `group`. A group stored only in owned
    /// rows is read for owners that have owned rows, which keeps the scan to rows with assets.
    async fn live_keys(
        &self,
        conn: &mut SqliteConnection,
        group: AssetGroup,
        after: Option<&str>,
    ) -> SyncResult<Vec<String>> {
        let (distinct, key, table) = match group.group.owned_tables() {
            [owned, ..] if group.group.columns().is_empty() => {
                ("DISTINCT ", owned.parent_column, owned.table)
            }
            _ => ("", group.table.key_column, group.table.name),
        };
        let key = ident(key);
        let condition = if after.is_some() {
            format!("WHERE {key} > ?")
        } else {
            String::new()
        };
        let sql = format!(
            "SELECT {distinct}{key} FROM {} {condition} ORDER BY {key} LIMIT {}",
            ident(table),
            self.rows_per_batch
        );
        let mut query = sqlx::query_scalar(AssertSqlSafe(sql));
        if let Some(after) = after {
            query = query.bind(after.to_string());
        }
        Ok(query.fetch_all(&mut *conn).await?)
    }

    /// Reads one page of retained versions and returns the position to continue after, if the
    /// page was full. An elided value the domain row holds is read from it with the other rows
    /// of the page, and any other from the operation that wrote it.
    async fn retained_batch(
        &mut self,
        conn: &mut SqliteConnection,
        group: AssetGroup,
        after: Option<(String, Vec<u8>)>,
    ) -> SyncResult<Option<(String, Vec<u8>)>> {
        let versions = self.retained_versions(conn, group, after.as_ref()).await?;
        let elided = versions
            .iter()
            .filter(|version| version.value.is_none())
            .map(|version| version.key.clone())
            .collect::<Vec<_>>();
        let live = if elided.is_empty() {
            BTreeMap::new()
        } else {
            read_group_values(self.engine, conn, group.table, group.group, &elided).await?
        };
        let (table, group_id) = (group.table.id, group.group.id);
        for version in &versions {
            let held = live
                .get(&version.key)
                .and_then(Option::as_ref)
                .filter(|value| value.hash(table, group_id) == version.hash);
            match version.value.as_ref().or(held) {
                Some(value) => self.name_assets(group, value)?,
                None => {
                    let value = hydrate::operation_value(
                        self.engine,
                        conn,
                        table,
                        &version.key,
                        group_id,
                        version.writer,
                        version.seq,
                        &version.hash,
                    )
                    .await?;
                    self.name_assets(group, &value)?;
                }
            }
        }
        Ok(versions
            .last()
            .filter(|_| versions.len() == self.rows_per_batch)
            .map(|last| (last.key.clone(), last.writer.as_bytes().to_vec())))
    }

    /// The next page of retained versions of `group`, by row and writer.
    async fn retained_versions(
        &self,
        conn: &mut SqliteConnection,
        group: AssetGroup,
        after: Option<&(String, Vec<u8>)>,
    ) -> SyncResult<Vec<RetainedVersion>> {
        // The row range alone bounds the search of the primary key; the writer only orders the
        // versions of the row the last page ended in.
        let condition = if after.is_some() {
            "AND row_key >= ? AND (row_key, writer_id) > (?, ?)"
        } else {
            ""
        };
        let sql = format!(
            "SELECT row_key, writer_id, seq, value_hash, value FROM sync_register_versions
             WHERE table_id = ? AND group_id = ? {condition}
             ORDER BY row_key, writer_id LIMIT {}",
            self.rows_per_batch
        );
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()))
            .bind(table_param(group.table.id))
            .bind(i64::from(group.group.id.get()));
        if let Some((key, writer)) = after {
            query = query
                .bind(key.as_str())
                .bind(key.as_str())
                .bind(writer.as_slice());
        }
        query
            .fetch_all(&mut *conn)
            .await?
            .iter()
            .map(|row| {
                let value = row
                    .try_get::<Option<Vec<u8>>, _>(4)?
                    .map(|value| Value::decode(&value))
                    .transpose()
                    .map_err(|_| corrupt("stored value does not decode"))?;
                Ok(RetainedVersion {
                    key: row.try_get(0)?,
                    writer: log::writer_id(&row.try_get::<Vec<u8>, _>(1)?)?,
                    seq: log::stored_u64(row.try_get(2)?, "version sequence")?,
                    hash: log::digest(&row.try_get::<Vec<u8>, _>(3)?)?,
                    value,
                })
            })
            .collect()
    }

    /// Reads the values only an exclusion can bring back.
    async fn held_batch(&mut self, conn: &mut SqliteConnection) -> SyncResult<()> {
        for (table, group, value) in held_group_values(conn).await? {
            let Some((domain, table)) = self.engine.asset_table(table, group) else {
                continue;
            };
            // A late value comes from a removed device and may be invalid: it names no file,
            // and it must not stop every later sweep.
            if let Ok(assets) = self.engine.asset_refs(domain, table, group, &value) {
                self.name(assets);
            }
        }
        Ok(())
    }

    fn name_assets(&mut self, group: AssetGroup, value: &Value) -> SyncResult<()> {
        let id: GroupId = group.group.id;
        let assets = self
            .engine
            .asset_refs(group.domain, group.table, id, value)?;
        self.name(assets);
        Ok(())
    }

    fn name(&mut self, assets: Vec<super::AssetRef>) {
        for asset in assets {
            self.unnamed.remove(&(asset.class.name, asset.sha256));
        }
    }
}
