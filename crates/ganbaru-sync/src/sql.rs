//! Dynamic SQL over manifest tables and exact field reads.
//!
//! Domain values are read with their storage class, so a value is never converted on the way
//! into an operation: a real number or text that is not UTF-8 is reported as unreadable.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync_contracts::Field;
use sqlx::sqlite::{SqliteArguments, SqliteRow};
use sqlx::{AssertSqlSafe, Row, Sqlite, SqliteConnection};

use crate::codec::OwnedRow;
use crate::manifest::{OwnedOrder, OwnedTable};

/// A query with SQLite arguments.
pub(crate) type SqliteQuery<'q> = sqlx::query::Query<'q, Sqlite, SqliteArguments>;

/// Quotes an identifier.
pub(crate) fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Binds a field with its storage class.
pub(crate) fn bind_field<'q>(query: SqliteQuery<'q>, field: &Field) -> SqliteQuery<'q> {
    match field {
        Field::Null => query.bind(Option::<i64>::None),
        Field::Integer(value) => query.bind(*value),
        Field::Text(text) => query.bind(text.clone()),
        Field::Blob(bytes) => query.bind(bytes.clone()),
    }
}

/// Select list reading each column as its storage class and its value.
pub(crate) fn typed_columns<'a>(columns: impl IntoIterator<Item = &'a str>) -> String {
    columns
        .into_iter()
        .map(|column| format!("typeof({name}), {name}", name = ident(column)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reads the field at `index` written by [`typed_columns`]; `None` when it has no field form.
pub(crate) fn read_field(row: &SqliteRow, index: usize) -> Result<Option<Field>, sqlx::Error> {
    let kind: String = row.try_get(index)?;
    let field = match kind.as_str() {
        "null" => Some(Field::Null),
        "integer" => Some(Field::Integer(row.try_get_unchecked(index + 1)?)),
        "blob" => Some(Field::Blob(row.try_get_unchecked(index + 1)?)),
        "text" => {
            let bytes: Vec<u8> = row.try_get_unchecked(index + 1)?;
            String::from_utf8(bytes).ok().map(Field::Text)
        }
        _ => None,
    };
    Ok(field)
}

/// Reads `count` typed fields starting at column `offset`.
pub(crate) fn read_fields(
    row: &SqliteRow,
    offset: usize,
    count: usize,
) -> Result<Vec<Option<Field>>, sqlx::Error> {
    (0..count)
        .map(|position| read_field(row, offset + position * 2))
        .collect()
}

/// Columns of one domain row by key, or `None` when the row does not exist.
pub(crate) async fn read_columns(
    conn: &mut SqliteConnection,
    table: &str,
    key_column: &str,
    key: &str,
    columns: &[&str],
) -> Result<Option<Vec<Option<Field>>>, sqlx::Error> {
    let select = if columns.is_empty() {
        "1".to_string()
    } else {
        typed_columns(columns.iter().copied())
    };
    let sql = format!(
        "SELECT {select} FROM {} WHERE {} = ?",
        ident(table),
        ident(key_column)
    );
    let row = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?;
    row.map(|row| read_fields(&row, 0, columns.len()))
        .transpose()
}

/// Columns of every row of `keys` that exists, by key.
pub(crate) async fn read_columns_of(
    conn: &mut SqliteConnection,
    table: &str,
    key_column: &str,
    keys: &str,
    columns: &[&str],
) -> Result<BTreeMap<String, Vec<Option<Field>>>, sqlx::Error> {
    let select = columns
        .iter()
        .map(|column| format!(", {}", typed_columns([*column])))
        .collect::<String>();
    let sql = format!(
        "SELECT {key}{select} FROM {table} WHERE {key} IN (SELECT value FROM json_each(?))",
        key = ident(key_column),
        table = ident(table),
    );
    sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(keys)
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|row| Ok((row.try_get(0)?, read_fields(row, 1, columns.len())?)))
        .collect()
}

/// Owned rows of an owner in order with their nested rows, or `None` when a field has no
/// field form.
pub(crate) async fn read_owned(
    conn: &mut SqliteConnection,
    owned: &OwnedTable,
    parent: &str,
) -> Result<Option<Vec<OwnedRow>>, sqlx::Error> {
    let rows = select_owned(conn, owned, owned_position(owned), parent).await?;
    let mut nested_rows = Vec::with_capacity(owned.nested.len());
    for nested in owned.nested {
        nested_rows.push(match nested.order {
            OwnedOrder::Nested { parent_ordinal, .. } => {
                Some(select_owned(conn, nested, Some(parent_ordinal), parent).await?)
            }
            OwnedOrder::Ordinal(_) | OwnedOrder::Key(_) => None,
        });
    }
    Ok(nest_owned(rows, nested_rows))
}

/// What [`read_owned`] returns for each owner of `keys` that has owned rows, by owner.
pub(crate) async fn read_owned_of(
    conn: &mut SqliteConnection,
    owned: &OwnedTable,
    keys: &str,
) -> Result<BTreeMap<String, Option<Vec<OwnedRow>>>, sqlx::Error> {
    let rows = select_owned_of(conn, owned, owned_position(owned), keys).await?;
    let mut nested_tables = Vec::with_capacity(owned.nested.len());
    for nested in owned.nested {
        nested_tables.push(match nested.order {
            OwnedOrder::Nested { parent_ordinal, .. } => {
                Some(select_owned_of(conn, nested, Some(parent_ordinal), keys).await?)
            }
            OwnedOrder::Ordinal(_) | OwnedOrder::Key(_) => None,
        });
    }
    // A nested row whose owner has no owned row makes that owner unreadable, as it does when
    // the owner is read alone.
    let parents = rows
        .keys()
        .chain(nested_tables.iter().flatten().flat_map(BTreeMap::keys))
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut rows = rows;
    Ok(parents
        .into_iter()
        .map(|parent| {
            let nested_rows = nested_tables
                .iter_mut()
                .map(|table| {
                    table
                        .as_mut()
                        .map(|table| table.remove(&parent).unwrap_or_default())
                })
                .collect();
            let owned_rows = rows.remove(&parent).unwrap_or_default();
            let read = nest_owned(owned_rows, nested_rows);
            (parent, read)
        })
        .collect())
}

/// Owned rows as read: the position nested rows name them by, and their data fields, or `None`
/// when a field has no field form.
type PositionedRows = Vec<(Option<i64>, Option<Vec<Field>>)>;

/// The column nested rows name an owned row by, its ordinal.
fn owned_position(owned: &OwnedTable) -> Option<&'static str> {
    match owned.order {
        OwnedOrder::Ordinal(ordinal) => Some(ordinal),
        OwnedOrder::Nested { .. } | OwnedOrder::Key(_) => None,
    }
}

/// The owned rows of one owner with their nested rows, one entry per nested table and `None`
/// for a table that does not nest. `None` when a field has no field form or a nested row names
/// no owned row.
fn nest_owned(rows: PositionedRows, nested: Vec<Option<PositionedRows>>) -> Option<Vec<OwnedRow>> {
    let mut parents = rows
        .into_iter()
        .map(|(position, fields)| Some((position, OwnedRow::flat(fields?))))
        .collect::<Option<Vec<_>>>()?;
    for nested_rows in nested {
        for (_, row) in &mut parents {
            row.nested.push(Vec::new());
        }
        for (position, fields) in nested_rows.into_iter().flatten() {
            let fields = fields?;
            let (_, row) = parents.iter_mut().find(|(at, _)| *at == position)?;
            if let Some(rows) = row.nested.last_mut() {
                rows.push(OwnedRow::flat(fields));
            }
        }
    }
    Some(parents.into_iter().map(|(_, row)| row).collect())
}

/// The select list and order of the rows of one owned table, see [`select_owned`].
fn owned_select(owned: &OwnedTable, position: Option<&str>) -> (String, String) {
    let order = owned
        .order
        .order_columns()
        .into_iter()
        .map(ident)
        .collect::<Vec<_>>()
        .join(", ");
    let position_column = position.map_or_else(|| "NULL".to_string(), ident);
    let select = format!(
        "{position_column}, {}",
        typed_columns(owned.columns.iter().map(|column| column.name))
    );
    (select, order)
}

/// The position and data fields of an owned row selected at column `offset`.
fn positioned_row(
    row: &SqliteRow,
    offset: usize,
    owned: &OwnedTable,
) -> Result<(Option<i64>, Option<Vec<Field>>), sqlx::Error> {
    let fields = read_fields(row, offset + 1, owned.columns.len())?
        .into_iter()
        .collect::<Option<Vec<_>>>();
    Ok((row.try_get(offset)?, fields))
}

/// Rows of one owned table for an owner in order: the value of `position` when given, and the
/// data fields, or `None` when a field has no field form.
async fn select_owned(
    conn: &mut SqliteConnection,
    owned: &OwnedTable,
    position: Option<&str>,
    parent: &str,
) -> Result<PositionedRows, sqlx::Error> {
    let (select, order) = owned_select(owned, position);
    let sql = format!(
        "SELECT {select} FROM {} WHERE {} = ? ORDER BY {order}",
        ident(owned.table),
        ident(owned.parent_column),
    );
    sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(parent)
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|row| positioned_row(row, 0, owned))
        .collect()
}

