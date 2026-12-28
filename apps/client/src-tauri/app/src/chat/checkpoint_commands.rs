//! Durable Chat cleanup command facade.

use super::cleanup_service::run_due_chat_cleanup;
use crate::chat::context::{ChatStore, ProviderSettings};
use ganbaru_chat_contracts::models::{ChatError, ChatErrorCode, ChatResult};
use sqlx::SqlitePool;

/// Retries due checkpoint ref and managed attachment cleanup now and returns
/// how many jobs completed.
pub async fn chat_run_checkpoint_cleanup(
    providers: &ProviderSettings,
    db_url: String,
) -> ChatResult<u64> {
    let pool = chat_pool(providers.store(), db_url).await?;
    run_due_chat_cleanup(providers, &pool).await
}

async fn chat_pool(store: &ChatStore, db_url: String) -> ChatResult<SqlitePool> {
    store
        .connect(db_url)
        .await
        .map_err(|_| ChatError::new(ChatErrorCode::Persistence, "open Chat database", true))
}
