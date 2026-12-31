use super::*;

/// Whether this system can encode a test video and decode it again. A system without the usual
/// GStreamer plugin packages cannot, and there the app shows no still either.
fn can_decode() -> bool {
    gst::init().unwrap();
    [
        "videotestsrc",
        "theoraenc",
        "vorbisenc",
        "oggmux",
        "theoradec",
        "videoflip",
        "jpegenc",
    ]
    .into_iter()
    .all(|name| gst::ElementFactory::find(name).is_some())
}

struct TestVideo(std::path::PathBuf);

impl TestVideo {
    /// Encodes the output of `source` as a video with sound. The name holds characters that an URI escapes.
    fn encode(name: &str, source: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ganbaru still #1 % {name} {}.ogv",
            std::process::id()
        ));
        let pipeline = gst::parse::launch(&format!(
            "{source} ! theoraenc keyframe-force=5 ! oggmux name=file_format ! filesink name=file \
             audiotestsrc num-buffers=130 ! audioconvert ! vorbisenc ! file_format."
        ))
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
        pipeline
            .by_name("file")
            .unwrap()
            .set_property("location", path.to_str().unwrap());
        pipeline.set_state(gst::State::Playing).unwrap();
        let end = pipeline.bus().unwrap().timed_pop_filtered(
            gst::ClockTime::from_seconds(20),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        pipeline.set_state(gst::State::Null).unwrap();
        assert_eq!(
            end.map(|message| message.type_()),
            Some(gst::MessageType::Eos)
        );
        Self(path)
    }
}

impl Drop for TestVideo {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Reads the width and height from the frame header of a JPEG.
fn jpeg_size(jpeg: &[u8]) -> (u16, u16) {
    let mut at = 2;
    loop {
        let (marker, length) = (
            jpeg[at + 1],
            u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]),
        );
        if matches!(marker, 0xC0..=0xC2) {
            let side =
                |offset: usize| u16::from_be_bytes([jpeg[at + offset], jpeg[at + offset + 1]]);
            return (side(7), side(5));
        }
        at += 2 + usize::from(length);
    }
}

#[test]
fn a_still_is_small_and_keeps_the_shape_of_its_video() {
    if !can_decode() {
        return;
    }
    for (name, size, large, small) in [
        ("wide", "width=1280,height=720", (640, 360), (192, 108)),
        ("tall", "width=360,height=720", (320, 640), (96, 192)),
        ("small", "width=320,height=240", (320, 240), (192, 144)),
    ] {
        let video = TestVideo::encode(
            name,
            &format!("videotestsrc num-buffers=30 ! video/x-raw,framerate=10/1,{size}"),
        );
        for (size, expected) in [
            (VideoStillSize::Large, large),
            (VideoStillSize::Small, small),
        ] {
            let still = decode_still(&video.0, size).unwrap().unwrap();
            assert_eq!(jpeg_size(&still.jpeg), expected, "{name}");
            assert!(still.bits_per_pixel >= MIN_BITS_PER_PIXEL);
            // The picture cache takes only complete files.
            assert!(still.jpeg.ends_with(&[0xff, 0xd9]));
        }
    }
}

#[test]
fn a_still_avoids_a_flat_frame_when_another_position_shows_more() {
    if !can_decode() {
        return;
    }
    // Black for half of the video, so the first position shows nothing and the second one does.
    let video = TestVideo::encode(
        "flat start",
        "concat name=joined \
         videotestsrc num-buffers=30 pattern=black ! video/x-raw,framerate=10/1,width=640,height=360 ! joined. \
         videotestsrc num-buffers=30 ! video/x-raw,framerate=10/1,width=640,height=360 ! joined. \
         joined.",
    );
    for size in [VideoStillSize::Large, VideoStillSize::Small] {
        let still = decode_still(&video.0, size).unwrap().unwrap();
        assert!(still.bits_per_pixel >= MIN_BITS_PER_PIXEL);
    }

    let black = TestVideo::encode(
        "black",
        "videotestsrc num-buffers=30 pattern=black ! video/x-raw,framerate=10/1,width=640,height=360",
    );
    for size in [VideoStillSize::Large, VideoStillSize::Small] {
        let still = decode_still(&black.0, size).unwrap().unwrap();
        assert!(still.bits_per_pixel < MIN_BITS_PER_PIXEL);
    }
}

#[test]
fn a_file_without_a_picture_has_no_still() {
    if !can_decode() {
        return;
    }
    let path = std::env::temp_dir().join(format!("ganbaru-no-video-{}.webm", std::process::id()));
    std::fs::write(&path, b"this is not a video").unwrap();
    let still = decode_still(&path, VideoStillSize::Large);
    std::fs::remove_file(&path).unwrap();
    assert!(!matches!(still, Ok(Some(_))));
}

fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

#[tokio::test]
async fn the_app_takes_the_output_of_a_helper_that_succeeds() {
    let limit = Duration::from_secs(10);
    let picture = read_picture(shell("printf picture"), limit).await.unwrap();
    assert_eq!(picture.as_deref(), Some(b"picture".as_slice()));
    // A helper without a picture, and one that crashed after a part of it.
    for script in ["true", "printf pict; exit 1"] {
        assert_eq!(read_picture(shell(script), limit).await, Ok(None));
    }
}

#[tokio::test]
async fn a_helper_that_hangs_or_prints_too_much_is_an_error() {
    let hung = read_picture(shell("exec sleep 30"), Duration::from_millis(100)).await;
    assert!(hung.unwrap_err().contains("too long"));
    let endless = read_picture(shell("exec cat /dev/zero"), Duration::from_secs(10)).await;
    assert!(endless.unwrap_err().contains("too large"));
}
