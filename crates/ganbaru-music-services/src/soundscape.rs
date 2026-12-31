use std::{
    hash::{BuildHasher, RandomState},
    path::Path,
    sync::{Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use ganbaru_music_library::{MusicBundledRecording, soundscapes::MAX_SOUNDSCAPE_LAYERS};
pub use ganbaru_soundscape_synthesis::LayerKind;
use ganbaru_soundscape_synthesis::{DEFAULT_PAUSE_SECONDS, PAUSE_SECONDS};
use layer_sources::{
    Dial, GeneratedSource, LocalFile, LoopMedia, StreamingLoopSource, VariedSource,
    generated_sample_rate,
};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source, mixer::Mixer};
use serde::{Deserialize, Serialize};

mod layer_sources;
mod recordings;

const RAMP_MILLIS: u64 = 40;
const RAMP_STEPS: u64 = 8;
/// How long a freshly started soundscape takes to rise from silence, so choosing one does not start abruptly.
/// Layer changes in a playing mix glide over the same time, so linear fades in and out keep the sum steady.
const START_FADE: Duration = Duration::from_millis(2_500);
/// How often the engine worker moves gliding layer volumes.
const GLIDE_TICK: Duration = Duration::from_millis(20);
/// Longest a command waits for the engine worker before reporting the engine unavailable.
const ENGINE_REPLY_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a playing soundscape waits before reopening an output the system took away, so a
/// route change such as plugging in headphones can settle on its new device first.
const OUTPUT_REOPEN_DELAY: Duration = Duration::from_millis(500);

/// One preset to play: its first sound, the remaining sounds, and the preset level.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundscapeStartRequest {
    pub source_id: String,
    pub generated_kind: Option<LayerKind>,
    /// Recording that ships inside the app.
    #[serde(default)]
    pub bundled_identity: Option<MusicBundledRecording>,
    pub local_path: Option<String>,
    /// Share of the preset level this sound plays at, from 0 to 1.
    pub level: f64,
    /// How much the level varies on its own while it plays, from 0 to 1.
    #[serde(default)]
    pub variation: f64,
    /// Seconds that a sound which comes now and then rests on average.
    #[serde(default = "default_pause_seconds")]
    pub pause_seconds: f64,
    #[serde(default)]
    pub extra_sources: Vec<SoundscapeLayer>,
    /// Multiplier of the Music volume setting, from 0 to 2.
    pub preset_level: f64,
    /// Changes a playing mix in place: layers that keep playing stay audible, new ones fade in, and dropped ones
    /// fade out. Without output to change, the request starts from silence as usual.
    #[serde(default)]
    pub keep_playing_layers: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundscapeLayer {
    pub source_id: String,
    pub generated_kind: Option<LayerKind>,
    /// Recording that ships inside the app.
    #[serde(default)]
    pub bundled_identity: Option<MusicBundledRecording>,
    pub local_path: Option<String>,
    /// Share of the preset level this sound plays at, from 0 to 1.
    pub level: f64,
    /// How much the level varies on its own while it plays, from 0 to 1.
    #[serde(default)]
    pub variation: f64,
    /// Seconds that a sound which comes now and then rests on average.
    #[serde(default = "default_pause_seconds")]
    pub pause_seconds: f64,
}

/// Where the audio of one layer comes from.
#[derive(Debug, Eq, PartialEq)]
enum LayerSound<'a> {
    Generated(LayerKind),
    Recording(MusicBundledRecording),
    File(&'a str),
}

impl SoundscapeLayer {
    /// The one source that the layer names.
    fn sound(&self) -> Result<LayerSound<'_>, SoundscapeError> {
        match (
            self.generated_kind,
            self.bundled_identity,
            self.local_path.as_deref(),
        ) {
            (Some(kind), None, None) => Ok(LayerSound::Generated(kind)),
            (None, Some(recording), None) => Ok(LayerSound::Recording(recording)),
            (None, None, Some(path)) => Ok(LayerSound::File(path)),
            _ => Err(SoundscapeError::validation(
                "Choose one generated sound, recording, or local sound.",
            )),
        }
    }
}

fn default_pause_seconds() -> f64 {
    f64::from(DEFAULT_PAUSE_SECONDS)
}

