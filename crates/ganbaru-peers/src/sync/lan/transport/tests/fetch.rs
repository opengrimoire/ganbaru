//! Copies over a link that drops, as a phone's Wi-Fi does.

use super::super::fetch::{RetryWindow, fetch_bundle_within, pause};
use super::*;
use crate::sync::lan::coordinator::{
    CoordinatorOperation, CoordinatorRequest, CoordinatorResponse,
};
use std::collections::VecDeque;
use std::sync::Mutex;
use tokio::io::AsyncWriteExt;

const QUICK_RETRY: RetryWindow = RetryWindow {
    window: Duration::from_secs(30),
    pause: Duration::from_millis(20),
};

/// A TCP relay in front of the coordinator that can drop connections. Only the phone notices a
/// drop: the coordinator's side stays open and silent, as when a phone leaves its Wi-Fi network.
#[derive(Clone, Default)]
struct FlakyLink {
    /// How many coordinator bytes each next connection delivers before it drops. Connections
    /// after the last entry are never dropped.
    drops: Arc<Mutex<VecDeque<u64>>>,
    /// Coordinator bytes each connection delivered since the drops were set, in order.
    delivered: Arc<Mutex<Vec<u64>>>,
    /// Drops every connection open at the time.
    severed: Arc<tokio::sync::Notify>,
}

impl FlakyLink {
    /// Starts the relay to `target` and returns it with the address it listens on.
    async fn start(target: String) -> (Self, SocketAddr) {
        let link = Self::default();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind relay");
        let address = listener.local_addr().expect("relay address");
        let relay = link.clone();
        tokio::spawn(async move {
            while let Ok((phone, _)) = listener.accept().await {
                tokio::spawn(relay.clone().carry(phone, target.clone()));
            }
        });
        (link, address)
    }

    async fn carry(self, phone: TcpStream, target: String) {
        let severed = self.severed.notified();
        tokio::pin!(severed);
        severed.as_mut().enable();
        let limit = self.drops.lock().expect("drops").pop_front();
        let connection = {
            let mut delivered = self.delivered.lock().expect("delivered");
            delivered.push(0);
            delivered.len() - 1
        };
        let desktop = TcpStream::connect(target).await.expect("reach desktop");
        let (mut from_desktop, mut to_desktop) = desktop.into_split();
        let (mut from_phone, mut to_phone) = phone.into_split();
        tokio::spawn(async move {
            let _ = tokio::io::copy(&mut from_phone, &mut to_desktop).await;
            // Holds the coordinator's side open after the phone is gone.
            std::future::pending::<()>().await;
        });
        let mut buffer = vec![0_u8; 4096];
        let mut sent = 0;
        while limit.is_none_or(|limit| sent < limit) {
            let read = tokio::select! {
                read = from_desktop.read(&mut buffer) => read,
                () = &mut severed => break,
            };
            let Ok(read @ 1..) = read else {
                break;
            };
            if to_phone.write_all(&buffer[..read]).await.is_err() {
                break;
            }
            sent += read as u64;
            if let Some(delivered) = self
                .delivered
                .lock()
                .expect("delivered")
                .get_mut(connection)
            {
                *delivered = sent;
            }
        }
    }

    /// Drops the connections that are open now.
    fn sever(&self) {
        self.severed.notify_waiters();
    }

    fn drop_next(&self, limits: impl IntoIterator<Item = u64>) {
        self.delivered.lock().expect("delivered").clear();
        self.drops.lock().expect("drops").extend(limits);
    }

    fn delivered(&self) -> Vec<u64> {
        self.delivered.lock().expect("delivered").clone()
    }
}

/// A phone enrolled with a coordinator it only reaches through the returned link.
async fn phone_behind_a_link() -> (
    LocalPair,
    FlakyLink,
    tokio::sync::mpsc::Receiver<CoordinatorRequest>,
) {
    let (mut pair, requests) = LocalPair::start_with_coordinator().await;
    let (link, address) = FlakyLink::start(pair.invitation.endpoint.clone()).await;
    pair.invitation.endpoint = address.to_string();
    pair.enroll().await;
    (pair, link, requests)
}

