#![allow(
    clippy::chunks_exact_to_as_chunks,
    clippy::field_reassign_with_default,
    clippy::too_many_arguments
)]
use or_core::{ExportQuality, ExportSettings};
use or_media::{ExportWriterOptions, FfmpegExportProfile, FfmpegExportWriter, WavPcmExportWriter};
use std::path::{Path, PathBuf};

/// Whether this FFmpeg build carries a named encoder. Several assertions in this
/// file pin encoders the macOS LGPL bundle does not include (a software H.264,
/// 24-bit PCM, FLAC); on a build without them the lane skips with a reason
/// instead of failing a healthy package.
fn has_encoder(name: &str) -> bool {
    ffmpeg_the_third::codec::encoder::find_by_name(name).is_some()
}

fn skip_unless_encoders(test: &str, names: &[&str]) -> bool {
    let missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| !has_encoder(name))
        .collect();
    if missing.is_empty() {
        return false;
    }
    eprintln!(
        "skipping {test}: this FFmpeg build does not carry {} (LGPL macOS bundle)",
        missing.join(", ")
    );
    true
}

/// Whether the only H.264 encoder this host can open is Media Foundation
/// (`h264_mf`). Its MFT encode path crashes in the Bước 1 FFmpeg prefix;
/// lanes that encode MP4 H.264 skip with a printed reason until Bước 2 ships
/// the rebuilt LGPL prefix with the full vendor set.
fn h264_is_mf_only() -> bool {
    // Installing the host adapter is what switches the probe from the
    // portable fallback list to this target's candidate list.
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
    let opened: Vec<String> = or_media::probe_h264_encoders()
        .into_iter()
        .filter(|candidate| candidate.opens)
        .map(|candidate| candidate.name)
        .collect();
    !opened.is_empty() && opened.iter().all(|name| name == "h264_mf")
}

fn dir(name: &str) -> PathBuf {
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
    let path = std::env::temp_dir().join(format!("or-ext-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn ffprobe(path: &Path) -> serde_json::Value {
    let output = std::process::Command::new(or_core::ffprobe_executable())
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,profile,pix_fmt,width,height,r_frame_rate,avg_frame_rate,sample_rate,channels,bits_per_sample,bits_per_raw_sample,bit_rate,duration,sample_fmt:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    assert!(
        output.status.success(),
        "ffprobe failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("ffprobe json")
}

fn stream<'a>(json: &'a serde_json::Value, kind: &str) -> Option<&'a serde_json::Value> {
    json["streams"]
        .as_array()
        .expect("streams")
        .iter()
        .find(|stream| stream["codec_type"] == kind)
}

fn write_video(
    name: &str,
    ext: &str,
    profile: FfmpegExportProfile,
    quality: ExportQuality,
    width: u32,
    height: u32,
    frames: u64,
    fps_num: u32,
    fps_den: u32,
    settings: ExportSettings,
    audio: bool,
) -> (PathBuf, String) {
    let d = dir(name);
    let path = d.join(format!("out.{ext}"));
    let mut writer = FfmpegExportWriter::create_with_options(
        &path,
        ExportWriterOptions {
            profile,
            quality,
            performance: or_core::PerformanceProfile::Automatic,
            preferred_h264_encoder: None,
            width,
            height,
            frame_rate_numerator: fps_num,
            frame_rate_denominator: fps_den,
            settings,
        },
    )
    .unwrap_or_else(|e| panic!("{name}: {e}"));
    let encoder = writer.video_encoder_name().to_owned();
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
        let x = (i as u32) % width;
        let y = (i as u32) / width;
        px[0] = (x * 255 / width.max(1)) as u8;
        px[1] = (y * 255 / height.max(1)) as u8;
        px[2] = 120;
        px[3] = 255;
    }
    let samples_per_frame = (48_000 / fps_num * fps_den) as u64;
    for i in 0..frames {
        let mut frame = rgba.clone();
        frame[0] = i as u8;
        writer
            .write_video_frame_owned(frame, width, height, i)
            .unwrap();
        if audio {
            let mut samples = Vec::with_capacity((samples_per_frame as usize) * 2);
            for s in 0..samples_per_frame {
                let idx = i * samples_per_frame + s;
                // A pseudo-noise signal so lossy bitrate targets are exercised.
                let v = (((idx as u32).wrapping_mul(1103515245).wrapping_add(12345) >> 8) % 12000)
                    as i16
                    - 6000;
                samples.push(v);
                samples.push(v / 2);
            }
            let start = i * samples_per_frame;
            writer.write_audio_frames(&samples, start).unwrap();
        }
    }
    writer
        .finish()
        .unwrap_or_else(|e| panic!("{name} finish: {e}"));
    (path, encoder)
}

