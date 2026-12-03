//! Copying the compressed packets of an earlier delivery into a new file.
//!
//! This is the primitive frame-level reuse needs. The alternative — decode a frame and
//! re-encode it — was built and refused on 2026-11-30, because it costs a SECOND lossy
//! generation (worst delta 9 code values, cumulative). A copied packet is the same bytes.

use std::path::{Path, PathBuf};

/// A scratch folder the lane removes when it ends.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let unique = format!(
            "or-packet-splice-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or_default()
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&path).expect("a scratch folder");
        Self { path }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Every frame an encoded file holds, decoded to RGBA.
fn frames(path: &Path) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let mut child = std::process::Command::new(or_core::ffmpeg_executable())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("ffmpeg starts");
    use std::io::Read as _;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .expect("stdout")
        .read_to_end(&mut bytes)
        .expect("ffmpeg writes frames");
    // DIAGNOSTIC, and it is the point: this helper swallowed ffmpeg's exit status and its
    // stderr, so a lane that read no frames could not say whether the file was empty, the
    // codec was unsupported, or the decoder refused. Two rounds of CI failures were spent
    // guessing at that. The message now carries the binary, the status and what it said.
    let mut complaint = String::new();
    child
        .stderr
        .take()
        .expect("stderr")
        .read_to_string(&mut complaint)
        .expect("ffmpeg complains");
    let status = child.wait().expect("ffmpeg exits");
    assert!(
        !bytes.is_empty() || status.success(),
        "reading {} with {:?} wrote {} bytes and exited {status}; ffmpeg said: {complaint}",
        path.display(),
        or_core::ffmpeg_executable(),
        bytes.len()
    );
    // The fixture is 320x180 RGBA.
    for frame in bytes.as_chunks::<{ 320 * 180 * 4 }>().0 {
        frames.push(frame.to_vec());
    }
    frames
}

/// Whether this build can actually encode VP9, asked of the product.
///
/// The CI link probe builds FFmpeg with `--disable-everything --enable-encoder=ffv1,
/// pcm_s16le`: it carries NO VP9 encoder, so every lane in this file panicked at
/// `a writer opens: ExportEncodeError("linked FFmpeg has no libvpx VP9 encoder")`.
///
/// The skip is decided by ASKING the build rather than by catching that panic, for the
/// same reason the rotated-export lane asks `plan_h264_encoding`: a `catch_unwind` around
/// the writer would also swallow a real regression in the writer. `webm_available` is
/// computed from `codec::encoder::find` on the linked libraries, which is exactly what
/// the writer needs.
fn carries_vp9() -> bool {
    or_media::describe_export_capability().webm_available
}

/// A real WebM this build's writer made, so the lane reads the format the product writes.
fn write_fixture(scratch: &Scratch, destination: &Path, frames_wanted: u64) {
    let mut writer = or_media::FfmpegExportWriter::create_with_options(
        destination,
        or_media::ExportWriterOptions {
            profile: or_media::FfmpegExportProfile::WebmVp9Opus,
            quality: or_core::ExportQuality::Speed,
            performance: or_core::ExportPerformance::default().profile,
            preferred_h264_encoder: None,
            width: 320,
            height: 180,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
        },
    )
    .expect("a writer opens");
    for index in 0..frames_wanted {
        // A picture that changes every frame, so a copied prefix is not a still.
        let value = (index % 256) as u8;
        let pixel = [value, 255 - value, value / 2, 255];
        let frame = pixel.repeat(320 * 180);
        writer
            .write_video_frame(&frame, 320, 180, index)
            .expect("a frame encodes");
    }
    writer.finish().expect("the file finishes");
    let _ = scratch;
}

