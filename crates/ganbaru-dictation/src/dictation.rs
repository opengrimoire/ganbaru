//! One running dictation, whichever way the recognizer runs.

use std::io::BufReader;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};

use crate::locate::installation;
use crate::protocol::{Input, Invocation, read_event, write_input};
use crate::{BYTES_PER_SECOND, DictationEvent, Language, Settings};

/// Audio reaches the recognizer in blocks of this many bytes, a tenth of a second.
const BLOCK_BYTES: usize = BYTES_PER_SECOND / 10;
/// Blocks that can wait for the recognizer, two minutes of audio. A full queue makes the sender
/// wait, which paces recordings and never happens to a device that keeps up with live speech.
const QUEUED_BLOCKS: usize = 1_200;

/// Receives events on a thread of the dictation.
pub type EventSink = Box<dyn FnMut(DictationEvent) + Send>;

/// Both models in memory.
#[cfg(feature = "engine")]
pub struct ModelBytes {
    pub recognition: Vec<u8>,
    pub voice: Vec<u8>,
}

/// Where the recognizer runs.
#[derive(Clone)]
pub enum Recognizer {
    /// In a helper process with the models of `models`.
    Helper { program: PathBuf, models: PathBuf },
    /// On a thread of this process, with the models the function reads.
    #[cfg(feature = "engine")]
    InProcess(Arc<dyn Fn() -> Result<ModelBytes, String> + Send + Sync>),
}

impl Recognizer {
    /// The helper process of this installation.
    ///
    /// # Errors
    ///
    /// Fails when this build does not include the helper or its models.
    pub fn installed() -> Result<Self, DictationError> {
        let installation = installation().map_err(DictationError::Unavailable)?;
        Ok(Self::Helper {
            program: installation.program,
            models: installation.models,
        })
    }
}

/// Why a dictation could not start or continue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationError {
    /// This build or device has no recognizer.
    Unavailable(String),
    /// The dictation already ended.
    Ended,
    Failed(String),
}

impl std::fmt::Display for DictationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(detail) => {
                write!(formatter, "speech recognition is unavailable: {detail}")
            }
            Self::Ended => formatter.write_str("the dictation already ended"),
            Self::Failed(detail) => write!(formatter, "speech recognition failed: {detail}"),
        }
    }
}

impl std::error::Error for DictationError {}