/// What [`select_owned`] reads for each owner of `keys`, by owner.
async fn select_owned_of(
    conn: &mut SqliteConnection,
    owned: &OwnedTable,
    position: Option<&str>,
    keys: &str,
) -> Result<BTreeMap<String, PositionedRows>, sqlx::Error> {
    let (select, order) = owned_select(owned, position);
    let sql = format!(
        "SELECT {parent}, {select} FROM {table}
         WHERE {parent} IN (SELECT value FROM json_each(?)) ORDER BY {parent}, {order}",
        parent = ident(owned.parent_column),
        table = ident(owned.table),
    );
    let rows = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(keys)
        .fetch_all(&mut *conn)
        .await?;
    let mut owners: BTreeMap<String, PositionedRows> = BTreeMap::new();
    for row in &rows {
        owners
            .entry(row.try_get(0)?)
            .or_default()
            .push(positioned_row(row, 1, owned)?);
    }
    Ok(owners)
}

/// Whether an owner's owned rows, and its nested rows under each parent row, number their
/// ordinals from zero without gaps, as [`replace_owned`] writes them. A deletion that cascades
/// to owned rows leaves gaps.
pub(crate) async fn owned_numbered(
    conn: &mut SqliteConnection,
    owned: &OwnedTable,
    parent: &str,
) -> Result<bool, sqlx::Error> {
    for table in std::iter::once(owned).chain(owned.nested) {
        let (group, ordinal) = match table.order {
            OwnedOrder::Ordinal(ordinal) => (None, ordinal),
            OwnedOrder::Nested {
                parent_ordinal,
                ordinal,
            } => (Some(parent_ordinal), ordinal),
            OwnedOrder::Key(_) => continue,
        };
        let same_group = group.map_or_else(String::new, |column| {
            format!(" AND other.{column} = row.{column}", column = ident(column))
        });
        let sql = format!(
            "SELECT count(*) FROM {table} AS row
             WHERE row.{parent_column} = ? AND row.{ordinal} <> (
                 SELECT count(*) FROM {table} AS other
                 WHERE other.{parent_column} = row.{parent_column}{same_group}
                     AND other.{ordinal} < row.{ordinal}
             )",
            table = ident(table.table),
            parent_column = ident(table.parent_column),
            ordinal = ident(ordinal),
        );
        let misnumbered: i64 = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
            .bind(parent)
            .fetch_one(&mut *conn)
            .await?;
        if misnumbered > 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Replaces the owned rows of an owner and their nested rows, numbering ordinals from zero:
/// nested rows are deleted first and inserted last.
pub(crate) async fn replace_owned(
    conn: &mut SqliteConnection,
    owned: &OwnedTable,
    parent: &str,
    rows: &[OwnedRow],
) -> Result<(), sqlx::Error> {
    for table in owned.nested.iter().chain(std::iter::once(owned)) {
        let delete = format!(
            "DELETE FROM {} WHERE {} = ?",
            ident(table.table),
            ident(table.parent_column)
        );
        sqlx::query(AssertSqlSafe(delete.as_str()))
            .bind(parent)
            .execute(&mut *conn)
            .await?;
    }
    let insert = insert_owned_sql(owned);
    let ordinals = owned.order.ordinal_columns().len();
    for (position, row) in rows.iter().enumerate() {
        let mut query = sqlx::query(AssertSqlSafe(insert.as_str())).bind(parent);
        if ordinals > 0 {
            query = query.bind(position as i64);
        }
        for field in &row.fields {
            query = bind_field(query, field);
        }
        query.execute(&mut *conn).await?;
    }
    for (index, nested) in owned.nested.iter().enumerate() {
        let insert = insert_owned_sql(nested);
        for (parent_position, row) in rows.iter().enumerate() {
            let nested_rows = row.nested.get(index).map_or(&[][..], Vec::as_slice);
            for (position, nested_row) in nested_rows.iter().enumerate() {
                let mut query = sqlx::query(AssertSqlSafe(insert.as_str()))
                    .bind(parent)
                    .bind(parent_position as i64)
                    .bind(position as i64);
                for field in &nested_row.fields {
                    query = bind_field(query, field);
                }
                query.execute(&mut *conn).await?;
            }
        }
    }
    Ok(())
}

fn insert_owned_sql(owned: &OwnedTable) -> String {
    let columns = owned
        .written_columns()
        .into_iter()
        .map(ident)
        .collect::<Vec<_>>();
    format!(
        "INSERT INTO {} ({}) VALUES ({})",
        ident(owned.table),
        columns.join(", "),
        vec!["?"; columns.len()].join(", ")
    )
}

/// Sets or clears the flag that suppresses capture while the engine writes domain rows.
pub(crate) async fn set_applying(
    conn: &mut SqliteConnection,
    applying: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE sync_apply_state SET applying = ? WHERE singleton = 1")
        .bind(i64::from(applying))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Starts an engine write inside the current transaction: capture is suppressed and foreign
/// keys are checked at commit, because merged rows of several tables materialize in steps.
pub(crate) async fn begin_engine_write(conn: &mut SqliteConnection) -> Result<(), sqlx::Error> {
    set_applying(conn, true).await?;
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *conn)
        .await?;
    Ok(())
}
