//! The speech models that the app downloads for the languages a person adds.
//!
//! The person's choice is synced, so every device downloads the models it misses and removes the
//! ones that nobody wants. One model downloads at a time. A file takes its final name only after
//! its size and digest match the published model.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use flate2::write::GzDecoder;
use ganbaru_atomic_files::{
    FileAccess, StagedFile, create_private_directories, is_temporary_file_name,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::language::{Language, SpeechModel};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a download may deliver nothing.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// The source sends downloads on to its storage servers.
const MOST_REDIRECTS: usize = 5;

/// How far the download of a model is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DownloadState {
    /// Another model downloads first.
    Waiting,
    Downloading {
        percent: u8,
    },
    Installed,
    /// The download stopped. [`SpeechModels::want`] tries again.
    Failed,
}

/// A model that the person wants and that does not come with the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WantedModel {
    pub languages: Vec<Language>,
    pub state: DownloadState,
}

/// Hears about every change of the wanted models. It must not call [`SpeechModels`].
pub type ModelListener = Box<dyn Fn(Vec<WantedModel>) + Send + Sync>;

/// The downloaded models of this device.
#[derive(Clone)]
pub struct SpeechModels {
    inner: Arc<Inner>,
}

struct Inner {
    folder: PathBuf,
    state: Mutex<State>,
    listener: ModelListener,
}

#[derive(Default)]
struct State {
    wanted: Wanted,
    /// Whether the task that downloads is running. It ends when no model waits.
    working: bool,
}

impl SpeechModels {
    /// Keeps the models in `folder`, which only this value may write to.
    pub fn new(folder: PathBuf, listener: ModelListener) -> Self {
        Self {
            inner: Arc::new(Inner {
                folder,
                state: Mutex::default(),
                listener,
            }),
        }
    }

    /// The folder of the models, when it exists.
    pub fn folder(&self) -> Option<PathBuf> {
        self.inner
            .folder
            .is_dir()
            .then(|| self.inner.folder.clone())
    }

    /// Downloads the models of `languages` that this device misses, and removes every other
    /// downloaded model. A failed download starts again. The listener hears the result, also when
    /// nothing changes. Blocks on the disk and needs a Tokio runtime.
    pub fn want(&self, languages: &[Language]) {
        let mut state = self.inner.state();
        let working = state.working;
        state
            .wanted
            .replace(languages, |model| self.inner.is_installed(model));
        if let Err(error) = self.inner.remove_unwanted(&state.wanted, working) {
            // The files only take space, and the next call tries again.
            eprintln!("[dictation] removing unwanted models: {error}");
        }
        if !working && state.wanted.is_waiting() {
            match create_private_directories(&self.inner.folder) {
                Ok(()) => {
                    state.working = true;
                    tokio::spawn(work(Arc::clone(&self.inner)));
                }
                Err(error) => {
                    eprintln!("[dictation] creating the folder of the models: {error}");
                    state.wanted.fail_waiting();
                }
            }
        }
        self.inner.tell(&state);
    }

    /// The models that the last [`SpeechModels::want`] asked for.
    pub fn wanted(&self) -> Vec<WantedModel> {
        self.inner.state().wanted.report()
    }

    /// The languages that this device can hear now, in the same order. Without any, the languages
    /// of the included model.
    pub fn usable(&self, languages: Vec<Language>) -> Vec<Language> {
        let usable: Vec<Language> = languages
            .into_iter()
            .filter(|language| {
                language.model().is_included() || self.inner.is_installed(language.model())
            })
            .collect();
        if usable.is_empty() {
            Language::of(SpeechModel::included()).collect()
        } else {
            usable
        }
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reports while the state is locked, so the listener hears the changes in order.
    fn tell(&self, state: &State) {
        (self.listener)(state.wanted.report());
    }

    fn path(&self, model: &SpeechModel) -> PathBuf {
        self.folder.join(model.file())
    }

    /// A file has its final name only after it was checked, so its size is enough here.
    fn is_installed(&self, model: &SpeechModel) -> bool {
        std::fs::symlink_metadata(self.path(model))
            .is_ok_and(|file| file.is_file() && file.len() == model.bytes)
    }

    fn remove_unwanted(&self, wanted: &Wanted, working: bool) -> io::Result<()> {
        for model in SpeechModel::all().filter(|model| !wanted.has(model)) {
            remove(&self.path(model))?;
        }
        if working || !self.folder.is_dir() {
            return Ok(());
        }
        // A download that the end of the app cut off.
        for entry in std::fs::read_dir(&self.folder)? {
            let entry = entry?;
            if is_temporary_file_name(&entry.file_name()) {
                remove(&entry.path())?;
            }
        }
        Ok(())
    }

    /// The next model to download, or the end of the work.
    fn next(&self) -> Option<&'static SpeechModel> {
        let mut state = self.state();
        let next = state.wanted.start_next();
        state.working = next.is_some();
        self.tell(&state);
        next
    }

