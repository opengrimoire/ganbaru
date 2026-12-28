//! Background runner for due Chat cleanup jobs: checkpoint refs and managed
//! attachment and browser artifact files queued by permanent deletion, expired
//! timeline removal records, and settled command receipts past their retention. The same hourly pass
//! prunes the command receipts of the other domains.

use super::checkpoints::run_checkpoint_cleanup;
use crate::chat::context::ProviderSettings;
use crate::vault;
use chrono::{SecondsFormat, Utc};
use ganbaru_chat::repository::attachments::run_due_attachment_cleanup;
use ganbaru_chat::repository::reads::prune_timeline_removals;
use ganbaru_chat::repository::receipts::{COMMAND_RECEIPT_RETENTION, prune_command_receipts};
use ganbaru_chat_contracts::models::{ChatError, ChatErrorCode, ChatResult, UtcTimestamp};
use ganbaru_db::retention::prune_receipts;
use sqlx::SqlitePool;
use std::time::Duration;

/// Time between background cleanup runs. Permanent deletion queues files with
/// a one-day grace period, so an hourly pass removes them soon after it ends.
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Runs every due Chat cleanup job once and returns how many completed.
/// Attachment files are removed only while this device may write the vault.
pub(crate) async fn run_due_chat_cleanup(
    providers: &ProviderSettings,
    pool: &SqlitePool,
) -> ChatResult<u64> {
    // Secret files go first, so a failure in another cleanup never keeps them on disk.
    crate::chat::secrets::sweep(providers, pool).await;
    let now = now_timestamp()?;
    let checkpoint_refs = run_checkpoint_cleanup(providers.store(), pool, &now).await?;
    let attachment_files = match providers.store().vault().writable_vault_path() {
        Ok(vault_root) => run_due_attachment_cleanup(pool, &vault_root, &now).await?,
        Err(_) => 0,
    };
    prune_timeline_removals(pool, &now).await?;
    let receipt_cutoff = timestamp_at(
        std::time::SystemTime::now()
            .checked_sub(COMMAND_RECEIPT_RETENTION)
            .unwrap_or(std::time::UNIX_EPOCH),
    )?;
    prune_command_receipts(pool, &receipt_cutoff).await?;
    Ok(checkpoint_refs + attachment_files)
}

/// Starts the hourly cleanup loop for the active vault. The first pass runs at
/// startup; a pass without an active vault does nothing.
pub(crate) fn start(providers: &ProviderSettings) -> tokio::task::JoinHandle<()> {
    let loop_providers = providers.clone();
    providers.store().spawn(async move {
        let providers = loop_providers;
        let mut interval = tokio::time::interval(CLEANUP_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut stop = providers.store().background().stop_signal();
        loop {
            tokio::select! {
                () = stop.stopped() => return,
                _ = interval.tick() => {}
            }
            if providers.store().vault().vault_path().is_err() {
                continue;
            }
            let db_url = format!("sqlite:{}", vault::APP_SQLITE_FILE);
            let pool = match providers.store().connect(db_url).await {
                Ok(pool) => pool,
                Err(error) => {
                    eprintln!("Chat cleanup could not open the database: {error}");
                    continue;
                }
            };
            if let Err(error) = prune_receipts(&pool, std::time::SystemTime::now()).await {
                eprintln!("Receipt cleanup failed: {error}");
            }
            if let Err(error) = run_due_chat_cleanup(&providers, &pool).await {
                eprintln!("Chat cleanup failed with code {:?}", error.code);
            }
        }
    })
}

fn now_timestamp() -> ChatResult<UtcTimestamp> {
    timestamp_at(std::time::SystemTime::now())
}

fn timestamp_at(time: std::time::SystemTime) -> ChatResult<UtcTimestamp> {
    let time: chrono::DateTime<Utc> = time.into();
    UtcTimestamp::new(time.to_rfc3339_opts(SecondsFormat::Millis, true))
        .map_err(|_| ChatError::new(ChatErrorCode::Internal, "create Chat timestamp", false))
}
