//! The `ganbaru-dictation` helper: hears one dictation on standard input and writes the words on
//! standard output. On Linux it keeps only read access to the model folders and no network.

use std::io::{BufReader, stdin, stdout};
use std::process::ExitCode;
use std::sync::mpsc;

use ganbaru_dictation::protocol::{Input, Invocation, read_input, write_event};
use ganbaru_dictation::{
    DictationEvent,
    engine::{self, IncludedModels, ModelFiles},
};

fn main() -> ExitCode {
    let mut output = stdout();
    match dictate(&mut |event| write_event(&mut output, &event).is_ok()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // The app reads the reason from the event; a closed output means it left.
            let _ = write_event(&mut stdout(), &DictationEvent::Failed { message });
            ExitCode::FAILURE
        }
    }
}

fn dictate(emit: &mut dyn FnMut(DictationEvent) -> bool) -> Result<(), String> {
    let invocation = Invocation::parse(std::env::args_os().skip(1))?;
    // Before any thread starts, because threads that already run would stay unconfined.
    let confined = confine(&invocation);
    // Reads while the models load, so the app never waits to send audio.
    let (sender, inputs) = mpsc::channel();
    std::thread::Builder::new()
        .name("dictation-input".into())
        .spawn(move || read_inputs(&sender))
        .map_err(|error| format!("start the input thread: {error}"))?;
    engine::run(
        ModelFiles {
            included: IncludedModels::Folder(invocation.models),
            downloads: invocation.downloads,
        },
        &invocation.settings,
        confined,
        &mut || inputs.recv().ok(),
        &mut |event| {
            if !emit(event) {
                // The app closed the output, so nobody reads what follows.
                std::process::exit(0);
            }
        },
    )
}

/// Passes messages on until the app closes the input, which cancels a dictation that did not
/// finish. A malformed message ends the input too.
fn read_inputs(sender: &mpsc::Sender<Input>) {
    let mut input = BufReader::new(stdin());
    while let Ok(Some(message)) = read_input(&mut input) {
        if sender.send(message).is_err() {
            return;
        }
    }
}

#[cfg(target_os = "linux")]
fn confine(invocation: &Invocation) -> bool {
    let policy = ganbaru_sandbox::SandboxPolicy {
        read: std::iter::once(&invocation.models)
            .chain(&invocation.downloads)
            .cloned()
            .collect(),
        ..ganbaru_sandbox::SandboxPolicy::deny_all()
    };
    // An older kernel cannot confine the helper. Dictation still works there, and the app logs it.
    ganbaru_sandbox::enforce(&policy).is_ok()
}

#[cfg(not(target_os = "linux"))]
fn confine(_: &Invocation) -> bool {
    false
}
