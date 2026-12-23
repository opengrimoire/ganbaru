//! One companion process as the server sees it: what it says, what it is told, what it prints,
//! and its end.

use crate::companion::control::{self, FromCompanion, Message, ToCompanion};
use crate::companion::spawn::Started;
use std::io;
use std::os::fd::OwnedFd;
use std::process::{Child, ExitStatus};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::unix::pipe;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// Longest the companion may take to accept a message. The socket holds many of them, so only
/// one that stopped reading reaches it.
const SEND_LIMIT: Duration = Duration::from_secs(5);
/// Longest the companion may take to close its store after it was told to stop.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// Longest the last lines of an ended companion may take to be copied.
const LAST_LINES_LIMIT: Duration = Duration::from_secs(1);

/// The window the limits of the error output apply to.
const OUTPUT_WINDOW: Duration = Duration::from_secs(60);
/// Lines copied to the server's log in one window. The rest are counted.
const MAX_LINES: usize = 40;
/// Bytes read from the pipe in one second. A companion that prints more waits for it.
const MAX_BYTES_PER_SECOND: usize = 64 * 1024;
const MAX_LINE_BYTES: usize = 400;

/// A started companion. Dropping it kills the process.
#[derive(Debug)]
pub(super) struct Process {
    child: Reaped,
    control: OwnedWriteHalf,
    heard: mpsc::Receiver<FromCompanion>,
    listening: JoinHandle<()>,
    printing: JoinHandle<()>,
}

/// A child that is killed and collected when it is dropped.
#[derive(Debug)]
struct Reaped(Option<Child>);

impl Reaped {
    /// Kills the child and collects it. Blocks until the kernel ended it.
    fn end(&mut self) -> io::Result<Option<ExitStatus>> {
        let Some(mut child) = self.0.take() else {
            return Ok(None);
        };
        // The child was not collected yet, so its id still belongs to it. One that ended by
        // itself needs no signal.
        let _ = child.kill();
        child.wait().map(Some)
    }
}

impl Drop for Reaped {
    fn drop(&mut self) {
        if let Err(error) = self.end() {
            eprintln!("collect the companion: {error}");
        }
    }
}

impl Process {
    pub(super) fn adopt(started: Started) -> io::Result<Self> {
        let Started { mut child, control } = started;
        let errors = child.stderr.take();
        let child = Reaped(Some(child));
        control.set_nonblocking(true)?;
        let (mut reader, control) = tokio::net::UnixStream::from_std(control)?.into_split();
        let errors = errors
            .map(|errors| pipe::Receiver::from_owned_fd(OwnedFd::from(errors)))
            .transpose()?;
        // A message is read by a task of its own, because a read that is dropped halfway would
        // lose its place.
        let (says, heard) = mpsc::channel(1);
        let listening = tokio::spawn(async move {
            loop {
                match control::receive(&mut reader).await {
                    Ok(Some(message)) => {
                        if says.send(message).await.is_err() {
                            return;
                        }
                    }
                    Ok(None) => return,
                    Err(error) => {
                        eprintln!("companion: {error}");
                        return;
                    }
                }
            }
        });
        let printing = tokio::spawn(async move {
            if let Some(errors) = errors {
                copy_output(errors, |line| eprintln!("companion: {line}")).await;
            }
        });
        Ok(Self {
            child,
            control,
            heard,
            listening,
            printing,
        })
    }

    /// The next message, or `None` once the companion ended or sent something invalid.
    pub(super) async fn next(&mut self) -> Option<FromCompanion> {
        self.heard.recv().await
    }

    /// Whether the companion took the message.
    pub(super) async fn tell(&mut self, message: &ToCompanion) -> bool {
        let bytes = message.encode();
        let sent = self.control.write_all(&bytes);
        matches!(tokio::time::timeout(SEND_LIMIT, sent).await, Ok(Ok(())))
    }

