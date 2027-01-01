//! Work that runs at the moment of an exit, for `scripts/exit-test.sh`.

use crate::services::Services;
use ganbaru_chat_services::context::{ConfirmPrompt, NativePrompts};
use ganbaru_notes::{NotePageCreate, NoteParent, guarded};
use gpui_kit::App;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

/// The id of the page that the slow write creates. The probe runs only when it is set.
const PAGE_VARIABLE: &str = "GANBARU_GPUI_EXIT_PROBE_PAGE";

/// The id of the first block of that page.
const BLOCK_ID: &str = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c02";

/// Longer than the script needs to end the app after the first line of the probe.
const WRITE_DELAY: Duration = Duration::from_secs(3);

/// Starts a slow write and asks a question that nobody answers.
pub fn start(asker: Arc<dyn NativePrompts>, cx: &mut App) {
    let Ok(page_id) = std::env::var(PAGE_VARIABLE) else {
        return;
    };
    let services = Services::of(cx);
    let host = services.host().clone();
    services
        .bridge()
        .write(cx, async move {
            println!("exit probe: the write runs");
            tokio::time::sleep(WRITE_DELAY).await;
            let pool = host.vault().connect().await?;
            guarded::create_page(&pool, page(page_id)).await?;
            println!("exit probe: the write ended");
            Ok::<_, String>(())
        })
        .detach();
    services
        .bridge()
        .read(cx, async move {
            let answer = asker.confirm(question()).await;
            println!("exit probe: the question ended with {answer:?}");
            Ok::<_, Infallible>(())
        })
        .detach();
}

fn page(id: String) -> NotePageCreate {
    NotePageCreate {
        first_block_id: BLOCK_ID.to_owned(),
        id,
        title: "Written at the exit".to_owned(),
        parent: NoteParent::Workspace { workspace: true },
        folder_id: None,
        project_id: None,
        after_block_id: None,
        properties: None,
    }
}

fn question() -> ConfirmPrompt {
    ConfirmPrompt {
        title: "Exit probe".to_owned(),
        message: "This question stays open.".to_owned(),
        allow_label: "Allow".to_owned(),
        cancel_label: "Cancel".to_owned(),
    }
}