/// The adjustable part of a playing layer.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundscapeLayerLevel {
    /// Share of the preset level the layer plays at, from 0 to 1.
    pub level: f64,
    /// How much the level varies on its own while it plays, from 0 to 1.
    pub variation: f64,
    /// Seconds that a sound which comes now and then rests on average.
    pub pause_seconds: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoundscapeStatus {
    Idle,
    Playing,
    Paused,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundscapeSnapshot {
    pub status: SoundscapeStatus,
    pub source_id: Option<String>,
    pub error_code: Option<String>,
}

impl Default for SoundscapeSnapshot {
    fn default() -> Self {
        Self {
            status: SoundscapeStatus::Idle,
            source_id: None,
            error_code: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundscapeError {
    code: String,
    message: String,
}

impl SoundscapeError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self {
            code: "validation".into(),
            message: message.into(),
        }
    }

    fn audio_device() -> Self {
        Self {
            code: "audio-device".into(),
            message: "The soundscape output is unavailable.".into(),
        }
    }

    fn local_file() -> Self {
        Self {
            code: "local-file".into(),
            message: "The selected background audio file is unavailable or unsupported.".into(),
        }
    }

    pub fn backend() -> Self {
        Self {
            code: "backend".into(),
            message: "The soundscape engine is unavailable.".into(),
        }
    }
}

/// Tells the engine worker that the output it opened as `generation` was lost, for example when
/// the audio route changed or the system invalidated the stream.
#[derive(Clone)]
struct OutputLossNotice {
    sender: Option<mpsc::Sender<EngineMessage>>,
    generation: u64,
}

impl OutputLossNotice {
    fn report(&self, error: &rodio::cpal::StreamError) {
        match error {
            rodio::cpal::StreamError::DeviceNotAvailable
            | rodio::cpal::StreamError::StreamInvalidated => {
                if let Some(sender) = &self.sender {
                    let _ = sender.send(EngineMessage::OutputLost(self.generation));
                }
            }
            rodio::cpal::StreamError::BufferUnderrun => {}
            error => eprintln!("soundscape output: {error}"),
        }
    }
}

/// One layer on the output.
struct PlayingLayer {
    source_id: String,
    player: Player,
    dials: LayerDials,
}

/// The settings that a playing layer follows without a restart.
#[derive(Clone)]
struct LayerDials {
    variation: Dial,
    pause: Dial,
}

impl LayerDials {
    fn new(variation: f64, pause_seconds: f64) -> Self {
        Self {
            variation: Dial::new(variation),
            pause: Dial::new(pause_seconds),
        }
    }

    fn set(&self, variation: f64, pause_seconds: f64) {
        self.variation.set(variation);
        self.pause.set(pause_seconds);
    }
}

struct ActiveOutput {
    sink: MixerDeviceSink,
    /// Generation the engine gave this output, matched against later loss reports.
    generation: u64,
    /// The layers in play order.
    layers: Vec<PlayingLayer>,
}

impl PlayingLayer {
    fn volume(&self) -> f32 {
        self.player.volume()
    }
}

impl ActiveOutput {
    fn open(
        request: &SoundscapeStartRequest,
        guard: Option<&OutputGuard>,
        notice: &OutputLossNotice,
    ) -> Result<Self, SoundscapeError> {
        check_output_guard(guard)?;
        let sample_rate = if let Some(path) = request.local_path.as_deref() {
            StreamingLoopSource::open(LocalFile::new(path))?.sample_rate()
        } else {
            generated_sample_rate()
        };
        let mut sink = DeviceSinkBuilder::from_default_device()
            .map(|builder| {
                let notice = notice.clone();
                builder
                    .with_sample_rate(sample_rate)
                    .with_error_callback(move |error| notice.report(&error))
            })
            .and_then(|builder| builder.open_sink_or_fallback())
            .map_err(|_| SoundscapeError::audio_device())?;
        sink.log_on_drop(false);
        let layers = request_layers(request)
            .into_iter()
            .map(|layer| playing_layer(sink.mixer(), layer))
            .collect::<Result<Vec<_>, _>>()?;
        check_output_guard(guard)?;
        Ok(Self {
            sink,
            generation: notice.generation,
            layers,
        })
    }

    /// Moves to the request's layers in place. Layers that keep playing only take their new settings, new
    /// layers start at their target and rise through their source fade, and the players of dropped layers are
    /// returned so they can fade out. Nothing changes when a new layer cannot open.
    fn change_layers(
        &mut self,
        request: &SoundscapeStartRequest,
        targets: &[f32],
    ) -> Result<Vec<Player>, SoundscapeError> {
        let layers = request_layers(request);
        let plan = {
            let playing = self.layers.iter().map(|layer| layer.source_id.as_str());
            let next = layers.iter().map(|layer| layer.source_id.as_str());
            reuse_plan(&playing.collect::<Vec<_>>(), next)
        };
        let settings = layers
            .iter()
            .map(|layer| (layer.variation, layer.pause_seconds))
            .collect::<Vec<_>>();
        let mut fresh = Vec::new();
        for ((layer, reuse), target) in layers.into_iter().zip(&plan).zip(targets) {
            if reuse.is_none() {
                let layer = playing_layer(self.sink.mixer(), layer)?;
                layer.player.set_volume(*target);
                fresh.push(layer);
            }
        }
        let mut fresh = fresh.into_iter();
        let mut previous = std::mem::take(&mut self.layers)
            .into_iter()
            .map(Some)
            .collect::<Vec<_>>();
        for (reuse, (variation, pause_seconds)) in plan.iter().zip(settings) {
            let layer = match reuse {
                Some(index) => previous[*index].take(),
                None => fresh.next(),
            };
            if let Some(layer) = layer {
                layer.dials.set(variation, pause_seconds);
                self.layers.push(layer);
            }
        }
        Ok(previous
            .into_iter()
            .flatten()
            .map(|layer| layer.player)
            .collect())
    }

    fn stop(self) {
        ramp_layers(&self.layers, &vec![0.0; self.layers.len()]);
        for layer in &self.layers {
            layer.player.stop();
        }
    }
}

/// Layer volumes moving to their targets after the playing mix changed, advanced by the engine worker.
struct VolumeGlide {
    started: Instant,
    /// Volume of each playing layer when the glide began, in play order.
    from: Vec<f32>,
    /// Players of dropped layers with the volume they fade out from; they stop when the glide ends.
    retiring: Vec<(Player, f32)>,
}

#[derive(Default)]
struct EngineCore {
    output: Option<ActiveOutput>,
    last_request: Option<SoundscapeStartRequest>,
    snapshot: SoundscapeSnapshot,
    /// Music volume setting, or zero while muted; silent until the Music session reports it.
    master: f64,
    glide: Option<VolumeGlide>,
    /// Whether a Music pause paused the soundscape, so resuming Music resumes it too. Any other
    /// playback choice clears it.
    paused_by_music: bool,
    /// Channel the worker hears output loss on; each opened output reports through a clone.
    loss_sender: Option<mpsc::Sender<EngineMessage>>,
    /// Generation given to the most recently opened output.
    output_generation: u64,
    /// When a playing soundscape whose output was lost opens a new one.
    reopen_at: Option<Instant>,
    /// Receives each change of playback status, for platform playback services.
    status_observer: Option<StatusObserver>,
    /// Status last given to the observer.
    observed_status: Option<SoundscapeStatus>,
}

impl EngineCore {
    fn handle(&mut self, command: EngineCommand) -> Result<SoundscapeSnapshot, SoundscapeError> {
        match command {
            EngineCommand::Automatic(request, guard) => {
                check_output_guard(Some(&guard))?;
                self.paused_by_music = false;
                match request {
                    Some(request) => self.start(request, Some(&guard)),
                    None => Ok(self.pause()),
                }
            }
            EngineCommand::ResumeGuarded(guard) => {
                check_output_guard(Some(&guard))?;
                self.paused_by_music = false;
                self.resume(Some(&guard))
            }
            EngineCommand::RecoverGuarded(guard) => {
                // Output paused with Music waits for Music instead of restarting after an interruption.
                if self.paused_by_music {
                    return Ok(self.snapshot.clone());
                }
                check_output_guard(Some(&guard))?;
                self.recover(Some(&guard))
            }
            EngineCommand::PauseWithMusic => Ok(self.pause_with_music()),
            EngineCommand::ResumeWithMusic(guard) => self.resume_with_music(guard),
            EngineCommand::Pause => {
                self.paused_by_music = false;
                Ok(self.pause())
            }
            EngineCommand::Stop => {
                self.paused_by_music = false;
                Ok(self.stop())
            }
            EngineCommand::SetPresetLevel(level) => self.set_preset_level(level),
            EngineCommand::SetMaster(master) => Ok(self.set_master(master)),
            EngineCommand::SetLevels(levels) => self.set_levels(&levels),
            EngineCommand::Snapshot => Ok(self.snapshot.clone()),
        }
    }

    fn start(
        &mut self,
        request: SoundscapeStartRequest,
        guard: Option<&OutputGuard>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        check_output_guard(guard)?;
        validate_request(&request)?;
        for path in std::iter::once(request.local_path.as_deref())
            .chain(
                request
                    .extra_sources
                    .iter()
                    .map(|layer| layer.local_path.as_deref()),
            )
            .flatten()
        {
            StreamingLoopSource::open(LocalFile::new(path))?;
        }
        check_output_guard(guard)?;
        if request.keep_playing_layers
            && self.snapshot.status == SoundscapeStatus::Playing
            && self.output.is_some()
        {
            return self.change_layers(request);
        }
        self.output_generation = self.output_generation.wrapping_add(1);
        let notice = OutputLossNotice {
            sender: self.loss_sender.clone(),
            generation: self.output_generation,
        };
        self.replace_output(request, guard, |request, guard| {
            ActiveOutput::open(request, guard, &notice)
        })
    }

    /// Replaces the output with a newly opened one for the request. When opening fails, the
    /// earlier mix stops too, so an error is never reported over audible output, and the
    /// request stays as the one a later recovery retries.
    fn replace_output<O>(
        &mut self,
        request: SoundscapeStartRequest,
        guard: Option<&OutputGuard>,
        open: O,
    ) -> Result<SoundscapeSnapshot, SoundscapeError>
    where
        O: FnOnce(
            &SoundscapeStartRequest,
            Option<&OutputGuard>,
        ) -> Result<ActiveOutput, SoundscapeError>,
    {
        self.reopen_at = None;
        match open(&request, guard) {
            Ok(output) => {
                check_output_guard(guard)?;
                self.stop_output();
                if let Err(error) = check_output_guard(guard) {
                    self.snapshot.status = SoundscapeStatus::Idle;
                    return Err(error);
                }
                ramp_layers(&output.layers, &layer_targets(&request, self.master));
                self.output = Some(output);
                self.last_request = Some(request.clone());
                self.snapshot = SoundscapeSnapshot {
                    status: SoundscapeStatus::Playing,
                    source_id: Some(request.source_id),
                    error_code: None,
                };
                Ok(self.snapshot.clone())
            }
            Err(error) => {
                self.stop_output();
                self.snapshot = SoundscapeSnapshot {
                    status: SoundscapeStatus::Error,
                    source_id: Some(request.source_id.clone()),
                    error_code: Some(error.code.clone()),
                };
                self.last_request = Some(request);
                Err(error)
            }
        }
    }

    /// Changes the playing mix to the request's layers without restarting the layers it keeps.
    fn change_layers(
        &mut self,
        request: SoundscapeStartRequest,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        let Some(output) = self.output.as_mut() else {
            return Err(SoundscapeError::backend());
        };
        let targets = layer_targets(&request, self.master);
        let dropped = match output.change_layers(&request, &targets) {
            Ok(dropped) => dropped,
            Err(error) => {
                self.snapshot.error_code = Some(error.code.clone());
                return Err(error);
            }
        };
        // Layers still fading out from an earlier change continue from where they are now.
        let retiring = self
            .glide
            .take()
            .into_iter()
            .flat_map(|glide| glide.retiring.into_iter().map(|(player, _)| player))
            .chain(dropped)
            .map(|player| {
                let volume = player.volume();
                (player, volume)
            })
            .collect();
        self.glide = Some(VolumeGlide {
            started: Instant::now(),
            from: output.layers.iter().map(PlayingLayer::volume).collect(),
            retiring,
        });
        self.snapshot.source_id = Some(request.source_id.clone());
        self.snapshot.error_code = None;
        self.last_request = Some(request);
        Ok(self.snapshot.clone())
    }

    /// Moves gliding layers toward their current targets, and stops dropped layers once the glide ends.
    fn advance_glide(&mut self, now: Instant) {
        let Some(glide) = self.glide.as_ref() else {
            return;
        };
        let progress = glide_progress(now.saturating_duration_since(glide.started));
        if let (Some(output), Some(request)) = (self.output.as_ref(), self.last_request.as_ref()) {
            let targets = layer_targets(request, self.master);
            for ((layer, from), target) in output.layers.iter().zip(&glide.from).zip(targets) {
                layer
                    .player
                    .set_volume(ramp_between(*from, target, progress));
            }
        }
        for (player, from) in &glide.retiring {
            player.set_volume(ramp_between(*from, 0.0, progress));
        }
        if progress >= 1.0 {
            self.finish_glide();
        }
    }

    /// Ends a glide early, stopping the layers that were fading out.
    fn finish_glide(&mut self) {
        if let Some(glide) = self.glide.take() {
            for (player, _) in glide.retiring {
                player.stop();
            }
        }
    }

    /// How long the worker may wait for a command before moving the glide or reopening a lost output.
    fn next_wake(&self, now: Instant) -> Option<Duration> {
        let reopen = self.reopen_at.map(|at| at.saturating_duration_since(now));
        let glide = self.glide.as_ref().map(|_| GLIDE_TICK);
        match (glide, reopen) {
            (Some(glide), Some(reopen)) => Some(glide.min(reopen)),
            (glide, reopen) => glide.or(reopen),
        }
    }

    /// Drops an output the system took away. A playing soundscape opens a new one shortly after;
    /// a paused one opens it when it resumes. Reports about earlier outputs are ignored.
    fn output_lost(&mut self, generation: u64, now: Instant) {
        if self.output.as_ref().map(|output| output.generation) != Some(generation) {
            return;
        }
        self.stop_output();
        if self.snapshot.status == SoundscapeStatus::Playing {
            self.reopen_at = Some(now + OUTPUT_REOPEN_DELAY);
        }
    }

    /// Opens a new output for a playing soundscape once its reopen delay has passed. A failure
    /// leaves the error in the snapshot for a later recovery.
    fn reopen_lost_output(&mut self, now: Instant) {
        if !self.reopen_at.is_some_and(|at| now >= at) {
            return;
        }
        self.reopen_at = None;
        if self.snapshot.status == SoundscapeStatus::Playing && self.output.is_none() {
            let _ = self.recover(None);
        }
    }

    /// Gives the observer the current status when it changed since the last report.
    fn report_status(&mut self) {
        let status = self.snapshot.status;
        if self.observed_status == Some(status) {
            return;
        }
        if let Some(observer) = &self.status_observer {
            observer(status);
            self.observed_status = Some(status);
        }
    }

    fn pause(&mut self) -> SoundscapeSnapshot {
        self.finish_glide();
        if let Some(output) = self.output.as_ref() {
            ramp_layers(&output.layers, &vec![0.0; output.layers.len()]);
            for layer in &output.layers {
                layer.player.pause();
            }
        }
        // A playing soundscape waiting to reopen a lost output pauses without one.
        if self.output.is_some() || self.reopen_at.take().is_some() {
            self.snapshot.status = SoundscapeStatus::Paused;
        }
        self.snapshot.clone()
    }

    fn resume(
        &mut self,
        guard: Option<&OutputGuard>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        check_output_guard(guard)?;
        if let Some(output) = self.output.as_ref() {
            for layer in &output.layers {
                layer.player.play();
            }
            if let Some(request) = self.last_request.as_ref() {
                ramp_layers(&output.layers, &layer_targets(request, self.master));
            }
            self.snapshot.status = SoundscapeStatus::Playing;
            self.snapshot.error_code = None;
            return Ok(self.snapshot.clone());
        }
        self.recover(guard)
    }

    /// Pauses playing output because Music paused; output that is already paused stays as it is.
    fn pause_with_music(&mut self) -> SoundscapeSnapshot {
        if self.snapshot.status != SoundscapeStatus::Playing {
            return self.snapshot.clone();
        }
        let snapshot = self.pause();
        self.paused_by_music = snapshot.status == SoundscapeStatus::Paused;
        snapshot
    }

    /// Resumes output only when a Music pause paused it, never one the listener paused.
    fn resume_with_music(
        &mut self,
        guard: OutputGuard,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        if !self.paused_by_music || self.snapshot.status != SoundscapeStatus::Paused {
            return Ok(self.snapshot.clone());
        }
        check_output_guard(Some(&guard))?;
        self.paused_by_music = false;
        self.resume(Some(&guard))
    }

    fn stop(&mut self) -> SoundscapeSnapshot {
        self.stop_output();
        self.reopen_at = None;
        self.last_request = None;
        self.snapshot = SoundscapeSnapshot::default();
        self.snapshot.clone()
    }

    fn set_preset_level(&mut self, level: f64) -> Result<SoundscapeSnapshot, SoundscapeError> {
        if !valid_preset_level(level) {
            return Err(SoundscapeError::validation(
                "The preset level must be between zero and two.",
            ));
        }
        if let Some(request) = self.last_request.as_mut() {
            request.preset_level = level;
        }
        self.apply_levels();
        Ok(self.snapshot.clone())
    }

    /// Follows the Music volume setting; invalid values are ignored because nobody awaits this command.
    fn set_master(&mut self, master: f64) -> SoundscapeSnapshot {
        if master.is_finite() {
            self.master = master.clamp(0.0, 1.0);
            self.apply_levels();
        }
        self.snapshot.clone()
    }

    fn set_levels(
        &mut self,
        levels: &[SoundscapeLayerLevel],
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        if levels.is_empty()
            || levels.len() > MAX_SOUNDSCAPE_LAYERS
            || levels.iter().any(|layer| {
                !valid_share(layer.level)
                    || !valid_share(layer.variation)
                    || !valid_pause(layer.pause_seconds)
            })
        {
            return Err(SoundscapeError::validation("Invalid soundscape levels."));
        }
        if let Some(request) = self.last_request.as_mut() {
            if levels.len() != 1 + request.extra_sources.len() {
                return Err(SoundscapeError::validation("Soundscape selection changed."));
            }
            request.level = levels[0].level;
            request.variation = levels[0].variation;
            request.pause_seconds = levels[0].pause_seconds;
            for (layer, chosen) in request.extra_sources.iter_mut().zip(&levels[1..]) {
                layer.level = chosen.level;
                layer.variation = chosen.variation;
                layer.pause_seconds = chosen.pause_seconds;
            }
            if let Some(output) = self.output.as_ref() {
                for (layer, chosen) in output.layers.iter().zip(levels) {
                    layer.dials.set(chosen.variation, chosen.pause_seconds);
                }
            }
        }
        self.apply_levels();
        Ok(self.snapshot.clone())
    }

    /// Moves playing layers to their current targets without a ramp, for continuous slider changes. A running glide
    /// keeps going toward the new targets instead.
    fn apply_levels(&mut self) {
        if self.snapshot.status != SoundscapeStatus::Playing {
            return;
        }
        if self.glide.is_some() {
            self.advance_glide(Instant::now());
            return;
        }
        if let (Some(output), Some(request)) = (self.output.as_ref(), self.last_request.as_ref()) {
            set_layer_volumes(&output.layers, &layer_targets(request, self.master));
        }
    }

    fn recover(
        &mut self,
        guard: Option<&OutputGuard>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        let mut request = self
            .last_request
            .clone()
            .ok_or_else(SoundscapeError::backend)?;
        request.keep_playing_layers = false;
        self.start(request, guard)
    }

    fn stop_output(&mut self) {
        self.finish_glide();
        if let Some(output) = self.output.take() {
            output.stop();
        }
    }
}

enum EngineCommand {
    Automatic(Option<SoundscapeStartRequest>, OutputGuard),
    Pause,
    ResumeGuarded(OutputGuard),
    Stop,
    SetPresetLevel(f64),
    /// Music volume setting pushed by the Music session; no caller waits for the reply.
    SetMaster(f64),
    SetLevels(Vec<SoundscapeLayerLevel>),
    RecoverGuarded(OutputGuard),
    /// Music paused; pushed by the Music session, which never waits for the reply.
    PauseWithMusic,
    /// Music resumed; pushed by the Music session, which never waits for the reply.
    ResumeWithMusic(OutputGuard),
    Snapshot,
}

enum EngineMessage {
    Command(
        EngineCommand,
        mpsc::Sender<Result<SoundscapeSnapshot, SoundscapeError>>,
    ),
    /// The output opened as this generation was lost.
    OutputLost(u64),
    /// Installs the observer of playback status changes.
    #[cfg(target_os = "android")]
    ObserveStatus(StatusObserver),
    Shutdown,
}

/// Receives each change of soundscape playback status on the engine worker. It must not block.
pub type StatusObserver = Box<dyn Fn(SoundscapeStatus) + Send>;

struct EngineController {
    sender: mpsc::Sender<EngineMessage>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl EngineController {
    fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        // The worker keeps a sender for output loss reports, so it ends on Shutdown, which Drop sends.
        let loss_sender = sender.clone();
        let worker = thread::Builder::new()
            .name("ganbaru-soundscape".into())
            .spawn(move || {
                let mut core = EngineCore {
                    loss_sender: Some(loss_sender),
                    ..EngineCore::default()
                };
                loop {
                    // A running glide or a pending reopen wakes the worker; otherwise it sleeps until a message arrives.
                    let message = match core.next_wake(Instant::now()) {
                        Some(tick) => match receiver.recv_timeout(tick) {
                            Ok(message) => Some(message),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        },
                        None => match receiver.recv() {
                            Ok(message) => Some(message),
                            Err(_) => break,
                        },
                    };
                    match message {
                        Some(EngineMessage::Command(command, reply)) => {
                            let _ = reply.send(core.handle(command));
                        }
                        Some(EngineMessage::OutputLost(generation)) => {
                            core.output_lost(generation, Instant::now());
                        }
                        #[cfg(target_os = "android")]
                        Some(EngineMessage::ObserveStatus(observer)) => {
                            core.status_observer = Some(observer);
                            core.observed_status = None;
                        }
                        Some(EngineMessage::Shutdown) => {
                            core.stop_output();
                            break;
                        }
                        None => {}
                    }
                    let now = Instant::now();
                    core.advance_glide(now);
                    core.reopen_lost_output(now);
                    core.report_status();
                }
            })
            .expect("failed to start soundscape worker");
        Self {
            sender,
            worker: Mutex::new(Some(worker)),
        }
    }

    fn dispatch(&self, command: EngineCommand) -> Result<SoundscapeSnapshot, SoundscapeError> {
        let (reply, receiver) = mpsc::channel();
        self.sender
            .send(EngineMessage::Command(command, reply))
            .map_err(|_| SoundscapeError::backend())?;
        await_reply(&receiver, ENGINE_REPLY_TIMEOUT)
    }

    /// Installs the observer of playback status changes; it first hears the current status.
    #[cfg(target_os = "android")]
    fn observe_status(&self, observer: StatusObserver) {
        let _ = self.sender.send(EngineMessage::ObserveStatus(observer));
    }

    /// Queues a command without waiting, for callers that must never block on audio work.
    fn notify(&self, command: EngineCommand) {
        let (reply, _receiver) = mpsc::channel();
        let _ = self.sender.send(EngineMessage::Command(command, reply));
    }
}

/// Waits a bounded time for the worker, which may be stuck on a slow file or audio device.
fn await_reply(
    receiver: &mpsc::Receiver<Result<SoundscapeSnapshot, SoundscapeError>>,
    timeout: Duration,
) -> Result<SoundscapeSnapshot, SoundscapeError> {
    receiver
        .recv_timeout(timeout)
        .map_err(|_| SoundscapeError::backend())?
}

impl Default for EngineController {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for EngineController {
    fn drop(&mut self) {
        let _ = self.sender.send(EngineMessage::Shutdown);
        if let Ok(mut worker) = self.worker.lock() {
            if let Some(worker) = worker.take() {
                let _ = worker.join();
            }
        }
    }
}

/// Whether a playback order is still wanted, checked right before output becomes audible.
pub type OutputGuard = Box<dyn Fn() -> bool + Send>;

/// Refuses a loop path that nothing on this device covers. It may read files, so it runs on
/// blocking threads only.
pub type LoopAuthority = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

fn check_output_guard(guard: Option<&OutputGuard>) -> Result<(), SoundscapeError> {
    if guard.is_some_and(|guard| !guard()) {
        return Err(SoundscapeError::validation(
            "The accepted soundscape was superseded.",
        ));
    }
    Ok(())
}

/// Extensions of the audio files that a soundscape loop can play.
pub const SOUNDSCAPE_AUDIO_EXTENSIONS: &[&str] =
    &["flac", "m4a", "mp3", "mp4", "oga", "ogg", "wav"];

/// Whether the extension of `path` is one that a soundscape loop can play.
pub fn is_soundscape_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SOUNDSCAPE_AUDIO_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

/// The soundscape engine of this process with the authority over the files it opens. Clones
/// drive the same engine.
#[derive(Clone)]
pub struct Soundscape(std::sync::Arc<Engine>);

struct Engine {
    controller: EngineController,
    authorize_loop: LoopAuthority,
}

impl Soundscape {
    /// Starts an engine that plays only the loops that a grant or root binding of this device
    /// covers.
    #[cfg(desktop)]
    pub fn new(vault: ganbaru_vault::access::VaultAccess) -> Self {
        use crate::path_authority::{MusicPathKind, authorize};
        Self::with_loop_authority(Box::new(move |path| {
            authorize(&vault, path, MusicPathKind::File)
                .map(|_| ())
                .map_err(String::from)
        }))
    }

    /// Starts an engine that plays only the loops that `authorize_loop` accepts.
    pub fn with_loop_authority(authorize_loop: LoopAuthority) -> Self {
        Self(std::sync::Arc::new(Engine {
            controller: EngineController::default(),
            authorize_loop,
        }))
    }

    fn dispatch(&self, command: EngineCommand) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.0.controller.dispatch(command)
    }

    /// Refuses a local loop that no grant or root binding on this device covers, so a webview
    /// request or a vault-sourced location cannot open a path the user never chose here.
    fn authorize_request(&self, request: &SoundscapeStartRequest) -> Result<(), SoundscapeError> {
        let paths = std::iter::once(request.local_path.as_deref())
            .chain(
                request
                    .extra_sources
                    .iter()
                    .map(|layer| layer.local_path.as_deref()),
            )
            .flatten();
        for path in paths {
            if !is_soundscape_audio_path(Path::new(path)) {
                return Err(SoundscapeError::local_file());
            }
            (self.0.authorize_loop)(path).map_err(|_| SoundscapeError::local_file())?;
        }
        Ok(())
    }

    /// Execute a persisted automatic effect, checking its authority before audible output.
    pub fn apply_automatic(
        &self,
        request: Option<SoundscapeStartRequest>,
        guard: OutputGuard,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        if let Some(request) = &request {
            self.authorize_request(request)?;
        }
        self.dispatch(EngineCommand::Automatic(request, guard))
    }

    /// Plays what the listener chose. `guard` is asked for after the paths are authorized.
    pub fn start(
        &self,
        request: SoundscapeStartRequest,
        guard: impl FnOnce() -> Result<OutputGuard, String>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.authorize_request(&request)?;
        let guard = guard().map_err(SoundscapeError::validation)?;
        self.dispatch(EngineCommand::Automatic(Some(request), guard))
    }

    /// Pauses at the listener's request.
    pub fn pause(&self) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.dispatch(EngineCommand::Pause)
    }

    /// Resumes at the listener's request.
    pub fn resume(
        &self,
        guard: impl FnOnce() -> Result<OutputGuard, String>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        let guard = guard().map_err(SoundscapeError::validation)?;
        self.dispatch(EngineCommand::ResumeGuarded(guard))
    }

    /// Opens the audio output again after it failed.
    pub fn recover(
        &self,
        guard: impl FnOnce() -> Result<OutputGuard, String>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        let guard = guard().map_err(SoundscapeError::validation)?;
        self.dispatch(EngineCommand::RecoverGuarded(guard))
    }

    /// Stops background output from a blocking context.
    pub fn stop(&self) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.dispatch(EngineCommand::Stop)
    }

    /// Sets the level of the whole preset.
    pub fn set_preset_level(&self, level: f64) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.dispatch(EngineCommand::SetPresetLevel(level))
    }

    /// Sets the level, variation, and pause of each sound, in play order.
    pub fn set_levels(
        &self,
        levels: Vec<SoundscapeLayerLevel>,
    ) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.dispatch(EngineCommand::SetLevels(levels))
    }

    /// What the engine plays now.
    pub fn snapshot(&self) -> Result<SoundscapeSnapshot, SoundscapeError> {
        self.dispatch(EngineCommand::Snapshot)
    }

    /// Makes the soundscape follow the Music volume setting, where `master` is zero while Music is muted.
    ///
    /// The command is queued without waiting so a Music session publish never blocks on the audio worker.
    pub fn set_master(&self, master: f64) {
        self.0.controller.notify(EngineCommand::SetMaster(master));
    }

    /// Pauses a playing soundscape because Music paused, and remembers that Music paused it.
    pub fn pause_with_music(&self) {
        self.0.controller.notify(EngineCommand::PauseWithMusic);
    }

    /// Resumes the soundscape because Music resumed, only when a Music pause paused it.
    pub fn resume_with_music(&self, guard: OutputGuard) {
        self.0
            .controller
            .notify(EngineCommand::ResumeWithMusic(guard));
    }

    /// Installs the observer that hears each change of soundscape playback status.
    #[cfg(target_os = "android")]
    pub fn observe_status(&self, observer: StatusObserver) {
        self.0.controller.observe_status(observer);
    }
}