    /// Returns `false` when nobody wants the download any more.
    fn progress(&self, model: &'static SpeechModel, received: u64) -> bool {
        let mut state = self.state();
        match state
            .wanted
            .progress(model, percent(received, model.download_bytes))
        {
            Progress::Unwanted => false,
            Progress::Same => true,
            Progress::Changed => {
                self.tell(&state);
                true
            }
        }
    }

    fn end(&self, model: &'static SpeechModel, result: Result<Outcome, String>) {
        let mut state = self.state();
        match result {
            Ok(Outcome::Installed) => {
                if !state.wanted.end(model, DownloadState::Installed)
                    && let Err(error) = remove(&self.path(model))
                {
                    eprintln!("[dictation] removing the model {}: {error}", model.name);
                }
            }
            Ok(Outcome::Unwanted) => {}
            Err(error) => {
                eprintln!("[dictation] downloading the model {}: {error}", model.name);
                state.wanted.end(model, DownloadState::Failed);
            }
        }
    }
}

/// The models that the person wants, in the order in which they download.
#[derive(Default)]
struct Wanted(Vec<(&'static SpeechModel, DownloadState)>);

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    Unwanted,
    Same,
    Changed,
}

impl Wanted {
    /// Wants the models of `languages` and no others. A running download goes on.
    fn replace(&mut self, languages: &[Language], is_installed: impl Fn(&SpeechModel) -> bool) {
        let old = std::mem::take(&mut self.0);
        for model in languages.iter().map(|language| language.model()) {
            if model.is_included() || self.has(model) {
                continue;
            }
            let running = old.iter().find(|(running, state)| {
                *running == model && matches!(state, DownloadState::Downloading { .. })
            });
            let state = match running {
                Some((_, state)) => *state,
                None if is_installed(model) => DownloadState::Installed,
                None => DownloadState::Waiting,
            };
            self.0.push((model, state));
        }
    }

    fn has(&self, model: &SpeechModel) -> bool {
        self.0.iter().any(|(wanted, _)| *wanted == model)
    }

    fn is_waiting(&self) -> bool {
        self.0
            .iter()
            .any(|(_, state)| *state == DownloadState::Waiting)
    }

    fn fail_waiting(&mut self) {
        for (_, state) in &mut self.0 {
            if *state == DownloadState::Waiting {
                *state = DownloadState::Failed;
            }
        }
    }

    fn start_next(&mut self) -> Option<&'static SpeechModel> {
        let (model, state) = self
            .0
            .iter_mut()
            .find(|(_, state)| *state == DownloadState::Waiting)?;
        *state = DownloadState::Downloading { percent: 0 };
        Some(model)
    }

    fn progress(&mut self, model: &SpeechModel, percent: u8) -> Progress {
        let running = self.0.iter_mut().find_map(|(wanted, state)| match state {
            DownloadState::Downloading { percent } if *wanted == model => Some(percent),
            _ => None,
        });
        match running {
            None => Progress::Unwanted,
            Some(current) if *current == percent => Progress::Same,
            Some(current) => {
                *current = percent;
                Progress::Changed
            }
        }
    }

    /// Returns `false` when nobody wants the model any more.
    fn end(&mut self, model: &SpeechModel, end: DownloadState) -> bool {
        match self.0.iter_mut().find(|(wanted, _)| *wanted == model) {
            Some((_, state)) => {
                *state = end;
                true
            }
            None => false,
        }
    }

    fn report(&self) -> Vec<WantedModel> {
        self.0
            .iter()
            .map(|&(model, state)| WantedModel {
                languages: Language::of(model).collect(),
                state,
            })
            .collect()
    }
}

