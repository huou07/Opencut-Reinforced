use or_core::{MediaSourceRef, ProjectDocument, RationalTime, TimeRange};
#[cfg(unix)]
use or_media::SeekableMediaIoCapability;
use or_media::{DecodeError, SnapshotQueue, SoftwareMediaDecoder};
use or_runtime::{
    BudgetLimits, CancellationToken, RenderSnapshot, ResourceBudgetMetrics, RuntimeBudgets,
};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    time::Duration,
};

const FIXTURE: &str = "tests/fixtures/tiny.mkv";
const AUDIO_FIXTURE: &str = "tests/fixtures/tiny.wav";
const MP3_FIXTURE: &str = "tests/fixtures/cc0_music_excerpt.mp3";
const PHONE_FIXTURE: &str = "tests/fixtures/tiny_h264_aac.mp4";
const LONG_FIXTURE: &str = "tests/fixtures/long720_h264_aac.mp4";
const EMPTY_AUDIO_FIXTURE: &str = "tests/fixtures/or-ffv1-empty-audio.mkv";
const BIG_BUCK_BUNNY_FIXTURE: &str = "tests/fixtures/big_buck_bunny_1080p_h264_aac.mp4";
const PHONE_PORTRAIT_FIXTURE: &str = "tests/fixtures/phone_portrait_90_h264_aac.mp4";

fn time(numerator: i64, denominator: u32) -> RationalTime {
    RationalTime::new(numerator, denominator).unwrap()
}

fn snapshot(start: RationalTime, duration: RationalTime) -> RenderSnapshot {
    let project = ProjectDocument::new("generated media fixture");
    RenderSnapshot::from_project(&project, TimeRange::new(start, duration).unwrap())
}

/// The decode budget now charges a frame-threaded decoder's own pooled
/// pictures (~30 MB for the 720p fixture at 8 threads) as well as the frames it
/// returns, so the test ceiling is raised to the production 128 MiB headroom
/// rather than the old 32 MiB that was sized for output frames only.
fn budgets() -> RuntimeBudgets {
    RuntimeBudgets::new(
        BudgetLimits::new(8, 128 * 1024 * 1024).unwrap(),
        BudgetLimits::new(8, 32 * 1024 * 1024).unwrap(),
        BudgetLimits::new(8, 128 * 1024 * 1024).unwrap(),
    )
}

fn fixture_source() -> MediaSourceRef {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    MediaSourceRef::local_file(file_uri(&path)).unwrap()
}

fn phone_fixture_source() -> MediaSourceRef {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(PHONE_FIXTURE);
    MediaSourceRef::local_file(file_uri(&path)).unwrap()
}

fn big_buck_bunny_fixture_source() -> MediaSourceRef {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(BIG_BUCK_BUNNY_FIXTURE);
    MediaSourceRef::local_file(file_uri(&path)).unwrap()
}

fn colour_fixture_source(file_name: &str) -> MediaSourceRef {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file_name);
    MediaSourceRef::local_file(file_uri(&path)).unwrap()
}

fn phone_portrait_fixture_source() -> MediaSourceRef {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(PHONE_PORTRAIT_FIXTURE);
    MediaSourceRef::local_file(file_uri(&path)).unwrap()
}

fn still_image_source(file_name: &str) -> MediaSourceRef {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file_name);
    MediaSourceRef::local_file(file_uri(&path)).unwrap()
}

fn file_uri(path: &Path) -> String {
    #[cfg(windows)]
    let (prefix, path) = ("file:///", path.to_string_lossy().replace('\\', "/"));
    #[cfg(not(windows))]
    let (prefix, path) = ("file://", path.to_string_lossy().into_owned());

    let mut uri = String::from(prefix);
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b':' | b'-' | b'.' | b'_' | b'~') {
            uri.push(char::from(byte));
        } else {
            use std::fmt::Write;
            write!(uri, "%{byte:02X}").unwrap();
        }
    }
    uri
}

/// The import gate must admit media the build can really decode. It sizes its
/// own budgets, so a budget that refuses its own session would turn every
/// import into `DECODE_UNAVAILABLE` — which is what the guided journey caught.
#[test]
fn the_import_decode_gate_admits_a_frame_it_can_decode() {
    let source = phone_fixture_source();
    or_media::video_frame_decodes(&source).expect("a phone H.264 file must decode its first frame");
}

#[test]
fn software_video_seek_produces_an_owned_exact_time_rgba_frame() {
    let snapshot = snapshot(time(1, 4), time(1, 4));
    let budgets = budgets();
    let decoder = SoftwareMediaDecoder::new(&fixture_source(), budgets.clone()).unwrap();
    let queue = SnapshotQueue::new(snapshot, 4).unwrap();
    let cancellation = CancellationToken::new();

    assert_eq!(
        decoder
            .decode_video(snapshot, &queue, &cancellation)
            .unwrap(),
        1
    );
    assert_eq!(queue.capacity(), 4);
    assert_eq!(queue.len(), 1);
    assert_eq!(
        budgets.decode().metrics(),
        ResourceBudgetMetrics {
            in_flight: 1,
            bytes_in_use: 1024,
            peak_in_flight: 1,
            peak_bytes: 1024,
            successful_acquisitions: 1,
            in_flight_rejections: 0,
            byte_rejections: 0,
        }
    );
    let item = queue.try_pop_current().unwrap().unwrap();
    let frame = item.into_value();
    assert_eq!(frame.descriptor().width(), 16);
    assert_eq!(frame.descriptor().height(), 16);
    assert_eq!(frame.descriptor().timing().timestamp(), time(1, 4));
    assert_eq!(frame.pixels().len(), 16 * 16 * 4);
    assert_eq!(frame.pixels()[3], 255);
    assert_eq!(budgets.decode().bytes_in_use(), 16 * 16 * 4);

    drop(frame);
    assert_eq!(budgets.decode().bytes_in_use(), 0);
    assert_eq!(budgets.decode().metrics().in_flight, 0);
    assert_eq!(budgets.decode().metrics().peak_bytes, 1024);
}

