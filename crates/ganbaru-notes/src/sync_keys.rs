//! Derived sync keys for Notes rows identified by other rows.
//!
//! Rows whose identity is a composite of other ids carry a `sync_key` that every device derives
//! from the same identity, so the same row written on two devices addresses one sync row.

use ganbaru_sync_contracts::derived_key;
use serde_json::Value;

/// A Notes table whose `sync_key` is derived from its identity columns.
#[derive(Debug, Clone, Copy)]
pub struct DerivedKeyTable {
    /// Table name.
    pub table: &'static str,
    /// Derived key prefix.
    pub prefix: &'static str,
    /// Identity columns, in derivation order.
    pub columns: &'static [&'static str],
}

/// Data source properties, keyed by data source and property.
pub const PROPERTIES: DerivedKeyTable = DerivedKeyTable {
    table: "notes_data_source_properties",
    prefix: "notes-property",
    columns: &["data_source_id", "property_id"],
};

/// Select, multi-select, and status options, keyed by data source, property, and option.
pub const PROPERTY_OPTIONS: DerivedKeyTable = DerivedKeyTable {
    table: "notes_data_source_property_options",
    prefix: "notes-property-option",
    columns: &["data_source_id", "property_id", "option_id"],
};

/// Row page property values, keyed by page and property.
pub const PROPERTY_VALUES: DerivedKeyTable = DerivedKeyTable {
    table: "notes_page_property_values",
    prefix: "notes-property-value",
    columns: &["page_id", "property_id"],
};

/// Canonical relation edges, keyed by source page, source property, and target page.
pub const RELATION_EDGES: DerivedKeyTable = DerivedKeyTable {
    table: "notes_relation_edges",
    prefix: "notes-relation-edge",
    columns: &["source_page_id", "source_property_id", "target_page_id"],
};

/// Comment reactions, keyed by comment, author, and emoji.
pub const COMMENT_REACTIONS: DerivedKeyTable = DerivedKeyTable {
    table: "notes_comment_reactions",
    prefix: "notes-comment-reaction",
    columns: &["comment_id", "created_by", "emoji"],
};

/// Every Notes table with a derived `sync_key`.
pub const DERIVED_KEY_TABLES: &[DerivedKeyTable] = &[
    PROPERTIES,
    PROPERTY_OPTIONS,
    PROPERTY_VALUES,
    RELATION_EDGES,
    COMMENT_REACTIONS,
];

impl DerivedKeyTable {
    /// The derived key of the row with identity `parts`.
    pub fn key(&self, parts: &[&str]) -> Result<String, String> {
        derived_key(self.prefix, parts)
            .map(|key| key.as_str().to_string())
            .map_err(|error| format!("derive {} key: {error}", self.prefix))
    }

    /// The derived key of a row exported as a JSON object, read from its identity columns.
    pub fn row_key(&self, row: &Value) -> Result<String, String> {
        let parts = self
            .columns
            .iter()
            .map(|column| {
                row.get(*column)
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{} row is missing {column}", self.table))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.key(&parts)
    }
}

/// The derived-key table named `table`, if it has one.
pub fn derived_key_table(table: &str) -> Option<&'static DerivedKeyTable> {
    DERIVED_KEY_TABLES.iter().find(|entry| entry.table == table)
}
