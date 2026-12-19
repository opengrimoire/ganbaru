//! Shared infrastructure for thin Chat command facades.

use crate::db;
#[cfg(desktop)]
use chrono::{SecondsFormat, Utc};
use ganbaru_chat::local_participant::{
    ensure_local_participant, identity_missing_error, is_identity_missing,
};
#[cfg(desktop)]
use ganbaru_chat_contracts::models::UtcTimestamp;
use ganbaru_chat_contracts::models::{ChatError, ChatErrorCode, ChatResult};
use sqlx::SqlitePool;

pub(crate) async fn chat_pool(app: tauri::AppHandle, db_url: String) -> ChatResult<SqlitePool> {
    let pool = db::connect_sqlite(app.clone(), db_url)
        .await
        .map_err(|_| ChatError::new(ChatErrorCode::Persistence, "open Chat database", true))?;
    ensure_local_chat_person(&app, &pool).await?;
    Ok(pool)
}

/// Makes sure the vault has the local person's Chat participant before a command reads or
/// writes. The participant derives from the person identity, so one read of the identity row
/// settles the common case without touching the operating system key store; the identity is
/// created only when the vault has none. A vault that cannot create one, such as an enrolled device
/// before its first copy, fails with `identity_missing_error`.
pub(crate) async fn ensure_local_chat_person<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    pool: &SqlitePool,
) -> ChatResult<()> {
    let persistence = || ChatError::new(ChatErrorCode::Persistence, "open Chat database", true);
    let mut connection = pool.acquire().await.map_err(|_| persistence())?;
    match ensure_local_participant(&mut connection).await {
        Err(error) if is_identity_missing(&error) => {}
        other => return other.map(|_| ()),
    }
    drop(connection);
    match crate::contacts::identity::ensure_identity(app, pool).await {
        Ok(_) => {}
        Err(crate::contacts::ContactsError::IdentityUnavailable(_)) => {
            return Err(identity_missing_error());
        }
        Err(_) => return Err(persistence()),
    }
    let mut connection = pool.acquire().await.map_err(|_| persistence())?;
    ensure_local_participant(&mut connection).await.map(|_| ())
}

#[cfg(desktop)]
pub(crate) fn now_timestamp() -> ChatResult<UtcTimestamp> {
    let now: chrono::DateTime<Utc> = std::time::SystemTime::now().into();
    UtcTimestamp::new(now.to_rfc3339_opts(SecondsFormat::Millis, true))
        .map_err(|_| ChatError::new(ChatErrorCode::Internal, "create Chat timestamp", false))
}
