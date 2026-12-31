//! Bounded device-local cache of the pictures that online music services publish, and of other
//! pictures that this device can make again.

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, StatusCode, Url, redirect::Policy};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};
use tokio::sync::{Mutex, Semaphore};

const MAX_CACHE_AGE: Duration = Duration::from_secs(28 * 24 * 60 * 60);
const MAX_TEMPORARY_AGE: Duration = Duration::from_secs(60 * 60);
const MAX_PICTURE_BYTES: usize = 512 * 1024;
const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 2_000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);

static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
static TEMPORARY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Cache of the pictures of one kind, in a directory of its own.
pub struct PictureCache {
    /// Names the pictures in errors.
    label: &'static str,
    directory: &'static str,
    /// Whether a file name without its extension is one that this cache gives.
    is_stem: fn(&str) -> bool,
    fetch_limit: Semaphore,
    prune_lock: Mutex<()>,
    pruned_once: AtomicBool,
    write_count: AtomicUsize,
}

impl PictureCache {
    /// Describes a cache that loads at most `parallel_requests` pictures at once.
    pub const fn new(
        label: &'static str,
        directory: &'static str,
        is_stem: fn(&str) -> bool,
        parallel_requests: usize,
    ) -> Self {
        Self {
            label,
            directory,
            is_stem,
            fetch_limit: Semaphore::const_new(parallel_requests),
            prune_lock: Mutex::const_new(()),
            pruned_once: AtomicBool::new(false),
            write_count: AtomicUsize::new(0),
        }
    }

    /// Returns a picture as a data URL, from the cache or else from the first address that has
    /// one. `cache_dir` is the app cache directory. The caller validates `stem`, which becomes a file
    /// name.
    pub async fn data_url(
        &self,
        cache_dir: &Path,
        stem: &str,
        urls: Vec<Url>,
    ) -> Result<Option<String>, String> {
        let load = async { self.fetch_first(client()?, urls).await };
        self.data_url_or_load(cache_dir, stem, load).await
    }