#[test]
fn audio_settings_reach_the_container_and_no_audio_writes_no_track() {
    if h264_is_mf_only() {
        eprintln!(
            "skipping audio_settings_reach_the_container_and_no_audio_writes_no_track: the only H.264 lane is h264_mf (FFmpeg Media Foundation path, Bước 2 prefix pending)"
        );
        return;
    }
    // AAC 320 kbps / 48 kHz / stereo.
    let mut s = ExportSettings::default();
    s.audio_codec = Some("aac".into());
    s.audio_bitrate_bps = Some(320_000);
    let (path, _) = write_video(
        "aac320",
        "mp4",
        FfmpegExportProfile::Mp4H264Aac,
        ExportQuality::Quality,
        320,
        180,
        15,
        30,
        1,
        s,
        true,
    );
    let json = ffprobe(&path);
    let audio = stream(&json, "audio").expect("aac audio");
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["channels"], 2);

    // Opus 256 kbps / 48 kHz.
    let mut s = ExportSettings::default();
    s.audio_codec = Some("opus".into());
    s.audio_bitrate_bps = Some(256_000);
    s.audio_sample_rate = 48_000;
    let (path, _) = write_video(
        "opus256",
        "webm",
        FfmpegExportProfile::WebmVp9Opus,
        ExportQuality::Speed,
        320,
        180,
        15,
        30,
        1,
        s,
        true,
    );
    let json = ffprobe(&path);
    let audio = stream(&json, "audio").expect("opus audio");
    assert_eq!(audio["codec_name"], "opus");
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["channels"], 2);

    // No audio: exactly one video stream and no audio stream.
    let mut s = ExportSettings::default();
    s.audio_codec = Some("none".into());
    let (path, _) = write_video(
        "noaudio",
        "mp4",
        FfmpegExportProfile::Mp4H264Aac,
        ExportQuality::Speed,
        320,
        180,
        5,
        30,
        1,
        s,
        false,
    );
    let json = ffprobe(&path);
    assert!(stream(&json, "video").is_some());
    assert!(stream(&json, "audio").is_none());
}

#[test]
fn wav_stem_settings_hit_96k_24bit_and_192k_32bit_float() {
    if skip_unless_encoders(
        "wav_stem_settings_hit_96k_24bit_and_192k_32bit_float",
        &["pcm_s24le", "pcm_f32le"],
    ) {
        return;
    }
    let d = dir("wav-settings");
    for (name, rate, depth, expected_codec, expected_rate, expected_bits) in [
        ("wav96-24", 96_000u32, "24", "pcm_s24le", "96000", 24u64),
        ("wav192-32f", 192_000, "32f", "pcm_f32le", "192000", 32),
    ] {
        let path = d.join(format!("{name}.wav"));
        let mut settings = ExportSettings::default();
        settings.audio_codec = Some("pcm".into());
        settings.audio_sample_rate = rate;
        settings.audio_bit_depth = depth.into();
        let mut writer = WavPcmExportWriter::create_with_settings(&path, &settings)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let samples: Vec<i16> = (0..48_000)
            .flat_map(|i| {
                let v =
                    ((i as f64 * std::f64::consts::TAU * 440.0 / 48_000.0).sin() * 8000.0) as i16;
                [v, v / 2]
            })
            .collect();
        writer.write_audio_frames(&samples).unwrap();
        writer.finish().unwrap();
        let json = ffprobe(&path);
        let audio = stream(&json, "audio").expect("wav audio");
        assert_eq!(audio["codec_name"], expected_codec, "{name}");
        assert_eq!(audio["sample_rate"], expected_rate, "{name}");
        assert_eq!(audio["channels"], 2, "{name}");
        assert_eq!(audio["bits_per_sample"], expected_bits, "{name}");
        let duration: f64 = json["format"]["duration"]
            .as_str()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        assert!((duration - 1.0).abs() < 0.03, "{name}: duration {duration}");
    }
}

