//! Fetching a vault copy: which source serves it, and how a dropped connection is retried.

use super::*;

/// How long a copy is retried after an interruption without progress. A phone needs a few seconds
/// to rejoin a Wi-Fi network that dropped it, and longer when it has to look for it again.
const COPY_RETRY: RetryWindow = RetryWindow {
    window: Duration::from_secs(45),
    pause: Duration::from_secs(1),
};
/// How long the acknowledgement of an active copy is retried. The copy already works by then, and
/// the background pass acknowledges it later when this ends without an answer.
const ACKNOWLEDGEMENT_RETRY: RetryWindow = RetryWindow {
    window: Duration::from_secs(10),
    pause: Duration::from_secs(1),
};
/// How often a wait between two attempts looks for a cancellation.
const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(100);
pub(super) const TRANSFER_CANCELLED: &str = "transfer was cancelled";

/// Why talking to the source of a vault copy failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TransferError {
    /// The source could not be reached or the connection ended early. Every step of a copy can be
    /// repeated, so the same step may succeed on a new connection.
    Interrupted(String),
    /// The source or this device turned the step down. Repeating it gives the same answer.
    Refused(String),
}

impl TransferError {
    pub(super) fn interrupted(error: impl Into<String>) -> Self {
        Self::Interrupted(error.into())
    }

    pub(super) fn refused(error: impl Into<String>) -> Self {
        Self::Refused(error.into())
    }
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Interrupted(error) | Self::Refused(error)) = self;
        formatter.write_str(error)
    }
}

impl From<TransferError> for String {
    fn from(error: TransferError) -> Self {
        let (TransferError::Interrupted(error) | TransferError::Refused(error)) = error;
        error
    }
}

/// How long an interrupted step is repeated, and how long to wait between two attempts.
#[derive(Clone, Copy, Debug)]
pub(super) struct RetryWindow {
    pub(super) window: Duration,
    pub(super) pause: Duration,
}

/// A vault copy downloaded from one source.
#[derive(Debug)]
pub(crate) struct FetchedBundle {
    pub source: BundleSource,
    pub metadata: BundleMetadata,
    pub archive: PathBuf,
}

/// Fetches a vault copy from the first of `sources` that serves one, trying them in order.
///
/// While a source was only interrupted, as a short Wi-Fi drop does, the sources are tried again
/// and a download continues where it stopped. The retries end once [`COPY_RETRY`] passes after an
/// interruption without progress. A source that refused is not asked again. When no source serves
/// a copy, the first source's error is returned, since the device this one enrolled with comes
/// first.
pub(crate) async fn fetch_bundle(
    manager: &PairingManager,
    sources: &[BundleSource],
    compatibility: crate::sync::lan::protocol::SyncCompatibility,
    cancellation: &TransferCancellation,
) -> Result<FetchedBundle, String> {
    fetch_bundle_within(manager, sources, compatibility, cancellation, COPY_RETRY).await
}

/// What [`fetch_bundle`] knows about one source between its attempts.
struct SourceAttempts<'a> {
    source: &'a BundleSource,
    last_error: Option<TransferError>,
    /// The copy the source prepared and has not delivered.
    prepared: Option<String>,
    /// Most bytes of a prepared copy received so far. `None` until the source prepared one.
    received: Option<u64>,
}

impl SourceAttempts<'_> {
    fn refused(&self) -> bool {
        matches!(self.last_error, Some(TransferError::Refused(_)))
    }

    /// Records a failed attempt. Returns whether it got further than the ones before it.
    fn record(&mut self, manager: &PairingManager, failure: FetchFailure) -> bool {
        eprintln!(
            "vault copy from {} failed: {}",
            self.source.describe(),
            failure.error
        );
        self.last_error = Some(failure.error);
        let received = failure.prepared.as_deref().map(|transfer_id| {
            manager
                .staging_paths(transfer_id)
                .ok()
                .and_then(|(partial, _, _)| partial.metadata().ok())
                .map_or(0, |partial| partial.len())
        });
        if failure.prepared.is_some() {
            self.prepared = failure.prepared;
        }
        let advanced = received > self.received;
        self.received = self.received.max(received);
        advanced
    }

    /// Asks the source to drop a copy it could not deliver. The coordinator keeps the copy it
    /// prepared so a later download can resume; a member or server holds one copy at a time and
    /// is released for the next device.
    async fn release(self, manager: &PairingManager) {
        if matches!(self.source, BundleSource::Coordinator) {
            return;
        }
        if let Some(transfer_id) = self.prepared {
            let _ = cancel_prepared_transfer(manager, self.source, &transfer_id).await;
        }
    }
}

