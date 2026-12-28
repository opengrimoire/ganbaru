//! Native dialogs for the questions of Chat. No web content can answer them.

use crate::native_dialogs::{claim_file_dialog, on_file_dialog_thread};
use ganbaru_chat_services::context::{
    Choice, ChoicePrompt, ConfirmPrompt, NativePrompts, PickKind, Picked, PromptAnswer,
};
use tauri::AppHandle;
use tauri_plugin_dialog::{
    DialogExt, FilePath, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};
use tokio::sync::oneshot;

pub(in crate::runtime) struct AppPrompts(pub(in crate::runtime) AppHandle);

impl NativePrompts for AppPrompts {
    fn confirm(&self, prompt: ConfirmPrompt) -> PromptAnswer<'_, Option<bool>> {
        let (sender, receiver) = oneshot::channel();
        let allow_label = prompt.allow_label.clone();
        self.0
            .dialog()
            .message(prompt.message)
            .title(prompt.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                prompt.allow_label,
                prompt.cancel_label,
            ))
            .show_with_result(move |result| {
                let _ = sender.send(allows(&result, &allow_label));
            });
        Box::pin(async move { receiver.await.ok() })
    }

    fn choose(&self, prompt: ChoicePrompt) -> PromptAnswer<'_, Option<Choice>> {
        let (sender, receiver) = oneshot::channel();
        let (accept, decline) = (prompt.accept_label.clone(), prompt.decline_label.clone());
        self.0
            .dialog()
            .message(prompt.message)
            .title(prompt.title)
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::YesNoCancelCustom(
                prompt.accept_label,
                prompt.decline_label,
                prompt.cancel_label,
            ))
            .show_with_result(move |result| {
                let _ = sender.send(choice(&result, &accept, &decline));
            });
        Box::pin(async move { receiver.await.ok() })
    }

    fn pick(&self, title: String, kind: PickKind) -> PromptAnswer<'_, Picked> {
        let picker = self.0.dialog().file().set_title(title);
        Box::pin(async move {
            match kind {
                PickKind::Save {
                    file_name,
                    filter_name,
                    extensions,
                } => {
                    let picker = picker
                        .set_file_name(file_name)
                        .add_filter(filter_name, extensions);
                    match on_file_dialog_thread(move || picker.blocking_save_file()).await {
                        Ok(path) => picked(path.map(|path| vec![path])),
                        Err(_) => Picked::Unanswered,
                    }
                }
                PickKind::File => {
                    let Some(claim) = claim_file_dialog() else {
                        return Picked::Canceled;
                    };
                    let (sender, receiver) = oneshot::channel();
                    picker.pick_file(move |path| {
                        let _claim = claim;
                        let _ = sender.send(path);
                    });
                    answered(receiver.await.map(|path| path.map(|path| vec![path])))
                }
                PickKind::Folder { start_directory } => {
                    let Some(claim) = claim_file_dialog() else {
                        return Picked::Canceled;
                    };
                    let picker = match start_directory {
                        Some(directory) => picker.set_directory(directory),
                        None => picker,
                    };
                    let (sender, receiver) = oneshot::channel();
                    picker.pick_folder(move |path| {
                        let _claim = claim;
                        let _ = sender.send(path);
                    });
                    answered(receiver.await.map(|path| path.map(|path| vec![path])))
                }
                PickKind::Files {
                    filter_name,
                    extensions,
                } => {
                    let Some(claim) = claim_file_dialog() else {
                        return Picked::Canceled;
                    };
                    let (sender, receiver) = oneshot::channel();
                    picker
                        .add_filter(filter_name, extensions)
                        .pick_files(move |paths| {
                            let _claim = claim;
                            let _ = sender.send(paths);
                        });
                    answered(receiver.await)
                }
            }
        })
    }
}

/// Only the button that allows grants anything; a closed dialog does not.
fn allows(result: &MessageDialogResult, allow_label: &str) -> bool {
    match result {
        MessageDialogResult::Yes | MessageDialogResult::Ok => true,
        MessageDialogResult::Custom(label) => label == allow_label,
        MessageDialogResult::No | MessageDialogResult::Cancel => false,
    }
}

fn choice(result: &MessageDialogResult, accept: &str, decline: &str) -> Choice {
    match result {
        MessageDialogResult::Yes => Choice::Accept,
        MessageDialogResult::No => Choice::Decline,
        MessageDialogResult::Custom(label) if label == accept => Choice::Accept,
        MessageDialogResult::Custom(label) if label == decline => Choice::Decline,
        _ => Choice::Cancel,
    }
}

fn answered(result: Result<Option<Vec<FilePath>>, oneshot::error::RecvError>) -> Picked {
    result.map_or(Picked::Unanswered, picked)
}

fn picked(paths: Option<Vec<FilePath>>) -> Picked {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Picked::Canceled;
    };
    paths
        .into_iter()
        .map(FilePath::into_path)
        .collect::<Result<_, _>>()
        .map_or(Picked::NotLocal, Picked::Paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(label: &str) -> MessageDialogResult {
        MessageDialogResult::Custom(label.to_string())
    }

    #[test]
    fn only_the_allow_button_allows() {
        assert!(allows(&custom("Run"), "Run"));
        assert!(allows(&MessageDialogResult::Ok, "Run"));
        assert!(!allows(&custom("Cancel"), "Run"));
        assert!(!allows(&MessageDialogResult::Cancel, "Run"));
    }

    #[test]
    fn a_choice_follows_the_pressed_button() {
        assert_eq!(choice(&custom("Trust"), "Trust", "Keep"), Choice::Accept);
        assert_eq!(choice(&custom("Keep"), "Trust", "Keep"), Choice::Decline);
        assert_eq!(choice(&custom("Close"), "Trust", "Keep"), Choice::Cancel);
        for (result, expected) in [
            (MessageDialogResult::Yes, Choice::Accept),
            (MessageDialogResult::No, Choice::Decline),
            (MessageDialogResult::Cancel, Choice::Cancel),
            (MessageDialogResult::Ok, Choice::Cancel),
        ] {
            assert_eq!(choice(&result, "Trust", "Keep"), expected);
        }
    }
}
