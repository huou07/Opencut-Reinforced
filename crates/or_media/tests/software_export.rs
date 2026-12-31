use ffmpeg_the_third as ffmpeg;
#[cfg(any(unix, windows))]
use or_media::{FfmpegExportProfile, FfmpegExportWriter};
use or_media::{FfmpegSoftwareExportWriter, MatroskaFfv1PcmS16leWriter, SoftwareExportProfile};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

fn install_test_host() {
    #[cfg(unix)]
    {
        if !or_os_adapter_mac_arm::install_host_on_macos() {
            let _ = or_os_adapter_deb_x86::install_host();
        }
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        let _ = or_os_adapter_winx86::install_host_on_windows();
    }
}

/// Whether the only H.264 encoder this host can open is Media Foundation
/// (`h264_mf`), whose MFT encode path crashes in the Bước 1 FFmpeg prefix;
/// the full-writer H.264 test skips with a printed reason until Bước 2 ships
/// the rebuilt LGPL prefix.
fn h264_is_mf_only() -> bool {
    install_test_host();
    let opened: Vec<String> = or_media::probe_h264_encoders()
        .into_iter()
        .filter(|candidate| candidate.opens)
        .map(|candidate| candidate.name)
        .collect();
    !opened.is_empty() && opened.iter().all(|name| name == "h264_mf")
}

impl TestDirectory {
    fn new() -> Self {
        install_test_host();
        loop {
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "or-software-export-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create export test directory: {error}"),
            }
        }
    }

    fn file(&self) -> PathBuf {
        self.0.join("profile.mkv")
    }

    fn webm_file(&self) -> PathBuf {
        self.0.join("profile.webm")
    }

    #[cfg(any(unix, windows))]
    fn mp4_file(&self) -> PathBuf {
        self.0.join("profile.mp4")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn writer_publishes_matroska_with_ffv1_and_pcm_s16le_streams() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.file();
    let mut writer = MatroskaFfv1PcmS16leWriter::create(&path, 4, 2, 24, 1).unwrap();
    let first = vec![255; 4 * 2 * 4];
    let second = vec![64; 4 * 2 * 4];
    writer.write_video_frame(&first, 4, 2, 0).unwrap();
    writer.write_video_frame(&second, 4, 2, 1).unwrap();
    writer.write_audio_frames(&vec![0; 960], 0).unwrap();
    writer.finish().unwrap();

    let input = ffmpeg::format::input(&path).unwrap();
    assert!(
        input
            .format()
            .name()
            .split(',')
            .any(|name| name == "matroska")
    );
    let codecs: Vec<_> = input
        .streams()
        .map(|stream| stream.parameters().id())
        .collect();
    assert!(codecs.contains(&ffmpeg::codec::Id::FFV1));
    assert!(codecs.contains(&ffmpeg::codec::Id::PCM_S16LE));
    assert_eq!(codecs.len(), 2);
}