fn validate_request(request: &SoundscapeStartRequest) -> Result<(), SoundscapeError> {
    if request.source_id.trim().is_empty() {
        return Err(SoundscapeError::validation(
            "A stable source id is required.",
        ));
    }
    if !valid_preset_level(request.preset_level) {
        return Err(SoundscapeError::validation(
            "The preset level must be between zero and two.",
        ));
    }
    if request.extra_sources.len() >= MAX_SOUNDSCAPE_LAYERS {
        return Err(SoundscapeError::validation("Too many soundscape sounds."));
    }
    let mut ids = std::collections::HashSet::new();
    for layer in request_layers(request) {
        if layer.source_id.trim().is_empty() || !ids.insert(layer.source_id.clone()) {
            return Err(SoundscapeError::validation(
                "Soundscape sounds need distinct source ids.",
            ));
        }
        if !valid_share(layer.level) || !valid_share(layer.variation) {
            return Err(SoundscapeError::validation(
                "Sound levels and variations must be between zero and one.",
            ));
        }
        if !valid_pause(layer.pause_seconds) {
            return Err(SoundscapeError::validation(
                "Sound pauses must be between 15 seconds and 30 minutes.",
            ));
        }
        if let LayerSound::File(path) = layer.sound()?
            && !Path::new(path).is_absolute()
        {
            return Err(SoundscapeError::validation(
                "A local sound needs an absolute path.",
            ));
        }
    }
    Ok(())
}