#[cfg(unix)]
#[test]
fn software_decoder_uses_transient_seekable_io_for_a_saf_source() {
    let source = MediaSourceRef::android_saf_document_uri(
        "content://com.android.providers.media.documents/document/video%3A42",
    )
    .unwrap();
    assert!(source.to_file_path().is_err());
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    let capability =
        SeekableMediaIoCapability::from_file(std::fs::File::open(path).unwrap()).unwrap();
    let decoder = SoftwareMediaDecoder::new_with_seekable_io(capability, budgets()).unwrap();
    let frame = decoder
        .decode_video_frame_at(time(1, 4), &CancellationToken::new())
        .unwrap()
        .unwrap();

    assert_eq!(frame.descriptor().timing().timestamp(), time(1, 4));
    assert_eq!(frame.pixels().len(), 16 * 16 * 4);
}

#[cfg(unix)]
#[test]
fn seekable_saf_probe_returns_metadata_accepted_by_the_core_import_matrix() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    let capability =
        SeekableMediaIoCapability::from_file(std::fs::File::open(path).unwrap()).unwrap();
    let size = capability.len();
    let output = or_media::probe_seekable_media(&capability).unwrap();
    let metadata = or_core::parse_media_probe_output(&output, size).unwrap();

    assert!(
        metadata
            .format_names()
            .iter()
            .any(|name| name == "matroska")
    );
    assert_eq!(metadata.streams().len(), 2);
    assert_eq!(metadata.duration().unwrap().numerator(), 1);
    assert_eq!(metadata.duration().unwrap().denominator(), 2);
    match &metadata.streams()[0] {
        or_core::MediaStreamMetadata::Video(video) => {
            assert_eq!(video.codec_name(), Some("ffv1"));
            assert_eq!((video.width(), video.height()), (16, 16));
        }
        _ => panic!("expected fixture video stream"),
    }
    match &metadata.streams()[1] {
        or_core::MediaStreamMetadata::Audio(audio) => {
            assert_eq!(audio.codec_name(), Some("pcm_s16le"));
            assert_eq!(audio.sample_rate(), Some(8_000));
            assert_eq!(audio.channels(), Some(1));
        }
        _ => panic!("expected fixture audio stream"),
    }
}

#[cfg(unix)]
#[test]
fn seekable_saf_probe_ignores_mp3_attached_cover_art() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cc0_music_excerpt.mp3");
    let capability =
        SeekableMediaIoCapability::from_file(std::fs::File::open(path).unwrap()).unwrap();
    let size = capability.len();
    let output = or_media::probe_seekable_media(&capability).unwrap();
    let metadata = or_core::parse_media_probe_output(&output, size).unwrap();

    assert!(metadata.format_names().iter().any(|name| name == "mp3"));
    assert_eq!(metadata.streams().len(), 1);
    assert!(matches!(
        &metadata.streams()[0],
        or_core::MediaStreamMetadata::Audio(audio)
            if audio.codec_name() == Some("mp3")
    ));
}

#[cfg(unix)]
#[test]
fn software_decoder_reads_mp3_audio_through_seekable_saf_io() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(MP3_FIXTURE);
    let capability =
        SeekableMediaIoCapability::from_file(std::fs::File::open(path).unwrap()).unwrap();
    let decoder = SoftwareMediaDecoder::new_with_seekable_io(capability, budgets()).unwrap();
    let snapshot = snapshot(time(1, 10), time(1, 8));
    let queue = SnapshotQueue::new(snapshot, 16).unwrap();
    let cancellation = CancellationToken::new();

    assert!(
        decoder
            .decode_audio(snapshot, &queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut decoded_sample_frames = 0;
    while let Some(item) = queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        decoded_sample_frames += chunk.sample_frames();
    }
    assert!(decoded_sample_frames > 0);
}

#[cfg(unix)]
#[test]
fn software_decoder_reads_successive_mp3_preview_windows_through_seekable_saf_io() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(MP3_FIXTURE);
    let capability =
        SeekableMediaIoCapability::from_file(std::fs::File::open(path).unwrap()).unwrap();
    let decoder = SoftwareMediaDecoder::new_with_seekable_io(capability, budgets()).unwrap();
    let cancellation = CancellationToken::new();

    // Exercise repeated independent seeks across the first second of preview
    // audio using the decoder's bounded 125 ms output window.
    for window in 0..8 {
        let start = time(i64::from(window), 8);
        let snapshot = snapshot(start, time(1, 8));
        let queue = SnapshotQueue::new(snapshot, 16).unwrap();
        let emitted = decoder
            .decode_audio(snapshot, &queue, &cancellation)
            .unwrap();
        assert!(emitted > 0, "MP3 preview window {window} produced no audio");
        while queue.try_pop_current().unwrap().is_some() {}
    }
}

#[test]
fn software_video_preview_holds_the_preceding_source_presentation_timestamp() {
    let decoder = SoftwareMediaDecoder::new(&fixture_source(), budgets()).unwrap();
    let cancellation = CancellationToken::new();

    let frame = decoder
        .decode_video_frame_at(time(3, 8), &cancellation)
        .unwrap()
        .unwrap();

    assert_eq!(frame.descriptor().timing().timestamp(), time(1, 4));
    assert_eq!(frame.pixels().len(), 16 * 16 * 4);
}

