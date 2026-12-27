// The library's two pictures, drawn by the linked runtime rather than by an
// `ffmpeg` executable. Each lane asserts the SHAPE the cache accepts and the
// pixels a reader would see, because a file that is merely non-empty is a
// picture the library can show as a blank box forever.

use or_media::artifacts::{
    ArtifactError, THUMBNAIL_MAX_EDGE, WAVEFORM_HEIGHT, WAVEFORM_WIDTH, thumbnail_png, waveform_png,
};

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn never_cancel() -> bool {
    false
}

/// A minimal PNG reader: the header plus the decoded pixels, so a lane can
/// assert what was drawn instead of only that something was.
struct Png {
    width: u32,
    height: u32,
    color: png::ColorType,
    pixels: Vec<u8>,
}

fn read_png(bytes: &[u8]) -> Png {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("a readable PNG");
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).expect("one frame");
    pixels.truncate(info.buffer_size());
    Png {
        width: info.width,
        height: info.height,
        color: info.color_type,
        pixels,
    }
}

#[test]
fn a_thumbnail_is_the_first_frame_scaled_inside_the_library_bound() {
    let source = fixture("long720_h264_aac.mp4");
    let bytes = thumbnail_png(&source, &never_cancel).expect("draw a thumbnail");
    let picture = read_png(&bytes);
    assert_eq!(picture.width, THUMBNAIL_MAX_EDGE);
    assert!(
        (picture.height as f32 - 180.0).abs() <= 1.0,
        "1280x720 keeps its aspect: {}",
        picture.height
    );
    // A black poster would satisfy every shape assertion above, so the picture
    // has to carry a real range of colour.
    let distinct = picture
        .pixels
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| pixel[0] / 32)
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        distinct.len() > 2,
        "the poster has {distinct:?} luminance bands"
    );
}

#[test]
fn a_picture_smaller_than_the_bound_is_not_enlarged() {
    let source = fixture("tiny_h264_aac.mp4");
    let bytes = thumbnail_png(&source, &never_cancel).expect("draw a thumbnail");
    let picture = read_png(&bytes);
    assert!(picture.width <= THUMBNAIL_MAX_EDGE && picture.height <= THUMBNAIL_MAX_EDGE);
    assert_eq!((picture.width, picture.height), (32, 24));
}

#[test]
fn a_waveform_is_the_media_strips_shape_with_a_drawn_envelope() {
    let source = fixture("tiny_h264_aac.mp4");
    let bytes = waveform_png(&source, &never_cancel).expect("draw a waveform");
    let picture = read_png(&bytes);
    assert_eq!(
        (picture.width, picture.height),
        (WAVEFORM_WIDTH, WAVEFORM_HEIGHT)
    );
    assert_eq!(picture.color, png::ColorType::Rgba);
    let opaque = picture
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] == u8::MAX)
        .count();
    let clear = picture
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] == 0)
        .count();
    assert!(opaque > 0, "the envelope is drawn");
    assert!(clear > opaque, "the background stays transparent");
    // Every drawn pixel is the white the strip is designed against.
    assert!(
        picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] == u8::MAX)
            .all(|pixel| pixel[..3] == [255, 255, 255])
    );
}

#[test]
fn a_waveform_reads_a_wav_without_a_named_channel_layout() {
    // A PCM WAV can carry a channel count while leaving the decoded frame's
    // channel layout unset. The resampler is built for the layout resolved from
    // the stream, so the frame has to be given that same layout before it runs.
    // Before this path was fixed the picture reported no audio stream at all.
    let source = fixture("tiny.wav");
    let bytes = waveform_png(&source, &never_cancel).expect("draw a WAV waveform");
    let picture = read_png(&bytes);
    assert_eq!(
        (picture.width, picture.height),
        (WAVEFORM_WIDTH, WAVEFORM_HEIGHT)
    );
    let opaque = picture
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] == u8::MAX)
        .count();
    assert!(opaque > 0, "the mono envelope is drawn");
}

#[test]
fn a_cancelled_job_stops_instead_of_drawing() {
    let source = fixture("long720_h264_aac.mp4");
    assert_eq!(
        thumbnail_png(&source, &|| true),
        Err(ArtifactError::Cancelled)
    );
}

#[test]
fn a_file_without_the_stream_a_picture_needs_is_refused() {
    let still = fixture("tiny_still.png");
    assert_eq!(
        waveform_png(&still, &never_cancel),
        Err(ArtifactError::MissingStream)
    );
}