fn valid_preset_level(level: f64) -> bool {
    level.is_finite() && (0.0..=2.0).contains(&level)
}

fn valid_share(share: f64) -> bool {
    share.is_finite() && (0.0..=1.0).contains(&share)
}

fn valid_pause(seconds: f64) -> bool {
    seconds.is_finite() && PAUSE_SECONDS.contains(&(seconds as f32))
}

/// The volume of each layer: the preset output, Music volume times preset level clamped to full scale, shared in
/// proportion to the layer levels. Volumes never add up to more than the preset output, so a mix of full-scale
/// layers cannot clip, and a quiet accent takes little from the layers it accompanies.
fn layer_volumes(master: f64, preset_level: f64, levels: &[f64]) -> Vec<f32> {
    let output = (master * preset_level).clamp(0.0, 1.0);
    let share = output / levels.iter().sum::<f64>().max(1.0);
    levels.iter().map(|level| (share * level) as f32).collect()
}

fn layer_targets(request: &SoundscapeStartRequest, master: f64) -> Vec<f32> {
    let levels: Vec<f64> = std::iter::once(request.level)
        .chain(request.extra_sources.iter().map(|layer| layer.level))
        .collect();
    layer_volumes(master, request.preset_level, &levels)
}

/// Every layer of a request in play order: the first sound, then the extra sources.
fn request_layers(request: &SoundscapeStartRequest) -> Vec<SoundscapeLayer> {
    std::iter::once(SoundscapeLayer {
        source_id: request.source_id.clone(),
        generated_kind: request.generated_kind,
        bundled_identity: request.bundled_identity,
        local_path: request.local_path.clone(),
        level: request.level,
        variation: request.variation,
        pause_seconds: request.pause_seconds,
    })
    .chain(request.extra_sources.iter().cloned())
    .collect()
}

