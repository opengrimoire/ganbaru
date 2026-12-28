//! The person key request between this person's own devices: the coordinator hands its copy to a
//! proven member, and an enrolled device fetches the copy it does not hold yet.

#[cfg(desktop)]
use crate::people::identity::identity_from_row;
use crate::people::identity::{
    IdentityRow, confirm_key, is_confirmed, key_matches_row, load_identity_row,
};
use crate::people::local_person;
#[cfg(desktop)]
use crate::sync::lan::coordinator::CoordinatorResponse;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_network::protocol::ControlMessage;
use tauri::{AppHandle, Manager, Runtime};

#[cfg(desktop)]
const KEY_UNAVAILABLE_CODE: &str = "key_unavailable";

/// Coordinator side: hands the key of `vault_id` to a device that already proved its
/// membership of that vault. The caller checks that `vault_id` is the active vault; the key is
/// still read for `vault_id` itself and must match the identity row, so a vault switch in
/// between yields a refusal instead of another vault's key.
#[cfg(desktop)]
pub(crate) async fn release_key_for_coordinator<R: Runtime>(
    app: &AppHandle<R>,
    vault_id: &str,
) -> Result<CoordinatorResponse, String> {
    let pool = super::contacts_pool(app).await?;
    let row = load_identity_row(&pool).await?;
    let pkcs8 = match row {
        Some(_) => local_person(app)?.load_key(vault_id).await?,
        None => None,
    };
    key_release_response(row, pkcs8)
}

/// The coordinator's answer to a key request, given the active identity row and the key copy
/// stored for the requested vault.
#[cfg(desktop)]
fn key_release_response(
    row: Option<IdentityRow>,
    pkcs8: Option<Vec<u8>>,
) -> Result<CoordinatorResponse, String> {
    let unavailable = |message: &str| CoordinatorResponse::Rejected {
        code: KEY_UNAVAILABLE_CODE.to_string(),
        message: message.to_string(),
        retryable: true,
    };
    let Some(row) = row else {
        return Ok(unavailable("the vault has no person identity yet"));
    };
    let Some(pkcs8) = pkcs8 else {
        return Ok(unavailable("the coordinator holds no person key copy"));
    };
    let identity = identity_from_row(row, Some(&pkcs8))?;
    if identity.key.is_none() {
        return Ok(unavailable(
            "the coordinator person key does not match the identity",
        ));
    }
    Ok(CoordinatorResponse::PersonKeyReleased {
        public_key: identity.public_key.to_text(),
        private_key_pkcs8: URL_SAFE_NO_PAD.encode(pkcs8),
    })
}

/// Enrolled device side: fetches the key from the coordinator when the replica carries an
/// identity row but this device has no key copy that matches it. Returns true when a matching
/// copy is present.
pub(crate) async fn try_release<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Ok(vault_id) = crate::vault::active_vault_id(app) else {
        return false;
    };
    let Ok(pool) = super::contacts_pool(app).await else {
        return false;
    };
    let Ok(Some(row)) = load_identity_row(&pool).await else {
        return false;
    };
    // The pool opens after the vault id is read, so a switch in between reads another vault's
    // row.
    if crate::vault::active_vault_id(app).ok().as_deref() != Some(vault_id.as_str()) {
        return false;
    }
    if is_confirmed(&vault_id, &row.public_key) {
        return true;
    }
    let manager = app.state::<PairingManager>().inner().clone();
    let fetch = || async move {
        match crate::sync::lan::transport::request_person_key(&manager).await {
            Ok(ControlMessage::PersonKeyRelease {
                public_key,
                private_key_pkcs8,
            }) => Some(ReleasedKey {
                public_key,
                private_key_pkcs8,
            }),
            _ => None,
        }
    };
    release_person_key(&AppKeyCopies(app), &vault_id, &row, fetch).await
}

/// A person key as the coordinator released it.
struct ReleasedKey {
    public_key: String,
    private_key_pkcs8: String,
}