#[test]
fn software_video_session_reuses_sequential_decode_and_seeks_on_discontinuity() {
    let baseline_budgets = budgets();
    let baseline_decoder = SoftwareMediaDecoder::new(&fixture_source(), baseline_budgets).unwrap();
    let cancellation = CancellationToken::new();
    let baseline_started = Instant::now();
    for _ in 0..4 {
        let preceding = baseline_decoder
            .decode_video_frame_at(time(1, 4), &cancellation)
            .unwrap()
            .unwrap();
        let sequential = baseline_decoder
            .decode_video_frame_at(time(3, 10), &cancellation)
            .unwrap()
            .unwrap();
        assert_eq!(preceding.descriptor().timing().timestamp(), time(1, 4));
        assert_eq!(preceding.pixels(), sequential.pixels());
    }
    let baseline_elapsed = baseline_started.elapsed();

    let runtime_budgets = budgets();
    let decoder = SoftwareMediaDecoder::new(&fixture_source(), runtime_budgets.clone()).unwrap();
    let session_started = Instant::now();
    let mut session = decoder.open_video_session(&cancellation).unwrap();
    for _ in 0..4 {
        let preceding = session
            .frame_at(time(1, 4), &cancellation)
            .unwrap()
            .unwrap();
        let sequential = session
            .frame_at(time(3, 10), &cancellation)
            .unwrap()
            .unwrap();
        assert_eq!(preceding.descriptor().timing().timestamp(), time(1, 4));
        assert_eq!(preceding.pixels(), sequential.pixels());
    }
    let session_elapsed = session_started.elapsed();
    assert_eq!(session.metrics().seeks, 4);
    assert_eq!(session.metrics().decoded_frames, 4);
    eprintln!(
        "OR_DECODER_SESSION_MEASUREMENT baseline_opens=8 baseline_seeks=8 baseline_elapsed_us={} session_opens=1 session_seeks={} session_decoded_frames={} session_elapsed_us={} session_peak_decode_bytes={}",
        baseline_elapsed.as_micros(),
        session.metrics().seeks,
        session.metrics().decoded_frames,
        session_elapsed.as_micros(),
        runtime_budgets.decode().metrics().peak_bytes,
    );

    let forward_jump = session
        .frame_at(time(2, 1), &cancellation)
        .unwrap()
        .unwrap();
    assert_eq!(forward_jump.descriptor().timing().timestamp(), time(1, 4));
    assert_eq!(session.metrics().seeks, 4);

    let discontinuous = session
        .frame_at(RationalTime::ZERO, &cancellation)
        .unwrap()
        .unwrap();
    assert_eq!(
        discontinuous.descriptor().timing().timestamp(),
        RationalTime::ZERO
    );
    assert_eq!(session.metrics().seeks, 5);
    assert_eq!(session.metrics().decoded_frames, 6);
    drop((forward_jump, discontinuous, session));
    assert_eq!(runtime_budgets.decode().bytes_in_use(), 0);
}

#[test]
fn still_images_hold_the_first_frame_for_any_source_time() {
    let cancellation = CancellationToken::new();
    let mut decoded = 0;
    for fixture in [
        "tiny_still.png",
        "tiny_still.jpg",
        "tiny_still.tiff",
        "tiny_still.exr",
    ] {
        // Release builds are deliberately minimal; a format whose decoder was
        // compiled out must not turn this into a false failure.
        let Ok(decoder) = SoftwareMediaDecoder::new(&still_image_source(fixture), budgets()) else {
            continue;
        };
        let Ok(Some(first)) = decoder.decode_video_frame_at(RationalTime::ZERO, &cancellation)
        else {
            continue;
        };
        let later = decoder
            .decode_video_frame_at(time(9, 1), &cancellation)
            .unwrap()
            .unwrap();
        assert_eq!(first.descriptor().width(), 16, "{fixture}");
        assert_eq!(first.descriptor().height(), 16, "{fixture}");
        assert_eq!(first.pixels(), later.pixels(), "{fixture}");
        assert_eq!(first.pixels()[3], 255, "{fixture}");

        let mut session = decoder.open_video_session(&cancellation).unwrap();
        let at_start = session
            .frame_at(RationalTime::ZERO, &cancellation)
            .unwrap()
            .unwrap();
        let later = session
            .frame_at(time(9, 1), &cancellation)
            .unwrap()
            .unwrap();
        let earlier = session
            .frame_at(time(1, 2), &cancellation)
            .unwrap()
            .unwrap();
        assert_eq!(at_start.pixels(), later.pixels(), "{fixture}");
        assert_eq!(at_start.pixels(), earlier.pixels(), "{fixture}");
        assert_eq!(session.metrics().seeks, 0, "{fixture}");
        assert_eq!(session.metrics().decoded_frames, 1, "{fixture}");

        let snapshot = snapshot(time(9, 1), time(1, 1));
        let queue = SnapshotQueue::new(snapshot, 2).unwrap();
        assert_eq!(
            decoder
                .decode_video(snapshot, &queue, &cancellation)
                .unwrap(),
            1,
            "{fixture}"
        );
        decoded += 1;
    }
    assert!(decoded > 0, "at least one still-image format must decode");
}

#[test]
fn cancelled_software_video_seek_returns_before_opening_media() {
    let decoder = SoftwareMediaDecoder::new(&fixture_source(), budgets()).unwrap();
    let cancellation = CancellationToken::new();
    cancellation.cancel();

    assert!(matches!(
        decoder.decode_video_frame_at(time(1, 4), &cancellation),
        Err(DecodeError::Cancelled)
    ));
}

