use super::*;
use ganbaru_youtube_tab::protocol::{Rejection, Token};
use std::{
    io::{BufRead, BufReader},
    net::TcpListener,
    num::NonZeroU16,
    path::PathBuf,
    thread::JoinHandle,
};

const TEST_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT: &[u8] = br#"{"type":"player_connect","protocol":2,"extensionVersion":"0.3.0"}"#;
const PLAY: &str = r#"{"type":"play","service":"youtube","session":"session-1","generation":3}"#;
const CLOSED: &str =
    r#"{"type":"closed","service":"youtube","session":"session-1","generation":3}"#;

/// An app that listens, and a browser that holds both ends of the host's pipes.
struct Bench {
    config_dir: PathBuf,
    app: TcpListener,
    endpoint: Endpoint,
    browser: TcpStream,
    host: JoinHandle<Result<(), String>>,
}

impl Bench {
    fn start() -> Self {
        let app = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = NonZeroU16::new(app.local_addr().unwrap().port()).unwrap();
        let endpoint = Endpoint::new(port).unwrap();
        let config_dir = std::env::temp_dir().join(format!(
            "ganbaru-player-relay-{}",
            String::from(Token::random().unwrap())
        ));
        std::fs::create_dir(&config_dir).unwrap();
        endpoint.write(&config_dir).unwrap();
        let (browser, host) = serve_browser(config_dir.clone());
        Self {
            config_dir,
            app,
            endpoint,
            browser,
            host,
        }
    }

    /// Accepts the host, answers it, and returns its greeting.
    fn accept(&self, answer: &ConnectAnswer) -> (BufReader<TcpStream>, Hello) {
        let (stream, _) = self.app.accept().unwrap();
        stream.set_read_timeout(Some(TEST_TIMEOUT)).unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        let hello = Hello::parse(line.trim_end().as_bytes()).unwrap();
        stream
            .get_mut()
            .write_all(&answer.to_line().unwrap())
            .unwrap();
        (stream, hello)
    }

    fn receive(&mut self) -> String {
        let frame = read_native_frame(&mut self.browser, 1_024)
            .unwrap()
            .unwrap();
        String::from_utf8(frame).unwrap()
    }

    fn welcome(&mut self) -> BufReader<TcpStream> {
        let (stream, _) = self.accept(&ConnectAnswer::Welcome);
        assert_eq!(self.receive(), r#"{"type":"welcome"}"#);
        stream
    }

    fn finish(self) -> Result<(), String> {
        let result = self.host.join().unwrap();
        std::fs::remove_dir_all(&self.config_dir).unwrap();
        result
    }
}

fn serve_browser(config_dir: PathBuf) -> (TcpStream, JoinHandle<Result<(), String>>) {
    let pipes = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let browser = TcpStream::connect(pipes.local_addr().unwrap()).unwrap();
    browser.set_read_timeout(Some(TEST_TIMEOUT)).unwrap();
    let (input, _) = pipes.accept().unwrap();
    let output = input.try_clone().unwrap();
    let host = std::thread::spawn(move || serve(CONNECT, Some(&config_dir), input, output));
    (browser, host)
}

#[test]
fn messages_pass_both_ways_until_the_browser_closes() {
    let mut bench = Bench::start();
    let (mut app, hello) = bench.accept(&ConnectAnswer::Welcome);
    let Hello::Hello {
        token,
        protocol,
        extension_version,
    } = hello;
    assert!(token == bench.endpoint.token);
    assert_eq!((protocol, extension_version.as_str()), (2, "0.3.0"));
    assert_eq!(bench.receive(), r#"{"type":"welcome"}"#);

    app.get_mut()
        .write_all(format!("{PLAY}\n{PLAY}\n").as_bytes())
        .unwrap();
    assert_eq!(bench.receive(), PLAY);
    assert_eq!(bench.receive(), PLAY);

    write_native_frame(&mut bench.browser, CLOSED.as_bytes()).unwrap();
    let mut line = String::new();
    app.read_line(&mut line).unwrap();
    assert_eq!(line, format!("{CLOSED}\n"));

    bench.browser.shutdown(Shutdown::Write).unwrap();
    line.clear();
    assert_eq!(app.read_line(&mut line).unwrap(), 0);
    assert_eq!(bench.finish(), Ok(()));
}

#[test]
fn the_relay_ends_with_the_app_while_the_browser_holds_its_pipe_open() {
    let mut bench = Bench::start();
    drop(bench.welcome());
    let browser = bench.browser.try_clone().unwrap();
    assert_eq!(bench.finish(), Ok(()));
    drop(browser);
}

#[test]
fn a_refusal_reaches_the_browser_and_ends_the_relay() {
    let mut bench = Bench::start();
    bench.accept(&ConnectAnswer::Rejected {
        reason: Rejection::Busy,
    });
    assert_eq!(bench.receive(), r#"{"type":"rejected","reason":"busy"}"#);
    assert_eq!(bench.finish(), Ok(()));
}

#[test]
fn a_message_outside_the_protocol_ends_the_relay_in_both_directions() {
    let mut bench = Bench::start();
    let app = bench.welcome();
    write_native_frame(&mut bench.browser, br#"{"type":"eval","code":"1"}"#).unwrap();
    assert!(bench.finish().is_err());
    drop(app);

    let mut bench = Bench::start();
    let mut app = bench.welcome();
    app.get_mut()
        .write_all(b"{\"type\":\"eval\",\"code\":\"1\"}\n")
        .unwrap();
    assert!(bench.finish().is_err());

    let mut bench = Bench::start();
    let mut app = bench.welcome();
    let endless = vec![b' '; Command::MAX_BYTES + READ_BYTES];
    app.get_mut().write_all(&endless).unwrap();
    assert!(bench.finish().is_err());

    let mut bench = Bench::start();
    let app = bench.welcome();
    let length = u32::try_from(MAX_APP_MESSAGE_BYTES + 1).unwrap();
    bench.browser.write_all(&length.to_ne_bytes()).unwrap();
    assert!(bench.finish().is_err());
    drop(app);
}

#[test]
fn a_browser_without_a_listening_app_learns_that_there_is_no_player() {
    let bench = Bench::start();
    let config_dir = bench.config_dir.clone();
    drop(bench.app);
    drop(bench.browser);
    let _ = bench.host.join().unwrap();
    for remove_endpoint in [false, true] {
        if remove_endpoint {
            bench.endpoint.remove(&config_dir).unwrap();
        }
        let (mut browser, host) = serve_browser(config_dir.clone());
        let frame = read_native_frame(&mut browser, 1_024).unwrap().unwrap();
        assert_eq!(frame, br#"{"type":"player_unavailable"}"#);
        assert_eq!(host.join().unwrap(), Ok(()));
    }
    std::fs::remove_dir_all(config_dir).unwrap();
}

#[test]
fn an_oversized_frame_is_refused_before_its_body_is_read() {
    let length = u32::try_from(crate::MAX_NATIVE_MESSAGE_BYTES + 1).unwrap();
    let error = read_native_frame(
        &mut length.to_ne_bytes().as_slice(),
        crate::MAX_NATIVE_MESSAGE_BYTES,
    )
    .unwrap_err();
    assert_eq!(error, "native message exceeds 1 MiB");
}