#[test]
#[ignore = "run against the codec-enabled FFmpeg packaging profile"]
fn writer_publishes_webm_with_vp9_and_opus_streams() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.webm_file();
    let mut writer = FfmpegSoftwareExportWriter::create_with_profile(
        &path,
        SoftwareExportProfile::WebmVp9Opus,
        64,
        48,
        30,
        1,
    )
    .expect("this integration test requires the pinned VP9 and Opus encoders");
    for frame_index in 0..10 {
        let mut rgba = vec![0; 64 * 48 * 4];
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[200, 100, 50, 255]);
        }
        writer
            .write_video_frame(&rgba, 64, 48, frame_index as u64)
            .unwrap();
    }
    for sample_frame_offset in (0..16_000_u64).step_by(2_048) {
        let frames = (16_000 - sample_frame_offset).min(2_048) as usize;
        let samples = vec![8_000_i16; frames * 2];
        writer
            .write_audio_frames(&samples, sample_frame_offset)
            .unwrap();
    }
    writer.finish().unwrap();

    let mut input = ffmpeg::format::input(&path).unwrap();
    assert!(
        input
            .format()
            .name()
            .split(',')
            .any(|name| name == "matroska,webm" || name == "webm")
    );
    let streams: Vec<_> = input
        .streams()
        .map(|stream| (stream.parameters().id(), stream.index()))
        .collect();
    assert_eq!(streams.len(), 2);
    assert!(
        streams
            .iter()
            .any(|(codec, _)| *codec == ffmpeg::codec::Id::VP9)
    );
    assert!(
        streams
            .iter()
            .any(|(codec, _)| *codec == ffmpeg::codec::Id::OPUS)
    );
    let video_stream = input
        .streams()
        .find(|stream| stream.parameters().id() == ffmpeg::codec::Id::VP9)
        .unwrap();
    let video_index = video_stream.index();
    let mut video_decoder =
        ffmpeg::codec::context::Context::from_parameters(video_stream.parameters())
            .unwrap()
            .decoder()
            .video()
            .unwrap();
    let audio_stream = input
        .streams()
        .find(|stream| stream.parameters().id() == ffmpeg::codec::Id::OPUS)
        .unwrap();
    let audio_index = audio_stream.index();
    let mut audio_decoder =
        ffmpeg::codec::context::Context::from_parameters(audio_stream.parameters())
            .unwrap()
            .decoder()
            .audio()
            .unwrap();
    let mut decoded_video_frames = 0;
    let mut decoded_color = None;
    let mut decoded_audio_frames = 0_usize;
    for (stream, packet) in input.packets().map(Result::unwrap) {
        if stream.index() == video_index {
            video_decoder.send_packet(&packet).unwrap();
            drain_video(
                &mut video_decoder,
                &mut decoded_video_frames,
                &mut decoded_color,
            )
            .unwrap();
        } else if stream.index() == audio_index {
            audio_decoder.send_packet(&packet).unwrap();
            drain_audio(&mut audio_decoder, &mut decoded_audio_frames).unwrap();
        }
    }
    video_decoder.send_eof().unwrap();
    drain_video(
        &mut video_decoder,
        &mut decoded_video_frames,
        &mut decoded_color,
    )
    .unwrap();
    audio_decoder.send_eof().unwrap();
    drain_audio(&mut audio_decoder, &mut decoded_audio_frames).unwrap();
    assert_eq!(decoded_video_frames, 10);
    assert_eq!(decoded_audio_frames, 16_000);
    assert!(matches!(
        decoded_color,
        Some((_, ffmpeg::color::Space::BT709, ffmpeg::color::Range::MPEG))
    ));
    assert!(fs::metadata(&path).unwrap().len() < 1_000_000);
}

#[cfg(any(unix, windows))]
#[test]
fn the_encoders_that_read_gpu_planes_accept_nv12_frames() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();

    let mp4 = FfmpegExportWriter::create_with_profile(
        directory.mp4_file(),
        FfmpegExportProfile::Mp4H264Aac,
        64,
        48,
        30,
        1,
    );
    // The shipping packages always carry an encoder, so a missing one is a
    // packaging fault on the platforms the product ships, and a skip elsewhere.
    let mp4 = match mp4 {
        Ok(writer) => writer,
        Err(error) if cfg!(any(target_os = "macos", target_os = "windows")) => panic!(
            "the {} FFmpeg build must carry an H.264 encoder: {error:?}",
            std::env::consts::OS
        ),
        Err(_) => return,
    };
    assert!(
        mp4.accepts_nv12(),
        "the H.264 profile feeds the hardware encoder NV12 planes"
    );

    // VP9 writes planar I420, which swscale produces from the packed RGBA
    // frame; handing it NV12 planes would need a hand-written split that
    // measured slower than the colour conversion it replaced.
    if let Ok(webm) = FfmpegExportWriter::create_with_profile(
        directory.webm_file(),
        FfmpegExportProfile::WebmVp9Opus,
        64,
        48,
        30,
        1,
    ) {
        assert!(
            !webm.accepts_nv12(),
            "the VP9 profile is fed packed RGBA and converts through swscale"
        );
    }

    if let Ok(ffv1) = FfmpegExportWriter::create_with_profile(
        directory.file(),
        FfmpegExportProfile::MatroskaFfv1PcmS16le,
        64,
        48,
        30,
        1,
    ) {
        assert!(
            !ffv1.accepts_nv12(),
            "the lossless profile encodes the rendered RGBA frame, not NV12"
        );
    }
}

