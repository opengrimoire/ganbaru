//! Bundled app sound effects played on a dedicated audio worker.

use rodio::{
    ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source,
    mixer::Mixer,
};
use std::io::Cursor;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TrySendError},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const APP_SOUND_COMMAND_QUEUE_LIMIT: usize = 32;
const APP_SOUND_PLAYER_QUEUE_LIMIT: usize = 8;
/// How late a queued sound may end before its device counts as stopped.
const APP_SOUND_STALL_GRACE: Duration = Duration::from_secs(3);
/// The assumed length of a sound that does not report one.
const APP_SOUND_MAX_LENGTH: Duration = Duration::from_secs(15);
const APP_SOUND_OUTPUT_SAMPLE_RATE_HZ: u32 = 48_000;
const APP_SOUND_OUTPUT_CHANNELS: u16 = 2;

/// A sound that ships with the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppSound {
    EventNotification,
    IdleAlert,
    FocusSessionFailedLongIdle,
    FocusEndingWarning,
    BreakStart,
    BreakFinished,
    EventFinished,
    PomodoroDayComplete,
    PomodoroWorkweekComplete,
}

impl AppSound {
    fn id(self) -> &'static str {
        match self {
            Self::EventNotification => "event-notification",
            Self::IdleAlert => "idle-alert",
            Self::FocusSessionFailedLongIdle => "focus-session-failed-long-idle",
            Self::FocusEndingWarning => "focus-ending-warning",
            Self::BreakStart => "break-start",
            Self::BreakFinished => "break-finished",
            Self::EventFinished => "event-finished",
            Self::PomodoroDayComplete => "pomodoro-day-complete",
            Self::PomodoroWorkweekComplete => "pomodoro-workweek-complete",
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::EventNotification => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/event-notification.wav"
            )),
            Self::IdleAlert => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/idle-alert.wav"
            )),
            Self::FocusSessionFailedLongIdle => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/focus-session-failed-long-idle.wav"
            )),
            Self::FocusEndingWarning => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/focus-ending-warning.wav"
            )),
            Self::BreakStart => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/break-start.wav"
            )),
            Self::BreakFinished => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/break-finished.wav"
            )),
            Self::EventFinished => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/event-finished.wav"
            )),
            Self::PomodoroDayComplete => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/pomodoro-day-complete.wav"
            )),
            Self::PomodoroWorkweekComplete => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/client/static/sfx/pomodoro-workweek-complete.wav"
            )),
        }
    }
}

/// Plays app sounds on a worker that starts with the first sound.
pub struct AppSoundState {
    controller: Mutex<Option<AppSoundController>>,
}

impl Default for AppSoundState {
    fn default() -> Self {
        Self {
            controller: Mutex::new(None),
        }
    }
}

impl AppSoundState {
    /// Queues `sound`. A full queue or a stopped worker drops it with a log line.
    pub fn play(&self, sound: AppSound) {
        self.handle().play(sound);
    }

    /// Reports actual source completion without sleeping on the audio worker or guessing asset lengths.
    /// The sound is refused when `is_current` no longer holds or `expires_at` passed once the
    /// worker reaches it.
    pub fn play_focus_completion(
        &self,
        sound: AppSound,
        is_current: impl Fn() -> bool + Send + 'static,
        expires_at: Instant,
    ) -> Result<oneshot::Receiver<Result<(), String>>, String> {
        let (reply, response) = oneshot::channel();
        self.handle()
            .sender
            .try_send(AppSoundMessage::FocusCompletion {
                sound,
                is_current: Box::new(is_current),
                expires_at,
                reply,
            })
            .map_err(|error| format!("Enqueue Focus completion audio: {error}"))?;
        Ok(response)
    }

    fn handle(&self) -> AppSoundHandle {
        let mut controller = self
            .controller
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if controller.is_none() {
            *controller = Some(AppSoundController::new());
        }
        controller
            .as_ref()
            .expect("app sound controller should exist")
            .handle()
    }
}

impl Drop for AppSoundState {
    fn drop(&mut self) {
        if let Ok(mut controller) = self.controller.lock() {
            controller.take();
        }
    }
}