#[test]
fn cancelled_software_video_session_returns_before_opening_media() {
    let missing = std::env::temp_dir().join(format!(
        "or-missing-video-session-{}.mkv",
        std::process::id()
    ));
    let source = MediaSourceRef::local_file(file_uri(&missing)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let cancellation = CancellationToken::new();
    cancellation.cancel();

    assert!(matches!(
        decoder.open_video_session(&cancellation),
        Err(DecodeError::Cancelled)
    ));
}

#[test]
fn software_audio_seek_resamples_and_clips_to_the_exact_requested_range() {
    let snapshot = snapshot(time(1, 4), time(1, 4));
    let decoder = SoftwareMediaDecoder::new(&fixture_source(), budgets()).unwrap();
    let queue = SnapshotQueue::new(snapshot, 8).unwrap();
    let cancellation = CancellationToken::new();

    assert!(
        decoder
            .decode_audio(snapshot, &queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut sample_frames = 0;
    while let Some(item) = queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        sample_frames += chunk.sample_frames();
    }
    assert_eq!(sample_frames, 12_000);
}

#[test]
fn software_decoder_reads_audio_only_pcm_wav() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(AUDIO_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let snapshot = snapshot(time(0, 1), time(1, 4));
    let queue = SnapshotQueue::new(snapshot, 16).unwrap();
    let cancellation = CancellationToken::new();
    assert!(
        decoder
            .decode_audio(snapshot, &queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut decoded_sample_frames = 0;
    while let Some(item) = queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        decoded_sample_frames += chunk.sample_frames();
    }
    assert_eq!(decoded_sample_frames, 12_000);
}

#[test]
fn transcription_audio_streams_bounded_mono_16khz_pcm_wav() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(AUDIO_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let mut wav = Cursor::new(Vec::new());
    let sample_frames = decoder
        .write_transcription_wav(&mut wav, 1_000, &CancellationToken::new())
        .unwrap();

    assert_eq!(sample_frames, 8_000);
    assert_eq!(wav.position() as usize, wav.get_ref().len());
    let bytes = wav.into_inner();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 1);
    assert_eq!(
        u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
        16_000
    );
    assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 16);
    assert_eq!(
        u32::from_le_bytes(bytes[40..44].try_into().unwrap()),
        16_000
    );
    assert_eq!(bytes.len(), 44 + 16_000);
}

#[test]
fn transcription_audio_preserves_nonzero_source_start_as_silence() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny_offset.mkv");
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let mut wav = Cursor::new(Vec::new());
    let sample_frames = decoder
        .write_transcription_wav(&mut wav, 1_000, &CancellationToken::new())
        .unwrap();
    let bytes = wav.into_inner();

    assert_eq!(sample_frames, 12_000);
    assert!(bytes[44..44 + 4_000 * 2].iter().all(|sample| *sample == 0));
    assert!(bytes[44 + 4_000 * 2..].iter().any(|sample| *sample != 0));
}

#[test]
fn transcription_audio_preserves_forward_timestamp_gaps_as_silence() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny_gap.mkv");
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let mut wav = Cursor::new(Vec::new());
    let sample_frames = decoder
        .write_transcription_wav(&mut wav, 1_000, &CancellationToken::new())
        .unwrap();
    let bytes = wav.into_inner();
    let gap_start = 3_000;
    let gap_end = 6_700;
    let gap = &bytes[44 + gap_start * 2..44 + gap_end * 2];

    assert!((8_000..=8_016).contains(&sample_frames));
    assert!(gap.iter().all(|sample| *sample == 0));
    assert!(
        bytes[44..44 + gap_start * 2]
            .iter()
            .any(|sample| *sample != 0)
    );
    assert!(bytes[44 + gap_end * 2..].iter().any(|sample| *sample != 0));
}

#[test]
fn transcription_audio_rejects_duration_overrun_and_cancellation() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(AUDIO_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let mut wav = Cursor::new(Vec::new());
    assert!(matches!(
        decoder.write_transcription_wav(&mut wav, 200, &CancellationToken::new()),
        Err(DecodeError::TranscriptionAudioTooLarge)
    ));

    let mut nonempty = Cursor::new(vec![1]);
    assert!(matches!(
        decoder.write_transcription_wav(&mut nonempty, 1_000, &CancellationToken::new()),
        Err(DecodeError::InvalidTranscriptionWavDestination)
    ));
    assert_eq!(nonempty.get_ref(), &[1]);

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let mut wav = Cursor::new(Vec::new());
    assert!(matches!(
        decoder.write_transcription_wav(&mut wav, 1_000, &cancelled),
        Err(DecodeError::Cancelled)
    ));
    assert!(wav.into_inner().is_empty());
}

#[test]
fn transcription_audio_accepts_packaged_aac_and_mp3_decoders() {
    for fixture in [PHONE_FIXTURE, MP3_FIXTURE] {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(fixture);
        let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
        let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
        let mut wav = Cursor::new(Vec::new());
        let sample_frames = decoder
            .write_transcription_wav(&mut wav, 60_000, &CancellationToken::new())
            .unwrap();
        let bytes = wav.into_inner();

        assert!(sample_frames > 0, "fixture {fixture} produced no audio");
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
            16_000
        );
        assert_eq!(
            u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize,
            bytes.len() - 44
        );
    }
}

