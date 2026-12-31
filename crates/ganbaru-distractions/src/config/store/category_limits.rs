//! The limit that belongs to a category, told by its derived id, and the rules as Settings shows
//! them.
//!
//! Such a limit shows the name of its category, so an edit can neither rename it, remove it, nor
//! take its own category out of it. A limit whose category is gone is an ordinary one.

use std::collections::BTreeMap;

use ganbaru_sync_contracts::derived_key;
use serde::Serialize;
use serde_json::Value;
use sqlx::SqliteConnection;

use super::{LimitDraft, RulesError, read_usable_limits};
use crate::config::{DistractionsConfig, is_rule_id};

/// Prefix of the digest that names the limit a category gets by default.
const CATEGORY_LIMIT_ID_PREFIX: &str = "category-limit";

/// The id of the limit a category gets by default. It follows from the category alone, so two
/// devices that give the same category its limit write one row.
pub(super) fn category_limit_id(category: &str) -> Result<String, RulesError> {
    let key = derived_key(CATEGORY_LIMIT_ID_PREFIX, &[category])
        .map_err(|error| RulesError::Storage(format!("derive category limit id: {error:?}")))?
        .to_string();
    let digits = key.rsplit(':').next().unwrap_or_default();
    if is_rule_id(digits) {
        Ok(digits.to_string())
    } else {
        Err(RulesError::Storage(
            "the derived category limit id is not a rule id".to_string(),
        ))
    }
}

/// The category that the limit `id` belongs to, among the `categories` it counts.
fn owner_category<'a>(id: &str, categories: &'a [String]) -> Result<Option<&'a str>, RulesError> {
    for category in categories {
        if category_limit_id(category)? == id {
            return Ok(Some(category));
        }
    }
    Ok(None)
}

/// Whether the stored limit `id` belongs to a category.
pub(super) async fn is_owned(conn: &mut SqliteConnection, id: &str) -> Result<bool, RulesError> {
    for limit in read_usable_limits(conn).await? {
        if limit.id == id {
            return Ok(owner_category(id, &limit.categories)?.is_some());
        }
    }
    Ok(false)
}

/// The draft that a save of the stored limit `id` writes: the limit of a category keeps its stored
/// name and its own category.
pub(super) async fn keep_owned_parts(
    conn: &mut SqliteConnection,
    id: &str,
    draft: &LimitDraft,
) -> Result<LimitDraft, RulesError> {
    let mut draft = draft.clone();
    let stored = read_usable_limits(conn)
        .await?
        .into_iter()
        .find(|limit| limit.id == id);
    if let Some(stored) = stored
        && let Some(category) = owner_category(id, &stored.categories)?
    {
        if !draft.categories.iter().any(|listed| listed == category) {
            draft.categories.insert(0, category.to_string());
        }
        draft.name = stored.name;
    }
    Ok(draft)
}

/// The rules as Settings reads them: the assembled configuration, where each usage limit also has
/// `ownerCategory`, the id of the category it belongs to or `null`.
///
/// The blockers read the plain configuration, whose limits are part of the digests and snapshots
/// they exchange, so this field stays out of [`DistractionsConfig`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SettingsRules(Value);

impl SettingsRules {
    /// Marks the limits of `config` that belong to a category.
    pub fn new(config: &DistractionsConfig) -> Result<Self, RulesError> {
        let mut rules = serde_json::to_value(config).map_err(|error| {
            RulesError::Storage(format!("encode distraction rules for settings: {error}"))
        })?;
        for (position, limit) in config.limits.items.iter().enumerate() {
            rules["limits"]["items"][position]["ownerCategory"] =
                owner_category(&limit.id, &limit.categories)?.into();
        }
        Ok(Self(rules))
    }
}

/// The category that each usage limit of the assembled rules `distractions` belongs to, by limit
/// id. A limit that belongs to no category is absent.
///
/// The browser host reads this beside the rules, so its block page names such a limit after its
/// category.
pub fn limit_owner_categories(
    distractions: &Value,
) -> Result<BTreeMap<String, String>, RulesError> {
    let mut owners = BTreeMap::new();
    let limits = distractions
        .pointer("/limits/items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for limit in limits {
        let Some(id) = limit.get("id").and_then(Value::as_str) else {
            continue;
        };
        let categories: Vec<String> = limit
            .get("categories")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|category| category.as_str().map(str::to_string))
            .collect();
        if let Some(category) = owner_category(id, &categories)? {
            owners.insert(id.to_string(), category.to_string());
        }
    }
    Ok(owners)
}