#[derive(Clone)]
struct AppSoundHandle {
    sender: SyncSender<AppSoundMessage>,
}

impl AppSoundHandle {
    fn play(&self, sound: AppSound) {
        match self.sender.try_send(AppSoundMessage::Play(sound)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                eprintln!("Dropped app sound {} because the queue is full", sound.id());
            }
            Err(TrySendError::Disconnected(_)) => {
                eprintln!(
                    "Dropped app sound {} because the audio worker stopped",
                    sound.id()
                );
            }
        }
    }
}

struct AppSoundController {
    sender: Option<SyncSender<AppSoundMessage>>,
    worker: Option<JoinHandle<()>>,
}

impl AppSoundController {
    fn new() -> Self {
        let (sender, receiver) = mpsc::sync_channel(APP_SOUND_COMMAND_QUEUE_LIMIT);
        let worker = std::thread::Builder::new()
            .name("ganbaru-app-sounds".to_string())
            .spawn(move || app_sound_worker(receiver))
            .expect("failed to start app sound worker thread");
        Self {
            sender: Some(sender),
            worker: Some(worker),
        }
    }

    fn handle(&self) -> AppSoundHandle {
        AppSoundHandle {
            sender: self
                .sender
                .as_ref()
                .expect("app sound controller sender should exist")
                .clone(),
        }
    }
}

impl Drop for AppSoundController {
    fn drop(&mut self) {
        let shutdown_sent = self
            .sender
            .take()
            .map(|sender| {
                let sent = match sender.try_send(AppSoundMessage::Shutdown) {
                    Ok(()) => true,
                    Err(TrySendError::Full(_)) => false,
                    Err(TrySendError::Disconnected(_)) => true,
                };
                drop(sender);
                sent
            })
            .unwrap_or(true);

        if shutdown_sent {
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

enum AppSoundMessage {
    Play(AppSound),
    FocusCompletion {
        sound: AppSound,
        is_current: Box<dyn Fn() -> bool + Send>,
        expires_at: Instant,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Shutdown,
}

/// The mixer drops this source on completion, interruption, or output replacement.
struct CompletionSource<S: Source> {
    source: S,
    reply: Option<oneshot::Sender<Result<(), String>>>,
}

impl<S: Source> Iterator for CompletionSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.source.next();
        if sample.is_none()
            && let Some(reply) = self.reply.take()
        {
            let _ = reply.send(Ok(()));
        }
        sample
    }
}

impl<S: Source> Source for CompletionSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }
}

impl<S: Source> Drop for CompletionSource<S> {
    fn drop(&mut self) {
        if let Some(reply) = self.reply.take() {
            let result = if self.source.is_exhausted() {
                Ok(())
            } else {
                Err("Focus completion audio was interrupted".into())
            };
            let _ = reply.send(result);
        }
    }
}

/// The sounds waiting on one mixer, played one after another.
///
/// Sounds are replaced by swapping the player. `Player::clear` waits for the current sound without a time limit and leaves the player paused, which silences every later sound.
struct AppSoundQueue {
    mixer: Mixer,
    player: Player,
    /// When the last queued sound ends on a device that still plays.
    ends_by: Option<Instant>,
}

impl AppSoundQueue {
    fn new(mixer: &Mixer) -> Self {
        Self {
            mixer: mixer.clone(),
            player: Player::connect_new(mixer),
            ends_by: None,
        }
    }

    /// Reports a device that stopped taking samples without an error.
    fn is_stalled(&self, now: Instant) -> bool {
        !self.player.empty()
            && self
                .ends_by
                .is_some_and(|ends_by| now > ends_by + APP_SOUND_STALL_GRACE)
    }

    /// Plays a sound after the ones already queued, or instead of them when too many wait.
    fn append<S>(&mut self, source: S, now: Instant)
    where
        S: Source<Item = f32> + Send + 'static,
    {
        if self.player.len() >= APP_SOUND_PLAYER_QUEUE_LIMIT {
            self.discard();
        }
        let length = source.total_duration().unwrap_or(APP_SOUND_MAX_LENGTH);
        let starts_at = self.ends_by.map_or(now, |ends_by| ends_by.max(now));
        self.ends_by = Some(starts_at + length);
        self.player.append(source);
    }