#[test]
fn software_decoder_reads_audio_only_mp3() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(MP3_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let snapshot = snapshot(time(0, 1), time(1, 8));
    let queue = SnapshotQueue::new(snapshot, 16).unwrap();
    let cancellation = CancellationToken::new();
    assert!(
        decoder
            .decode_audio(snapshot, &queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut decoded_sample_frames = 0;
    let mut first_timestamp = None;
    let mut final_end = None;
    while let Some(item) = queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        first_timestamp.get_or_insert(chunk.timestamp());
        final_end = Some(
            chunk
                .timestamp()
                .checked_add(time(chunk.sample_frames() as i64, 48_000))
                .unwrap(),
        );
        decoded_sample_frames += chunk.sample_frames();
    }
    assert!(decoded_sample_frames > 0);
    assert!(
        first_timestamp.is_some_and(|timestamp| {
            timestamp > RationalTime::ZERO && timestamp < time(1, 100)
        })
    );
    // The last chunk ends at the range end or one sample past it: the sample
    // that straddles the end belongs to the range, because it is the sample
    // covering the range's last frame (see the audio mixer's R3c). More than
    // one sample of overshoot would be audio the caller did not ask for.
    let end = time(1, 8);
    let final_end = final_end.unwrap();
    assert!(final_end >= end.checked_sub(time(1, 48_000)).unwrap());
    assert!(final_end <= end.checked_add(time(1, 48_000)).unwrap());
}

#[test]
fn software_decoder_reads_h264_video_and_aac_audio_from_phone_mp4() {
    let decoder = SoftwareMediaDecoder::new(&phone_fixture_source(), budgets()).unwrap();
    let cancellation = CancellationToken::new();

    let frame = decoder
        .decode_video_frame_at(time(1, 4), &cancellation)
        .unwrap()
        .unwrap();
    assert_eq!(
        (frame.descriptor().width(), frame.descriptor().height()),
        (32, 24)
    );
    assert_eq!(frame.pixels().len(), 32 * 24 * 4);

    let audio_snapshot = snapshot(time(0, 1), time(1, 8));
    let audio_queue = SnapshotQueue::new(audio_snapshot, 8).unwrap();
    assert!(
        decoder
            .decode_audio(audio_snapshot, &audio_queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut decoded_sample_frames = 0;
    while let Some(item) = audio_queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        decoded_sample_frames += chunk.sample_frames();
    }
    assert_eq!(decoded_sample_frames, 6_000);

    // AAC packets can begin before the requested edit point. Seeking with the
    // codec's priming interval must still produce an exact half-open range.
    let audio_snapshot = snapshot(time(1, 4), time(1, 8));
    let audio_queue = SnapshotQueue::new(audio_snapshot, 8).unwrap();
    assert!(
        decoder
            .decode_audio(audio_snapshot, &audio_queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut decoded_sample_frames = 0;
    while let Some(item) = audio_queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        decoded_sample_frames += chunk.sample_frames();
    }
    assert_eq!(decoded_sample_frames, 6_000);
}

#[test]
fn software_decoder_reads_real_1080p_h264_and_surround_aac_media() {
    let decoder = SoftwareMediaDecoder::new(&big_buck_bunny_fixture_source(), budgets()).unwrap();
    let cancellation = CancellationToken::new();

    let frame = decoder
        .decode_video_frame_at(time(1, 4), &cancellation)
        .unwrap()
        .unwrap();
    assert_eq!(
        (frame.descriptor().width(), frame.descriptor().height()),
        (1920, 1080)
    );
    assert_eq!(frame.pixels().len(), 1920 * 1080 * 4);
    drop(frame);

    let audio_snapshot = snapshot(time(1, 4), time(1, 8));
    let audio_queue = SnapshotQueue::new(audio_snapshot, 8).unwrap();
    assert!(
        decoder
            .decode_audio(audio_snapshot, &audio_queue, &cancellation)
            .unwrap()
            > 0
    );
    let mut decoded_sample_frames = 0;
    while let Some(item) = audio_queue.try_pop_current().unwrap() {
        let chunk = item.into_value();
        assert_eq!(chunk.sample_rate(), 48_000);
        assert_eq!(chunk.channels(), 2);
        decoded_sample_frames += chunk.sample_frames();
    }
    assert_eq!(decoded_sample_frames, 6_000);
}

#[test]
fn software_decoder_applies_phone_display_rotation_to_h264_video() {
    let decoder = SoftwareMediaDecoder::new(&phone_portrait_fixture_source(), budgets()).unwrap();
    let cancellation = CancellationToken::new();
    let frame = decoder
        .decode_video_frame_at(time(1, 4), &cancellation)
        .unwrap()
        .unwrap();

    assert_eq!(
        (frame.descriptor().width(), frame.descriptor().height()),
        (1080, 1920)
    );
    assert_eq!(frame.pixels().len(), 1080 * 1920 * 4);
}

#[cfg(unix)]
#[test]
fn granted_private_file_decodes_without_reopening_and_clones_have_independent_cursors() {
    use std::{
        fs::{File, Permissions},
        io::Read,
        os::unix::fs::PermissionsExt,
        time::{SystemTime, UNIX_EPOCH},
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "or-granted-private-{}-{stamp}.mkv",
        std::process::id()
    ));
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    std::fs::copy(fixture, &path).unwrap();
    let file = File::open(&path).unwrap();
    let raw_fd = std::os::fd::AsRawFd::as_raw_fd(&file);
    std::fs::set_permissions(&path, Permissions::from_mode(0o000)).unwrap();
    // Normal unprivileged CI cannot reopen this inode. The existing grant can
    // still read it; this matches provider-owned private Android media.
    assert!(
        File::open(&path).is_err(),
        "Run this permission guard without root privileges"
    );
    #[cfg(target_os = "linux")]
    assert!(File::open(format!("/proc/self/fd/{raw_fd}")).is_err());
    #[cfg(not(target_os = "linux"))]
    let _ = raw_fd;
    let mut direct = &file;
    let mut header = [0; 4];
    direct.read_exact(&mut header).unwrap();
    assert_eq!(header, [0x1a, 0x45, 0xdf, 0xa3]);
    let capability = SeekableMediaIoCapability::from_file(file).unwrap();
    let first = SoftwareMediaDecoder::new_with_seekable_io(capability.clone(), budgets()).unwrap();
    let second = SoftwareMediaDecoder::new_with_seekable_io(capability, budgets()).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..8 {
                let frame = first
                    .decode_video_frame_at(time(1, 4), &CancellationToken::new())
                    .unwrap()
                    .unwrap();
                assert_eq!(frame.descriptor().timing().timestamp(), time(1, 4));
                assert_eq!(frame.pixels().len(), 1024);
            }
        });
        scope.spawn(|| {
            for _ in 0..8 {
                let frame = second
                    .decode_video_frame_at(time(3, 4), &CancellationToken::new())
                    .unwrap()
                    .unwrap();
                // tiny.mkv carries frames only through 1/4, so a later target
                // correctly resolves to the greatest frame at or before it;
                // the file-path decoder agrees (see scratch parity probe).
                assert_eq!(frame.descriptor().timing().timestamp(), time(1, 4));
                assert_eq!(frame.pixels().len(), 1024);
            }
        });
    });
    drop(first);
    drop(second);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn software_decoder_treats_a_track_with_no_audio_packets_as_silence() {
    // Matroska indexes keyframes, so a seek aimed at the audio stream of a file
    // whose audio track carries no packets fails with a bare error that FFmpeg
    // reports as "Operation not permitted". That failure used to abort an export
    // before its first frame; the track has to read as silence instead.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(EMPTY_AUDIO_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).unwrap();
    let decoder = SoftwareMediaDecoder::new(&source, budgets()).unwrap();
    let snapshot = snapshot(time(0, 1), time(1, 2));
    let queue = SnapshotQueue::new(snapshot, 16).unwrap();
    let cancellation = CancellationToken::new();

    let decoded = decoder
        .decode_audio(snapshot, &queue, &cancellation)
        .expect("an audio track with no packets decodes as silence, not an error");
    assert_eq!(decoded, 0);
    assert!(queue.try_pop_current().unwrap().is_none());
}