    /// Ends the process: with a chance to close its store when `asked`, and by force otherwise
    /// or when it does not use that chance. Returns after the process was collected.
    pub(super) async fn end(mut self, asked: bool) {
        if asked && self.tell(&ToCompanion::Stop).await {
            // Nothing follows a stop. A socket that is gone already ended.
            let _ = self.control.shutdown().await;
            let closed = async { while self.next().await.is_some() {} };
            let _ = tokio::time::timeout(STOP_LIMIT, closed).await;
        }
        let ended = tokio::task::spawn_blocking(move || self.child.end()).await;
        match ended {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => eprintln!("collect the companion: {error}"),
            Err(error) => eprintln!("end the companion: {error}"),
        }
        self.listening.abort();
        if tokio::time::timeout(LAST_LINES_LIMIT, &mut self.printing)
            .await
            .is_err()
        {
            self.printing.abort();
        }
    }
}

/// Copies the lines of `errors` to `print` within the limits above until the other side ends.
///
/// People outside the vault can make a companion print, and one that was broken into prints
/// what it likes. So lines are cut, hold no control characters, and are limited in number.
async fn copy_output(mut errors: impl tokio::io::AsyncRead + Unpin, mut print: impl FnMut(&str)) {
    let mut buffer = [0u8; 4096];
    let mut line = Vec::new();
    let mut left_out = 0usize;
    let (mut printed, mut window) = (0usize, Instant::now());
    let (mut bytes, mut second) = (0usize, Instant::now());
    loop {
        let read = match errors.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        if window.elapsed() >= OUTPUT_WINDOW {
            if left_out > 0 {
                print(&format!("{left_out} more lines were left out"));
            }
            (printed, left_out, window) = (0, 0, Instant::now());
        }
        for byte in &buffer[..read] {
            match byte {
                b'\n' if printed < MAX_LINES => {
                    print(&readable(&line));
                    printed += 1;
                    line.clear();
                }
                b'\n' => {
                    left_out += 1;
                    line.clear();
                }
                byte if line.len() < MAX_LINE_BYTES => line.push(*byte),
                _ => {}
            }
        }
        bytes += read;
        if second.elapsed() >= Duration::from_secs(1) {
            (bytes, second) = (0, Instant::now());
        } else if bytes >= MAX_BYTES_PER_SECOND {
            tokio::time::sleep_until(second + Duration::from_secs(1)).await;
            (bytes, second) = (0, Instant::now());
        }
    }
    if !line.is_empty() && printed < MAX_LINES {
        print(&readable(&line));
    }
    if left_out > 0 {
        print(&format!("{left_out} more lines were left out"));
    }
}

fn readable(line: &[u8]) -> String {
    let shown = |byte: &u8| match byte {
        b' '..=b'~' => char::from(*byte),
        _ => '?',
    };
    line.iter().map(shown).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn copied(output: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        copy_output(output, |line| lines.push(line.to_string())).await;
        lines
    }

    #[tokio::test]
    async fn output_is_copied_by_line_without_control_characters_and_cut() {
        let mut output = b"first\n\x1b[2Jsecond\r\nlast without an end".to_vec();
        assert_eq!(
            copied(&output).await,
            ["first", "?[2Jsecond?", "last without an end"]
        );
        output = vec![b'x'; 10_000];
        output.push(b'\n');
        assert_eq!(copied(&output).await, ["x".repeat(MAX_LINE_BYTES)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_flood_is_counted_instead_of_copied_and_is_read_slowly() {
        let started = Instant::now();
        let lines = copied(&b"no\n".repeat(200_000)).await;
        assert_eq!(lines.len(), MAX_LINES + 1);
        assert_eq!(lines[MAX_LINES], "199960 more lines were left out");
        // 600 kB at 64 KiB in each second.
        assert!(started.elapsed() >= Duration::from_secs(8));
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_minute_allows_lines_again() {
        let (mut writer, reader) = tokio::io::duplex(64 * 1024);
        let copying = tokio::spawn(async move {
            let mut lines = Vec::new();
            copy_output(reader, |line| lines.push(line.to_string())).await;
            lines
        });
        writer
            .write_all(&b"no\n".repeat(MAX_LINES + 2))
            .await
            .unwrap();
        tokio::time::sleep(OUTPUT_WINDOW).await;
        writer.write_all(b"yes\n").await.unwrap();
        drop(writer);
        let lines = copying.await.unwrap();
        assert_eq!(
            lines[MAX_LINES..],
            ["2 more lines were left out".to_string(), "yes".to_string()]
        );
    }
}