pub(super) async fn fetch_bundle_within(
    manager: &PairingManager,
    sources: &[BundleSource],
    compatibility: crate::sync::lan::protocol::SyncCompatibility,
    cancellation: &TransferCancellation,
    retry: RetryWindow,
) -> Result<FetchedBundle, String> {
    let mut attempts: Vec<SourceAttempts<'_>> = sources
        .iter()
        .map(|source| SourceAttempts {
            source,
            last_error: None,
            prepared: None,
            received: None,
        })
        .collect();
    // Counted from the first failure since the last progress, so a source that takes long to
    // prepare a copy does not use up the retries before the link drops.
    let mut interrupted_since = None;
    let mut fetched = None;
    'passes: loop {
        for attempt in attempts.iter_mut().filter(|attempt| !attempt.refused()) {
            if cancellation.is_cancelled() {
                break 'passes;
            }
            match fetch_from(manager, attempt.source, &compatibility, cancellation).await {
                Ok(bundle) => {
                    attempt.prepared = None;
                    fetched = Some(bundle);
                    break 'passes;
                }
                Err(failure) => {
                    let now = tokio::time::Instant::now();
                    if attempt.record(manager, failure) {
                        interrupted_since = Some(now);
                    }
                    interrupted_since.get_or_insert(now);
                }
            }
        }
        if attempts.iter().all(SourceAttempts::refused)
            || interrupted_since.is_some_and(|since| since.elapsed() >= retry.window)
            || !pause(retry.pause, cancellation).await
        {
            break;
        }
    }
    let first_error = attempts
        .iter()
        .find_map(|attempt| attempt.last_error.as_ref().map(ToString::to_string));
    for attempt in attempts {
        attempt.release(manager).await;
    }
    match fetched {
        Some(bundle) => Ok(bundle),
        None if cancellation.is_cancelled() => Err(TRANSFER_CANCELLED.to_string()),
        None => Err(first_error.unwrap_or_else(|| "no device can serve a vault copy".to_string())),
    }
}

/// Waits `duration` in short steps. Returns `false` as soon as the transfer is cancelled.
pub(super) async fn pause(duration: Duration, cancellation: &TransferCancellation) -> bool {
    let until = tokio::time::Instant::now() + duration;
    loop {
        if cancellation.is_cancelled() {
            return false;
        }
        let left = until.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return true;
        }
        tokio::time::sleep(left.min(CANCELLATION_POLL_INTERVAL)).await;
    }
}

/// Why one attempt to copy from a source failed, and the copy the source had prepared by then.
struct FetchFailure {
    error: TransferError,
    prepared: Option<String>,
}

async fn fetch_from(
    manager: &PairingManager,
    source: &BundleSource,
    compatibility: &crate::sync::lan::protocol::SyncCompatibility,
    cancellation: &TransferCancellation,
) -> Result<FetchedBundle, FetchFailure> {
    let metadata = request_bundle(manager, source, compatibility.clone(), cancellation)
        .await
        .map_err(|error| FetchFailure {
            error,
            prepared: None,
        })?;
    let downloaded =
        match crate::sync::lan::protocol::ensure_compatible(compatibility, &metadata.compatibility)
        {
            Ok(()) => download_bundle(manager, source, metadata.clone(), cancellation).await,
            Err(error) => {
                // No later attempt can use this copy, so even the coordinator drops it.
                let _ = cancel_prepared_transfer(manager, source, &metadata.transfer_id).await;
                return Err(FetchFailure {
                    error: TransferError::Refused(error),
                    prepared: None,
                });
            }
        };
    match downloaded {
        Ok(archive) => Ok(FetchedBundle {
            source: source.clone(),
            metadata,
            archive,
        }),
        Err(error) => Err(FetchFailure {
            error,
            prepared: Some(metadata.transfer_id),
        }),
    }
}

/// Tells `source` that the copy `pending` names is active, retrying an interrupted connection for
/// [`ACKNOWLEDGEMENT_RETRY`].
pub(crate) async fn acknowledge_new_copy(
    manager: &PairingManager,
    source: &BundleSource,
    pending: &crate::sync::lan::pairing::PendingAcknowledgement,
) -> Result<(), String> {
    let started = tokio::time::Instant::now();
    loop {
        match acknowledge_activation(manager, source, pending).await {
            Err(TransferError::Interrupted(error))
                if started.elapsed() < ACKNOWLEDGEMENT_RETRY.window =>
            {
                eprintln!("acknowledge the new vault copy: {error}; trying again");
                tokio::time::sleep(ACKNOWLEDGEMENT_RETRY.pause).await;
            }
            answer => return answer.map_err(String::from),
        }
    }
}
