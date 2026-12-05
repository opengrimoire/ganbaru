use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn space() -> SpaceId {
    SpaceId::personal("shared-stand-in")
}

fn ids() -> PeerIds {
    PeerIds {
        vault_id: "vault".to_string(),
        space_id: space().to_hex(),
        device_id: "guest-desktop".to_string(),
    }
}

/// Answers every request through `answer`, counting them.
struct Scripted<F> {
    answer: F,
    requests: AtomicUsize,
}

impl<F> Scripted<F>
where
    F: Fn(usize, u64) -> ControlMessage + Send + Sync,
{
    fn new(answer: F) -> Self {
        Self {
            answer,
            requests: AtomicUsize::new(0),
        }
    }
}

impl<F> SyncTransport for Scripted<F>
where
    F: Fn(usize, u64) -> ControlMessage + Send + Sync,
{
    async fn request(&self, message: ControlMessage) -> Result<ControlMessage, String> {
        let ControlMessage::SyncCheckpointGet { offset, .. } = message else {
            return Err("unexpected request".to_string());
        };
        let index = self.requests.fetch_add(1, Ordering::SeqCst);
        Ok((self.answer)(index, offset))
    }
}

fn built(bytes: Vec<u8>) -> BuiltCheckpoint {
    BuiltCheckpoint::new(space(), "guest-desktop".to_string(), bytes)
}

/// Bytes that span more than two chunks, with a varying pattern so a misplaced chunk shows.
fn long_bytes() -> Vec<u8> {
    (0..SYNC_ASSET_CHUNK_BYTES * 2 + 17)
        .map(|index| (index % 251) as u8)
        .collect()
}

fn error(code: &str) -> ControlMessage {
    ControlMessage::Error {
        code: code.to_string(),
        message: "refused".to_string(),
        retryable: false,
    }
}