/// Decodes one snapshot into a flat stereo buffer.
fn collect_audio(decoder: &SoftwareMediaDecoder, snap: RenderSnapshot) -> Vec<f32> {
    let queue: SnapshotQueue<or_media::AudioChunk> =
        SnapshotQueue::new(snap, 64).expect("the test queue capacity is valid");
    let decoder_queue = queue.clone();
    let cancellation = CancellationToken::new();
    let decoded = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sink = Arc::clone(&decoded);
    std::thread::scope(|scope| {
        let handle = scope.spawn(move || decoder.decode_audio(snap, &decoder_queue, &cancellation));
        loop {
            match queue.try_pop_current() {
                Ok(Some(item)) => sink
                    .lock()
                    .expect("the sample sink is not poisoned")
                    .extend_from_slice(item.into_value().samples()),
                Ok(None) if handle.is_finished() => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                Err(_) => break,
            }
        }
        handle
            .join()
            .expect("the decode worker does not panic")
            .expect("the window decodes");
    });
    let sink = decoded.lock().expect("the sample sink is not poisoned");
    sink.clone()
}

/// The decoder's audio budget has to hold one window of the fixture; the
/// decode budget holds the frame-thread pool charge (~30 MB at 720p/8 threads)
/// plus the output frames, so it matches the production decode ceiling headroom.
fn roomy_budgets() -> RuntimeBudgets {
    RuntimeBudgets::new(
        BudgetLimits::new(8, 32 * 1024 * 1024).expect("nonzero render budget"),
        BudgetLimits::new(512, 512 * 1024 * 1024).expect("nonzero audio budget"),
        BudgetLimits::new(8, 128 * 1024 * 1024).expect("nonzero decode budget"),
    )
}

/// A forward jump long enough to be a scrub MUST seek, not decode every frame.
///
/// The session defines a discontinuity as a target EARLIER than the last
/// request, so before this lane a five-second jump forward decoded all 120
/// frames in between — 143 ms of work to present one picture on the six-second
/// fixture, and minutes on a long source. Playback only ever asks for one frame
/// at a time, so nothing in the product noticed.
///
/// The decision is made from the stream's declared frame rate, before a single
/// frame is decoded, because the break-even measured on this host is a count of
/// frames: a seek costs 42.8 ms on a sparse-GOP source and 10.3 ms on a dense one,
/// against ~1.0 ms per walked frame.
#[test]
fn a_forward_jump_seeks_before_walking_every_frame() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(LONG_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).expect("the fixture path is a URI");
    let decoder = SoftwareMediaDecoder::new(&source, roomy_budgets()).expect("the fixture opens");
    let cancellation = CancellationToken::new();
    let mut session = decoder.open_video_session(&cancellation).unwrap();
    session
        .frame_at(time(1, 24), &cancellation)
        .unwrap()
        .unwrap();
    let before = session.metrics();
    let frame = session
        .frame_at(time(5, 1), &cancellation)
        .unwrap()
        .unwrap();
    let after = session.metrics();
    eprintln!(
        "OR_DECODER_FORWARD_JUMP seeks={} decoded={} presented={}/{}",
        after.seeks - before.seeks,
        after.decoded_frames - before.decoded_frames,
        frame.descriptor().timing().timestamp().numerator(),
        frame.descriptor().timing().timestamp().denominator(),
    );
    assert_eq!(
        after.seeks - before.seeks,
        1,
        "a five-second forward jump must ask the container for a keyframe instead of walking"
    );
}

/// A seek that still had to walk most of the span teaches the next jump to walk.
///
/// A seek lands on the keyframe at or BEFORE its target. On this fixture, whose
/// 144 frames share one keyframe, the seek bought almost nothing — so the session
/// records what the seek still cost and raises its own limit by that much. The
/// second identical jump then walks, because walking is what the evidence says
/// is cheaper here.
#[test]
fn a_seek_that_still_walked_teaches_the_next_jump_to_walk() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(LONG_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).expect("the fixture path is a URI");
    let decoder = SoftwareMediaDecoder::new(&source, roomy_budgets()).expect("the fixture opens");
    let cancellation = CancellationToken::new();
    let mut session = decoder.open_video_session(&cancellation).unwrap();
    session
        .frame_at(time(1, 24), &cancellation)
        .unwrap()
        .unwrap();
    let jump = |session: &mut or_media::VideoDecodeSession| {
        let before = session.metrics();
        session
            .frame_at(time(5, 1), &cancellation)
            .unwrap()
            .unwrap();
        let after = session.metrics();
        after.seeks - before.seeks
    };
    assert_eq!(jump(&mut session), 1, "the first long jump seeks");
    session
        .frame_at(RationalTime::ZERO, &cancellation)
        .unwrap()
        .unwrap();
    assert_eq!(
        jump(&mut session),
        0,
        "a second identical jump must not pay for a seek the first one proved fruitless"
    );
}

