//! The audio-only export writes a real WAV of the samples it was given.
//!
//! An audio-only export is only worth having if a stem can be trusted: the file
//! must be playable, must carry every sample it was handed, and must be
//! **exactly** the length of the audio the caller mixed — not rounded to a block
//! boundary. Those are the three things this lane checks, by reading the written
//! file back through FFmpeg rather than by trusting the writer's own accounting.

use or_media::WavPcmExportWriter;
use std::path::PathBuf;

fn destination(name: &str) -> (or_scratch::Scratch, PathBuf) {
    // The guard is returned with the path so the lane keeps it alive and the WAV goes
    // with it. The old version shared ONE fixed folder under `/tmp` between every lane
    // and every run, and removed only the file it was about to write.
    let directory = or_scratch::Scratch::new("wav-stem");
    let path = directory.join(name);
    (directory, path)
}

/// A ramp the reader can recognise sample by sample.
fn ramp(frames: usize) -> Vec<i16> {
    let mut samples = Vec::with_capacity(frames * 2);
    for index in 0..frames {
        let value = i16::try_from(index % 30_000).unwrap_or(0) - 15_000;
        samples.push(value);
        samples.push(value.saturating_neg());
    }
    samples
}

/// Reads back the interleaved samples of a stereo WAV through FFmpeg.
fn read_samples(path: &PathBuf) -> Vec<i16> {
    use ffmpeg_the_third as ffmpeg;
    ffmpeg::init().expect("ffmpeg initialises");
    let mut input = ffmpeg::format::input(path).expect("the WAV opens");
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Audio)
        .expect("the WAV has an audio stream");
    let index = stream.index();
    let context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
        .expect("the stream has parameters");
    let mut decoder = context.decoder().audio().expect("the decoder opens");
    let mut samples = Vec::new();
    let mut audio = ffmpeg::frame::Audio::empty();
    for packet in input.packets() {
        let Ok(packet) = packet else { continue };
        if packet.0.index() != index {
            continue;
        }
        if decoder.send_packet(&packet.1).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut audio).is_ok() {
            let size = audio.samples() * audio.ch_layout().channels() as usize;
            let data = audio.data(0);
            let (words, _) = data.as_chunks::<2>();
            for word in words.iter().take(size) {
                samples.push(i16::from_le_bytes(*word));
            }
        }
    }
    let _ = decoder.send_eof();
    while decoder.receive_frame(&mut audio).is_ok() {
        let size = audio.samples() * audio.ch_layout().channels() as usize;
        let data = audio.data(0);
        let (words, _) = data.as_chunks::<2>();
        for word in words.iter().take(size) {
            samples.push(i16::from_le_bytes(*word));
        }
    }
    samples
}

/// Every sample handed over reaches the file, and nothing else does.
#[test]
fn a_stem_carries_exactly_the_samples_it_was_given() {
    let (_guard, path) = destination("exact.wav");
    // Deliberately not a multiple of the writer's block size: a tail that is
    // dropped or padded is the defect this asserts against.
    let frames = 1_024 * 3 + 517;
    let samples = ramp(frames);
    let mut writer = WavPcmExportWriter::create(&path).expect("the writer opens");
    writer
        .write_audio_frames(&samples)
        .expect("the samples write");
    writer.finish().expect("the stem finishes");
    let read_back = read_samples(&path);
    assert_eq!(
        read_back.len(),
        samples.len(),
        "the stem must carry every sample: wrote {} frames, read {}",
        samples.len() / 2,
        read_back.len() / 2
    );
    assert_eq!(read_back, samples, "the stem must not alter a sample");
}

/// A caller chunking its mix differently gets the same file.
///
/// The mixing loop's block size is not part of the format, so the file must not
/// depend on it. A writer that padded each call to its own block would pass the
/// exactness lane above for one chunk size and fail this one.
#[test]
fn the_file_does_not_depend_on_how_the_caller_chunked() {
    let frames = 5_000;
    let samples = ramp(frames);

    let (_guard_whole, whole) = destination("whole.wav");
    let mut writer = WavPcmExportWriter::create(&whole).expect("the writer opens");
    writer.write_audio_frames(&samples).expect("write");
    writer.finish().expect("finish");

    let (_guard_chunked, chunked) = destination("chunked.wav");
    let mut writer = WavPcmExportWriter::create(&chunked).expect("the writer opens");
    for chunk in samples.chunks(2 * 97) {
        writer.write_audio_frames(chunk).expect("write");
    }
    writer.finish().expect("finish");

    let whole_samples = read_samples(&whole);
    let chunked_samples = read_samples(&chunked);
    assert_eq!(whole_samples.len(), chunked_samples.len());
    assert_eq!(whole_samples, chunked_samples);
}

/// A stem shuts down cleanly with nothing written, rather than leaving a
/// half-published file.
#[test]
fn an_empty_stem_is_an_empty_but_valid_wav() {
    let (_guard, path) = destination("empty.wav");
    let writer = WavPcmExportWriter::create(&path).expect("the writer opens");
    writer.finish().expect("an empty stem still finishes");
    let metadata = std::fs::metadata(&path).expect("the file exists");
    // A 44-byte header with no samples, or the 78-byte variant FFmpeg writes;
    // either is valid, and both are far below one block of audio.
    assert!(
        metadata.len() < 1_024,
        "an empty stem should be only a header, got {} bytes",
        metadata.len()
    );
    assert_eq!(read_samples(&path).len(), 0);
}

/// The format the writer promises is the format the file has.
#[test]
fn the_stem_is_48k_stereo_16_bit() {
    use ffmpeg_the_third as ffmpeg;
    ffmpeg::init().expect("ffmpeg initialises");
    let (_guard, path) = destination("format.wav");
    let mut writer = WavPcmExportWriter::create(&path).expect("the writer opens");
    writer.write_audio_frames(&ramp(1_000)).expect("write");
    writer.finish().expect("finish");
    let input = ffmpeg::format::input(&path).expect("the WAV opens");
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Audio)
        .expect("audio stream");
    let parameters = stream.parameters();
    let decoded = ffmpeg::codec::context::Context::from_parameters(parameters)
        .expect("parameters")
        .decoder()
        .audio()
        .expect("the decoder opens");
    assert_eq!(
        decoded.format(),
        ffmpeg::format::Sample::I16(ffmpeg::format::sample::Type::Packed),
        "a stem must be packed 16-bit PCM"
    );
    assert_eq!(decoded.ch_layout().channels(), 2, "a stem is stereo");
    // Read the rate from the decoder, not from the stream: a WAV's AVStream
    // carries no `rate` of its own (it answers 0/0), while the codec parameters
    // parsed from the `fmt ` chunk hold the real one. `ffprobe` on the same file
    // reports sample_rate=48000, and this is the same field it reads.
    assert_eq!(decoded.rate(), 48_000, "a stem is 48 kHz");
}