    /// Returns a picture as a data URL, from the cache or else from `load`, which runs only when
    /// the cache holds none. The arguments follow [`Self::data_url`]. `load` gives a complete JPEG.
    pub async fn data_url_or_load(
        &self,
        cache_dir: &Path,
        stem: &str,
        load: impl Future<Output = Result<Option<Vec<u8>>, String>>,
    ) -> Result<Option<String>, String> {
        let directory = cache_dir.join(self.directory);
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|error| self.error("create the cache of", error))?;
        self.maybe_prune(&directory, false).await?;
        let path = picture_path(&directory, stem);
        let bytes = if let Some(bytes) = self.cached(&path).await? {
            bytes
        } else {
            let _permit = self
                .fetch_limit
                .acquire()
                .await
                .map_err(|error| self.error("prepare a request for", error))?;
            if let Some(bytes) = self.cached(&path).await? {
                bytes
            } else {
                let Some(bytes) = load.await? else {
                    return Ok(None);
                };
                if !is_valid_jpeg(&bytes) {
                    return Err(self.error("load", "the image is not a complete JPEG"));
                }
                self.save(&path, &bytes).await?;
                self.maybe_prune(&directory, true).await?;
                bytes
            }
        };
        Ok(Some(format!(
            "data:image/jpeg;base64,{}",
            STANDARD.encode(bytes)
        )))
    }

    fn error(&self, action: &str, error: impl std::fmt::Display) -> String {
        format!("{action} {}: {error}", self.label)
    }

    async fn cached(&self, path: &Path) -> Result<Option<Vec<u8>>, String> {
        let metadata = match tokio::fs::metadata(path).await {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(self.error("inspect cached", error)),
        };
        let is_fresh = metadata.len() <= MAX_PICTURE_BYTES as u64
            && metadata
                .modified()
                .is_ok_and(|modified| fresh(modified, SystemTime::now()));
        if is_fresh {
            let bytes = match tokio::fs::read(path).await {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(self.error("read cached", error)),
            };
            if is_valid_jpeg(&bytes) {
                return Ok(Some(bytes));
            }
        }
        match tokio::fs::remove_file(path).await {
            Ok(()) => Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(self.error("remove stale", error)),
        }
    }

    /// Downloads the first picture that exists and fits the size limit.
    async fn fetch_first(
        &self,
        client: &Client,
        urls: Vec<Url>,
    ) -> Result<Option<Vec<u8>>, String> {
        for url in urls {
            if let Some(bytes) = self.fetch(client, url).await? {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    /// Downloads one picture, or returns `None` when it does not exist or exceeds the size limit.
    async fn fetch(&self, client: &Client, url: Url) -> Result<Option<Vec<u8>>, String> {
        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|error| self.error("request", error))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        response = response
            .error_for_status()
            .map_err(|error| self.error("load", error))?;
        if response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            != Some("image/jpeg")
        {
            return Err(self.error("load", "the response is not a JPEG image"));
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_PICTURE_BYTES as u64)
        {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| self.error("read", error))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_PICTURE_BYTES {
                return Ok(None);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Some(bytes))
    }

    async fn save(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let sequence = TEMPORARY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("{}.{sequence}.tmp", std::process::id()));
        tokio::fs::write(&temporary, bytes)
            .await
            .map_err(|error| self.error("write cached", error))?;
        if let Err(error) = tokio::fs::rename(&temporary, path).await {
            let _ = tokio::fs::remove_file(&temporary).await;
            if self.cached(path).await?.is_some() {
                return Ok(());
            }
            return Err(self.error("finish writing cached", error));
        }
        Ok(())
    }

    async fn maybe_prune(&self, directory: &Path, after_write: bool) -> Result<(), String> {
        let should_prune = if after_write {
            self.write_count.fetch_add(1, Ordering::Relaxed) % 32 == 31
        } else {
            !self.pruned_once.swap(true, Ordering::Relaxed)
        };
        if should_prune {
            self.prune(directory).await?;
        }
        Ok(())
    }

    async fn prune(&self, directory: &Path) -> Result<(), String> {
        let _guard = self.prune_lock.lock().await;
        let mut entries = Vec::new();
        let mut read_dir = tokio::fs::read_dir(directory)
            .await
            .map_err(|error| self.error("inspect the cache of", error))?;
        let now = SystemTime::now();
        while let Some(entry) = read_dir
            .next_entry()
            .await
            .map_err(|error| self.error("read the cache of", error))?
        {
            let path = entry.path();
            let extension = path.extension().and_then(|extension| extension.to_str());
            if !matches!(extension, Some("tmp" | "jpg")) {
                continue;
            }
            let metadata = entry
                .metadata()
                .await
                .map_err(|error| self.error("inspect cached", error))?;
            let modified = metadata.modified().ok();
            if extension == Some("tmp") {
                if metadata.is_file()
                    && modified.is_some_and(|modified| self.is_abandoned(&path, modified, now))
                {
                    tokio::fs::remove_file(&path)
                        .await
                        .map_err(|error| self.error("remove abandoned", error))?;
                }
                continue;
            }
            // The directory holds only this cache, so a picture under any other name is unreachable.
            let is_current = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(self.is_stem);
            match modified {
                Some(modified)
                    if is_current
                        && metadata.is_file()
                        && metadata.len() <= MAX_PICTURE_BYTES as u64
                        && fresh(modified, now) =>
                {
                    entries.push((path, modified, metadata.len()));
                }
                _ => tokio::fs::remove_file(&path)
                    .await
                    .map_err(|error| self.error("remove stale", error))?,
            }
        }
        entries.sort_by_key(|entry| entry.1);
        let mut total_bytes: u64 = entries.iter().map(|entry| entry.2).sum();
        let mut count = entries.len();
        for (path, _, len) in entries {
            if count <= MAX_CACHE_ENTRIES && total_bytes <= MAX_CACHE_BYTES {
                break;
            }
            tokio::fs::remove_file(&path)
                .await
                .map_err(|error| self.error("trim the cache of", error))?;
            count -= 1;
            total_bytes -= len;
        }
        Ok(())
    }

    /// Whether a file is a write of this cache that never finished.
    fn is_abandoned(&self, path: &Path, modified: SystemTime, now: SystemTime) -> bool {
        let is_number = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        let mut parts = name.rsplitn(4, '.');
        let (Some("tmp"), Some(sequence), Some(process), Some(stem)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        (self.is_stem)(stem)
            && is_number(process)
            && is_number(sequence)
            && now
                .duration_since(modified)
                .is_ok_and(|age| age >= MAX_TEMPORARY_AGE)
    }
}

fn picture_path(directory: &Path, stem: &str) -> PathBuf {
    directory.join(format!("{stem}.jpg"))
}

fn is_valid_jpeg(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && bytes.len() <= MAX_PICTURE_BYTES
        && bytes.starts_with(&[0xff, 0xd8])
        && bytes.ends_with(&[0xff, 0xd9])
}

fn fresh(modified: SystemTime, now: SystemTime) -> bool {
    now.duration_since(modified)
        .is_ok_and(|age| age < MAX_CACHE_AGE)
}

fn client() -> Result<&'static Client, String> {
    CLIENT
        .get_or_init(|| {
            ganbaru_web_client::builder()?
                .redirect(Policy::none())
                .timeout(REQUEST_TIMEOUT)
                .user_agent("Ganbaru/0.1 music pictures")
                .build()
                .map_err(|error| format!("prepare the music picture client: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const IMAGE: [u8; 4] = [0xff, 0xd8, 0xff, 0xd9];

    fn cache() -> PictureCache {
        PictureCache::new(
            "test picture",
            "unused",
            |stem| matches!(stem, "one.small" | "two.large"),
            1,
        )
    }

    /// Serves one JPEG response and returns its address.
    async fn serve_image(status: &'static str, body: Vec<u8>) -> Url {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request).await;
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&body).await;
        });
        Url::parse(&format!("http://{address}/picture.jpg")).unwrap()
    }

    #[tokio::test]
    async fn falls_back_past_missing_and_oversized_pictures() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let urls = vec![
            serve_image("404 Not Found", IMAGE.to_vec()).await,
            serve_image("200 OK", vec![0xff; MAX_PICTURE_BYTES + 1]).await,
            serve_image("200 OK", IMAGE.to_vec()).await,
        ];
        assert_eq!(
            cache().fetch_first(&Client::new(), urls).await.unwrap(),
            Some(IMAGE.to_vec())
        );
    }

    #[test]
    fn only_accepts_bounded_complete_jpeg_images() {
        assert!(is_valid_jpeg(&IMAGE));
        assert!(!is_valid_jpeg(&[0xff, 0xd8, 0x00, 0x00]));
        assert!(!is_valid_jpeg(&vec![0xff; MAX_PICTURE_BYTES + 1]));
    }

    #[test]
    fn expires_images_before_thirty_days() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(40 * 24 * 60 * 60);
        assert!(fresh(now - Duration::from_secs(27 * 24 * 60 * 60), now));
        assert!(!fresh(now - MAX_CACHE_AGE, now));
        assert!(!fresh(now + Duration::from_secs(1), now));
    }

    #[test]
    fn only_prunes_old_temporary_files_from_this_cache() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let old = now - MAX_TEMPORARY_AGE;
        let abandoned = |name: &str, modified| cache().is_abandoned(Path::new(name), modified, now);
        assert!(abandoned("one.small.123.4.tmp", old));
        assert!(!abandoned("one.small.123.4.tmp", now));
        for name in ["unrelated.tmp", "other.123.4.tmp", "one.small.x.4.tmp"] {
            assert!(!abandoned(name, old), "{name}");
        }
    }

    #[tokio::test]
    async fn removes_expired_and_unreachable_files_without_touching_fresh_images() {
        let sequence = TEMPORARY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "ganbaru-music-picture-test-{}-{sequence}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let stale = picture_path(&directory, "one.small");
        let current = picture_path(&directory, "two.large");
        let unknown = picture_path(&directory, "two");
        for path in [&stale, &current, &unknown] {
            std::fs::write(path, IMAGE).unwrap();
        }
        std::fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(SystemTime::now() - MAX_CACHE_AGE - Duration::from_secs(60))
            .unwrap();

        cache().prune(&directory).await.unwrap();
        assert!(!stale.exists());
        assert!(!unknown.exists());
        assert_eq!(
            cache().cached(&current).await.unwrap(),
            Some(IMAGE.to_vec())
        );
        std::fs::remove_dir_all(directory).unwrap();
    }
}
