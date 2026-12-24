//! The companion process itself: confinement first, then an ordinary relay over its own
//! directory until the anchor ends it.

use super::confine::{self, ConfineError, Handles, Rights};
use super::control::{self, FromCompanion, Message, Refusal, ToCompanion, VaultClaimant};
use crate::config::DATABASE_FILE;
use crate::identity::RelayIdentity;
use crate::lock_data_dir;
use crate::server::{ConnectionLimits, RelayServer};
use crate::store::{RelayStore, RetentionPolicy};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// Most threads for blocking work. The relay does its own on the store's thread.
const MAX_BLOCKING_THREADS: usize = 4;
/// Largest the companion's database file grows. The limits of its lanes add up to about 4.7 GiB:
/// 1 GiB of records and assets in shared spaces, 1 GiB of checkpoints, 1 GiB each of
/// authorization records and proposals and 0.5 GiB of key epoch entries over 64 spaces, and the
/// mailboxes.
pub const MAX_DATABASE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// Longest the store may take to close.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Runs the companion in the current directory with the sockets on the standard streams.
pub fn run(rights: Rights) -> ExitCode {
    let mut handles = match Handles::take() {
        Ok(handles) => handles,
        Err(error) => {
            eprintln!("only a Ganbaru server starts this command: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(ConfineError { refusal, reason }) = confine::enter(&handles, rights) {
        eprintln!("companion is not confined: {reason}");
        return refuse(&mut handles, refusal);
    }
    match serve_confined(handles) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("companion: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Reports `refusal` and ends. An anchor that is gone needs no answer.
fn refuse(handles: &mut Handles, refusal: Refusal) -> ExitCode {
    if let Err(error) = handles
        .control
        .write_all(&FromCompanion::Refused(refusal).encode())
    {
        eprintln!("companion: report refusal: {error}");
    }
    ExitCode::FAILURE
}

fn serve_confined(mut handles: Handles) -> Result<(), String> {
    let report = |error| format!("report confinement: {error}");
    handles
        .control
        .write_all(&FromCompanion::Confined.encode())
        .map_err(report)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .build()
        .map_err(|error| format!("start runtime: {error}"))?;
    runtime.block_on(serve(handles))
}

async fn serve(handles: Handles) -> Result<(), String> {
    let adopt = |error| format!("adopt handed over sockets: {error}");
    handles.control.set_nonblocking(true).map_err(adopt)?;
    handles.listener.set_nonblocking(true).map_err(adopt)?;
    let mut control = tokio::net::UnixStream::from_std(handles.control).map_err(adopt)?;
    let listener = tokio::net::TcpListener::from_std(handles.listener).map_err(adopt)?;

    // The anchor answers the confinement with who may claim, so the relay never serves with the
    // admins of an earlier run.
    let claimant = match control::receive(&mut control).await? {
        Some(ToCompanion::Claimant(claimant)) => claimant,
        Some(ToCompanion::Stop) | None => return Ok(()),
    };
    let directory = Path::new(".");
    let opened = async {
        let lock = lock_data_dir(directory)?;
        let identity = RelayIdentity::load_or_create(directory)?;
        let database = directory.join(DATABASE_FILE);
        let store =
            RelayStore::open_within(&database, RetentionPolicy::default(), MAX_DATABASE_BYTES)
                .await?;
        give_claimant(&store, &claimant).await?;
        Ok::<_, String>((lock, identity, store))
    }
    .await;
    let (_lock, identity, store) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            let refused = FromCompanion::Refused(Refusal::Storage).encode();
            // The storage error is the useful one.
            let _ = control.write_all(&refused).await;
            return Err(error);
        }
    };
    let server = RelayServer::new(
        listener,
        identity.server_config()?,
        store.clone(),
        ConnectionLimits::default(),
    );
    let ready = FromCompanion::Ready {
        fingerprint: identity.fingerprint_bytes(),
    };
    control
        .write_all(&ready.encode())
        .await
        .map_err(|error| format!("report readiness: {error}"))?;
    let ended = tokio::select! {
        () = server.run() => Ok(()),
        ended = follow_anchor(&mut control, &store) => ended,
    };
    // A connection that still holds the store ends with the process.
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, store.close()).await;
    ended
}

/// Applies each change of who may claim until the anchor says stop or is gone. A change that
/// cannot be stored is an error, because the relay would go on with admins that were removed.
async fn follow_anchor(
    control: &mut tokio::net::UnixStream,
    store: &RelayStore,
) -> Result<(), String> {
    loop {
        match control::receive(control).await? {
            Some(ToCompanion::Claimant(claimant)) => give_claimant(store, &claimant).await?,
            Some(ToCompanion::Stop) | None => return Ok(()),
        }
    }
}

async fn give_claimant(store: &RelayStore, claimant: &VaultClaimant) -> Result<(), String> {
    store
        .set_vault_claimant(&claimant.space(), claimant.admins())
        .await
        .map_err(|error| format!("store who may claim: {error}"))
}