fn percent(received: u64, total: u64) -> u8 {
    u8::try_from(received.saturating_mul(100) / total.max(1))
        .map_or(100, |percent| percent.min(100))
}

fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Downloads the waiting models one after the other.
async fn work(inner: Arc<Inner>) {
    while let Some(model) = inner.next() {
        let result = download(&inner, model).await;
        inner.end(model, result);
    }
}

enum Outcome {
    Installed,
    Unwanted,
}

async fn download(inner: &Inner, model: &'static SpeechModel) -> Result<Outcome, String> {
    let mut response = client()
        .await?
        .get(model.url())
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| explained(&error))?;
    let mut unpacking = Unpacking::start(model, &inner.path(model)).map_err(|e| e.to_string())?;
    while let Some(chunk) = response.chunk().await.map_err(|error| explained(&error))? {
        unpacking.push(&chunk).map_err(|error| error.to_string())?;
        if !inner.progress(model, unpacking.received) {
            return Ok(Outcome::Unwanted);
        }
    }
    tokio::task::spawn_blocking(move || unpacking.finish())
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    Ok(Outcome::Installed)
}

/// The error with its causes, which name the real problem.
fn explained(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut cause = std::error::Error::source(error);
    while let Some(error) = cause {
        text.push_str(": ");
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}

async fn client() -> Result<reqwest::Client, String> {
    // Another part of the app may have installed the same provider.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let builder = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(MOST_REDIRECTS))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .user_agent("Ganbaru");
    #[cfg(target_os = "android")]
    let builder = {
        let folders = SYSTEM_CERTIFICATES.map(PathBuf::from);
        let certificates = tokio::task::spawn_blocking(move || system_certificates(&folders))
            .await
            .map_err(|error| error.to_string())??;
        builder.tls_certs_only(certificates)
    };
    builder.build().map_err(|error| explained(&error))
}

/// Where Android keeps the certificates it trusts, the updatable ones first.
#[cfg(target_os = "android")]
const SYSTEM_CERTIFICATES: [&str; 2] = [
    "/apex/com.android.conscrypt/cacerts",
    "/system/etc/security/cacerts",
];

/// The certificates in the first of `folders` that has any. The TLS library reaches the Android
/// trust store only through Java, and these files hold the same certificates.
#[cfg(any(target_os = "android", test))]
fn system_certificates(folders: &[PathBuf]) -> Result<Vec<reqwest::Certificate>, String> {
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let certificates: Vec<reqwest::Certificate> = entries
            .filter_map(|entry| std::fs::read(entry.ok()?.path()).ok())
            .filter_map(|file| reqwest::Certificate::from_pem_bundle(&file).ok())
            .flatten()
            .collect();
        if !certificates.is_empty() {
            return Ok(certificates);
        }
    }
    Err("the system has no readable certificates".into())
}

/// A compressed model on its way to the disk.
struct Unpacking {
    model: &'static SpeechModel,
    received: u64,
    digest: Sha256,
    unpacked: GzDecoder<Bounded>,
}

impl Unpacking {
    fn start(model: &'static SpeechModel, path: &Path) -> io::Result<Self> {
        Ok(Self {
            model,
            received: 0,
            digest: Sha256::new(),
            unpacked: GzDecoder::new(Bounded {
                file: StagedFile::create(path, FileAccess::OwnerOnly)?,
                most: model.bytes,
            }),
        })
    }

    fn push(&mut self, chunk: &[u8]) -> io::Result<()> {
        self.received += chunk.len() as u64;
        if self.received > self.model.download_bytes {
            return Err(refused("the download is too large"));
        }
        self.digest.update(chunk);
        self.unpacked.write_all(chunk)
    }

    fn finish(self) -> io::Result<()> {
        if self.received != self.model.download_bytes {
            return Err(refused("the download is incomplete"));
        }
        if format!("{:x}", self.digest.finalize()) != self.model.download_sha256 {
            return Err(refused("the download is not the published model"));
        }
        let file = self.unpacked.finish()?.file;
        if file.written() != self.model.bytes {
            return Err(refused("the model has another size"));
        }
        file.commit()
    }
}

fn refused(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

/// A file that takes at most `most` bytes, so a wrong download cannot fill the disk.
struct Bounded {
    file: StagedFile,
    most: u64,
}

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.file.written() + bytes.len() as u64 > self.most {
            return Err(refused("the model is too large"));
        }
        self.file.write_all(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