/// One-frame steps — what playback asks for — must never seek.
#[test]
fn a_one_frame_step_never_seeks() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(LONG_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).expect("the fixture path is a URI");
    let decoder = SoftwareMediaDecoder::new(&source, roomy_budgets()).expect("the fixture opens");
    let cancellation = CancellationToken::new();
    let mut session = decoder.open_video_session(&cancellation).unwrap();
    session
        .frame_at(RationalTime::ZERO, &cancellation)
        .unwrap()
        .unwrap();
    let before = session.metrics();
    for step in 1..=30_i64 {
        let frame = session
            .frame_at(time(step, 24), &cancellation)
            .unwrap()
            .unwrap();
        let presented = frame.descriptor().timing().timestamp();
        assert!(
            presented.is_zero() || presented <= time(step, 24),
            "step {step} presented {}/{} after the time it asked for",
            presented.numerator(),
            presented.denominator(),
        );
    }
    let after = session.metrics();
    assert_eq!(
        after.seeks - before.seeks,
        0,
        "sequential playback must not seek"
    );
}

/// A window decoded on its own must carry the same waveform a continuous
/// decode of the same span produces.
///
/// A codec frame depends on the frame before it: AAC overlaps and adds
/// adjacent MDCT windows, an MP3 frame borrows bits from the one before, and
/// the resampler keeps filter history. A seek to the window's start throws all
/// of that away unless the decode is primed with lead-in, and the container's
/// own declared priming is not enough — an AAC track in MP4 declares
/// `initial_padding` 0. The decoder therefore primes with two codec frames of
/// history. Before that lead-in every window started on the wrong waveform:
/// the assistant's exported narration clicked at each 250 ms block boundary and
/// the cached and streaming mixers disagreed by up to a tenth of full scale on
/// exactly the frame boundaries a window begins on.
#[test]
fn an_audio_window_decoded_alone_matches_a_continuous_decode() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(LONG_FIXTURE);
    let source = MediaSourceRef::local_file(file_uri(&path)).expect("the fixture path is a URI");
    let open = || SoftwareMediaDecoder::new(&source, roomy_budgets()).expect("the fixture opens");
    // 1600 frames is one 30 fps frame: the block size an export mixes with.
    const WINDOW: i64 = 1600;
    let whole = collect_audio(&open(), snapshot(time(0, 1), time(4, 1)));
    let mut worst = 0.0_f32;
    for block in 1..16_i64 {
        let target = block * WINDOW;
        let window = collect_audio(
            &open(),
            snapshot(time(target, 48_000), time(WINDOW, 48_000)),
        );
        assert_eq!(
            window.len(),
            (WINDOW as usize) * 2,
            "window {block} decoded a different number of samples"
        );
        for (index, sample) in window.iter().enumerate() {
            let reference = whole[(target as usize) * 2 + index];
            worst = worst.max((sample - reference).abs());
        }
    }
    // One 16-bit LSB, which is the quantum the export writes anyway. The
    // resampler's own float rounding leaves a few hundredths of an LSB even
    // with the lead-in, so anything below one is exact as far as the product is
    // concerned; the defect this guards sat at 1e-1, over three thousand LSBs.
    assert!(
        worst < 1.0 / 32768.0,
        "a windowed decode drifted from the continuous decode by {worst:e}, more than one 16-bit LSB"
    );
}

/// The corner colours of the colour fixtures' four quadrants.
///
/// Sampled at the centre of each quadrant rather than at a corner, because a
/// corner pixel is a chroma block shared with its neighbour and would report a
/// colour the fixture does not actually hold there.
const QUADRANT_SAMPLES: [(usize, usize); 4] = [(32, 32), (96, 32), (32, 96), (96, 96)];

fn quadrant_colours(pixels: &[u8], width: usize) -> Vec<[u8; 3]> {
    QUADRANT_SAMPLES
        .iter()
        .map(|(x, y)| {
            let index = (y * width + x) * 4;
            [pixels[index], pixels[index + 1], pixels[index + 2]]
        })
        .collect()
}

fn decoded_quadrants(file_name: &str) -> Vec<[u8; 3]> {
    let decoder = SoftwareMediaDecoder::new(&colour_fixture_source(file_name), budgets()).unwrap();
    let cancellation = CancellationToken::new();
    let frame = decoder
        .decode_video_frame_at(time(0, 1), &cancellation)
        .unwrap()
        .unwrap();
    quadrant_colours(frame.pixels(), 128)
}

/// The four colours the fixtures hold, as ffmpeg's own decoder reports them.
///
/// `ffmpeg -i or-colour-tagged.mp4 -frames:v 1 -f rawvideo -pix_fmt rgba`
/// gives exactly these on Debian, and the numbers matter: they are what a viewer
/// would see.
const TAGGED_QUADRANTS: [[u8; 3]; 4] =
    [[197, 87, 40], [39, 159, 88], [87, 87, 197], [223, 223, 223]];
const UNTAGGED_QUADRANTS: [[u8; 3]; 4] =
    [[197, 86, 38], [38, 159, 88], [88, 88, 197], [223, 223, 223]];

