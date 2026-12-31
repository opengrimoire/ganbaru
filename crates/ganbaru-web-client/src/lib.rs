//! The start of every HTTP client that contacts a public website.
//!
//! On Android the TLS library asks the system about a certificate through Java. It panics during
//! the first connection when the app did not connect it to Java. [`builder`] reads the certificate
//! files of the system instead, which needs neither Java nor unsafe code.

use reqwest::ClientBuilder;

#[cfg(any(target_os = "android", test))]
mod certificates;

/// A client builder that trusts the certificates of the system. It also makes ring the TLS provider
/// of the process, unless there is one already.
///
/// # Errors
///
/// Fails on Android when no system certificate can be read.
pub fn builder() -> Result<ClientBuilder, String> {
    // An error means that another part of the app installed a provider first.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(certificates::of_android()?);
    Ok(builder)
}