/// The device-local key copies a release reads and writes, each step bound to the vault it
/// names.
trait PersonKeyCopies {
    /// The vault that is active now.
    fn active_vault_id(&self) -> Result<String, String>;
    /// Admits the final key write; the admission is held until the write finished.
    fn admit_write(&self) -> Result<impl Send, String>;
    async fn load(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String>;
    async fn store(&self, vault_id: &str, pkcs8: Vec<u8>) -> Result<(), String>;
}

struct AppKeyCopies<'a, R: Runtime>(&'a AppHandle<R>);

impl<R: Runtime> PersonKeyCopies for AppKeyCopies<'_, R> {
    fn active_vault_id(&self) -> Result<String, String> {
        crate::vault::active_vault_id(self.0)
    }

    fn admit_write(&self) -> Result<impl Send, String> {
        self.0
            .state::<crate::vault::write_fence::VaultWriteFence>()
            .acquire_managed_write()
    }

    async fn load(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
        local_person(self.0)?.load_key(vault_id).await
    }

    async fn store(&self, vault_id: &str, pkcs8: Vec<u8>) -> Result<(), String> {
        local_person(self.0)?.store_key(vault_id, pkcs8).await
    }
}

/// Makes sure `copies` holds a key of `vault_id` that matches the identity `row` read from that
/// vault, fetching one with `fetch` when it does not. The fetched key is written into the entry
/// of `vault_id` only while that vault is still the active one, so a vault switch during the
/// fetch writes nothing, and the copy is confirmed only once it matches the row.
async fn release_person_key<C, F, Fut>(
    copies: &C,
    vault_id: &str,
    row: &IdentityRow,
    fetch: F,
) -> bool
where
    C: PersonKeyCopies,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<ReleasedKey>>,
{
    if let Ok(Some(stored)) = copies.load(vault_id).await
        && key_matches_row(row, &stored)
    {
        confirm_key(vault_id, &row.public_key);
        return true;
    }
    let Some(released) = fetch().await else {
        return false;
    };
    if released.public_key != row.public_key {
        return false;
    }
    let Ok(pkcs8) = URL_SAFE_NO_PAD.decode(released.private_key_pkcs8) else {
        return false;
    };
    if !key_matches_row(row, &pkcs8) {
        return false;
    }
    let Ok(_admitted) = copies.admit_write() else {
        return false;
    };
    if copies.active_vault_id().ok().as_deref() != Some(vault_id) {
        return false;
    }
    if copies.store(vault_id, pkcs8).await.is_err() {
        return false;
    }
    confirm_key(vault_id, &row.public_key);
    true
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use ganbaru_contacts::{CARD_NONCE_BYTES, PersonKeyPair, PersonPublicKey, encode_nonce};

    fn row_for(public_key: &PersonPublicKey) -> IdentityRow {
        IdentityRow {
            public_key: public_key.to_text(),
            card_nonce: encode_nonce(&[7; CARD_NONCE_BYTES]),
            card_revision: 1,
        }
    }

    #[test]
    fn key_release_survives_an_unreadable_card_nonce() {
        let (pkcs8, key) = PersonKeyPair::generate().unwrap();
        let mut row = row_for(&key.public_key());
        row.card_nonce = "!".repeat(22);

        let released = key_release_response(Some(row), Some(pkcs8));

        assert!(
            matches!(
                released,
                Ok(CoordinatorResponse::PersonKeyReleased { ref public_key, .. })
                    if *public_key == key.public_key().to_text()
            ),
            "the key is released whatever the card nonce holds"
        );
    }

    #[test]
    fn key_release_refuses_a_key_copy_that_does_not_match_the_open_vault() {
        let (pkcs8, key) = PersonKeyPair::generate().unwrap();
        let (_, other) = PersonKeyPair::generate().unwrap();

        let released =
            key_release_response(Some(row_for(&key.public_key())), Some(pkcs8.clone())).unwrap();
        assert!(matches!(
            released,
            CoordinatorResponse::PersonKeyReleased { ref public_key, .. }
                if *public_key == key.public_key().to_text()
        ));

        // The key stored for the requested vault belongs to another identity than the open one.
        let mismatched =
            key_release_response(Some(row_for(&other.public_key())), Some(pkcs8)).unwrap();
        assert!(matches!(
            mismatched,
            CoordinatorResponse::Rejected { ref code, .. } if code == KEY_UNAVAILABLE_CODE
        ));

        for refused in [
            key_release_response(None, None).unwrap(),
            key_release_response(Some(row_for(&key.public_key())), None).unwrap(),
        ] {
            assert!(matches!(
                refused,
                CoordinatorResponse::Rejected { ref code, .. } if code == KEY_UNAVAILABLE_CODE
            ));
        }
    }

    /// Key copies by vault id with a settable active vault.
    struct FakeCopies {
        active: std::cell::RefCell<String>,
        stored: std::cell::RefCell<std::collections::HashMap<String, Vec<u8>>>,
    }

    impl FakeCopies {
        fn new(active: &str) -> Self {
            Self {
                active: std::cell::RefCell::new(active.to_string()),
                stored: std::cell::RefCell::default(),
            }
        }

        fn stored(&self, vault_id: &str) -> Option<Vec<u8>> {
            self.stored.borrow().get(vault_id).cloned()
        }
    }

    impl PersonKeyCopies for FakeCopies {
        fn active_vault_id(&self) -> Result<String, String> {
            Ok(self.active.borrow().clone())
        }

        fn admit_write(&self) -> Result<impl Send, String> {
            Ok(())
        }

        async fn load(&self, vault_id: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.stored(vault_id))
        }

        async fn store(&self, vault_id: &str, pkcs8: Vec<u8>) -> Result<(), String> {
            self.stored.borrow_mut().insert(vault_id.to_string(), pkcs8);
            Ok(())
        }
    }

    fn released(public_key: &PersonPublicKey, pkcs8: &[u8]) -> ReleasedKey {
        ReleasedKey {
            public_key: public_key.to_text(),
            private_key_pkcs8: URL_SAFE_NO_PAD.encode(pkcs8),
        }
    }

    #[test]
    fn a_vault_switch_during_the_key_fetch_stores_the_key_nowhere() {
        let (pkcs8, key) = PersonKeyPair::generate().unwrap();
        let row = row_for(&key.public_key());
        let copies = FakeCopies::new("vault-fetch-a");

        let present = tauri::async_runtime::block_on(release_person_key(
            &copies,
            "vault-fetch-a",
            &row,
            || async {
                *copies.active.borrow_mut() = "vault-fetch-b".to_string();
                Some(released(&key.public_key(), &pkcs8))
            },
        ));

        assert!(!present);
        assert_eq!(copies.stored("vault-fetch-a"), None);
        assert_eq!(copies.stored("vault-fetch-b"), None);
        assert!(!is_confirmed("vault-fetch-a", &row.public_key));
        assert!(!is_confirmed("vault-fetch-b", &row.public_key));
    }

    #[test]
    fn a_stored_key_of_another_identity_is_replaced_before_it_is_confirmed() {
        let (pkcs8, key) = PersonKeyPair::generate().unwrap();
        let (other_pkcs8, _) = PersonKeyPair::generate().unwrap();
        let row = row_for(&key.public_key());
        let copies = FakeCopies::new("vault-replace");
        copies
            .stored
            .borrow_mut()
            .insert("vault-replace".to_string(), other_pkcs8);

        let present = tauri::async_runtime::block_on(release_person_key(
            &copies,
            "vault-replace",
            &row,
            || async { Some(released(&key.public_key(), &pkcs8)) },
        ));

        assert!(present);
        assert_eq!(copies.stored("vault-replace"), Some(pkcs8));
        assert!(is_confirmed("vault-replace", &row.public_key));
        assert!(!is_confirmed("vault-replace", "another public key"));
    }

    #[test]
    fn a_released_key_that_does_not_match_the_row_is_refused() {
        let (_, key) = PersonKeyPair::generate().unwrap();
        let (other_pkcs8, _) = PersonKeyPair::generate().unwrap();
        let row = row_for(&key.public_key());
        let copies = FakeCopies::new("vault-mismatch");

        let present = tauri::async_runtime::block_on(release_person_key(
            &copies,
            "vault-mismatch",
            &row,
            || async { Some(released(&key.public_key(), &other_pkcs8)) },
        ));

        assert!(!present);
        assert_eq!(copies.stored("vault-mismatch"), None);
        assert!(!is_confirmed("vault-mismatch", &row.public_key));
    }
}
