use super::*;

fn language(code: &str) -> Language {
    Language::from_code(code).expect("is listed")
}

fn folder(name: &str) -> PathBuf {
    ganbaru_atomic_files::create_private_temporary_directory(&std::env::temp_dir(), name)
        .expect("creates a folder")
}

/// A small model and its compressed bytes.
fn published(content: &[u8]) -> (&'static SpeechModel, Vec<u8>) {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(content).expect("compresses");
    let compressed = encoder.finish().expect("compresses");
    let model = SpeechModel::for_test(
        format!("{:x}", Sha256::digest(&compressed)),
        compressed.len() as u64,
        content.len() as u64,
    );
    (model, compressed)
}

fn unpack(model: &'static SpeechModel, path: &Path, download: &[u8]) -> io::Result<()> {
    let mut unpacking = Unpacking::start(model, path)?;
    for chunk in download.chunks(7) {
        unpacking.push(chunk)?;
    }
    unpacking.finish()
}

#[test]
fn only_the_published_bytes_become_a_model() {
    let folder = folder("ganbaru-speech-model");
    let path = folder.join("model.tzf");
    let content = b"a speech model that hears people ".repeat(20);
    let (model, download) = published(&content);

    let mut changed = download.clone();
    let middle = changed.len() / 2;
    changed[middle] ^= 1;
    let longer = [download.as_slice(), &[0]].concat();
    for wrong in [&download[..download.len() - 1], &changed, &longer] {
        assert!(unpack(model, &path, wrong).is_err());
    }
    // A model that says it is smaller than its content.
    let small = SpeechModel::for_test(
        model.download_sha256.to_owned(),
        model.download_bytes,
        model.bytes - 1,
    );
    assert!(unpack(small, &path, &download).is_err());
    let left = std::fs::read_dir(&folder).expect("reads").count();
    assert_eq!(left, 0, "a refused download leaves nothing");

    unpack(model, &path, &download).expect("unpacks");
    assert_eq!(std::fs::read(&path).expect("reads"), content);
    std::fs::remove_dir_all(folder).expect("cleans up");
}

#[test]
fn models_download_in_order_and_once_for_all_their_languages() {
    let mut wanted = Wanted::default();
    wanted.replace(&["es", "fr", "ja", "de"].map(language), |model| {
        model == language("ja").model()
    });
    let states = |wanted: &Wanted| -> Vec<DownloadState> {
        wanted
            .report()
            .into_iter()
            .map(|model| model.state)
            .collect()
    };
    assert_eq!(
        states(&wanted),
        [DownloadState::Waiting, DownloadState::Installed]
    );
    let model = wanted.start_next().expect("one waits");
    assert_eq!(model, language("fr").model());
    assert_eq!(wanted.start_next(), None);
    assert_eq!(wanted.progress(model, 0), Progress::Same);
    assert_eq!(wanted.progress(model, 1), Progress::Changed);

    // A new choice keeps the running download and its progress.
    wanted.replace(&["ko", "de"].map(language), |_| false);
    assert_eq!(
        states(&wanted),
        [
            DownloadState::Waiting,
            DownloadState::Downloading { percent: 1 }
        ]
    );
    wanted.replace(&[language("ko")], |_| false);
    assert_eq!(wanted.progress(model, 2), Progress::Unwanted);
    assert!(!wanted.end(model, DownloadState::Installed));
}

#[test]
fn a_new_wish_retries_a_failed_download() {
    let mut wanted = Wanted::default();
    wanted.replace(&[language("ko")], |_| false);
    let model = wanted.start_next().expect("one waits");
    assert!(wanted.end(model, DownloadState::Failed));
    assert!(!wanted.is_waiting());
    wanted.replace(&[language("ko")], |_| false);
    assert!(wanted.is_waiting());
}

#[test]
fn a_model_that_nobody_wants_leaves_the_disk() {
    let folder = folder("ganbaru-speech-models");
    let unwanted = folder.join(language("ko").model().file());
    let temporary = StagedFile::create(&unwanted, FileAccess::OwnerOnly).expect("creates");
    let cut_off = folder.join("cut-off");
    std::fs::copy(temporary.staged_path(), &cut_off).expect("copies");
    let cut_off_name = temporary.staged_path().to_owned();
    drop(temporary);
    std::fs::rename(&cut_off, &cut_off_name).expect("renames");
    std::fs::write(&unwanted, b"model").expect("writes");
    let other = folder.join("notes.txt");
    std::fs::write(&other, b"not a model").expect("writes");

    let heard = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&heard);
    let models = SpeechModels::new(
        folder.clone(),
        Box::new(move |wanted| {
            assert!(wanted.is_empty());
            *counted.lock().expect("locks") += 1;
        }),
    );
    models.want(&[language("en")]);
    assert_eq!(*heard.lock().expect("locks"), 1);
    assert!(!unwanted.exists() && !cut_off_name.exists() && other.exists());
    std::fs::remove_dir_all(folder).expect("cleans up");
}

#[test]
fn a_language_without_its_model_is_left_out() {
    let folder = folder("ganbaru-speech-usable");
    let models = SpeechModels::new(folder.clone(), Box::new(|_| {}));
    assert_eq!(
        models.usable(["ko", "es"].map(language).to_vec()),
        [language("es")]
    );
    assert_eq!(
        models.usable(vec![language("ko")]),
        ["en", "es", "it", "pt"].map(language)
    );
    let korean = std::fs::File::create(folder.join(language("ko").model().file()));
    korean
        .and_then(|file| file.set_len(language("ko").model().bytes))
        .expect("writes");
    assert_eq!(models.usable(vec![language("ko")]), [language("ko")]);
    std::fs::remove_dir_all(folder).expect("cleans up");
}

/// Downloads one published model. With `GANBARU_CERTIFICATES`, a folder of certificates such as the
/// one of an Android device, it trusts only those.
#[tokio::test]
#[ignore = "downloads a model from the Internet"]
async fn a_published_model_downloads() {
    let model = SpeechModel::all()
        .min_by_key(|model| model.download_bytes)
        .expect("there are models");
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut client = reqwest::Client::builder().https_only(true);
    if let Some(certificates) = std::env::var_os("GANBARU_CERTIFICATES") {
        let trusted = system_certificates(&[certificates.into()]).expect("reads certificates");
        client = client.tls_certs_only(trusted);
    }
    let folder = folder("ganbaru-speech-download");
    let path = folder.join(model.file());
    let response = client.build().expect("builds").get(model.url()).send();
    let download = response.await.expect("answers").bytes().await;
    unpack(model, &path, &download.expect("downloads")).expect("is the published model");
    std::fs::remove_dir_all(folder).expect("cleans up");
}
