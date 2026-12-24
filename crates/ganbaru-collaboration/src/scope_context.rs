//! The scope context of a shared space: the kind, title, icon, and color of the nearest
//! ancestors of its shared root, which a member who cannot see those ancestors shows around the
//! root.
//!
//! The rows live in `collaboration_scope_context`, which replicates in the space it names. Only a person
//! holding `manage_space` may write them; the sync engine drops any other person's change at
//! seal and holds it on receipt, so this module checks only the values. The caller resolves the
//! ancestors it chooses to show; nothing here walks a tree.

use ganbaru_contacts::validate_display_text;
use ganbaru_sync_contracts::bounds::{
    MAX_SCOPE_CONTEXT_ANCESTORS, MAX_SCOPE_CONTEXT_COLOR, MAX_SCOPE_CONTEXT_ICON_CHARS,
    MAX_SCOPE_CONTEXT_TITLE_CHARS,
};
use ganbaru_sync_contracts::{DerivedKeyError, SCOPE_CONTEXT_KEY_PREFIX, SpaceId, derived_key};
use sqlx::{Row, SqlitePool};

/// What kind of ancestor a scope context row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeContextKind {
    /// A project.
    Project,
    /// A Notes folder.
    NotesFolder,
}

impl ScopeContextKind {
    /// The stored name of the kind, the same name a device shell stores.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::NotesFolder => "notes_folder",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "project" => Some(Self::Project),
            "notes_folder" => Some(Self::NotesFolder),
            _ => None,
        }
    }
}

/// One ancestor of a shared root as its space shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeContextAncestor {
    /// What the ancestor is.
    pub kind: ScopeContextKind,
    /// Its title.
    pub title: String,
    /// Its icon, when it has one.
    pub icon: Option<String>,
    /// Its palette color slot, when it has one.
    pub color: Option<u8>,
}

/// Why a scope context read or write failed.
#[derive(Debug)]
pub enum ScopeContextError {
    /// More ancestors than a space shows.
    TooManyAncestors,
    /// A title that is blank, too long, or not displayable.
    Title,
    /// An icon that is too long or holds a NUL character.
    Icon,
    /// A color slot past the palette.
    Color,
    /// The row key did not derive.
    Key(DerivedKeyError),
    /// The database refused the statement.
    Database(sqlx::Error),
    /// A stored row does not hold the shape the schema promises.
    Malformed,
}

impl std::fmt::Display for ScopeContextError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyAncestors => write!(
                formatter,
                "a scope context names at most {MAX_SCOPE_CONTEXT_ANCESTORS} ancestors"
            ),
            Self::Title => formatter.write_str("scope context title is not displayable"),
            Self::Icon => formatter.write_str("scope context icon is too long"),
            Self::Color => formatter.write_str("scope context color is past the palette"),
            Self::Key(error) => write!(formatter, "scope context key: {error}"),
            Self::Database(error) => write!(formatter, "scope context query failed: {error}"),
            Self::Malformed => formatter.write_str("scope context row is malformed"),
        }
    }
}

impl std::error::Error for ScopeContextError {}

impl From<sqlx::Error> for ScopeContextError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// The row key of the context row of `space` at `position`, the key the sync engine derives.
///
/// # Errors
///
/// Returns [`DerivedKeyError`] when the parts do not form a row key, which a space id and a
/// position never do.
pub fn scope_context_key(space: &SpaceId, position: usize) -> Result<String, DerivedKeyError> {
    derived_key(
        SCOPE_CONTEXT_KEY_PREFIX,
        &[&space.to_hex(), &position.to_string()],
    )
    .map(|key| key.as_str().to_owned())
}

fn check(ancestor: &ScopeContextAncestor) -> Result<(), ScopeContextError> {
    let title = &ancestor.title;
    if title.chars().count() > MAX_SCOPE_CONTEXT_TITLE_CHARS
        || validate_display_text(title, 4 * MAX_SCOPE_CONTEXT_TITLE_CHARS).is_err()
    {
        return Err(ScopeContextError::Title);
    }
    if let Some(icon) = &ancestor.icon
        && (icon.chars().count() > MAX_SCOPE_CONTEXT_ICON_CHARS || icon.contains('\0'))
    {
        return Err(ScopeContextError::Icon);
    }
    if ancestor
        .color
        .is_some_and(|color| color > MAX_SCOPE_CONTEXT_COLOR)
    {
        return Err(ScopeContextError::Color);
    }
    Ok(())
}

/// Replaces the scope context of `space` with `ancestors`, nearest first, in one transaction.
///
/// A position whose values do not change is left alone and positions past the new length are
/// deleted, so a write captures only what changed. An empty list clears the context.
///
/// # Errors
///
/// Returns [`ScopeContextError`] when the list or a value is out of bounds, before anything is
/// written, or when the database refuses a statement, including the sync engine's guards.
pub async fn write_scope_context(
    pool: &SqlitePool,
    space: &SpaceId,
    ancestors: &[ScopeContextAncestor],
) -> Result<(), ScopeContextError> {
    if ancestors.len() > MAX_SCOPE_CONTEXT_ANCESTORS {
        return Err(ScopeContextError::TooManyAncestors);
    }
    ancestors.iter().try_for_each(check)?;
    let space_hex = space.to_hex();
    let mut transaction = pool.begin().await?;
    for (position, ancestor) in ancestors.iter().enumerate() {
        sqlx::query(
            "INSERT INTO collaboration_scope_context
                (space_id, position, kind, title, icon, color, sync_key)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (space_id, position) DO UPDATE SET
                kind = excluded.kind, title = excluded.title, icon = excluded.icon,
                color = excluded.color
             WHERE kind IS NOT excluded.kind OR title IS NOT excluded.title
                OR icon IS NOT excluded.icon OR color IS NOT excluded.color",
        )
        .bind(&space_hex)
        .bind(position as i64)
        .bind(ancestor.kind.as_str())
        .bind(&ancestor.title)
        .bind(ancestor.icon.as_deref())
        .bind(ancestor.color.map(i64::from))
        .bind(scope_context_key(space, position).map_err(ScopeContextError::Key)?)
        .execute(&mut *transaction)
        .await?;
    }
    sqlx::query("DELETE FROM collaboration_scope_context WHERE space_id = ? AND position >= ?")
        .bind(&space_hex)
        .bind(ancestors.len() as i64)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(())
}

/// The scope context of `space`, nearest ancestor first, or an empty list when it has none.
///
/// # Errors
///
/// Returns [`ScopeContextError`] when the database refuses the query or a stored row does not
/// hold the shape the schema promises.
pub async fn scope_context_of_space(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<Vec<ScopeContextAncestor>, ScopeContextError> {
    let rows = sqlx::query(
        "SELECT kind, title, icon, color FROM collaboration_scope_context
         WHERE space_id = ? ORDER BY position",
    )
    .bind(space.to_hex())
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            let kind = ScopeContextKind::parse(&row.try_get::<String, _>("kind")?)
                .ok_or(ScopeContextError::Malformed)?;
            let color = row
                .try_get::<Option<i64>, _>("color")?
                .map(|color| u8::try_from(color).map_err(|_| ScopeContextError::Malformed))
                .transpose()?;
            Ok(ScopeContextAncestor {
                kind,
                title: row.try_get("title")?,
                icon: row.try_get("icon")?,
                color,
            })
        })
        .collect()
}
