//! What the app and the helper process say to each other.
//!
//! The app writes frames to the standard input of the helper: one byte for the kind, the payload
//! length as a little-endian `u32`, and the payload. The helper writes one JSON event on each line
//! of its standard output. A closed input without a finish frame cancels the dictation.

use std::ffi::OsString;
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

use crate::{DictationEvent, Language, Mode, Settings};

/// Longest payload a frame can carry; the handle sends blocks far below it.
const MAX_PAYLOAD_BYTES: u32 = 1 << 16;

const AUDIO: u8 = 1;
const LANGUAGE: u8 = 2;
const FINISH: u8 = 3;

/// One message to the recognizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// Signed 16-bit little-endian mono audio at [`crate::SAMPLE_RATE`].
    Audio(Vec<u8>),
    /// The user chose the language: it is this one from the words that are still pending.
    Language(Language),
    /// No audio follows.
    Finish,
}

/// Writes one message as a frame.
///
/// # Errors
///
/// Fails when the writer fails or the audio is longer than a frame can carry.
pub fn write_input(writer: &mut impl Write, input: &Input) -> io::Result<()> {
    let (kind, payload): (u8, &[u8]) = match input {
        Input::Audio(audio) => (AUDIO, audio),
        Input::Language(language) => (LANGUAGE, language.code().as_bytes()),
        Input::Finish => (FINISH, &[]),
    };
    let length = u32::try_from(payload.len())
        .ok()
        .filter(|length| *length <= MAX_PAYLOAD_BYTES)
        .ok_or_else(|| invalid("the frame is too long"))?;
    writer.write_all(&[kind])?;
    writer.write_all(&length.to_le_bytes())?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Reads the next message, or `None` when the writer closed between frames.
///
/// # Errors
///
/// Fails when the reader fails, ends inside a frame, or holds a malformed frame.
pub fn read_input(reader: &mut impl Read) -> io::Result<Option<Input>> {
    let mut kind = [0_u8];
    loop {
        match reader.read(&mut kind) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let mut length = [0_u8; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    if length > MAX_PAYLOAD_BYTES {
        return Err(invalid("the frame is too long"));
    }
    let mut payload = vec![0_u8; length as usize];
    reader.read_exact(&mut payload)?;
    match kind[0] {
        AUDIO => Ok(Some(Input::Audio(payload))),
        LANGUAGE => std::str::from_utf8(&payload)
            .ok()
            .and_then(Language::from_code)
            .map(|language| Some(Input::Language(language)))
            .ok_or_else(|| invalid("the language is unknown")),
        FINISH if payload.is_empty() => Ok(Some(Input::Finish)),
        _ => Err(invalid("the frame kind is unknown")),
    }
}

/// Writes one event as a line.
///
/// # Errors
///
/// Fails when the writer fails.
pub fn write_event(writer: &mut impl Write, event: &DictationEvent) -> io::Result<()> {
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()
}

/// Reads the next event, or `None` when the helper closed its output.
///
/// # Errors
///
/// Fails when the reader fails or a line is not an event.
pub fn read_event(reader: &mut impl BufRead) -> io::Result<Option<DictationEvent>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(&line)?))
}

/// The command line of one helper process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// Folder of the models that come with the app.
    pub models: PathBuf,
    /// Folder of the models that the app downloaded.
    pub downloads: Option<PathBuf>,
    pub settings: Settings,
}

impl Invocation {
    /// The arguments that start the helper with this invocation.
    pub fn arguments(&self) -> Vec<OsString> {
        let mode = match self.settings.mode {
            Mode::Live { low_cpu: false } => "live",
            Mode::Live { low_cpu: true } => "live-low",
            Mode::Recording => "recording",
        };
        vec![
            self.models.clone().into_os_string(),
            self.downloads.clone().unwrap_or_default().into_os_string(),
            self.settings
                .languages
                .iter()
                .map(|language| language.code())
                .collect::<Vec<_>>()
                .join(LANGUAGE_SEPARATOR)
                .into(),
            mode.into(),
            self.settings.threads.to_string().into(),
        ]
    }