/// State the handle shares with the threads that report events.
#[derive(Default)]
struct Shared {
    cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Shared {
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// A running dictation. Dropping it cancels what is not recognized yet.
pub struct Dictation {
    inputs: SyncSender<Input>,
    /// Audio that does not fill a block yet.
    block: Mutex<Vec<u8>>,
    shared: Arc<Shared>,
}

impl Dictation {
    /// Starts the recognizer and returns at once: audio can follow before the models are loaded.
    /// `sink` receives [`DictationEvent::Finished`] or [`DictationEvent::Failed`] last, and nothing
    /// after a cancellation.
    ///
    /// # Errors
    ///
    /// Fails when the helper process or a thread does not start.
    pub fn start(
        recognizer: Recognizer,
        settings: Settings,
        sink: EventSink,
    ) -> Result<Self, DictationError> {
        let shared = Arc::new(Shared::default());
        let (sender, inputs) = sync_channel(QUEUED_BLOCKS);
        match recognizer {
            Recognizer::Helper { program, models } => start_helper(
                &program,
                &Invocation { models, settings },
                inputs,
                Arc::clone(&shared),
                sink,
            )?,
            #[cfg(feature = "engine")]
            Recognizer::InProcess(models) => {
                start_thread(models, settings, inputs, Arc::clone(&shared), sink)?;
            }
        }
        Ok(Self {
            inputs: sender,
            block: Mutex::new(Vec::with_capacity(BLOCK_BYTES)),
            shared,
        })
    }

    /// Sends signed 16-bit little-endian mono audio at [`crate::SAMPLE_RATE`], in pieces of any
    /// length. Waits when the recognizer is far behind.
    ///
    /// # Errors
    ///
    /// Fails when the dictation already ended.
    pub fn push(&self, audio: &[u8]) -> Result<(), DictationError> {
        let mut block = self.block.lock().unwrap_or_else(PoisonError::into_inner);
        let mut rest = audio;
        while !rest.is_empty() {
            let (head, tail) = rest.split_at(rest.len().min(BLOCK_BYTES - block.len()));
            block.extend_from_slice(head);
            rest = tail;
            if block.len() == BLOCK_BYTES {
                let full = std::mem::replace(&mut *block, Vec::with_capacity(BLOCK_BYTES));
                self.send(Input::Audio(full))?;
            }
        }
        Ok(())
    }

    /// Hears the audio after this call in `language`.
    ///
    /// # Errors
    ///
    /// Fails when the dictation already ended.
    pub fn set_language(&self, language: Language) -> Result<(), DictationError> {
        self.after_block(Input::Language(language))
    }

    /// Marks the end of the audio. The last words and [`DictationEvent::Finished`] follow.
    ///
    /// # Errors
    ///
    /// Fails when the dictation already ended.
    pub fn finish(&self) -> Result<(), DictationError> {
        self.after_block(Input::Finish)
    }

    /// Stops the recognizer at once. No event follows, except one that is being delivered.
    pub fn cancel(&self) {
        self.shared.cancelled.store(true, Ordering::Release);
        let mut child = self
            .shared
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(child) = child.as_mut() {
            // A helper that already exited needs nothing.
            let _ = child.kill();
        }
    }

    fn after_block(&self, input: Input) -> Result<(), DictationError> {
        let mut block = self.block.lock().unwrap_or_else(PoisonError::into_inner);
        if !block.is_empty() {
            self.send(Input::Audio(std::mem::take(&mut *block)))?;
        }
        self.send(input)
    }

    fn send(&self, input: Input) -> Result<(), DictationError> {
        if self.shared.is_cancelled() {
            return Err(DictationError::Ended);
        }
        self.inputs.send(input).map_err(|_| DictationError::Ended)
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn failed(context: &str, error: impl std::fmt::Display) -> DictationError {
    DictationError::Failed(format!("{context}: {error}"))
}

fn start_helper(
    program: &std::path::Path,
    invocation: &Invocation,
    inputs: Receiver<Input>,
    shared: Arc<Shared>,
    mut sink: EventSink,
) -> Result<(), DictationError> {
    let mut command = Command::new(program);
    command
        .args(invocation.arguments())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // The helper needs nothing from the environment of the app. Windows programs need a few system
    // variables to start.
    #[cfg(unix)]
    command.env_clear();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|error| failed("start the speech recognizer", error))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(DictationError::Failed(
            "the speech recognizer has no pipes".into(),
        ));
    };
    *shared.child.lock().unwrap_or_else(PoisonError::into_inner) = Some(child);

    let helper = StopOnDrop(Arc::clone(&shared));
    std::thread::Builder::new()
        .name("dictation-send".into())
        .spawn(move || {
            // A closed pipe means the helper ended, which the other thread reports.
            while let Ok(input) = inputs.recv() {
                let finished = input == Input::Finish;
                if write_input(&mut stdin, &input).is_err() || finished {
                    return;
                }
            }
        })
        .map_err(|error| failed("start the audio thread", error))?;
    std::thread::Builder::new()
        .name("dictation-receive".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let ending = loop {
                match read_event(&mut reader) {
                    Ok(Some(
                        event @ (DictationEvent::Finished | DictationEvent::Failed { .. }),
                    )) => break event,
                    Ok(Some(event)) if !shared.is_cancelled() => sink(event),
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        break DictationEvent::Failed {
                            message: "the speech recognizer stopped".into(),
                        };
                    }
                    Err(error) => {
                        break DictationEvent::Failed {
                            message: format!("read the recognized words: {error}"),
                        };
                    }
                }
            };
            let cancelled = shared.is_cancelled();
            // Ends the helper even when it sent something unreadable, and reaps it.
            drop(helper);
            if !cancelled {
                sink(ending);
            }
        })
        .map_err(|error| failed("start the text thread", error))?;
    Ok(())
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ends and reaps the helper process.
struct StopOnDrop(Arc<Shared>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let child = self
            .0
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut child) = child {
            // Both fail only for a process that is already gone.
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(feature = "engine")]
fn start_thread(
    models: Arc<dyn Fn() -> Result<ModelBytes, String> + Send + Sync>,
    settings: Settings,
    inputs: Receiver<Input>,
    shared: Arc<Shared>,
    mut sink: EventSink,
) -> Result<(), DictationError> {
    std::thread::Builder::new()
        .name("dictation".into())
        .spawn(move || {
            let mut report = |event| {
                if !shared.is_cancelled() {
                    sink(event);
                }
            };
            let mut next = || inputs.recv().ok().filter(|_| !shared.is_cancelled());
            let result = (|| {
                let bytes = models()?;
                let mut loaded = crate::engine::load_bytes(&bytes.recognition, &bytes.voice)?;
                drop(bytes);
                report(DictationEvent::Ready { confined: false });
                crate::engine::run(&mut loaded, settings, &mut next, &mut report)
            })();
            if let Err(message) = result {
                report(DictationEvent::Failed { message });
            }
        })
        .map(drop)
        .map_err(|error| failed("start the speech recognizer", error))
}

#[cfg(test)]
pub(crate) mod tests;