#[cfg(any(unix, windows))]
#[test]
fn writer_publishes_mp4_with_the_host_h264_encoder_and_aac_streams() {
    if h264_is_mf_only() {
        eprintln!(
            "skipping writer_publishes_mp4_with_the_host_h264_encoder_and_aac_streams: the only H.264 lane is h264_mf (FFmpeg Media Foundation path, Bước 2 prefix pending)"
        );
        return;
    }
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.mp4_file();
    let writer = FfmpegExportWriter::create_with_profile(
        &path,
        FfmpegExportProfile::Mp4H264Aac,
        64,
        48,
        30,
        1,
    );
    let mut writer = match writer {
        Ok(writer) => writer,
        // The shipping packages always carry an encoder: VideoToolbox on macOS,
        // Media Foundation on Windows and x264 on Linux.
        Err(error) if cfg!(any(target_os = "macos", target_os = "windows")) => panic!(
            "the {} FFmpeg build must carry an H.264 encoder: {error:?}",
            std::env::consts::OS
        ),
        // A Linux build without the x264 link has no encoder at all; the
        // profile reports that instead of pretending to encode.
        Err(_) => {
            eprintln!("skipping: this FFmpeg build carries no H.264 encoder");
            return;
        }
    };
    eprintln!("MP4 encoder: {}", writer.video_encoder_name());
    let mut rgba = vec![0; 64 * 48 * 4];
    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut() {
        *pixel = [80, 140, 210, 255];
    }
    for frame_index in 0..10 {
        writer
            .write_video_frame(&rgba, 64, 48, frame_index)
            .unwrap();
    }
    writer.write_audio_frames(&vec![0; 16_000 * 2], 0).unwrap();
    writer.finish().unwrap();

    let input = ffmpeg::format::input(&path).unwrap();
    assert!(input.format().name().split(',').any(|name| name == "mp4"));
    let codecs: Vec<_> = input
        .streams()
        .map(|stream| stream.parameters().id())
        .collect();
    assert!(codecs.contains(&ffmpeg::codec::Id::H264));
    assert!(codecs.contains(&ffmpeg::codec::Id::AAC));
    assert_eq!(codecs.len(), 2);
}

fn drain_video(
    decoder: &mut ffmpeg::codec::decoder::Video,
    decoded_frames: &mut usize,
    color: &mut Option<((u8, u8, u8), ffmpeg::color::Space, ffmpeg::color::Range)>,
) -> Result<(), ffmpeg::Error> {
    loop {
        let mut frame = ffmpeg::frame::Video::empty();
        match decoder.receive_frame(&mut frame) {
            Ok(()) => {
                if color.is_none() {
                    let mut scaler = ffmpeg::software::scaling::Context::get(
                        frame.format(),
                        frame.width(),
                        frame.height(),
                        ffmpeg::format::Pixel::RGB24,
                        frame.width(),
                        frame.height(),
                        ffmpeg::software::scaling::Flags::BILINEAR,
                    )?;
                    let mut rgb = ffmpeg::frame::Video::empty();
                    scaler.run(&frame, &mut rgb)?;
                    let pixel = rgb.data(0);
                    let measured = (pixel[0], pixel[1], pixel[2]);
                    for (actual, expected) in [measured.0, measured.1, measured.2]
                        .into_iter()
                        .zip([200_u8, 100_u8, 50_u8])
                    {
                        assert!(
                            actual.abs_diff(expected) <= 18,
                            "decoded WebM RGB sample {measured:?} differs from the source"
                        );
                    }
                    *color = Some((measured, frame.color_space(), frame.color_range()));
                }
                *decoded_frames += 1;
            }
            Err(error) if decoder_drain_complete(error) => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}

fn drain_audio(
    decoder: &mut ffmpeg::codec::decoder::Audio,
    decoded_frames: &mut usize,
) -> Result<(), ffmpeg::Error> {
    loop {
        let mut frame = ffmpeg::frame::Audio::empty();
        match decoder.receive_frame(&mut frame) {
            Ok(()) => *decoded_frames += frame.samples(),
            Err(error) if decoder_drain_complete(error) => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}

fn decoder_drain_complete(error: ffmpeg::Error) -> bool {
    match error {
        ffmpeg::Error::Eof => true,
        ffmpeg::Error::Other { errno } => {
            errno
                == if or_platform::host().identity().os == or_platform::OsFamily::MacOs {
                    35
                } else {
                    11
                }
        }
        _ => false,
    }
}

#[test]
fn webm_missing_encoder_preserves_an_existing_destination() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.webm_file();
    fs::write(&path, b"existing export").unwrap();
    let result = FfmpegSoftwareExportWriter::create_with_profile(
        &path,
        SoftwareExportProfile::WebmVp9Opus,
        64,
        48,
        30,
        1,
    );
    let error = match result {
        Ok(writer) => {
            drop(writer);
            return;
        }
        Err(error) => error.to_string(),
    };
    assert!(error.contains("no libvpx VP9 encoder") || error.contains("no libopus encoder"));
    assert_eq!(fs::read(&path).unwrap(), b"existing export");
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
}

#[test]
fn webm_rejects_odd_dimensions_before_creating_output() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.webm_file();
    let error = FfmpegSoftwareExportWriter::create_with_profile(
        &path,
        SoftwareExportProfile::WebmVp9Opus,
        63,
        48,
        30,
        1,
    )
    .err()
    .unwrap();
    assert!(error.to_string().contains("even video dimensions"));
    assert!(!path.exists());
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 0);
}

#[test]
fn export_rejects_a_folder_destination_before_creating_staging() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let destination = directory.0.join("failed-export.webm");
    fs::create_dir(&destination).unwrap();
    let sentinel = destination.join("preserve-me.txt");
    fs::write(&sentinel, b"preserve this destination").unwrap();

    let error = FfmpegSoftwareExportWriter::create_with_profile(
        &destination,
        SoftwareExportProfile::WebmVp9Opus,
        64,
        48,
        30,
        1,
    )
    .err()
    .unwrap();

    assert!(error.to_string().contains("Export destination is a folder"));
    assert_eq!(fs::read(&sentinel).unwrap(), b"preserve this destination");
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
}