    /// Plays a sound now and drops the queued ones.
    fn replace<S>(&mut self, source: S, now: Instant)
    where
        S: Source<Item = f32> + Send + 'static,
    {
        self.discard();
        self.append(source, now);
    }

    fn discard(&mut self) {
        self.player = Player::connect_new(&self.mixer);
        self.ends_by = None;
    }
}

struct AppSoundOutput {
    _sink: MixerDeviceSink,
    queue: AppSoundQueue,
    stream_failed: Arc<AtomicBool>,
}

impl AppSoundOutput {
    fn open() -> Result<Self, String> {
        let stream_failed = Arc::new(AtomicBool::new(false));
        let stream_failed_for_callback = stream_failed.clone();
        let mut sink = DeviceSinkBuilder::from_default_device()
            .map(|builder| {
                builder
                    .with_sample_rate(nonzero_sample_rate(APP_SOUND_OUTPUT_SAMPLE_RATE_HZ))
                    .with_channels(nonzero_channels(APP_SOUND_OUTPUT_CHANNELS))
                    .with_error_callback(move |e| {
                        stream_failed_for_callback.store(true, Ordering::Release);
                        eprintln!("App sound audio output error: {e}");
                    })
            })
            .and_then(|builder| builder.open_sink_or_fallback())
            .map_err(|e| format!("open audio output for app sounds: {e}"))?;
        sink.log_on_drop(false);
        let queue = AppSoundQueue::new(sink.mixer());
        Ok(Self {
            _sink: sink,
            queue,
            stream_failed,
        })
    }

    fn should_reopen(&self, now: Instant) -> bool {
        self.stream_failed.load(Ordering::Acquire) || self.queue.is_stalled(now)
    }
}

fn app_sound_worker(receiver: Receiver<AppSoundMessage>) {
    let mut output: Option<AppSoundOutput> = None;
    while let Ok(message) = receiver.recv() {
        match message {
            AppSoundMessage::Play(sound) => {
                if let Err(e) = queue_app_sound(&mut output, sound) {
                    output = None;
                    eprintln!("Failed to play app sound: {e}");
                }
            }
            AppSoundMessage::FocusCompletion {
                sound,
                is_current,
                expires_at,
                reply,
            } => {
                let now = Instant::now();
                let is_current = now < expires_at && is_current();
                let prepared = if is_current {
                    decode_app_sound(sound)
                        .and_then(|source| Ok((source, ready_output(&mut output, now)?)))
                } else {
                    Err("Focus completion audio was superseded or expired".into())
                };
                match prepared {
                    // Completion replaces queued reminders instead of waiting behind them.
                    Ok((source, output)) => output.queue.replace(
                        CompletionSource {
                            source,
                            reply: Some(reply),
                        },
                        now,
                    ),
                    Err(error) => {
                        eprintln!("Focus completion audio: {error}");
                        let _ = reply.send(Err(error));
                    }
                }
            }
            AppSoundMessage::Shutdown => break,
        }
    }
}

fn queue_app_sound(output: &mut Option<AppSoundOutput>, sound: AppSound) -> Result<(), String> {
    let now = Instant::now();
    let source = decode_app_sound(sound)?;
    ready_output(output, now)?.queue.append(source, now);
    Ok(())
}

/// Returns the open output, or opens a new one when there is none or it stopped playing.
fn ready_output(
    output: &mut Option<AppSoundOutput>,
    now: Instant,
) -> Result<&mut AppSoundOutput, String> {
    if output
        .as_ref()
        .is_some_and(|output| output.should_reopen(now))
    {
        eprintln!("Reopening the app sound output because it stopped playing");
        *output = None;
    }
    match output {
        Some(output) => Ok(output),
        None => Ok(output.insert(AppSoundOutput::open()?)),
    }
}

fn decode_app_sound(sound: AppSound) -> Result<Decoder<Cursor<&'static [u8]>>, String> {
    Decoder::try_from(Cursor::new(sound.bytes()))
        .map_err(|e| format!("decode app sound {}: {e}", sound.id()))
}

fn nonzero_sample_rate(value: u32) -> SampleRate {
    SampleRate::new(value).expect("sample rate must be greater than zero")
}