/// The service path the app actually uses: a project's media item becomes a
/// cached thumbnail and waveform with no `ffmpeg` program anywhere.
///
/// The executable handed to the service is a path that does not exist, so a
/// lane that passes here cannot have started a helper process.
#[test]
fn the_artifact_service_draws_pictures_without_a_helper_program() {
    use or_core::{
        CacheArtifactKind, CacheStoreConfig, JobManagerConfig, MediaArtifactEvent,
        MediaArtifactEventState, MediaArtifactRequest, MediaArtifactService,
        MediaArtifactServiceConfig, prepare_media_import,
    };
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    fn wait_for_success(
        events: &Receiver<MediaArtifactEvent>,
        request: &MediaArtifactRequest,
        kind: CacheArtifactKind,
    ) -> MediaArtifactEvent {
        let job_id = request.job_id.expect("generation job id");
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "the picture job timed out");
            match events.recv_timeout(remaining) {
                Ok(event) if event.job_id == job_id => {
                    assert_eq!(event.kind, kind);
                    assert_eq!(
                        event.state,
                        MediaArtifactEventState::Succeeded,
                        "the picture job failed with {:?}",
                        event.error_code
                    );
                    return event;
                }
                Ok(_) => continue,
                Err(RecvTimeoutError::Timeout) => panic!("the picture job timed out"),
                Err(RecvTimeoutError::Disconnected) => panic!("the event stream closed"),
            }
        }
    }

    or_media::install_linked_runtime();
    // The contract is that the service draws in-process when no program is
    // named. A developer or CI shell may export OR_FFMPEG_PATH/OR_FFPROBE_PATH
    // to point helper-process tests at a system binary; scrub those two names
    // for the duration of this test so it measures the promised lane instead
    // of the shell's override. Only this test in this binary reads them.
    struct ScrubbedHelperEnvironment {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }
    impl Drop for ScrubbedHelperEnvironment {
        fn drop(&mut self) {
            for (name, value) in self.saved.drain(..) {
                // SAFETY: this binary's other tests never read the process
                // environment, and this test restores both names on drop.
                unsafe {
                    match value {
                        Some(value) => std::env::set_var(name, value),
                        None => std::env::remove_var(name),
                    }
                }
            }
        }
    }
    let _scrubbed_helpers = ScrubbedHelperEnvironment {
        saved: ["OR_FFMPEG_PATH", "OR_FFPROBE_PATH"]
            .into_iter()
            .map(|name| {
                let value = std::env::var_os(name);
                // SAFETY: see the Drop impl above.
                unsafe { std::env::remove_var(name) };
                (name, value)
            })
            .collect(),
    };
    let scratch = or_scratch::Scratch::new("or-artifacts-in-process");
    let item = prepare_media_import(&fixture("long720_h264_aac.mp4")).expect("import the fixture");
    let service = MediaArtifactService::new(MediaArtifactServiceConfig::new(
        scratch.join("cache"),
        JobManagerConfig::new(2, 32, 128).unwrap(),
        CacheStoreConfig::new(8 * 1024 * 1024, 256 * 1024 * 1024).unwrap(),
        scratch.join("no-such-ffmpeg-program"),
    ))
    .expect("initialize the artifact service");
    let events = service.subscribe_events();

    let thumbnail = service
        .request_thumbnail(&item)
        .expect("request a thumbnail");
    wait_for_success(&events, &thumbnail, CacheArtifactKind::Thumbnail);
    let key = thumbnail.cache_key.expect("thumbnail cache key");
    let bytes = service
        .read_artifact(CacheArtifactKind::Thumbnail, key)
        .unwrap()
        .expect("a cached thumbnail");
    assert_eq!(read_png(&bytes).width, THUMBNAIL_MAX_EDGE);

    let waveform = service.request_waveform(&item).expect("request a waveform");
    wait_for_success(&events, &waveform, CacheArtifactKind::Waveform);
    let key = waveform.cache_key.expect("waveform cache key");
    let bytes = service
        .read_artifact(CacheArtifactKind::Waveform, key)
        .unwrap()
        .expect("a cached waveform");
    let picture = read_png(&bytes);
    assert_eq!(
        (picture.width, picture.height),
        (WAVEFORM_WIDTH, WAVEFORM_HEIGHT)
    );
    service.shutdown();
}
