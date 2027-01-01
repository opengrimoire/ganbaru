//! Measures the input latency of any X11 window from outside its process.
//!
//! It sends input with XTEST and waits for the damage that the window reports when it draws. The
//! same tool therefore measures two apps with the same signal. It prints one JSON object. The modes
//! `press` and `close` only send input, for scripts that test an app from outside.

mod input;
mod stats;
mod watcher;

use input::{Seat, Shortcut};
use serde::Serialize;
use stats::{Summary, frame_starts, intervals, summarize};
use std::error::Error;
use std::time::{Duration, Instant};
use watcher::Watcher;

const USAGE: &str = "usage:
  latency-probe typing [--window ID] [--at X,Y] [--count 200] [--gap-ms 150]
  latency-probe scrolling [--window ID] [--at X,Y] [--up] [--rate 120] [--seconds 5]
  latency-probe tab-switch [--window ID] [--count 40] [--quiet-ms 100] --shortcut ctrl+1 --shortcut ctrl+2 ...
  latency-probe press [--window ID] [--at X,Y] --shortcut ctrl+shift+q ...
  latency-probe close [--window ID]";

/// How long a window may take to answer before the sample counts as lost.
const ANSWER_LIMIT: Duration = Duration::from_secs(5);
/// How long the window rests before the first sample.
const SETTLE: Duration = Duration::from_secs(1);

/// The options of every mode.
struct Options {
    window: Option<u32>,
    at: Option<(i16, i16)>,
    count: Option<usize>,
    gap: Duration,
    rate: u32,
    seconds: u64,
    quiet: Duration,
    up: bool,
    shortcuts: Vec<Shortcut>,
}

impl Options {
    fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            window: None,
            at: None,
            count: None,
            gap: Duration::from_millis(150),
            rate: 120,
            seconds: 5,
            quiet: Duration::from_millis(100),
            up: false,
            shortcuts: Vec::new(),
        };
        while let Some(name) = arguments.next() {
            if name == "--up" {
                options.up = true;
                continue;
            }
            let value = arguments
                .next()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))?;
            match name.as_str() {
                "--window" => options.window = Some(parse_window(&value)?),
                "--at" => {
                    let (x, y) = value.split_once(',').ok_or("--at needs X,Y")?;
                    options.at = Some((x.parse()?, y.parse()?));
                }
                "--count" => options.count = Some(value.parse()?),
                "--gap-ms" => options.gap = Duration::from_millis(value.parse()?),
                "--rate" => options.rate = value.parse::<u32>()?.max(1),
                "--seconds" => options.seconds = value.parse()?,
                "--quiet-ms" => options.quiet = Duration::from_millis(value.parse()?),
                "--shortcut" => options.shortcuts.push(value.parse()?),
                _ => return Err(format!("unknown option {name}\n{USAGE}").into()),
            }
        }
        Ok(options)
    }
}

/// Reads a window id in the decimal form of `xdotool` or the hexadecimal form of `xwininfo`.
fn parse_window(text: &str) -> Result<u32, std::num::ParseIntError> {
    match text.strip_prefix("0x") {
        Some(digits) => u32::from_str_radix(digits, 16),
        None => text.parse(),
    }
}

/// What one run prints.
#[derive(Serialize)]
struct Report {
    mode: &'static str,
    window: u32,
    /// What each sample measures, in milliseconds.
    signal: &'static str,
    sent: usize,
    /// Inputs that the window never answered.
    lost: usize,
    summary: Summary,
    samples: Vec<f64>,
}

/// Sends one key at a time and measures the time until the first damage.
fn typing(seat: &Seat, watcher: &Watcher, options: &Options) -> Result<Report, Box<dyn Error>> {
    let count = options.count.unwrap_or(200);
    let keys: Vec<Shortcut> = ('a'..='z')
        .map(|letter| letter.to_string().parse())
        .collect::<Result<_, _>>()?;
    let mut samples = Vec::with_capacity(count);
    for key in keys.iter().cycle().take(count) {
        watcher.discard();
        let sent = Instant::now();
        seat.press(key)?;
        if let Some(first) = watcher.next_before(sent + options.gap) {
            samples.push(milliseconds(first - sent));
        }
        std::thread::sleep(options.gap.saturating_sub(sent.elapsed()));
    }
    Ok(report(
        "typing",
        "key to first damage",
        count,
        samples,
        watcher,
    ))
}