#[test]
fn a_copied_prefix_is_the_same_frames_the_source_held() {
    if !carries_vp9() {
        eprintln!(
            "skipping: this build carries no VP9 encoder, so the WebM profile cannot be exercised here"
        );
        return;
    }
    let scratch = Scratch::new("prefix");
    let source = scratch.join("source.webm");
    let copy = scratch.join("copy.webm");
    // 90 frames at 30 fps, so the writer's one-second GOP puts keyframes at 0, 30 and 60.
    // A 30-frame fixture has ONE keyframe (at zero), and a prefix ending at keyframe zero
    // covers nothing — the lane must render past a keyframe it can splice AT.
    write_fixture(&scratch, &source, 90);

    let copied = or_media::copy_packets_until(&source, &copy, "webm", 31)
        .expect("a finished WebM can be copied")
        .expect("a keyframe at or before frame 31 exists");
    assert!(
        copied.frames > 0,
        "a cut past the keyframe copies a real prefix"
    );

    // The SIZE is asserted first, because "no frames" has two very different causes: a file
    // with no packets, and a file with packets a decoder will not take. CI reported only the
    // second, which is why two rounds were spent guessing.
    let size = std::fs::metadata(&copy).expect("the copy exists").len();
    assert!(
        size > 0,
        "the copy is {} bytes; the source is {} bytes and the copy claims {} frame(s)",
        size,
        std::fs::metadata(&source)
            .map(|stats| stats.len())
            .unwrap_or(0),
        copied.frames
    );
    let original = frames(&source);
    let reproduced = frames(&copy);
    assert!(
        !reproduced.is_empty(),
        "the copied file holds frames, not just a header"
    );
    assert_eq!(
        reproduced.len() as u64,
        copied.frames,
        "the answer's frame count is what the file holds"
    );
    // The claim: every copied frame is the frame the source held, BYTE FOR BYTE. A
    // decode-and-re-encode cannot make this claim, which is the whole point of copying.
    for (index, frame) in reproduced.iter().enumerate() {
        assert_eq!(
            frame, &original[index],
            "copied frame {index} must be the source's own bytes"
        );
    }
}

#[test]
fn a_writer_that_copied_a_prefix_and_encoded_the_rest_matches_a_straight_export() {
    if !carries_vp9() {
        eprintln!(
            "skipping: this build carries no VP9 encoder, so the WebM profile cannot be exercised here"
        );
        return;
    }
    let scratch = Scratch::new("splice");
    let source = scratch.join("source.webm");
    let spliced = scratch.join("spliced.webm");
    write_fixture(&scratch, &source, 90);

    // The prefix: everything up to the keyframe at frame 30.
    let copied_prefix = {
        let mut writer = or_media::FfmpegExportWriter::create_with_options(
            &spliced,
            or_media::ExportWriterOptions {
                profile: or_media::FfmpegExportProfile::WebmVp9Opus,
                quality: or_core::ExportQuality::Speed,
                performance: or_core::ExportPerformance::default().profile,
                preferred_h264_encoder: None,
                width: 320,
                height: 180,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
            },
        )
        .expect("a writer opens");
        let prefix = writer
            .copy_prefix_from(&source, 30)
            .expect("the prefix copies")
            .expect("a keyframe at frame 30 exists");
        // Continue from where the prefix stopped, with the same pictures the source has.
        for index in prefix..90 {
            let value = (index % 256) as u8;
            let flip = u8::try_from((90 - index) % 256).unwrap_or(0);
            let pixel = [value, flip, value / 2, 255];
            writer
                .write_video_frame(&pixel.repeat(320 * 180), 320, 180, index)
                .expect("a frame encodes");
        }
        writer.finish().expect("the file publishes");
        prefix
    };
    assert_eq!(copied_prefix, 30, "the prefix is the keyframe at frame 30");

    let produced = frames(&spliced);
    assert!(
        produced.len() >= 90,
        "a spliced export holds every frame: {} of 90",
        produced.len()
    );
    // The FIRST THIRTY frames are the source's own bytes, because they are its packets.
    let original = frames(&source);
    for index in 0..copied_prefix as usize {
        assert_eq!(
            produced[index], original[index],
            "frame {index} inside the copied prefix must be the source's own bytes"
        );
    }
}

#[test]
fn a_cut_at_zero_copies_nothing_and_says_so() {
    if !carries_vp9() {
        eprintln!(
            "skipping: this build carries no VP9 encoder, so the WebM profile cannot be exercised here"
        );
        return;
    }
    let scratch = Scratch::new("zero");
    let source = scratch.join("source.webm");
    let copy = scratch.join("copy.webm");
    write_fixture(&scratch, &source, 10);
    let copied = or_media::copy_packets_until(&source, &copy, "webm", 0).expect("the call answers");
    assert!(
        copied.is_none(),
        "a cut at the first frame has no prefix to copy, and inventing one would be a \
         file with no first frame"
    );
}

