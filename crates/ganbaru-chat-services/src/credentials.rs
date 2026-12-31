//! Operating-system credential storage for Chat secrets.

use ganbaru_chat_contracts::models::CredentialReferenceId;

pub use ganbaru_chat::credentials::*;

/// Keyring service for provider secrets, addressed by instance-derived references.
const CHAT_CREDENTIAL_SERVICE: &str = "org.opengrimoire.ganbaru.chat";
/// Separate keyring service for source-control credentials, so provider references cannot name them.
const SOURCE_CONTROL_CREDENTIAL_SERVICE: &str = "org.opengrimoire.ganbaru.source-control";
const AVAILABILITY_PROBE_REFERENCE: &str = "credential-store-availability-probe";

fn native_availability(service: &str) -> CredentialStoreAvailability {
    match keyring::Entry::new(service, AVAILABILITY_PROBE_REFERENCE) {
        Ok(_) => CredentialStoreAvailability::Available,
        Err(_) => CredentialStoreAvailability::Unavailable,
    }
}

fn native_entry(
    service: &str,
    reference: &CredentialReferenceId,
    operation: CredentialStoreOperation,
) -> Result<keyring::Entry, CredentialStoreError> {
    keyring::Entry::new(service, reference.as_str())
        .map_err(|error| map_keyring_error(&error, operation))
}

fn native_read(
    service: &str,
    reference: &CredentialReferenceId,
) -> Result<Option<SecretValue>, CredentialStoreError> {
    let entry = native_entry(service, reference, CredentialStoreOperation::Read)?;
    match entry.get_password() {
        Ok(value) => SecretValue::new(value).map(Some),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(map_keyring_error(&error, CredentialStoreOperation::Read)),
    }
}

fn native_replace(
    service: &str,
    reference: &CredentialReferenceId,
    value: &SecretValue,
) -> Result<(), CredentialStoreError> {
    let entry = native_entry(service, reference, CredentialStoreOperation::Replace)?;
    entry
        .set_password(value.expose())
        .map_err(|error| map_keyring_error(&error, CredentialStoreOperation::Replace))
}

fn native_remove(
    service: &str,
    reference: &CredentialReferenceId,
) -> Result<bool, CredentialStoreError> {
    let entry = native_entry(service, reference, CredentialStoreOperation::Remove)?;
    match entry.delete_credential() {
        Ok(()) => Ok(true),
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(error) => Err(map_keyring_error(&error, CredentialStoreOperation::Remove)),
    }
}

fn map_keyring_error(
    error: &keyring::Error,
    operation: CredentialStoreOperation,
) -> CredentialStoreError {
    let code = match error {
        keyring::Error::NoDefaultStore | keyring::Error::NotSupportedByStore(_) => {
            CredentialStoreErrorCode::Unavailable
        }
        keyring::Error::NoStorageAccess(_) => CredentialStoreErrorCode::AccessDenied,
        keyring::Error::Invalid(_, _) | keyring::Error::TooLong(_, _) => {
            CredentialStoreErrorCode::InvalidReference
        }
        keyring::Error::BadEncoding(_)
        | keyring::Error::BadDataFormat(_, _)
        | keyring::Error::BadStoreFormat(_) => CredentialStoreErrorCode::CorruptEntry,
        keyring::Error::Ambiguous(_) => CredentialStoreErrorCode::AmbiguousEntry,
        keyring::Error::PlatformFailure(_) | keyring::Error::NoEntry => {
            CredentialStoreErrorCode::OperationFailed
        }
        _ => CredentialStoreErrorCode::OperationFailed,
    };
    CredentialStoreError::new(code, operation)
}

macro_rules! native_credential_store {
    ($name:ident, $service:expr) => {
        #[derive(Clone, Copy, Debug, Default)]
        pub struct $name;

        impl CredentialStore for $name {
            fn availability(&self) -> CredentialStoreAvailability {
                native_availability($service)
            }

            fn read(
                &self,
                reference: &CredentialReferenceId,
            ) -> Result<Option<SecretValue>, CredentialStoreError> {
                native_read($service, reference)
            }

            fn replace(
                &self,
                reference: &CredentialReferenceId,
                value: &SecretValue,
            ) -> Result<(), CredentialStoreError> {
                native_replace($service, reference, value)
            }

            fn remove(
                &self,
                reference: &CredentialReferenceId,
            ) -> Result<bool, CredentialStoreError> {
                native_remove($service, reference)
            }
        }
    };
}

#[cfg(target_os = "linux")]
native_credential_store!(LinuxCredentialStore, CHAT_CREDENTIAL_SERVICE);

#[cfg(target_os = "windows")]
native_credential_store!(WindowsCredentialStore, CHAT_CREDENTIAL_SERVICE);

#[cfg(target_os = "macos")]
native_credential_store!(MacOsCredentialStore, CHAT_CREDENTIAL_SERVICE);

#[cfg(target_os = "linux")]
pub type PlatformCredentialStore = LinuxCredentialStore;

#[cfg(target_os = "windows")]
pub type PlatformCredentialStore = WindowsCredentialStore;

#[cfg(target_os = "macos")]
pub type PlatformCredentialStore = MacOsCredentialStore;

#[cfg(target_os = "linux")]
native_credential_store!(
    LinuxSourceControlCredentialStore,
    SOURCE_CONTROL_CREDENTIAL_SERVICE
);

#[cfg(target_os = "windows")]
native_credential_store!(
    WindowsSourceControlCredentialStore,
    SOURCE_CONTROL_CREDENTIAL_SERVICE
);

#[cfg(target_os = "macos")]
native_credential_store!(
    MacOsSourceControlCredentialStore,
    SOURCE_CONTROL_CREDENTIAL_SERVICE
);

/// Credential store for source-control hosts such as Bitbucket.
#[cfg(target_os = "linux")]
pub type PlatformSourceControlCredentialStore = LinuxSourceControlCredentialStore;

/// Credential store for source-control hosts such as Bitbucket.
#[cfg(target_os = "windows")]
pub type PlatformSourceControlCredentialStore = WindowsSourceControlCredentialStore;

/// Credential store for source-control hosts such as Bitbucket.
#[cfg(target_os = "macos")]
pub type PlatformSourceControlCredentialStore = MacOsSourceControlCredentialStore;