    /// Reads the arguments the helper was started with, without the program name.
    ///
    /// # Errors
    ///
    /// Fails when an argument is missing, unknown, or left over.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let arguments: Vec<OsString> = arguments.into_iter().collect();
        let [models, downloads, languages, mode, threads] = arguments.as_slice() else {
            return Err("expected two model folders, languages, mode, and thread count".into());
        };
        let languages = languages
            .to_str()
            .and_then(|codes| {
                codes
                    .split(LANGUAGE_SEPARATOR)
                    .map(Language::from_code)
                    .collect()
            })
            .ok_or("a language is unknown")?;
        let mode = match mode.to_str() {
            Some("live") => Mode::Live { low_cpu: false },
            Some("live-low") => Mode::Live { low_cpu: true },
            Some("recording") => Mode::Recording,
            _ => return Err("the mode is unknown".into()),
        };
        let threads = threads
            .to_str()
            .and_then(|threads| threads.parse().ok())
            .filter(|threads| (1..=MAX_THREADS).contains(threads))
            .ok_or("the thread count is invalid")?;
        Ok(Self {
            models: models.into(),
            downloads: (!downloads.is_empty()).then(|| PathBuf::from(downloads)),
            settings: Settings {
                languages,
                mode,
                threads,
            },
        })
    }
}

/// Separates the language codes of one argument.
const LANGUAGE_SEPARATOR: &str = ",";
/// Most threads the helper accepts.
const MAX_THREADS: usize = 64;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language(code: &str) -> Language {
        Language::from_code(code).expect("is listed")
    }

    fn round_trip(input: &Input) -> Option<Input> {
        let mut bytes = Vec::new();
        write_input(&mut bytes, input).expect("writes");
        read_input(&mut bytes.as_slice()).expect("reads")
    }

    #[test]
    fn messages_survive_a_round_trip() {
        for input in [
            Input::Audio(vec![1, 2, 3, 4]),
            Input::Audio(Vec::new()),
            Input::Language(language("pt")),
            Input::Finish,
        ] {
            assert_eq!(round_trip(&input), Some(input));
        }
    }

    #[test]
    fn a_reader_that_closes_between_frames_ends_and_inside_a_frame_fails() {
        assert_eq!(read_input(&mut [].as_slice()).expect("ends"), None);
        assert!(read_input(&mut [AUDIO, 4, 0, 0, 0, 1].as_slice()).is_err());
    }

    #[test]
    fn malformed_frames_are_refused() {
        assert!(read_input(&mut [9, 0, 0, 0, 0].as_slice()).is_err());
        assert!(read_input(&mut [FINISH, 1, 0, 0, 0, 7].as_slice()).is_err());
        assert!(read_input(&mut [LANGUAGE, 2, 0, 0, 0, b'x', b'x'].as_slice()).is_err());
        assert!(read_input(&mut [AUDIO, 255, 255, 255, 255].as_slice()).is_err());
        let long = Input::Audio(vec![0; MAX_PAYLOAD_BYTES as usize + 1]);
        assert!(write_input(&mut Vec::new(), &long).is_err());
    }

    #[test]
    fn events_are_one_line_each() {
        let events = [
            DictationEvent::Ready { confined: true },
            DictationEvent::Failed {
                message: "two\nlines".into(),
            },
        ];
        let mut bytes = Vec::new();
        for event in &events {
            write_event(&mut bytes, event).expect("writes");
        }
        let mut reader = bytes.as_slice();
        for event in events {
            assert_eq!(read_event(&mut reader).expect("reads"), Some(event));
        }
        assert_eq!(read_event(&mut reader).expect("ends"), None);
    }

    #[test]
    fn invocations_survive_a_round_trip_and_reject_unknown_arguments() {
        for (mode, downloads) in [
            (Mode::Live { low_cpu: false }, None),
            (Mode::Live { low_cpu: true }, Some("/downloaded models")),
            (Mode::Recording, None),
        ] {
            let invocation = Invocation {
                models: "/models of the app".into(),
                downloads: downloads.map(Into::into),
                settings: Settings {
                    languages: vec![language("es"), language("sr-Cyrl")],
                    mode,
                    threads: 2,
                },
            };
            assert_eq!(Invocation::parse(invocation.arguments()), Ok(invocation));
        }
        for arguments in [
            vec!["/m", "", "es", "live"],
            vec!["/m", "", "", "live", "1"],
            vec!["/m", "", "es,xx", "live", "1"],
            vec!["/m", "", "es", "fast", "1"],
            vec!["/m", "", "es", "live", "0"],
        ] {
            assert!(Invocation::parse(arguments.into_iter().map(OsString::from)).is_err());
        }
    }
}
