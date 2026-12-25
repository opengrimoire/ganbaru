//! Relay between the browser extension and the YouTube tab player of the running app.

use crate::{read_native_frame, write_native_frame};
use ganbaru_youtube_tab::{
    endpoint::Endpoint,
    protocol::{
        Command, ConnectAnswer, ConnectRequest, Hello, LineBuffer, MAX_APP_MESSAGE_BYTES, Message,
        Report,
    },
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream},
    path::Path,
    sync::mpsc,
    time::Duration,
};

#[cfg(test)]
mod tests;

/// Message type that turns this process into a relay.
pub const CONNECT_MESSAGE: &str = "player_connect";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
/// A socket that takes no bytes for this long belongs to an app that no longer runs well.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const READ_BYTES: usize = 8 * 1_024;

/// Serves one connection of the extension until either side closes.
///
/// A blocked read of `input` cannot be interrupted, so its thread may outlive this call. The
/// process must end after it.
///
/// # Errors
///
/// Returns why the connection could not start, or which message ended it.
pub fn serve(
    request: &[u8],
    config_dir: Option<&Path>,
    input: impl Read + Send + 'static,
    mut output: impl Write + Send + 'static,
) -> Result<(), String> {
    let ConnectRequest::PlayerConnect {
        protocol,
        extension_version,
    } = ConnectRequest::parse(request).map_err(|error| error.to_string())?;
    let connected = config_dir
        .and_then(|directory| Endpoint::read(directory).ok())
        .and_then(|endpoint| connect(endpoint, protocol, extension_version).ok());
    let Some((answer, stream)) = connected else {
        return write_message(&mut output, &ConnectAnswer::PlayerUnavailable);
    };
    write_message(&mut output, &answer)?;
    if answer != ConnectAnswer::Welcome {
        return Ok(());
    }
    relay(&stream, input, output)
}

/// Authenticates to the app. The token goes only to the socket.
fn connect(
    endpoint: Endpoint,
    protocol: u32,
    extension_version: String,
) -> Result<(ConnectAnswer, TcpStream), String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port.get()));
    let mut stream =
        TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|e| e.to_string())?;
    stream.set_nodelay(true).map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(WRITE_TIMEOUT))
        .map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(ANSWER_TIMEOUT))
        .map_err(|e| e.to_string())?;
    let hello = Hello::Hello {
        token: endpoint.token,
        protocol,
        extension_version,
    };
    stream
        .write_all(&hello.to_line().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    // Commands may follow the answer at once, so nothing after its line is read here.
    let mut line = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        stream.read_exact(&mut byte).map_err(|e| e.to_string())?;
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
        if line.len() > ConnectAnswer::MAX_BYTES {
            return Err("the player answer exceeds its size limit".to_string());
        }
    }
    let answer = ConnectAnswer::parse(&line).map_err(|e| e.to_string())?;
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    Ok((answer, stream))
}

/// Passes messages both ways until one direction ends. The other end of the socket then closes.
fn relay(
    stream: &TcpStream,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
) -> Result<(), String> {
    let commands = stream.try_clone().map_err(|e| e.to_string())?;
    let reports = stream.try_clone().map_err(|e| e.to_string())?;
    let (ended, first_end) = mpsc::channel();
    let commands_ended = ended.clone();
    std::thread::spawn(move || {
        let _ = commands_ended.send(pass_commands(commands, output));
    });
    std::thread::spawn(move || {
        let _ = ended.send(pass_reports(input, reports));
    });
    let result = first_end.recv().map_err(|e| e.to_string())?;
    // The other side may have closed the socket already.
    let _ = stream.shutdown(Shutdown::Both);
    result
}

fn pass_commands(mut stream: TcpStream, mut output: impl Write) -> Result<(), String> {
    let mut lines = LineBuffer::for_message::<Command>();
    let mut bytes = [0_u8; READ_BYTES];
    loop {
        let length = stream.read(&mut bytes).map_err(|e| e.to_string())?;
        if length == 0 {
            return Ok(());
        }
        lines.extend(&bytes[..length]);
        while let Some(line) = lines.next_line().map_err(|e| e.to_string())? {
            let command = Command::parse(&line).map_err(|e| e.to_string())?;
            write_message(&mut output, &command)?;
        }
    }
}

fn pass_reports(mut input: impl Read, mut stream: TcpStream) -> Result<(), String> {
    loop {
        let Some(frame) = read_native_frame(&mut input, MAX_APP_MESSAGE_BYTES)? else {
            return Ok(());
        };
        let report = Report::parse(&frame).map_err(|e| e.to_string())?;
        stream
            .write_all(&report.to_line().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    }
}

fn write_message(output: &mut impl Write, message: &impl Message) -> Result<(), String> {
    write_native_frame(output, &message.to_json().map_err(|e| e.to_string())?)
}