/// What the TAGGED fixture decodes to when its declaration is ignored.
///
/// Measured by reverting `ColourMatrix::from_space` to answer `Default601` for
/// every declaration. It is the picture this lane exists to be different from,
/// and it is a separate constant rather than "the untagged fixture" because that
/// fixture is a DIFFERENT ENCODE of the same picture: converting it with BT.601
/// lands within two counts of the tagged file's correct answer, so comparing the
/// two would pass on a decoder that ignored the declaration entirely.
const TAGGED_IF_IGNORED: [[u8; 3]; 4] =
    [[187, 79, 43], [49, 176, 90], [88, 81, 192], [223, 223, 223]];

/// Two counts, not one, and the number is measured rather than chosen.
///
/// The same file decodes to `[[197, 87, 40], [39, 159, 88], [87, 87, 197], …]`
/// on Debian's libswscale and `[[198, 88, 40], [39, 160, 89], [88, 89, 198], …]`
/// on the macOS one the gate runs on: the two builds round the same coefficients
/// differently. A one-count tolerance made this lane red on macOS for a decoder
/// that was right, which is the kind of assertion that gets deleted instead of
/// read. The separation that matters is ten counts (see `TAGGED_IF_IGNORED`), so
/// two leaves seven of slack.
const COLOUR_TOLERANCE: u8 = 2;

fn within_tolerance(left: [u8; 3], right: [u8; 3]) -> bool {
    left.iter()
        .zip(right)
        .all(|(l, r)| l.abs_diff(r) <= COLOUR_TOLERANCE)
}

#[test]
fn a_bt709_file_decodes_with_the_matrix_it_declares() {
    let decoded = decoded_quadrants("or-colour-tagged.mp4");
    assert!(
        decoded
            .iter()
            .copied()
            .zip(TAGGED_QUADRANTS)
            .all(|(got, want)| within_tolerance(got, want)),
        "a BT.709 file must decode to the colour it declares: got {decoded:?}, want {TAGGED_QUADRANTS:?}"
    );
    // The assertion above can only fail if the two matrices are far enough
    // apart on this picture, so the separation is asserted rather than assumed.
    assert!(
        decoded
            .iter()
            .copied()
            .zip(TAGGED_IF_IGNORED)
            .any(|(got, ignored)| !within_tolerance(got, ignored)),
        "ignoring the declaration must produce a different picture, or this lane \
         proves nothing: got {decoded:?}, ignoring gives {TAGGED_IF_IGNORED:?}"
    );
}

#[test]
fn an_untagged_file_keeps_the_default_matrix() {
    let decoded = decoded_quadrants("or-colour-untagged.mp4");
    assert!(
        decoded
            .iter()
            .copied()
            .zip(UNTAGGED_QUADRANTS)
            .all(|(got, want)| within_tolerance(got, want)),
        "reading a colour matrix must not change a file that declares BT.601: got {decoded:?}"
    );
}

#[test]
fn a_file_that_declares_no_matrix_keeps_the_default_one() {
    // This fixture is the same picture as the untagged one with the H.264
    // matrix coefficient erased, so it exercises the branch a genuinely
    // unspecified file takes rather than the BT.601 one beside it.
    let decoded = decoded_quadrants("or-colour-unspecified.mp4");
    assert!(
        decoded
            .iter()
            .copied()
            .zip(UNTAGGED_QUADRANTS)
            .all(|(got, want)| within_tolerance(got, want)),
        "an unspecified matrix must fall back to the default: got {decoded:?}"
    );
}

/// Reads four quadrant centres out of OR's own NV12 planes, using the exact
/// arithmetic of the shader that consumes them.
///
/// Copied from `fs_main` in `crates/or_render/src/lib.rs` rather than called
/// through it: this crate does not depend on the renderer, and a lane that
/// asked the renderer to decode the planes it is testing would agree with any
/// change to the renderer's matrix.
fn nv12_quadrants(planes: &[u8]) -> Vec<[u8; 3]> {
    const WIDTH: usize = 128;
    let luma = &planes[..WIDTH * WIDTH];
    let chroma = &planes[WIDTH * WIDTH..];
    QUADRANT_SAMPLES
        .iter()
        .map(|(x, y)| {
            let l = (f64::from(luma[y * WIDTH + x]) - 16.0) / 219.0;
            let index = (y / 2) * WIDTH + (x / 2) * 2;
            let u = (f64::from(chroma[index]) - 128.0) / 224.0;
            let v = (f64::from(chroma[index + 1]) - 128.0) / 224.0;
            [l + 1.4020 * v, l - 0.3441 * u - 0.7141 * v, l + 1.7720 * u]
                .map(|channel: f64| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect()
}

#[test]
fn the_nv12_path_converts_a_bt709_source_into_the_matrix_its_consumers_invert() {
    // The NV12 planes are read by a shader that inverts the BT.601
    // limited-range form (`fs_main` in `crates/or_render/src/lib.rs`), so a
    // BT.709 source has to be converted INTO BT.601 here rather than handed
    // over as BT.709 planes. Decoding the planes with that same arithmetic is
    // the only way to say whether it happened.
    let decoder =
        SoftwareMediaDecoder::new(&colour_fixture_source("or-colour-tagged.mp4"), budgets())
            .unwrap();
    let cancellation = CancellationToken::new();
    let mut session = decoder
        .open_video_session_with_output(
            or_media::DecodeOutput::Nv12 {
                width: 128,
                height: 128,
            },
            &cancellation,
        )
        .unwrap();
    let frame = session
        .frame_at(time(0, 1), &cancellation)
        .unwrap()
        .unwrap();
    let planes = frame.pixels();
    let decoded = crate::nv12_quadrants(planes);
    assert!(
        decoded
            .iter()
            .copied()
            .zip(TAGGED_QUADRANTS)
            .all(|(got, want)| within_tolerance(got, want)),
        "the NV12 path must hand over planes that read back as the declared colour: got {decoded:?}"
    );
}
