//! Questions of the services that only the person can answer.

use ganbaru_chat_services::context::{
    Choice, ChoicePrompt, ConfirmPrompt, NativePrompts, PickKind, Picked, PromptAnswer,
};
use gpui_kit::{App, AppContext, Context, Entity, PathPromptOptions, Task};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use tokio::sync::{mpsc, oneshot};

/// Names one question, so that a late answer cannot reach the question that took its place.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuestionId(u64);

/// A question that waits for a dialog. Dropping it refuses it.
pub enum Question {
    Confirm {
        prompt: ConfirmPrompt,
        answer: oneshot::Sender<bool>,
    },
    Choose {
        prompt: ChoicePrompt,
        answer: oneshot::Sender<Choice>,
    },
}

enum Request {
    Question(Question),
    Pick {
        title: String,
        kind: PickKind,
        answer: oneshot::Sender<Picked>,
    },
}

/// The end of the questions that the services hold.
pub struct PromptSender(mpsc::UnboundedSender<Request>);

/// The end of the questions that the interface holds.
pub struct PromptReceiver(mpsc::UnboundedReceiver<Request>);

/// Connects the services with the interface.
pub fn prompt_channel() -> (PromptSender, PromptReceiver) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (PromptSender(sender), PromptReceiver(receiver))
}

impl PromptSender {
    /// Asks and waits. A question that nobody takes or answers gives `None`.
    async fn ask<T>(&self, request: impl FnOnce(oneshot::Sender<T>) -> Request) -> Option<T> {
        let (answer, answered) = oneshot::channel();
        self.0.send(request(answer)).ok()?;
        answered.await.ok()
    }
}

impl NativePrompts for PromptSender {
    fn confirm(&self, prompt: ConfirmPrompt) -> PromptAnswer<'_, Option<bool>> {
        Box::pin(self.ask(|answer| Request::Question(Question::Confirm { prompt, answer })))
    }

    fn choose(&self, prompt: ChoicePrompt) -> PromptAnswer<'_, Option<Choice>> {
        Box::pin(self.ask(|answer| Request::Question(Question::Choose { prompt, answer })))
    }

    fn pick(&self, title: String, kind: PickKind) -> PromptAnswer<'_, Picked> {
        Box::pin(async move {
            self.ask(|answer| Request::Pick {
                title,
                kind,
                answer,
            })
            .await
            .unwrap_or(Picked::Unanswered)
        })
    }
}

/// The open questions, oldest first. The main window shows the first one.
pub struct PromptDesk {
    questions: VecDeque<(QuestionId, Question)>,
    /// The open pickers of the system. Dropping one leaves its caller without an answer.
    picks: BTreeMap<u64, Task<()>>,
    next_id: u64,
    /// Whether the exit refuses every request.
    closed: bool,
    _intake: Task<()>,
}

impl PromptDesk {
    pub fn new(mut receiver: PromptReceiver, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let intake = cx.spawn(async move |desk, cx| {
                while let Some(request) = receiver.0.recv().await {
                    let taken = desk.update(cx, |desk, cx| desk.take(request, cx));
                    if taken.is_err() {
                        return;
                    }
                }
            });
            Self {
                questions: VecDeque::new(),
                picks: BTreeMap::new(),
                next_id: 0,
                closed: false,
                _intake: intake,
            }
        })
    }

    fn take(&mut self, request: Request, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        match request {
            Request::Question(question) => {
                self.questions.push_back((QuestionId(id), question));
                cx.notify();
            }
            Request::Pick {
                title,
                kind,
                answer,
            } => {
                let picked = pick(title, kind, cx);
                let pick = cx.spawn(async move |desk, cx| {
                    let _ = answer.send(picked.await);
                    let _ = desk.update(cx, |desk, _| desk.picks.remove(&id));
                });
                self.picks.insert(id, pick);
            }
        }
    }

    /// The question to show now. One whose asker went away is skipped.
    pub fn current(&self) -> Option<(QuestionId, &Question)> {
        self.questions
            .iter()
            .find(|(_, question)| !question.is_abandoned())
            .map(|(id, question)| (*id, question))
    }

    /// Answers a [`Question::Confirm`].
    pub fn confirm(&mut self, id: QuestionId, allow: bool, cx: &mut Context<Self>) {
        if let Some(Question::Confirm { answer, .. }) = self.remove(id, cx) {
            let _ = answer.send(allow);
        }
    }

    /// Answers a [`Question::Choose`].
    pub fn choose(&mut self, id: QuestionId, choice: Choice, cx: &mut Context<Self>) {
        if let Some(Question::Choose { answer, .. }) = self.remove(id, cx) {
            let _ = answer.send(choice);
        }
    }

    /// Refuses a question, because its dialog closed.
    pub fn refuse(&mut self, id: QuestionId, cx: &mut Context<Self>) {
        drop(self.remove(id, cx));
    }

    /// Refuses every open question and picker and every later one.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.closed = true;
        self.questions.clear();
        self.picks.clear();
        cx.notify();
    }

    /// Takes requests again after [`Self::close`].
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.closed = false;
        cx.notify();
    }

    fn remove(&mut self, id: QuestionId, cx: &mut Context<Self>) -> Option<Question> {
        self.questions
            .retain(|(other, question)| *other == id || !question.is_abandoned());
        cx.notify();
        let index = self.questions.iter().position(|(other, _)| *other == id)?;
        self.questions.remove(index).map(|(_, question)| question)
    }
}

impl Question {
    fn is_abandoned(&self) -> bool {
        match self {
            Self::Confirm { answer, .. } => answer.is_closed(),
            Self::Choose { answer, .. } => answer.is_closed(),
        }
    }
}

/// Opens the picker of the system and returns its answer when it closes.
fn pick(title: String, kind: PickKind, cx: &mut App) -> Task<Picked> {
    let paths = |files, multiple| PathPromptOptions {
        files,
        directories: !files,
        multiple,
        prompt: Some(title.clone().into()),
    };
    match kind {
        PickKind::Save { file_name, .. } => {
            let folder = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
            let picked = cx.prompt_for_new_path(&folder, Some(file_name));
            cx.background_spawn(async move {
                match picked.await {
                    Ok(Ok(path)) => path.map_or(Picked::Canceled, |path| Picked::Paths(vec![path])),
                    Ok(Err(_)) | Err(_) => Picked::Unanswered,
                }
            })
        }
        PickKind::File | PickKind::Files { .. } | PickKind::Folder { .. } => {
            let picked = cx.prompt_for_paths(match kind {
                PickKind::Folder { .. } => paths(false, false),
                PickKind::Files { .. } => paths(true, true),
                _ => paths(true, false),
            });
            cx.background_spawn(async move {
                match picked.await {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => Picked::Paths(paths),
                    Ok(Ok(_)) => Picked::Canceled,
                    Ok(Err(_)) | Err(_) => Picked::Unanswered,
                }
            })
        }
    }
}
