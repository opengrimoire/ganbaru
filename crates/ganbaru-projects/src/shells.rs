//! Shells: device-only places in the tree for shared roots whose project or folder a person cannot see.
//!
//! A person who holds a page, folder, or channel without the project above it still needs somewhere to open it
//! from. The device keeps one shell row per such root in `collaboration_shells`: the root's id and kind, plus the name,
//! icon, and color of the ancestor when the space owner chose to show it (see `collaboration_scope_context`). A shell is
//! never sealed or sent, so each device derives its own, and a snapshot copy resets the table.

use ganbaru_sync_contracts::SpaceId;
use sqlx::{FromRow, SqliteConnection};

/// What kind of shared root a shell stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellRootKind {
    /// A Notes folder.
    NotesFolder,
    /// A Notes page.
    NotesPage,
    /// A Chat channel.
    ChatChannel,
}

impl ShellRootKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::NotesFolder => "notes_folder",
            Self::NotesPage => "notes_page",
            Self::ChatChannel => "chat_channel",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "notes_folder" => Ok(Self::NotesFolder),
            "notes_page" => Ok(Self::NotesPage),
            "chat_channel" => Ok(Self::ChatChannel),
            other => Err(format!("unknown shell root kind {other}")),
        }
    }
}

/// What kind of ancestor a shell names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellContextKind {
    /// A project.
    Project,
    /// A Notes folder.
    NotesFolder,
}

impl ShellContextKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::NotesFolder => "notes_folder",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "project" => Ok(Self::Project),
            "notes_folder" => Ok(Self::NotesFolder),
            other => Err(format!("unknown shell context kind {other}")),
        }
    }
}

/// The ancestor a shell may show, as the space owner published it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellContext {
    /// Kind of the ancestor.
    pub kind: ShellContextKind,
    /// Its title.
    pub title: String,
    /// Its icon, when it has one.
    pub icon: Option<String>,
    /// Its color slot, when it has one.
    pub color: Option<u8>,
}

/// One shell: where a shared root sits in a tree that lacks its real parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    /// Id of the shared root.
    pub root_id: String,
    /// Kind of the shared root.
    pub root_kind: ShellRootKind,
    /// The ancestor to show, or `None` when the owner shows nothing above the root.
    pub context: Option<ShellContext>,
}

#[derive(FromRow)]
struct ShellRow {
    root_id: String,
    root_kind: String,
    context_kind: Option<String>,
    context_title: Option<String>,
    context_icon: Option<String>,
    context_color: Option<i64>,
}

impl ShellRow {
    fn into_shell(self) -> Result<Shell, String> {
        let context = match (self.context_kind, self.context_title) {
            (Some(kind), Some(title)) => Some(ShellContext {
                kind: ShellContextKind::parse(&kind)?,
                title,
                icon: self.context_icon,
                color: self
                    .context_color
                    .map(u8::try_from)
                    .transpose()
                    .map_err(|e| format!("shell color: {e}"))?,
            }),
            _ => None,
        };
        Ok(Shell {
            root_id: self.root_id,
            root_kind: ShellRootKind::parse(&self.root_kind)?,
            context,
        })
    }
}

/// Creates or updates the shell of a shared root. Passing no context keeps the shell but shows nothing above it.
pub async fn upsert_shell(conn: &mut SqliteConnection, shell: &Shell) -> Result<(), String> {
    let context = shell.context.as_ref();
    sqlx::query(
        "INSERT INTO collaboration_shells
            (root_id, root_kind, context_kind, context_title, context_icon, context_color)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (root_id) DO UPDATE SET
            root_kind = excluded.root_kind,
            context_kind = excluded.context_kind,
            context_title = excluded.context_title,
            context_icon = excluded.context_icon,
            context_color = excluded.context_color,
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
    )
    .bind(&shell.root_id)
    .bind(shell.root_kind.as_str())
    .bind(context.map(|c| c.kind.as_str()))
    .bind(context.map(|c| c.title.as_str()))
    .bind(context.and_then(|c| c.icon.as_deref()))
    .bind(context.and_then(|c| c.color).map(i64::from))
    .execute(conn)
    .await
    .map_err(|e| format!("write shell: {e}"))?;
    Ok(())
}

/// Removes the shell of a root, for instance once the person can see its real parent or leaves the space.
pub async fn remove_shell(conn: &mut SqliteConnection, root_id: &str) -> Result<(), String> {
    sqlx::query("DELETE FROM collaboration_shells WHERE root_id = ?")
        .bind(root_id)
        .execute(conn)
        .await
        .map_err(|e| format!("remove shell: {e}"))?;
    Ok(())
}

/// The shell of one root, if it has one.
pub async fn shell_of(conn: &mut SqliteConnection, root_id: &str) -> Result<Option<Shell>, String> {
    sqlx::query_as::<_, ShellRow>(
        "SELECT root_id, root_kind, context_kind, context_title, context_icon, context_color
         FROM collaboration_shells WHERE root_id = ?",
    )
    .bind(root_id)
    .fetch_optional(conn)
    .await
    .map_err(|e| format!("load shell: {e}"))?
    .map(ShellRow::into_shell)
    .transpose()
}

/// Every shell on this device, ordered by context title (roots with no context last), then root id.
pub async fn list_shells(conn: &mut SqliteConnection) -> Result<Vec<Shell>, String> {
    sqlx::query_as::<_, ShellRow>(
        "SELECT root_id, root_kind, context_kind, context_title, context_icon, context_color
         FROM collaboration_shells
         ORDER BY context_title IS NULL, context_title, root_id",
    )
    .fetch_all(conn)
    .await
    .map_err(|e| format!("list shells: {e}"))?
    .into_iter()
    .map(ShellRow::into_shell)
    .collect()
}

/// Creates or updates the shell of `root_id` from the scope context of `space`, showing the nearest
/// ancestor its managers published, or nothing above the root when they published none. The caller
/// decides that the person needs a shell for the root.
pub async fn fill_shell_from_scope_context(
    conn: &mut SqliteConnection,
    root_id: &str,
    root_kind: ShellRootKind,
    space: &SpaceId,
) -> Result<Shell, String> {
    let nearest: Option<(String, String, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT kind, title, icon, color FROM collaboration_scope_context
         WHERE space_id = ? AND position = 0",
    )
    .bind(space.to_hex())
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| format!("load scope context: {e}"))?;
    let context = nearest
        .map(|(kind, title, icon, color)| {
            Ok::<_, String>(ShellContext {
                kind: ShellContextKind::parse(&kind)?,
                title,
                icon,
                color: color
                    .map(u8::try_from)
                    .transpose()
                    .map_err(|e| format!("scope context color: {e}"))?,
            })
        })
        .transpose()?;
    let shell = Shell {
        root_id: root_id.to_owned(),
        root_kind,
        context,
    };
    upsert_shell(conn, &shell).await?;
    Ok(shell)
}
