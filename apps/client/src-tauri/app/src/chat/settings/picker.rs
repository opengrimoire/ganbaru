use crate::chat::context::{PickKind, Picked, ProviderSettings};
use ganbaru_chat_contracts::models::{ChatError, ChatErrorCode, ChatResult};

pub(crate) async fn pick_local_path(
    providers: &ProviderSettings,
    directory: bool,
    title: &str,
) -> ChatResult<Option<String>> {
    let kind = if directory {
        PickKind::Folder {
            start_directory: None,
        }
    } else {
        PickKind::File
    };
    let selected = match providers.prompts().pick(title.to_string(), kind).await {
        Picked::Paths(paths) => paths.into_iter().next(),
        Picked::Canceled => None,
        Picked::NotLocal => {
            return Err(ChatError::validation(
                "providerPath",
                "Selected path is not local",
            ));
        }
        Picked::Unanswered => {
            return Err(ChatError::new(
                ChatErrorCode::Internal,
                "Native picker did not respond",
                true,
            ));
        }
    };
    let Some(selected) = selected else {
        return Ok(None);
    };
    let metadata = std::fs::metadata(&selected).map_err(|_| {
        ChatError::new(
            ChatErrorCode::NotFound,
            "Selected provider path is missing",
            true,
        )
    })?;
    if (directory && !metadata.is_dir()) || (!directory && !metadata.is_file()) {
        return Err(ChatError::validation(
            "providerPath",
            "Selected provider path has the wrong type",
        ));
    }
    let canonical = std::fs::canonicalize(selected).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Permission,
            "Selected provider path could not be resolved",
            true,
        )
    })?;
    canonical
        .to_str()
        .map(|value| Some(value.to_string()))
        .ok_or_else(|| ChatError::validation("providerPath", "Selected path is not supported"))
}

pub(crate) fn validate_picker_title(title: &str) -> ChatResult<&str> {
    let title = title.trim();
    if title.is_empty() || title.len() > 160 || title.chars().any(char::is_control) {
        return Err(ChatError::validation(
            "title",
            "Native picker title is invalid",
        ));
    }
    Ok(title)
}