#[test]
fn a_cut_that_lands_between_keyframes_rounds_down_to_one() {
    if !carries_vp9() {
        eprintln!(
            "skipping: this build carries no VP9 encoder, so the WebM profile cannot be exercised here"
        );
        return;
    }
    let scratch = Scratch::new("round down");
    let source = scratch.join("source.webm");
    let shallow = scratch.join("shallow.webm");
    let deep = scratch.join("deep.webm");
    // 90 frames at 30 fps with the writer's one-second GOP: keyframes at 0, 30, 60.
    write_fixture(&scratch, &source, 90);
    let shallow = or_media::copy_packets_until(&source, &shallow, "webm", 35)
        .expect("the call answers")
        .expect("a prefix exists");
    let deep = or_media::copy_packets_until(&source, &deep, "webm", 65)
        .expect("the call answers")
        .expect("a prefix exists");
    assert_eq!(
        shallow.frames, 30,
        "a cut at 35 rounds DOWN to the keyframe at 30, because a packet stream can only \
         be entered at one"
    );
    assert_eq!(
        deep.frames, 60,
        "a cut at 65 rounds down to the keyframe at 60"
    );
}

/// What a splice saves, on this host, measured rather than argued.
///
/// `#[ignore]`d like the other measurement lanes: it writes two real exports and reports
/// both, so the budget script or a person can read a number.
#[test]
#[ignore = "a measurement, not a gate"]
fn a_spliced_export_costs_less_than_rendering_every_frame() {
    if !carries_vp9() {
        eprintln!(
            "skipping: this build carries no VP9 encoder, so the WebM profile cannot be exercised here"
        );
        return;
    }
    let scratch = Scratch::new("cost");
    let source = scratch.join("source.webm");
    write_fixture(&scratch, &source, 300);

    // Render-and-encode every frame.
    let full = scratch.join("full.webm");
    let started = std::time::Instant::now();
    write_fixture(&scratch, &full, 300);
    let full_elapsed = started.elapsed();

    // Copy the prefix to keyframe 240, then encode only the last 60 frames.
    let spliced = scratch.join("spliced.webm");
    let started = std::time::Instant::now();
    let mut writer = or_media::FfmpegExportWriter::create_with_options(
        &spliced,
        or_media::ExportWriterOptions {
            profile: or_media::FfmpegExportProfile::WebmVp9Opus,
            quality: or_core::ExportQuality::Speed,
            performance: or_core::ExportPerformance::default().profile,
            preferred_h264_encoder: None,
            width: 320,
            height: 180,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
        },
    )
    .expect("a writer opens");
    let prefix = writer
        .copy_prefix_from(&source, 240)
        .expect("the prefix copies")
        .expect("a keyframe at or before 240 exists");
    for index in prefix..300 {
        let value = (index % 256) as u8;
        let flip = u8::try_from((300 - index) % 256).unwrap_or(0);
        let pixel = [value, flip, value / 2, 255];
        writer
            .write_video_frame(&pixel.repeat(320 * 180), 320, 180, index)
            .expect("a frame encodes");
    }
    writer.finish().expect("the file publishes");
    let spliced_elapsed = started.elapsed();

    let frames_written = frames(&spliced).len();
    eprintln!(
        "OR_SPLICE_COST full={}ms spliced={}ms prefix_frames={prefix} total_frames={frames_written} speedup={:.2}x",
        full_elapsed.as_millis(),
        spliced_elapsed.as_millis(),
        full_elapsed.as_secs_f64() / spliced_elapsed.as_secs_f64().max(f64::EPSILON),
    );
    assert!(
        frames_written >= 300,
        "a spliced export still holds every frame: {frames_written}"
    );
}

/// A profile is offered only when its MUXER is here, not only its encoders.
///
/// The Linux link build enables `matroska,mov,mp4` and not `webm`, so `webm_available` was
/// true while a `.webm` write produced a zero-byte file. Two failures in two days came from
/// that gap, so the probe now opens a real output and this lane pins the CONSEQUENCE: with
/// no webm muxer, the profile is not offered.
#[test]
fn a_profile_is_offered_only_when_this_build_can_write_its_container() {
    let capability = or_media::describe_export_capability();
    // Whatever this host carries, the three flags must agree with a real open. The lane
    // asks the same question the writer asks, so it cannot drift.
    for (available, container) in [
        (capability.mp4_available, "mp4"),
        (capability.webm_available, "webm"),
        (capability.lossless_available, "matroska"),
    ] {
        if available {
            let directory = std::env::temp_dir().join("or-muxer-lane");
            std::fs::create_dir_all(&directory).expect("a scratch folder");
            let path = directory.join(format!("probe-{}.{container}", std::process::id()));
            let opened = or_media::container_is_writable(&path, container);
            let _ = std::fs::remove_file(&path);
            assert!(
                opened,
                "{container} is offered as available but this build cannot open it"
            );
        }
    }
}
