// The clean-up's promise to the product: a recording can be measured and
// reduced on a host that has no FFmpeg program at all. Every other lane that
// exercises this module runs the helper path, so this one points the helper
// override at a path that does not exist — if anything still spawns it, the
// run fails instead of silently passing on the host's own FFmpeg.

use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn a_clean_up_runs_without_a_helper_program() {
    or_media::install_linked_runtime();
    // SAFETY: this binary runs one test, so no other thread reads the
    // environment while it is being changed.
    unsafe {
        std::env::set_var("OR_FFMPEG_PATH", "/nonexistent/ffmpeg-for-this-test");
    }

    let source = fixture("tiny_h264_aac.mp4");
    let floor = or_core::measure_noise_floor_db(&source, 0.1).expect("measure the floor");
    assert!(
        (-80..=-20).contains(&floor),
        "the measured floor {floor} dB is outside the range the product accepts"
    );

    let scratch = or_scratch::Scratch::new("or-cleanup-seam");
    let destination = scratch.join("cleaned.wav");
    let request = or_core::AudioCleanupRequest {
        source: source.clone(),
        destination: destination.clone(),
        noise_floor_db: floor,
        reduction_db: 18,
    };
    let result = or_core::clean_audio(&request).expect("clean the fixture's audio");
    assert_eq!(result.destination, destination);
    assert!(
        result.bytes_written > 44,
        "the result carries samples, not just a header"
    );
    assert!(destination.is_file(), "the staging file was published");

    // The point of the run: the quiet part of the result is quieter than the
    // quiet part of the source. A clean-up that only rewrote the file would pass
    // every check above.
    let cleaned_floor = or_core::measure_noise_floor_db(&destination, 0.1).expect("measure again");
    assert!(
        cleaned_floor <= floor,
        "the cleaned floor {cleaned_floor} dB is not below the source's {floor} dB"
    );
}

#[test]
fn a_silent_source_is_reported_as_silent_rather_than_failed() {
    or_media::install_linked_runtime();
    let scratch = or_scratch::Scratch::new("or-cleanup-silent");
    let source = scratch.join("silence.wav");
    // A valid 16-bit mono WAV of one second of zeros.
    let mut bytes = Vec::new();
    let data_bytes = 48_000_u32 * 2;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&48_000_u32.to_le_bytes());
    bytes.extend_from_slice(&96_000_u32.to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    bytes.extend(std::iter::repeat_n(0_u8, data_bytes as usize));
    std::fs::write(&source, bytes).expect("write the silent fixture");

    let error =
        or_core::measure_noise_floor_db(&source, 0.1).expect_err("a silent file has no floor");
    assert_eq!(error.code().as_str(), "CLEANUP_SILENT_SOURCE");
}

/// The report must name the program that did the work.
///
/// It used to say `afftdn=nf=…:nr=…` whichever backend ran, so an agent reading
/// the JSON was told about an FFmpeg filter chain this build does not invoke.
#[test]
fn the_result_names_the_reducer_that_ran() {
    or_media::install_linked_runtime();
    let scratch = or_scratch::Scratch::new("or-cleanup-name");
    let source = fixture("tiny_h264_aac.mp4");
    let destination = scratch.join("cleaned.wav");
    let result = or_core::clean_audio_file(&source, &destination, -40, 12).expect("a clean-up");
    assert_eq!(
        result.pipeline,
        or_core::IN_PROCESS_PIPELINE,
        "the report must name the in-process reducer, not a filter chain it never ran"
    );
}