#[test]
fn hevc_5k_8k_10bit_and_prores_and_vp9_high_resolution() {
    let hevc = if has_encoder("hevc_nvenc") || has_encoder("hevc_vaapi") {
        Some("hevc_vaapi")
    } else if has_encoder("hevc_videotoolbox") {
        Some("hevc_videotoolbox")
    } else if has_encoder("libx265") {
        Some("libx265")
    } else {
        None
    };
    if hevc.is_none()
        || skip_unless_encoders(
            "hevc_5k_8k_10bit_and_prores_and_vp9_high_resolution",
            &["prores", "libvpx-vp9"],
        )
    {
        eprintln!(
            "skipping hevc_5k_8k_10bit_and_prores_and_vp9_high_resolution: no HEVC encoder in this build"
        );
        return;
    }
    // 5K 10-bit HEVC with audio.
    let mut s = ExportSettings::default();
    s.video_bit_depth = 10;
    let (path, _) = write_video(
        "hevc5k10",
        "mp4",
        FfmpegExportProfile::Mp4H265Aac,
        ExportQuality::Speed,
        5120,
        2880,
        15,
        30,
        1,
        s,
        true,
    );
    let json = ffprobe(&path);
    let video = stream(&json, "video").expect("video");
    assert_eq!(video["codec_name"], "hevc");
    assert_eq!(video["width"], 5120);
    assert_eq!(video["height"], 2880);
    assert_eq!(video["pix_fmt"], "yuv420p10le");
    let duration: f64 = json["format"]["duration"]
        .as_str()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    assert!(duration > 0.35 && duration < 0.8, "5K duration {duration}");

    // 8K HEVC, 0.5 second at 30 fps.
    let (path, _) = write_video(
        "hevc8k",
        "mp4",
        FfmpegExportProfile::Mp4H265Aac,
        ExportQuality::Speed,
        7680,
        4320,
        15,
        30,
        1,
        ExportSettings::default(),
        false,
    );
    let json = ffprobe(&path);
    let video = stream(&json, "video").expect("video");
    assert_eq!(video["codec_name"], "hevc");
    assert_eq!(video["width"], 7680);
    assert_eq!(video["height"], 4320);

    // ProRes 422 HQ at 5K.
    let mut s = ExportSettings::default();
    s.prores_profile = Some("hq".into());
    let (path, _) = write_video(
        "prores5k",
        "mov",
        FfmpegExportProfile::ProresMovPcmS16le,
        ExportQuality::Quality,
        5120,
        2880,
        15,
        30,
        1,
        s,
        false,
    );
    let json = ffprobe(&path);
    let video = stream(&json, "video").expect("video");
    assert_eq!(video["codec_name"], "prores");
    assert_eq!(video["width"], 5120);
    assert_eq!(video["height"], 2880);

    // VP9 at 5K.
    let (path, _) = write_video(
        "vp95k",
        "webm",
        FfmpegExportProfile::WebmVp9Opus,
        ExportQuality::Speed,
        5120,
        2880,
        15,
        30,
        1,
        ExportSettings::default(),
        false,
    );
    let json = ffprobe(&path);
    let video = stream(&json, "video").expect("video");
    assert_eq!(video["codec_name"], "vp9");
    assert_eq!(video["width"], 5120);
    assert_eq!(video["height"], 2880);
}

#[test]
fn h264_hardware_resolution_guard_falls_back_to_software() {
    // Above the 4096 hardware ceiling H.264 needs a software fallback; a build
    // with only VideoToolbox H.264 (the macOS LGPL bundle) has none to switch to.
    if skip_unless_encoders(
        "h264_hardware_resolution_guard_falls_back_to_software",
        &["libx264"],
    ) {
        return;
    }
    let (path, encoder) = write_video(
        "h264-5k-guard",
        "mp4",
        FfmpegExportProfile::Mp4H264Aac,
        ExportQuality::Speed,
        5120,
        2880,
        2,
        30,
        1,
        ExportSettings::default(),
        false,
    );
    assert_eq!(
        encoder, "libx264",
        "above the 4096 hardware ceiling H.264 must switch to software rather than fail"
    );
    let json = ffprobe(&path);
    let video = stream(&json, "video").expect("video");
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["width"], 5120);
    assert_eq!(video["height"], 2880);
}

#[test]
fn prores_profile_and_mkv_flac_24bit_are_honoured() {
    if skip_unless_encoders(
        "prores_profile_and_mkv_flac_24bit_are_honoured",
        &["prores", "pcm_s24le", "flac"],
    ) {
        return;
    }
    let mut s = ExportSettings::default();
    s.prores_profile = Some("4444".into());
    s.audio_codec = Some("pcm".into());
    s.audio_bit_depth = "24".into();
    s.audio_sample_rate = 96_000;
    let (path, _) = write_video(
        "prores4444",
        "mov",
        FfmpegExportProfile::ProresMovPcmS16le,
        ExportQuality::Quality,
        320,
        180,
        5,
        30,
        1,
        s.clone(),
        true,
    );
    let json = ffprobe(&path);
    let video = stream(&json, "video").expect("video");
    assert_eq!(video["codec_name"], "prores");
    assert_eq!(video["profile"], "4444");
    let audio = stream(&json, "audio").expect("audio");
    assert_eq!(audio["codec_name"], "pcm_s24le");
    assert_eq!(audio["sample_rate"], "96000");
    assert_eq!(audio["bits_per_sample"], 24);

    let mut s = ExportSettings::default();
    s.audio_codec = Some("flac".into());
    s.audio_bit_depth = "24".into();
    s.audio_sample_rate = 192_000;
    let (path, _) = write_video(
        "mkvflac",
        "mkv",
        FfmpegExportProfile::MatroskaFfv1PcmS16le,
        ExportQuality::Quality,
        320,
        180,
        5,
        30,
        1,
        s,
        true,
    );
    let json = ffprobe(&path);
    let audio = stream(&json, "audio").expect("audio");
    assert_eq!(audio["codec_name"], "flac");
    assert_eq!(audio["sample_rate"], "192000");
    assert_eq!(audio["bits_per_raw_sample"], "24");
}