#[test]
fn exporting_over_an_existing_destination_replaces_it_atomically() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.file();
    let first = vec![255; 4 * 2 * 4];
    let mut writer = MatroskaFfv1PcmS16leWriter::create(&path, 4, 2, 24, 1).unwrap();
    writer.write_video_frame(&first, 4, 2, 0).unwrap();
    writer.write_audio_frames(&vec![0; 960], 0).unwrap();
    writer.finish().unwrap();
    let replaced_bytes = fs::read(&path).unwrap();

    // Saving over an existing export must succeed on every platform, including
    // Windows where a plain rename refuses to replace the destination, and must
    // never leave a half-written file behind.
    let second = vec![64; 4 * 2 * 4];
    let mut writer = MatroskaFfv1PcmS16leWriter::create(&path, 4, 2, 24, 1).unwrap();
    writer.write_video_frame(&second, 4, 2, 0).unwrap();
    writer.write_video_frame(&second, 4, 2, 1).unwrap();
    writer.write_audio_frames(&vec![0; 960], 0).unwrap();
    writer.finish().unwrap();

    let published = fs::read(&path).unwrap();
    assert_ne!(published, replaced_bytes);
    let input = ffmpeg::format::input(&path).unwrap();
    assert_eq!(input.streams().count(), 2);
}

#[test]
fn dropping_an_incomplete_export_preserves_destination_and_removes_staging() {
    let directory = TestDirectory::new();
    let path = directory.file();
    fs::write(&path, b"existing export").unwrap();
    {
        let _writer = MatroskaFfv1PcmS16leWriter::create(&path, 4, 2, 24, 1).unwrap();
        let staging = fs::read_dir(&directory.0)
            .unwrap()
            .map(Result::unwrap)
            .find(|entry| entry.file_type().unwrap().is_dir())
            .unwrap()
            .path();
        assert!(staging.is_dir());
        #[cfg(unix)]
        if or_platform::host().capabilities().unix_mode_bits {
            use std::os::unix::fs::PermissionsExt;

            assert_eq!(
                fs::metadata(staging).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
    }
    assert_eq!(fs::read(&path).unwrap(), b"existing export");
    let remaining: Vec<_> = fs::read_dir(&directory.0)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].path(), path);
}

/// A lossless Matroska export keeps the fourth byte.
///
/// The PNG sequence lane proves the RENDERER divides the premultiplied alpha
/// back out; this proves the CONTAINER stores it. Both are needed: a transparent
/// frame handed to a writer that drops alpha arrives black in the file, and the
/// export reports success either way. The lossless profile is the only DELIVERED
/// container that can carry a matte — VP9 and H.264 are YUV with no alpha plane.
#[test]
#[ignore = "run against the codec-enabled FFmpeg packaging profile"]
fn a_lossless_matroska_export_keeps_the_alpha_channel_it_was_given() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.file();
    let mut writer = MatroskaFfv1PcmS16leWriter::create(&path, 2, 1, 24, 1).unwrap();
    // Left pixel absent, right pixel opaque red: the two values a matte pass
    // actually needs, in one frame. A writer that fills alpha with 255 makes the
    // two indistinguishable, which is exactly what every PNG sequence of this
    // build used to be.
    let frame = vec![0u8, 0, 0, 0, 200, 16, 16, 255];
    writer.write_video_frame(&frame, 2, 1, 0).unwrap();
    writer.write_audio_frames(&vec![0; 480], 0).unwrap();
    writer.finish().unwrap();

    // Ask FFmpeg what the stream says it is, then what the pixels say.
    let mut input = ffmpeg::format::input(&path).unwrap();
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .expect("the export has a video stream");
    let stream_index = stream.index();
    let context = ffmpeg::codec::context::Context::from_parameters(stream.parameters()).unwrap();
    let mut decoder = context.decoder().video().unwrap();
    let pixel = decoder.format();
    assert!(
        matches!(
            pixel,
            ffmpeg::format::Pixel::BGRA | ffmpeg::format::Pixel::RGBA
        ),
        "a container that promises alpha must store a format that has one, not {pixel:?}"
    );

    let mut decoded = ffmpeg::frame::Video::empty();
    let mut alphas: Vec<u8> = Vec::new();
    for packet in input.packets() {
        let (_, packet) = packet.unwrap();
        if packet.stream() != stream_index {
            continue;
        }
        decoder.send_packet(&packet).unwrap();
        while decoder.receive_frame(&mut decoded).is_ok() {
            let rgba = decoded.format();
            assert!(
                matches!(
                    rgba,
                    ffmpeg::format::Pixel::BGRA | ffmpeg::format::Pixel::RGBA
                ),
                "the decoded picture must still have an alpha plane, not {rgba:?}"
            );
            alphas.extend(decoded.data(0).iter().skip(3).step_by(4).copied().take(2));
        }
    }
    // A writer may hold its last frame until the flush, so the flush is part of
    // reading the file rather than an optimisation.
    decoder.send_eof().unwrap();
    while decoder.receive_frame(&mut decoded).is_ok() {
        alphas.extend(decoded.data(0).iter().skip(3).step_by(4).copied().take(2));
    }

    assert_eq!(
        alphas,
        vec![0, 255],
        "a transparent pixel must arrive transparent and an opaque one opaque"
    );
}

