//! Commands for contacts, contact cards, trust, and contact requests.

use ganbaru_peers::Collaboration;
use ganbaru_peers::PeersStore;
use ganbaru_peers::SyncServices;
use ganbaru_peers::contacts::AcceptContactRequest;
use ganbaru_peers::contacts::BlockPersonRequest;
use ganbaru_peers::contacts::ContactsSnapshot;
use ganbaru_peers::contacts::LocalCardView;
use ganbaru_peers::contacts::ParsedCardView;
use ganbaru_peers::contacts::RowRevision;
use ganbaru_peers::contacts::SendContactRequest;
use ganbaru_peers::contacts::SendMemberContactRequest;
use ganbaru_peers::contacts::UpdateTrustRequest;
use ganbaru_people::ContactsError;
use tauri::State;

#[tauri::command]
pub async fn contacts_list(
    peers: State<'_, PeersStore>,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_list(&peers).await
}

#[tauri::command]
pub async fn contacts_local_card(
    peers: State<'_, SyncServices>,
) -> Result<LocalCardView, ContactsError> {
    ganbaru_peers::contacts::contacts_local_card(&peers).await
}

#[tauri::command]
pub async fn contacts_regenerate_card(
    peers: State<'_, SyncServices>,
) -> Result<LocalCardView, ContactsError> {
    ganbaru_peers::contacts::contacts_regenerate_card(&peers).await
}

#[tauri::command]
pub async fn contacts_parse_card(
    peers: State<'_, PeersStore>,
    text: String,
) -> Result<ParsedCardView, ContactsError> {
    ganbaru_peers::contacts::contacts_parse_card(&peers, text).await
}

#[tauri::command]
pub async fn contacts_decode_card_qr(
    width: usize,
    height: usize,
    luma: Vec<u8>,
) -> Result<String, ContactsError> {
    ganbaru_peers::contacts::contacts_decode_card_qr(width, height, luma).await
}

#[tauri::command]
pub async fn contacts_send_request(
    peers: State<'_, SyncServices>,
    request: SendContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_send_request(&peers, request).await
}

/// Sends a contact request to a person this person shares a space with, from the signed card
/// they publish in that space's member directory. The request then follows the same path as one
/// sent from a pasted card.
#[tauri::command]
pub async fn contacts_send_member_request(
    peers: State<'_, SyncServices>,
    request: SendMemberContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_send_member_request(&peers, request).await
}

#[tauri::command]
pub async fn contacts_accept_request(
    peers: State<'_, Collaboration>,
    request: AcceptContactRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_accept_request(&peers, request).await
}

#[tauri::command]
pub async fn contacts_decline_request(
    peers: State<'_, Collaboration>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_decline_request(&peers, request).await
}

#[tauri::command]
pub async fn contacts_cancel_request(
    peers: State<'_, PeersStore>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_cancel_request(&peers, request).await
}

#[tauri::command]
pub async fn contacts_block(
    peers: State<'_, PeersStore>,
    request: BlockPersonRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_block(&peers, request).await
}

#[tauri::command]
pub async fn contacts_unblock(
    peers: State<'_, PeersStore>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_unblock(&peers, request).await
}

#[tauri::command]
pub async fn contacts_remove(
    peers: State<'_, PeersStore>,
    request: RowRevision,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_remove(&peers, request).await
}

#[tauri::command]
pub async fn contacts_update_trust(
    peers: State<'_, PeersStore>,
    request: UpdateTrustRequest,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_update_trust(&peers, request).await
}

#[tauri::command]
pub async fn contacts_sync_requests(
    peers: State<'_, SyncServices>,
) -> Result<ContactsSnapshot, ContactsError> {
    ganbaru_peers::contacts::contacts_sync_requests(&peers).await
}

/// Writes a PNG rendering of the card to a user-selected path. Returns false when cancelled.
#[cfg(desktop)]
#[tauri::command]
pub async fn contacts_save_card_image(
    app: tauri::AppHandle,
    title: String,
    file_name: String,
    png_base64: String,
) -> Result<bool, ContactsError> {
    const MAX_PNG_BYTES: usize = 2 * 1024 * 1024;
    use base64::Engine;
    if png_base64.len() > MAX_PNG_BYTES.div_ceil(3) * 4 {
        return Err(ContactsError::Failed("card image is too large".to_string()));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png_base64)
        .map_err(|error| ContactsError::Failed(format!("decode card image: {error}")))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(ContactsError::Failed("card image is not a PNG".to_string()));
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        crate::vault::pick_save_path(
            &app,
            &title,
            &file_name,
            "PNG image",
            &["png"],
            crate::vault::existing_downloads_directory(&app),
        )
    })
    .await
    .map_err(|error| ContactsError::Failed(format!("save dialog: {error}")))??;
    let Some(path) = picked else {
        return Ok(false);
    };
    if path.extension().and_then(|value| value.to_str()) != Some("png") {
        return Err(ContactsError::Failed(
            "card image must be saved as a PNG file".to_string(),
        ));
    }
    std::fs::write(&path, bytes)
        .map_err(|error| ContactsError::Failed(format!("write card image: {error}")))?;
    Ok(true)
}