/// A silent layer on the mixer whose source rises from silence over the start fade. Every start has
/// its own seed, so the same rain never falls twice and a recording begins at another moment.
fn playing_layer(mixer: &Mixer, layer: SoundscapeLayer) -> Result<PlayingLayer, SoundscapeError> {
    let dials = LayerDials::new(layer.variation, layer.pause_seconds);
    let seed = RandomState::new().hash_one(&layer.source_id);
    let player = Player::connect_new(mixer);
    player.set_volume(0.0);
    match layer.sound()? {
        LayerSound::Generated(kind) => {
            let LayerDials { variation, pause } = dials.clone();
            player.append(GeneratedSource::new(kind, seed, variation, pause).fade_in(START_FADE));
        }
        LayerSound::Recording(recording) => {
            let moment = (seed >> 40) as f32 / (1_u32 << 24) as f32;
            let source = StreamingLoopSource::open(recording)?.starting_at(moment);
            append_loop(&player, source, seed, &dials);
        }
        LayerSound::File(path) => {
            let source = StreamingLoopSource::open(LocalFile::new(path))?;
            append_loop(&player, source, seed, &dials);
        }
    }
    Ok(PlayingLayer {
        source_id: layer.source_id,
        player,
        dials,
    })
}

fn append_loop<M: LoopMedia + Send + 'static>(
    player: &Player,
    source: StreamingLoopSource<M>,
    seed: u64,
    dials: &LayerDials,
) {
    player.append(VariedSource::new(source, seed, dials.variation.clone()).fade_in(START_FADE));
}