/// ProRes in QuickTime: the profile an editor hands to another editor.
///
/// The assertion is on the file FFmpeg's own demuxer reads back, not on an
/// in-memory decision: container `mov`, a `prores` video stream and an
/// uncompressed PCM track. A profile that names ProRes but writes H.264 would
/// pass every test that only asks the writer what it planned.
#[cfg(target_os = "linux")]
#[test]
fn writer_publishes_prores_in_quicktime_with_pcm_audio() {
    ffmpeg::init().unwrap();
    let directory = TestDirectory::new();
    let path = directory.0.join("profile.mov");
    let mut writer = match FfmpegExportWriter::create_with_profile(
        &path,
        FfmpegExportProfile::ProresMovPcmS16le,
        64,
        48,
        30,
        1,
    ) {
        Ok(writer) => writer,
        // A build without the `prores` encoder says so; the capability mean
        // reported by `describe_export_capability` is what the dialog reads.
        Err(error) => {
            eprintln!("skipping: this FFmpeg build carries no ProRes encoder: {error}");
            return;
        }
    };
    assert_eq!(writer.video_encoder_name(), "prores");
    let mut rgba = vec![0; 64 * 48 * 4];
    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut() {
        *pixel = [70, 120, 200, 255];
    }
    for frame_index in 0..5 {
        writer
            .write_video_frame(&rgba, 64, 48, frame_index)
            .unwrap();
    }
    writer.write_audio_frames(&vec![0; 4_800 * 2], 0).unwrap();
    writer.finish().unwrap();

    let mut input = ffmpeg::format::input(&path).unwrap();
    assert!(
        input
            .format()
            .name()
            .split(',')
            .any(|name| name == "mov" || name == "mp4"),
        "a QuickTime file is demuxed by the mov demuxer, got {:?}",
        input.format().name()
    );
    let streams: Vec<_> = input
        .streams()
        .map(|stream| (stream.parameters().id(), stream.parameters().medium()))
        .collect();
    assert!(
        streams
            .iter()
            .any(|(id, _)| *id == ffmpeg::codec::Id::PRORES),
        "the video stream must be ProRes, got {streams:?}"
    );
    assert!(
        streams
            .iter()
            .any(|(id, _)| *id == ffmpeg::codec::Id::PCM_S16LE),
        "the audio stream must be PCM S16LE, got {streams:?}"
    );
    // Ten-bit 4:2:2, not a 4:2:0 delivery format: the point of the profile.
    // Decoded rather than asked of the parameters: the packet's stream header
    // does not carry a pixel format until the codec has parsed a frame.
    let mut decoded = None;
    for entry in input.packets() {
        let Ok((stream, packet)) = entry else {
            continue;
        };
        if stream.parameters().id() != ffmpeg::codec::Id::PRORES {
            continue;
        }
        let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .unwrap()
            .decoder()
            .video()
            .unwrap();
        decoder.send_packet(&packet).unwrap();
        let mut frame = ffmpeg::frame::Video::empty();
        decoder.receive_frame(&mut frame).unwrap();
        decoded = Some(frame.format());
        break;
    }
    assert_eq!(decoded, Some(ffmpeg::format::Pixel::YUV422P10LE));
}
