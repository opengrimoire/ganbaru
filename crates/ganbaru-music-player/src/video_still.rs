//! One frame of a local video as a JPEG picture.
//!
//! WebKitGTK gives a page only noise or blank data when it copies a frame that a graphics card
//! decoded, so the app reads the frame through GStreamer with software decoders. The app starts
//! its own executable for each picture, because decoders keep over 100 MB in the process that
//! used them.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Semaphore;

/// Selects the helper mode and carries the path of the video.
const VIDEO_ENV: &str = "GANBARU_VIDEO_STILL";
/// The running executable, which stays usable after an update or a rebuild replaces its file.
const RUNNING_EXECUTABLE: &str = "/proc/self/exe";

const HELPER_TIME_LIMIT: Duration = Duration::from_secs(10);
const MAX_PICTURE_BYTES: u64 = 2 * 1024 * 1024;

const MAX_SIDE_PX: i32 = 640;
const STATE_CHANGE_LIMIT: gst::ClockTime = gst::ClockTime::from_seconds(8);
/// Where the frame may come from, as thirtieths of the video, in order of preference. File
/// managers also prefer a third, because videos often open and end on a black screen.
const POSITIONS: [u64; 3] = [10, 20, 3];
const POSITION_PARTS: u64 = 30;
/// Compressed bits per pixel below which a picture is almost one flat color.
const MIN_BITS_PER_PIXEL: f64 = 0.3;

/// Reads a JPEG picture of the video at `path` in a process of its own, one video at a time.
/// Returns `None` when the video shows no picture that this system can decode.
///
/// # Errors
///
/// Fails when the helper process cannot run or does not end in time.
pub async fn read_video_still(path: &Path) -> Result<Option<Vec<u8>>, String> {
    static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
    let _turn = ONE_AT_A_TIME
        .acquire()
        .await
        .map_err(|error| format!("wait for the video still helper: {error}"))?;
    let mut helper = Command::new(RUNNING_EXECUTABLE);
    helper.env(VIDEO_ENV, path);
    read_picture(helper, HELPER_TIME_LIMIT).await
}

/// Collects what `helper` prints. The helper ends with this call, whatever the result is.
async fn read_picture(mut helper: Command, limit: Duration) -> Result<Option<Vec<u8>>, String> {
    let mut child = helper
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("start the video still helper: {error}"))?;
    let output = child
        .stdout
        .take()
        .ok_or("the video still helper has no output")?;
    let mut picture = Vec::new();
    let status = tokio::time::timeout(limit, async {
        output
            .take(MAX_PICTURE_BYTES + 1)
            .read_to_end(&mut picture)
            .await?;
        if picture.len() as u64 > MAX_PICTURE_BYTES {
            return Err(std::io::Error::other("the picture is too large"));
        }
        child.wait().await
    })
    .await
    .map_err(|_| "the video still helper took too long".to_string())?
    .map_err(|error| format!("read the video still: {error}"))?;
    Ok((status.success() && !picture.is_empty()).then_some(picture))
}

/// Runs the helper mode when this process was started for it, and reports whether it was.
pub fn run_if_requested() -> bool {
    let Some(path) = std::env::var_os(VIDEO_ENV) else {
        return false;
    };
    // No picture on standard output tells the app that there is none.
    if let Ok(Some(still)) = decode_still(Path::new(&path)) {
        let _ = std::io::stdout().lock().write_all(&still.jpeg);
    }
    true
}

struct Still {
    jpeg: Vec<u8>,
    bits_per_pixel: f64,
}

/// A pipeline that stops its decoders when it goes away.
struct StillPipeline(gst::Pipeline);

impl Drop for StillPipeline {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

/// Decodes the most telling frame among a few fixed positions of the video.
fn decode_still(path: &Path) -> Result<Option<Still>, String> {
    let failed = |error: gst::glib::Error| format!("read a video frame: {error}");
    gst::init().map_err(failed)?;
    // The caps leave the sound undecoded. `expose-all-streams=false` would refuse H.264 files.
    let pipeline = gst::parse::launch(&format!(
        "uridecodebin name=source force-sw-decoders=true caps=video/x-raw \
         ! videoconvert ! videoflip video-direction=auto ! videoscale \
         ! video/x-raw,width=[1,{MAX_SIDE_PX}],height=[1,{MAX_SIDE_PX}],pixel-aspect-ratio=1/1 \
         ! jpegenc ! fakesink name=sink"
    ))
    .map_err(failed)?
    .downcast::<gst::Pipeline>()
    .map_err(|_| "the video frame reader is not a pipeline")?;
    let pipeline = StillPipeline(pipeline);
    let named = |name: &str| {
        pipeline
            .0
            .by_name(name)
            .ok_or_else(|| format!("the video frame reader has no {name}"))
    };
    let sink = named("sink")?;
    let uri = gst::glib::filename_to_uri(path, None).map_err(failed)?;
    named("source")?.set_property("uri", uri.as_str());

    pipeline
        .0
        .set_state(gst::State::Paused)
        .map_err(|error| format!("open the video: {error}"))?;
    if !shows_frame(&pipeline.0) {
        return Ok(None);
    }
    let mut best = shown_still(&sink);
    let Some(duration) = pipeline.0.query_duration::<gst::ClockTime>() else {
        return Ok(best);
    };
    for (attempt, part) in POSITIONS.into_iter().enumerate() {
        let position = gst::ClockTime::from_nseconds(duration.nseconds() / POSITION_PARTS * part);
        // A key frame needs no earlier frames, so the seek stays fast in long videos.
        let flags = gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT;
        if pipeline.0.seek_simple(flags, position).is_err() || !shows_frame(&pipeline.0) {
            break;
        }
        let Some(still) = shown_still(&sink) else {
            continue;
        };
        if still.bits_per_pixel >= MIN_BITS_PER_PIXEL {
            return Ok(Some(still));
        }
        // The first frame only stands in for a video that cannot seek.
        if attempt == 0
            || best
                .as_ref()
                .is_none_or(|best| still.bits_per_pixel > best.bits_per_pixel)
        {
            best = Some(still);
        }
    }
    Ok(best)
}

/// Waits until the paused pipeline holds a frame.
fn shows_frame(pipeline: &gst::Pipeline) -> bool {
    matches!(
        pipeline.state(STATE_CHANGE_LIMIT),
        (Ok(gst::StateChangeSuccess::Success), gst::State::Paused, _)
    )
}

fn shown_still(sink: &gst::Element) -> Option<Still> {
    let sample = sink.property::<Option<gst::Sample>>("last-sample")?;
    let format = sample.caps()?.structure(0)?;
    let side = |name: &str| format.get::<i32>(name).ok().filter(|side| *side > 0);
    let pixels = f64::from(side("width")?) * f64::from(side("height")?);
    let jpeg = sample.buffer()?.map_readable().ok()?.as_slice().to_vec();
    Some(Still {
        bits_per_pixel: jpeg.len() as f64 * 8.0 / pixels,
        jpeg,
    })
}

#[cfg(test)]
mod tests;
