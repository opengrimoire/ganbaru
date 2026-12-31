use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};

use super::trusted;

/// A folder that goes away with the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ganbaru-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("creates a folder");
        Self(path)
    }

    fn with_certificate(self, file: &str) -> Self {
        let certificate = rcgen::generate_simple_self_signed([file.to_owned()]).expect("signs");
        let body = STANDARD.encode(certificate.cert.der());
        // Android adds a readable description after some certificates.
        let text = format!(
            "-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----\nCertificate:\n    Data:\n"
        );
        std::fs::write(self.0.join(file), text).expect("writes a certificate");
        self
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_first_folder_with_certificates_is_the_only_one_read() {
    let missing = PathBuf::from("/nonexistent/cacerts");
    let empty = Folder::new("certificates-empty");
    let updated = Folder::new("certificates-updated").with_certificate("a.0");
    let built_in = Folder::new("certificates-built-in")
        .with_certificate("a.0")
        .with_certificate("b.0");
    let folders = [
        missing.clone(),
        empty.0.clone(),
        updated.0.clone(),
        built_in.0.clone(),
    ];
    assert_eq!(trusted(&folders, &missing).expect("reads").len(), 1);
}

#[test]
fn unreadable_files_and_turned_off_certificates_are_left_out() {
    let system = Folder::new("certificates-system")
        .with_certificate("a.0")
        .with_certificate("b.0")
        .with_certificate("c.0");
    std::fs::write(system.0.join("notes.txt"), "not a certificate").expect("writes");
    let turned_off = Folder::new("certificates-turned-off").with_certificate("b.0");
    let certificates = trusted(std::slice::from_ref(&system.0), &turned_off.0).expect("reads");
    assert_eq!(certificates.len(), 2);
}

#[test]
fn no_certificates_is_an_error() {
    let empty = Folder::new("certificates-none");
    assert!(trusted(std::slice::from_ref(&empty.0), Path::new("/nonexistent")).is_err());
}

/// Contacts the websites that the app uses and trusts only the certificates in the folder
/// `GANBARU_CERTIFICATES`, a copy of `/system/etc/security/cacerts` of an Android device.
#[tokio::test]
#[ignore = "contacts public websites"]
async fn certificates_of_a_device_open_the_websites_of_the_app() {
    let folder = std::env::var_os("GANBARU_CERTIFICATES").expect("names a folder");
    let certificates = trusted(&[folder.into()], Path::new("/nonexistent")).expect("reads");
    let client = crate::builder()
        .expect("starts")
        .tls_certs_only(certificates)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("builds");
    for host in [
        "api.notion.com",
        "www.youtube.com",
        "i.ytimg.com",
        "i.scdn.co",
        "huggingface.co",
    ] {
        let answer = client.head(format!("https://{host}/")).send().await;
        assert!(answer.is_ok(), "{host}: {answer:?}");
    }
}