#[tokio::test]
async fn a_fetch_assembles_every_chunk_of_the_checkpoint() {
    let bytes = long_bytes();
    let checkpoint = built(bytes.clone());
    let transport = Scripted::new(|_, offset| checkpoint.chunk(offset).unwrap());
    let fetched = fetch_checkpoint(&transport, &ids()).await.unwrap();
    assert_eq!(fetched, bytes);
    assert_eq!(transport.requests.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_chunk_that_names_another_checkpoint_is_refused() {
    let first = built(long_bytes());
    let mut other = long_bytes();
    other[0] ^= 1;
    let second = built(other);
    let transport = Scripted::new(|index, offset| {
        if index == 0 {
            first.chunk(offset).unwrap()
        } else {
            second.chunk(offset).unwrap()
        }
    });
    let refusal = fetch_checkpoint(&transport, &ids()).await.unwrap_err();
    assert!(matches!(refusal, FetchRefusal::Invalid(_)), "{refusal:?}");
}

#[tokio::test]
async fn bytes_that_do_not_match_the_announced_digest_are_refused() {
    let honest = built(b"checkpoint bytes".to_vec());
    let transport = Scripted::new(|_, offset| {
        let Some(ControlMessage::SyncCheckpointChunk { size, digest, .. }) = honest.chunk(offset)
        else {
            unreachable!()
        };
        ControlMessage::SyncCheckpointChunk {
            size,
            digest,
            data: bytes_to_wire(b"checkpoint BYTES"),
        }
    });
    let refusal = fetch_checkpoint(&transport, &ids()).await.unwrap_err();
    assert_eq!(
        refusal,
        FetchRefusal::Invalid("the checkpoint does not match its digest".to_string())
    );
}

#[tokio::test]
async fn a_chunk_past_the_announced_size_or_an_oversized_announcement_is_refused() {
    let checkpoint = built(b"short".to_vec());
    let overflowing = Scripted::new(|_, _| {
        let Some(ControlMessage::SyncCheckpointChunk { size, digest, .. }) = checkpoint.chunk(0)
        else {
            unreachable!()
        };
        ControlMessage::SyncCheckpointChunk {
            size,
            digest,
            data: bytes_to_wire(b"far too long for five bytes"),
        }
    });
    assert!(matches!(
        fetch_checkpoint(&overflowing, &ids()).await,
        Err(FetchRefusal::Invalid(_))
    ));
    let oversized = Scripted::new(|_, _| ControlMessage::SyncCheckpointChunk {
        size: MAX_SYNC_CHECKPOINT_BYTES + 1,
        digest: "0".repeat(64),
        data: bytes_to_wire(b"x"),
    });
    assert!(matches!(
        fetch_checkpoint(&oversized, &ids()).await,
        Err(FetchRefusal::Invalid(_))
    ));
}

#[tokio::test]
async fn a_restart_fetches_again_from_the_first_byte_and_endless_restarts_give_up() {
    let bytes = long_bytes();
    let checkpoint = built(bytes.clone());
    let once = Scripted::new(|index, offset| {
        if index == 1 {
            error(CHECKPOINT_RESTART)
        } else {
            checkpoint.chunk(offset).unwrap()
        }
    });
    assert_eq!(fetch_checkpoint(&once, &ids()).await.unwrap(), bytes);
    let endless = Scripted::new(|_, offset| {
        if offset > 0 {
            error(CHECKPOINT_RESTART)
        } else {
            checkpoint.chunk(offset).unwrap()
        }
    });
    assert!(matches!(
        fetch_checkpoint(&endless, &ids()).await,
        Err(FetchRefusal::Invalid(_))
    ));
    assert_eq!(
        endless.requests.load(Ordering::SeqCst),
        2 * (MAX_FETCH_RESTARTS + 1)
    );
}

#[tokio::test]
async fn a_hub_refusal_ends_the_fetch_with_its_code() {
    let transport = Scripted::new(|_, _| error(CHECKPOINT_UNAVAILABLE));
    let refusal = fetch_checkpoint(&transport, &ids()).await.unwrap_err();
    assert_eq!(
        refusal,
        FetchRefusal::Refused {
            code: CHECKPOINT_UNAVAILABLE.to_string(),
            message: "refused".to_string(),
        }
    );
}

#[test]
fn a_built_checkpoint_serves_bounded_chunks_and_nothing_past_its_end() {
    let bytes = long_bytes();
    let checkpoint = built(bytes.clone());
    let Some(ControlMessage::SyncCheckpointChunk { size, data, .. }) = checkpoint.chunk(0) else {
        panic!("no first chunk");
    };
    assert_eq!(size, bytes.len() as u64);
    assert_eq!(
        bytes_from_wire(&data).unwrap().len(),
        SYNC_ASSET_CHUNK_BYTES
    );
    assert!(checkpoint.chunk(bytes.len() as u64).is_none());
    assert!(checkpoint.chunk(u64::MAX).is_none());
}

#[test]
fn held_checkpoints_stay_within_the_byte_bound_and_the_newest_is_always_kept() {
    let key: CheckpointKeys = Arc::new(|_| Box::pin(async { Err("no key".to_string()) }));
    let checkpoints = HubCheckpoints::new(key);
    let held = |device: &str, len: usize| {
        checkpoints.hold_within(
            BuiltCheckpoint::new(space(), device.to_string(), vec![7; len]),
            10,
        );
    };
    held("first", 4);
    held("second", 4);
    assert!(checkpoints.cached(space(), "first").is_some());
    held("third", 4);
    assert!(checkpoints.cached(space(), "first").is_none());
    assert!(checkpoints.cached(space(), "second").is_some());
    assert!(checkpoints.cached(space(), "third").is_some());
    // One checkpoint past the bound alone replaces every other one.
    held("large", 11);
    for device in ["second", "third"] {
        assert!(checkpoints.cached(space(), device).is_none());
    }
    assert!(checkpoints.cached(space(), "large").is_some());
}

#[test]
fn the_hub_holds_one_checkpoint_per_recipient_within_its_bound() {
    let key: CheckpointKeys = Arc::new(|_| Box::pin(async { Err("no key".to_string()) }));
    let checkpoints = HubCheckpoints::new(key);
    checkpoints.hold(built(b"first".to_vec()));
    checkpoints.hold(built(b"second".to_vec()));
    let held = checkpoints.cached(space(), "guest-desktop").unwrap();
    assert_eq!(held.bytes, b"second");
    for index in 0..MAX_CACHED_CHECKPOINTS {
        checkpoints.hold(BuiltCheckpoint::new(
            space(),
            format!("device-{index}"),
            b"other".to_vec(),
        ));
    }
    assert!(checkpoints.cached(space(), "guest-desktop").is_none());
    assert!(checkpoints.cached(space(), "device-0").is_some());
    assert!(
        checkpoints
            .cached(SpaceId::personal("another-space"), "device-0")
            .is_none()
    );
}

/// Variable naming the directory of sealed checkpoints whose transfer is recorded, one file
/// each, as the engine's checkpoint measurement writes them.
const CHECKPOINT_DIR_VARIABLE: &str = "GANBARU_CHECKPOINT_DIR";
/// Fetches of each checkpoint; the median is reported.
const TRANSFER_RUNS: usize = 5;

/// Moves every request and answer through the control frame encoding, validation included, as
/// a pinned connection does, and answers each chunk request from one built checkpoint. No
/// socket and no TLS are involved.
struct Framed {
    checkpoint: BuiltCheckpoint,
    requests: AtomicUsize,
}

impl Framed {
    async fn through_frame(message: &ControlMessage) -> Result<ControlMessage, String> {
        let mut encoded = Vec::new();
        ganbaru_sync_network::protocol::write_frame(&mut encoded, message).await?;
        ganbaru_sync_network::protocol::read_frame(
            &mut encoded.as_slice(),
            ganbaru_sync_network::protocol::MAX_CONTROL_BYTES,
        )
        .await
    }
}

impl SyncTransport for Framed {
    async fn request(&self, message: ControlMessage) -> Result<ControlMessage, String> {
        let ControlMessage::SyncCheckpointGet { offset, .. } =
            Self::through_frame(&message).await?
        else {
            return Err("unexpected request".to_string());
        };
        self.requests.fetch_add(1, Ordering::SeqCst);
        let answer = self
            .checkpoint
            .chunk(offset)
            .ok_or_else(|| "a fetch past the end".to_string())?;
        Self::through_frame(&answer).await
    }
}

/// Records the chunked fetch of each sealed checkpoint in the directory
/// [`CHECKPOINT_DIR_VARIABLE`] names, from the first chunk request to the digest check:
/// `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' checkpoint_transfer -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "timings are meaningful only in the release profile"]
async fn checkpoint_transfer_is_recorded() {
    let Some(directory) = std::env::var_os(CHECKPOINT_DIR_VARIABLE) else {
        println!("{CHECKPOINT_DIR_VARIABLE} is not set; no checkpoint transfer was measured");
        return;
    };
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .expect("read the checkpoint directory")
        .map(|entry| entry.expect("checkpoint entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "checkpoint")
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no checkpoint in {directory:?}");
    for path in paths {
        let bytes = std::fs::read(&path).expect("read checkpoint");
        let mut runs = Vec::with_capacity(TRANSFER_RUNS);
        let mut requests = 0;
        for _ in 0..TRANSFER_RUNS {
            let transport = Framed {
                checkpoint: built(bytes.clone()),
                requests: AtomicUsize::new(0),
            };
            let started = std::time::Instant::now();
            let fetched = fetch_checkpoint(&transport, &ids()).await.unwrap();
            runs.push(started.elapsed());
            assert_eq!(fetched, bytes);
            requests = transport.requests.load(Ordering::SeqCst);
        }
        runs.sort();
        println!(
            "checkpoint transfer {}: {} bytes in {requests} chunks, median {:?} of {runs:?}",
            path.file_stem().unwrap_or_default().to_string_lossy(),
            bytes.len(),
            runs[runs.len() / 2],
        );
    }
}