fn nonzero_channels(value: u16) -> ChannelCount {
    ChannelCount::new(value).expect("channel count must be greater than zero")
}

#[cfg(test)]
mod completion_tests {
    use super::*;

    fn source() -> (
        CompletionSource<rodio::buffer::SamplesBuffer>,
        oneshot::Receiver<Result<(), String>>,
    ) {
        let (reply, response) = oneshot::channel();
        (
            CompletionSource {
                source: rodio::buffer::SamplesBuffer::new(
                    nonzero_channels(1),
                    nonzero_sample_rate(2),
                    vec![0.0, 0.5],
                ),
                reply: Some(reply),
            },
            response,
        )
    }

    #[test]
    fn completion_audio_signals_actual_exhaustion_once_and_preserves_source_metadata() {
        let (mut source, mut response) = source();
        assert_eq!(source.total_duration(), Some(Duration::from_secs(1)));
        assert_eq!(source.channels().get(), 1);
        assert_eq!(source.sample_rate().get(), 2);
        assert_eq!(source.next(), Some(0.0));
        assert!(matches!(
            response.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        assert_eq!(source.next(), Some(0.5));
        assert_eq!(source.next(), None);
        assert_eq!(response.try_recv(), Ok(Ok(())));
        assert_eq!(source.next(), None);
    }

    #[test]
    fn output_replacement_reports_interruption_instead_of_leaving_music_silent() {
        let (mut source, mut response) = source();
        source.next();
        drop(source);
        assert!(
            response
                .try_recv()
                .unwrap()
                .unwrap_err()
                .contains("interrupted")
        );
    }

    fn tone(level: f32) -> rodio::buffer::SamplesBuffer {
        rodio::buffer::SamplesBuffer::new(
            nonzero_channels(1),
            nonzero_sample_rate(1_000),
            vec![level; 100],
        )
    }

    fn queue_and_device() -> (AppSoundQueue, rodio::mixer::MixerSource) {
        let (mixer, device) = rodio::mixer::mixer(nonzero_channels(1), nonzero_sample_rate(1_000));
        (AppSoundQueue::new(&mixer), device)
    }

    fn loudest(device: &mut rodio::mixer::MixerSource, samples: usize) -> f32 {
        device.take(samples).fold(0.0, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn sounds_after_a_completion_still_play() {
        let (mut queue, mut device) = queue_and_device();
        let now = Instant::now();
        let (reply, mut response) = oneshot::channel();
        queue.append(tone(0.25), now);
        queue.replace(
            CompletionSource {
                source: tone(0.5),
                reply: Some(reply),
            },
            now,
        );
        assert!(loudest(&mut device, 1_000) >= 0.5);
        assert_eq!(response.try_recv(), Ok(Ok(())));

        queue.append(tone(0.75), now + Duration::from_secs(60));
        assert!(loudest(&mut device, 1_000) >= 0.75);
        assert!(queue.player.empty());
    }

    #[test]
    fn replacing_sounds_never_waits_for_a_device_that_stopped() {
        let (mut queue, _device) = queue_and_device();
        let now = Instant::now();
        queue.append(tone(0.25), now);
        queue.replace(tone(0.5), now);
        assert_eq!(queue.player.len(), 1);
    }

    #[test]
    fn a_full_queue_plays_the_newest_sound() {
        let (mut queue, mut device) = queue_and_device();
        let now = Instant::now();
        for _ in 0..APP_SOUND_PLAYER_QUEUE_LIMIT {
            queue.append(tone(0.25), now);
        }
        queue.append(tone(0.75), now);
        assert_eq!(queue.player.len(), 1);
        assert!(loudest(&mut device, 1_000) >= 0.75);
    }

    #[test]
    fn a_queue_that_outlives_its_sounds_is_stalled() {
        let (mut queue, mut device) = queue_and_device();
        let now = Instant::now();
        let late = now + APP_SOUND_STALL_GRACE + Duration::from_secs(1);
        assert!(!queue.is_stalled(late));
        queue.append(tone(0.25), now);
        assert!(!queue.is_stalled(now));
        assert!(queue.is_stalled(late));
        loudest(&mut device, 1_000);
        assert!(!queue.is_stalled(late));
    }
}