/// For each next layer, the index of the playing layer that continues as it, or `None` when it starts fresh.
fn reuse_plan<'a>(playing: &[&str], next: impl Iterator<Item = &'a str>) -> Vec<Option<usize>> {
    next.map(|id| playing.iter().position(|entry| *entry == id))
        .collect()
}

/// Share of a layer glide completed after this much time, from 0 to 1.
fn glide_progress(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / START_FADE.as_secs_f32()).min(1.0)
}

fn ramp_between(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

fn set_layer_volumes(layers: &[PlayingLayer], volumes: &[f32]) {
    for (layer, volume) in layers.iter().zip(volumes) {
        layer.player.set_volume(*volume);
    }
}

fn ramp_layers(layers: &[PlayingLayer], targets: &[f32]) {
    let starts: Vec<f32> = layers.iter().map(PlayingLayer::volume).collect();
    for step in 1..=RAMP_STEPS {
        for ((layer, start), target) in layers.iter().zip(&starts).zip(targets) {
            layer.player.set_volume(ramp_value(*start, *target, step));
        }
        thread::sleep(Duration::from_millis(RAMP_MILLIS / RAMP_STEPS));
    }
}

fn ramp_value(from: f32, to: f32, step: u64) -> f32 {
    ramp_between(from, to, step as f32 / RAMP_STEPS as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_reports_the_engine_unavailable_when_the_worker_does_not_reply() {
        let (_reply, receiver) = mpsc::channel();
        assert_eq!(
            await_reply(&receiver, Duration::from_millis(20)),
            Err(SoundscapeError::backend())
        );
    }

    #[test]
    fn native_music_background_rejects_revoked_automatic_start_before_opening_an_audio_device() {
        let mut core = EngineCore::default();
        let request = SoundscapeStartRequest {
            source_id: "generated-white".into(),
            generated_kind: Some(LayerKind::White),
            bundled_identity: None,
            local_path: None,
            level: 1.0,
            variation: 0.0,
            pause_seconds: 30.0,
            extra_sources: Vec::new(),
            preset_level: 0.5,
            keep_playing_layers: false,
        };
        assert!(
            core.handle(EngineCommand::Automatic(Some(request), Box::new(|| false)))
                .is_err()
        );
        assert_eq!(core.snapshot.status, SoundscapeStatus::Idle);
        assert!(core.output.is_none());
    }

    fn levels(level: f64, variation: f64) -> SoundscapeLayerLevel {
        SoundscapeLayerLevel {
            level,
            variation,
            pause_seconds: 30.0,
        }
    }

    fn generated_request(source_id: &str, kind: LayerKind) -> SoundscapeStartRequest {
        SoundscapeStartRequest {
            source_id: source_id.into(),
            generated_kind: Some(kind),
            bundled_identity: None,
            local_path: None,
            level: 1.0,
            variation: 0.0,
            pause_seconds: 30.0,
            extra_sources: Vec::new(),
            preset_level: 0.5,
            keep_playing_layers: false,
        }
    }

    #[test]
    fn a_failed_output_open_stops_the_earlier_mix_and_keeps_the_chosen_one_for_recovery() {
        let mut core = EngineCore {
            last_request: Some(generated_request("brown", LayerKind::Brown)),
            snapshot: SoundscapeSnapshot {
                status: SoundscapeStatus::Playing,
                source_id: Some("brown".into()),
                error_code: None,
            },
            master: 1.0,
            ..EngineCore::default()
        };
        let chosen = generated_request("pink", LayerKind::Pink);
        assert!(
            core.replace_output(chosen, None, |_, _| Err(SoundscapeError::backend()))
                .is_err()
        );
        assert_eq!(core.snapshot.status, SoundscapeStatus::Error);
        assert_eq!(core.snapshot.source_id.as_deref(), Some("pink"));
        assert!(core.output.is_none());
        assert_eq!(
            core.last_request
                .as_ref()
                .map(|request| request.source_id.as_str()),
            Some("pink")
        );
    }

    fn waiting_to_reopen(now: Instant) -> EngineCore {
        let mut core = EngineCore::default();
        core.snapshot.status = SoundscapeStatus::Playing;
        core.reopen_at = Some(now + OUTPUT_REOPEN_DELAY);
        core
    }

    #[test]
    fn a_loss_report_about_an_earlier_output_changes_nothing() {
        let now = Instant::now();
        let mut core = EngineCore::default();
        core.snapshot.status = SoundscapeStatus::Playing;
        core.output_generation = 3;
        core.output_lost(2, now);
        assert_eq!(core.snapshot.status, SoundscapeStatus::Playing);
        assert!(core.reopen_at.is_none());
    }

    #[test]
    fn the_worker_wakes_for_the_earlier_of_a_glide_tick_and_a_pending_reopen() {
        let now = Instant::now();
        let mut core = waiting_to_reopen(now);
        assert_eq!(core.next_wake(now), Some(OUTPUT_REOPEN_DELAY));
        assert_eq!(
            core.next_wake(now + OUTPUT_REOPEN_DELAY * 2),
            Some(Duration::ZERO)
        );
        core.reopen_at = None;
        assert_eq!(core.next_wake(now), None);
    }

    #[test]
    fn a_reopen_waits_for_its_delay() {
        let now = Instant::now();
        let mut core = waiting_to_reopen(now);
        core.reopen_lost_output(now);
        assert!(core.reopen_at.is_some());
        assert_eq!(core.snapshot.status, SoundscapeStatus::Playing);
    }

    #[test]
    fn pausing_while_waiting_to_reopen_cancels_the_reopen() {
        let mut core = waiting_to_reopen(Instant::now());
        let snapshot = core.handle(EngineCommand::Pause).unwrap();
        assert_eq!(snapshot.status, SoundscapeStatus::Paused);
        assert!(core.reopen_at.is_none());
    }

    #[test]
    fn stopping_while_waiting_to_reopen_cancels_the_reopen() {
        let mut core = waiting_to_reopen(Instant::now());
        let snapshot = core.handle(EngineCommand::Stop).unwrap();
        assert_eq!(snapshot.status, SoundscapeStatus::Idle);
        assert!(core.reopen_at.is_none());
    }

    #[test]
    fn the_status_observer_hears_each_change_once() {
        let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&heard);
        let mut core = EngineCore {
            status_observer: Some(Box::new(move |status| sink.lock().unwrap().push(status))),
            ..EngineCore::default()
        };
        core.report_status();
        core.report_status();
        core.snapshot.status = SoundscapeStatus::Paused;
        core.report_status();
        assert_eq!(
            *heard.lock().unwrap(),
            vec![SoundscapeStatus::Idle, SoundscapeStatus::Paused]
        );
    }

    fn paused_by_music() -> EngineCore {
        let mut core = EngineCore::default();
        core.snapshot.status = SoundscapeStatus::Paused;
        core.paused_by_music = true;
        core
    }

    #[test]
    fn output_paused_with_music_waits_for_music_instead_of_recovering() {
        let mut core = paused_by_music();
        let snapshot = core
            .handle(EngineCommand::RecoverGuarded(Box::new(|| true)))
            .unwrap();
        assert_eq!(snapshot.status, SoundscapeStatus::Paused);
        assert!(core.paused_by_music);
    }

    #[test]
    fn resuming_music_leaves_output_the_listener_paused() {
        let mut core = paused_by_music();
        core.paused_by_music = false;
        let snapshot = core
            .handle(EngineCommand::ResumeWithMusic(Box::new(|| true)))
            .unwrap();
        assert_eq!(snapshot.status, SoundscapeStatus::Paused);

        let mut idle = EngineCore::default();
        assert_eq!(
            idle.handle(EngineCommand::PauseWithMusic).unwrap().status,
            SoundscapeStatus::Idle
        );
        assert!(!idle.paused_by_music);
    }

    #[test]
    fn resuming_music_spends_the_music_pause_once() {
        let mut core = paused_by_music();
        // Without output the engine restarts the last request, and there is none here.
        assert!(
            core.handle(EngineCommand::ResumeWithMusic(Box::new(|| true)))
                .is_err()
        );
        assert!(!core.paused_by_music);
    }

    #[test]
    fn listener_choices_clear_the_music_pause_but_rejected_automation_does_not() {
        let mut core = paused_by_music();
        assert!(
            core.handle(EngineCommand::Automatic(None, Box::new(|| false)))
                .is_err()
        );
        assert!(core.paused_by_music);
        assert!(
            core.handle(EngineCommand::ResumeWithMusic(Box::new(|| false)))
                .is_err()
        );
        assert!(core.paused_by_music);

        for command in [EngineCommand::Pause, EngineCommand::Stop] {
            let mut core = paused_by_music();
            core.handle(command).unwrap();
            assert!(!core.paused_by_music);
        }
        let mut core = paused_by_music();
        core.handle(EngineCommand::Automatic(None, Box::new(|| true)))
            .unwrap();
        assert!(!core.paused_by_music);
    }

    #[test]
    fn source_request_requires_exactly_one_source() {
        let request = SoundscapeStartRequest {
            source_id: "rain".into(),
            generated_kind: Some(LayerKind::White),
            bundled_identity: None,
            local_path: Some("/tmp/rain.wav".into()),
            level: 1.0,
            variation: 0.0,
            pause_seconds: 30.0,
            extra_sources: Vec::new(),
            preset_level: 0.5,
            keep_playing_layers: false,
        };
        assert!(validate_request(&request).is_err());
    }

    #[test]
    fn layered_requests_require_distinct_sources_and_share_the_preset_output() {
        let request = SoundscapeStartRequest {
            source_id: "brown".into(),
            generated_kind: Some(LayerKind::Brown),
            bundled_identity: None,
            local_path: None,
            level: 1.0,
            variation: 0.0,
            pause_seconds: 30.0,
            extra_sources: vec![SoundscapeLayer {
                source_id: "pink".into(),
                generated_kind: Some(LayerKind::Pink),
                bundled_identity: None,
                local_path: None,
                level: 0.5,
                variation: 0.0,
                pause_seconds: 30.0,
            }],
            preset_level: 0.5,
            keep_playing_layers: false,
        };
        assert!(validate_request(&request).is_ok());
        assert_volumes(&layer_targets(&request, 0.6), &[0.2, 0.1]);
        for invalid in [
            SoundscapeStartRequest {
                level: 1.1,
                ..request.clone()
            },
            SoundscapeStartRequest {
                preset_level: 2.1,
                ..request.clone()
            },
            SoundscapeStartRequest {
                preset_level: f64::NAN,
                ..request.clone()
            },
        ] {
            assert!(validate_request(&invalid).is_err());
        }
        let duplicate = SoundscapeStartRequest {
            extra_sources: vec![SoundscapeLayer {
                source_id: "brown".into(),
                generated_kind: Some(LayerKind::Pink),
                bundled_identity: None,
                local_path: None,
                level: 1.0,
                variation: 0.0,
                pause_seconds: 30.0,
            }],
            ..request
        };
        assert!(validate_request(&duplicate).is_err());
    }

    #[test]
    fn layers_share_the_output_in_proportion_to_their_levels() {
        assert_volumes(&layer_volumes(1.0, 1.0, &[0.5]), &[0.5]);
        assert_volumes(&layer_volumes(1.0, 1.0, &[0.6, 0.4]), &[0.6, 0.4]);
        assert_volumes(&layer_volumes(1.0, 0.5, &[1.0, 0.25]), &[0.4, 0.1]);
        assert_volumes(&layer_volumes(1.0, 1.0, &[0.0, 0.0]), &[0.0, 0.0]);
        for levels in [vec![1.0; 16], vec![1.0, 0.1, 0.05], vec![0.3; 7]] {
            let total: f32 = layer_volumes(1.0, 2.0, &levels).iter().sum();
            assert!(total <= 1.0 + 1e-6, "{levels:?} add up to {total}");
        }
    }

    fn assert_volumes(volumes: &[f32], expected: &[f32]) {
        assert_eq!(volumes.len(), expected.len());
        for (volume, wanted) in volumes.iter().zip(expected) {
            assert!(
                (volume - wanted).abs() < 1e-6,
                "{volumes:?} instead of {expected:?}"
            );
        }
    }

    #[test]
    fn preset_output_follows_music_volume_and_clamps_at_full_scale() {
        assert_volumes(&layer_volumes(0.0, 2.0, &[1.0]), &[0.0]);
        assert_volumes(&layer_volumes(0.6, 1.0, &[1.0]), &[0.6]);
        assert_volumes(&layer_volumes(0.8, 2.0, &[1.0]), &[1.0]);
        assert_volumes(&layer_volumes(0.8, 2.0, &[1.0; 4]), &[0.25; 4]);
        let mut core = EngineCore::default();
        assert_eq!(core.master, 0.0);
        core.set_master(0.7);
        assert_eq!(core.master, 0.7);
        core.set_master(f64::NAN);
        assert_eq!(core.master, 0.7);
        core.set_master(1.5);
        assert_eq!(core.master, 1.0);
        assert!(core.set_preset_level(2.5).is_err());
        assert!(core.set_levels(&[levels(1.2, 0.0)]).is_err());
    }

    #[test]
    fn a_layer_varies_only_as_much_as_a_share_allows() {
        let request = SoundscapeStartRequest {
            variation: 0.5,
            ..generated_request("rain", LayerKind::RainSteady)
        };
        assert!(validate_request(&request).is_ok());
        for variation in [-0.1, 1.1, f64::NAN] {
            let invalid = SoundscapeStartRequest {
                variation,
                ..request.clone()
            };
            assert!(validate_request(&invalid).is_err());
        }
        let mut core = EngineCore {
            last_request: Some(request),
            ..EngineCore::default()
        };
        assert!(core.set_levels(&[levels(0.5, 1.5)]).is_err());
        assert!(
            core.set_levels(&[levels(0.5, 0.0), levels(1.0, 0.0)])
                .is_err()
        );
        core.set_levels(&[levels(0.5, 1.0)]).unwrap();
        let kept = core.last_request.unwrap();
        assert_eq!((kept.level, kept.variation), (0.5, 1.0));
    }

    #[test]
    fn a_layer_rests_only_as_long_as_the_limits_allow() {
        let request = SoundscapeStartRequest {
            pause_seconds: 600.0,
            ..generated_request("storm", LayerKind::Thunder)
        };
        assert!(validate_request(&request).is_ok());
        for pause_seconds in [0.0, 14.0, 1_801.0, f64::NAN, f64::INFINITY] {
            let invalid = SoundscapeStartRequest {
                pause_seconds,
                ..request.clone()
            };
            assert!(validate_request(&invalid).is_err(), "{pause_seconds}");
        }
        let mut core = EngineCore {
            last_request: Some(request),
            ..EngineCore::default()
        };
        let resting = |pause_seconds| SoundscapeLayerLevel {
            pause_seconds,
            ..levels(1.0, 0.0)
        };
        assert!(core.set_levels(&[resting(5.0)]).is_err());
        core.set_levels(&[resting(900.0)]).unwrap();
        assert_eq!(core.last_request.unwrap().pause_seconds, 900.0);
    }

    #[test]
    fn requests_name_every_generated_kind_and_may_leave_out_variation_and_pause() {
        let request: SoundscapeStartRequest = serde_json::from_str(
            r#"{"sourceId":"rain","generatedKind":"rain-steady","localPath":null,"level":1,
                "extraSources":[{"sourceId":"storm","generatedKind":"thunder","localPath":null,
                    "level":0.4,"variation":0.25,"pauseSeconds":600}],
                "presetLevel":1}"#,
        )
        .unwrap();
        assert_eq!(request.generated_kind, Some(LayerKind::RainSteady));
        assert_eq!(request.variation, 0.0);
        assert_eq!(request.pause_seconds, default_pause_seconds());
        assert_eq!(request.extra_sources[0].variation, 0.25);
        assert_eq!(request.extra_sources[0].pause_seconds, 600.0);
    }

    #[test]
    fn volume_ramps_end_at_target_without_an_abrupt_step() {
        let down = (1..=RAMP_STEPS)
            .map(|step| ramp_value(0.8, 0.0, step))
            .collect::<Vec<_>>();
        assert_eq!(down.last().copied(), Some(0.0));
        assert!(down.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!(
            down.windows(2)
                .all(|pair| (pair[1] - pair[0]).abs() <= 0.11)
        );
        let up = (1..=RAMP_STEPS)
            .map(|step| ramp_value(0.0, 0.8, step))
            .collect::<Vec<_>>();
        assert_eq!(up.last().copied(), Some(0.8));
        assert!(up.windows(2).all(|pair| pair[1] >= pair[0]));
    }

    #[test]
    fn changing_layers_keeps_the_ones_still_chosen_and_starts_only_new_ones() {
        let plan = |playing: &[&str], next: &[&str]| reuse_plan(playing, next.iter().copied());
        assert_eq!(
            plan(&["brown", "rain"], &["brown", "rain", "pink"]),
            vec![Some(0), Some(1), None]
        );
        assert_eq!(
            plan(&["brown", "rain", "pink"], &["pink", "brown"]),
            vec![Some(2), Some(0)]
        );
        assert_eq!(plan(&["brown"], &["white"]), vec![None]);
    }

    #[test]
    fn layer_glides_last_as_long_as_the_start_fade_and_keep_the_sum_steady() {
        assert_eq!(glide_progress(Duration::ZERO), 0.0);
        assert_eq!(glide_progress(START_FADE / 2), 0.5);
        assert_eq!(glide_progress(START_FADE * 2), 1.0);
        // A kept layer gliding from full to half while a new layer's fade rises to half sums to full throughout.
        for step in 0..=10 {
            let progress = step as f32 / 10.0;
            let kept = ramp_between(0.4, 0.2, progress);
            let added = ramp_between(0.0, 0.2, progress);
            assert!((kept + added - 0.4).abs() < 1e-6);
        }
    }
}