/// Turns the wheel at a steady rate and measures the time between drawn frames.
fn scrolling(seat: &Seat, watcher: &Watcher, options: &Options) -> Result<Report, Box<dyn Error>> {
    let steps = options.seconds * u64::from(options.rate);
    let step = Duration::from_secs(1) / options.rate;
    watcher.discard();
    let started = Instant::now();
    for index in 0..steps {
        let due = started + step * u32::try_from(index)?;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        seat.turn_wheel(options.up)?;
    }
    let damage = watcher.until(started + Duration::from_secs(options.seconds));
    let frames = frame_starts(&damage);
    // A page that reaches its end stops drawing, and the long pause after it would not be a slow frame.
    if let Some(last) = frames.last()
        && last.duration_since(started) + Duration::from_millis(500)
            < Duration::from_secs(options.seconds)
    {
        return Err(format!(
            "the window stopped drawing after {:?}: it reached the end of the page or ignores the wheel",
            last.duration_since(started)
        )
        .into());
    }
    let samples = intervals(&frames);
    let mut report = report(
        "scrolling",
        "time between frames",
        usize::try_from(steps)?,
        samples,
        watcher,
    );
    report.lost = 0;
    Ok(report)
}

/// Presses the shortcuts in turn and measures the time until the window stops drawing.
fn tab_switch(seat: &Seat, watcher: &Watcher, options: &Options) -> Result<Report, Box<dyn Error>> {
    if options.shortcuts.len() < 2 {
        return Err(format!("tab-switch needs at least two shortcuts\n{USAGE}").into());
    }
    let count = options.count.unwrap_or(40);
    let mut samples = Vec::with_capacity(count);
    for shortcut in options.shortcuts.iter().cycle().take(count) {
        watcher.discard();
        let sent = Instant::now();
        seat.press(shortcut)?;
        if let Some(last) = watcher.last_before_quiet(sent + ANSWER_LIMIT, options.quiet) {
            samples.push(milliseconds(last - sent));
        }
    }
    Ok(report(
        "tab-switch",
        "shortcut to last damage",
        count,
        samples,
        watcher,
    ))
}

fn report(
    mode: &'static str,
    signal: &'static str,
    sent: usize,
    samples: Vec<f64>,
    watcher: &Watcher,
) -> Report {
    Report {
        mode,
        window: watcher.window(),
        signal,
        sent,
        lost: sent.saturating_sub(samples.len()),
        summary: summarize(&samples),
        samples,
    }
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let mode = arguments.next().ok_or(USAGE)?;
    let options = Options::parse(arguments)?;
    let seat = Seat::connect()?;
    let window = match options.window {
        Some(window) => window,
        None => seat.largest_window()?,
    };
    if let Some((x, y)) = options.at {
        seat.point_at(window, x, y)?;
        if mode == "typing" || mode == "press" {
            seat.click()?;
            seat.focus_if_nobody_has(window)?;
        }
        if mode == "press" {
            // The window uses the keyboard only after it has handled the click and the focus.
            std::thread::sleep(SETTLE);
        }
    }
    match mode.as_str() {
        "close" => return seat.ask_to_close(window),
        "press" => {
            options
                .shortcuts
                .iter()
                .try_for_each(|key| seat.press(key))?;
            return seat.settle();
        }
        _ => {}
    }
    let watcher = Watcher::start(window)?;
    std::thread::sleep(SETTLE);
    let report = match mode.as_str() {
        "typing" => typing(&seat, &watcher, &options)?,
        "scrolling" => scrolling(&seat, &watcher, &options)?,
        "tab-switch" => tab_switch(&seat, &watcher, &options)?,
        _ => return Err(format!("unknown mode {mode}\n{USAGE}").into()),
    };
    println!("{}", serde_json::to_string(&report)?);
    if report.samples.is_empty() {
        return Err("the window never drew after an input".into());
    }
    Ok(())
}
