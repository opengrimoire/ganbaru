//! What a process sets up once, before it composes its [`Host`](crate::Host).

/// Service and user of the entry that selects the credential store; it is never read or written.
#[cfg(desktop)]
const CREDENTIAL_STORE_SERVICE: &str = "org.opengrimoire.ganbaru";
#[cfg(desktop)]
const CREDENTIAL_STORE_PROBE: &str = "store-selection";

/// Makes ring the process TLS provider.
///
/// `install_default` fails only when a provider is already set, and that one is ring as well: it
/// is the only provider the workspace enables, and rustls config builders set it on first use.
/// Android reaches this after that point, because a background sync pass can run before the first
/// activity and each new activity starts the app again in the same process.
pub fn install_default_tls_crypto_provider() {
    drop(rustls::crypto::ring::default_provider().install_default());
}

/// Selects the operating-system credential store on the setup thread before any task opens an
/// entry.
///
/// The keyring crate marks its store as selected before it finishes selecting it, so a second
/// thread opening an entry meanwhile fails with `NoDefaultStore`, and a failed selection is never
/// retried.
#[cfg(desktop)]
pub fn select_credential_store() {
    if let Err(error) = keyring::Entry::new(CREDENTIAL_STORE_SERVICE, CREDENTIAL_STORE_PROBE) {
        eprintln!("credential store is unavailable: {error}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tls_provider_install_tolerates_an_installed_provider() {
        super::install_default_tls_crypto_provider();
        super::install_default_tls_crypto_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