/// Answers every request for a copy with `metadata`, as a coordinator that holds one does.
fn offer(mut requests: tokio::sync::mpsc::Receiver<CoordinatorRequest>, metadata: BundleMetadata) {
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            let answer = match request.operation {
                CoordinatorOperation::Prepare { .. } => CoordinatorResponse::Prepared {
                    metadata: metadata.clone(),
                },
                operation => panic!("unexpected coordinator operation: {operation:?}"),
            };
            let _ = request.response.send(Ok(answer));
        }
    });
}

#[tokio::test]
async fn a_dropped_link_resumes_the_copy_without_the_user() {
    let (pair, link, requests) = phone_behind_a_link().await;
    let bytes = vec![42_u8; TRANSFER_CHUNK_BYTES * 6];
    let metadata = pair.register_bundle(&bytes, "transfer-dropped");
    offer(requests, metadata.clone());
    // The first request never gets an answer, the second one does, and its download drops halfway.
    link.drop_next([0, u64::MAX, bytes.len() as u64 / 2]);

    let fetched = fetch_bundle_within(
        &pair.phone,
        &[BundleSource::Coordinator],
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
        QUICK_RETRY,
    )
    .await
    .expect("the copy survives both drops");

    assert_eq!(fetched.metadata, metadata);
    assert_eq!(fs::read(&fetched.archive).expect("read copy"), bytes);
    let delivered = link.delivered();
    assert_eq!(delivered.len(), 5, "{delivered:?}");
    assert!(
        delivered[4] < bytes.len() as u64,
        "the last download continues instead of starting over: {delivered:?}"
    );
}

#[tokio::test]
async fn a_link_that_drops_after_a_long_preparation_is_retried() {
    let (pair, link, mut requests) = phone_behind_a_link().await;
    let bytes = vec![7_u8; TRANSFER_CHUNK_BYTES];
    let metadata = pair.register_bundle(&bytes, "transfer-slow");
    link.drop_next([]);
    let retry = RetryWindow {
        window: Duration::from_millis(100),
        pause: Duration::from_millis(20),
    };
    tokio::spawn({
        let (link, metadata) = (link.clone(), metadata.clone());
        async move {
            let first = requests.recv().await.expect("first request");
            tokio::time::sleep(retry.window * 3).await;
            link.sever();
            // The coordinator finishes the copy for a phone that is gone, then answers the
            // request the phone repeated meanwhile.
            tokio::time::sleep(retry.pause * 3).await;
            let _ = first.response.send(Ok(CoordinatorResponse::Prepared {
                metadata: metadata.clone(),
            }));
            offer(requests, metadata);
        }
    });

    let fetched = fetch_bundle_within(
        &pair.phone,
        &[BundleSource::Coordinator],
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
        retry,
    )
    .await
    .expect("the copy survives a drop after a long preparation");

    assert_eq!(fetched.metadata, metadata);
    assert_eq!(fs::read(&fetched.archive).expect("read copy"), bytes);
    assert_eq!(link.delivered().len(), 3);
}

#[tokio::test]
async fn a_refused_copy_is_not_asked_for_again() {
    let (pair, link, mut requests) = phone_behind_a_link().await;
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            let _ = request
                .response
                .send(Err("the vault is not open here".to_string()));
        }
    });
    link.drop_next([]);

    let error = fetch_bundle_within(
        &pair.phone,
        &[BundleSource::Coordinator],
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
        QUICK_RETRY,
    )
    .await
    .expect_err("the coordinator refuses");

    assert!(error.contains("not open here"), "{error}");
    assert_eq!(link.delivered().len(), 1);
}

#[tokio::test]
async fn cancelling_ends_the_wait_between_two_attempts() {
    let cancellation = TransferCancellation::default();
    let waiting = tokio::spawn({
        let cancellation = cancellation.clone();
        async move { pause(Duration::from_secs(60), &cancellation).await }
    });
    cancellation.cancel();
    let waited = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .expect("the wait ends early")
        .expect("wait task");
    assert!(!waited);
}
