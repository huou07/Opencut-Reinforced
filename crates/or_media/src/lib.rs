pub mod artifacts;
pub mod audio_export;
mod decoder;
pub mod denoise;
mod encoder;
mod export_destination;
pub mod gif;
pub mod inventory;
pub mod matting;
mod probe;
#[cfg(unix)]
mod seekable_io;
pub mod sequence_export;
mod snapshot_queue;
pub mod svg;

pub use audio_export::{
    STEM_FORMAT_DESCRIPTION, STEM_SAMPLE_RATE, WavPcmExportWriter, stem_export_available,
};
#[cfg(unix)]
pub use decoder::SeekableMediaIoCapability;
pub use decoder::{
    AudioChunk, AudioDecodeSession, DecodeError, DecodeOutput, SoftwareMediaDecoder,
    VideoDecodeSession, VideoDecodeSessionMetrics, VideoFrame, probe_decoders,
};
/// The process-wide frozen machine profile. The composition root seeds it with
/// the real wgpu adapter snapshot; direct crate callers fall back to the OS
/// adapter snapshots with an empty wgpu list, still initialized once. Encoder
/// lanes are left empty here: the probe table opens hardware encoders and is
/// only needed by surfaces that plan an export.
pub fn machine_profile() -> &'static or_platform::MachineProfile {
    or_platform::machine_profile_or_init(|| {
        let mut profile = or_platform::host().machine_profile(
            &or_platform::EncoderProbeTable::default(),
            &or_platform::WgpuAdapterSnapshot::default(),
        );
        profile.encoders.clear();
        profile
    })
}

/// Seeds the process profile with the caller's wgpu adapter snapshot, once.
pub fn ensure_machine_profile(
    wgpu: &or_platform::WgpuAdapterSnapshot,
) -> &'static or_platform::MachineProfile {
    or_platform::machine_profile_or_init(|| {
        or_platform::host().machine_profile(encoder_probe_table(), wgpu)
    })
}

/// Whether this process may use a hardware video decoder (D3D11VA/VAAPI/
/// VideoToolbox) when one is probed.
///
/// Decoding stays on the software FFmpeg decoder when `OR_DISABLE_HW_DECODE=1`
/// is set: a machine whose driver answers the hardware decode probe but then
/// produces corrupt frames can be put on the CPU path without reinstalling.
/// The flag is read at call time (never cached) so a test can set it per case.
pub fn hardware_decode_enabled() -> bool {
    !matches!(
        std::env::var("OR_DISABLE_HW_DECODE")
            .map(|value| value.trim().to_ascii_lowercase())
            .as_deref(),
        Ok("1" | "true" | "yes" | "on")
    )
}

/// The software encoder that backs `codec` at `bit_depth` when a hardware lane
/// fails at runtime.
///
/// Reads the frozen profile when it carries encoder lanes; the startup profile
/// built without encoder probing does not, and the codec-level software
/// encoder is a static fact (`libx264`, `libx265`, `libvpx-vp9`, `libsvtav1`)
/// that needs no probe.
pub fn software_encoder_fallback(codec: &str, bit_depth: u8) -> String {
    if let Some(selection) = or_platform::installed_machine_profile()
        .and_then(|profile| profile.software_encoder_for(codec, bit_depth))
    {
        return selection;
    }
    match codec {
        "hevc" => "libx265",
        "vp9" => "libvpx-vp9",
        "av1" => "libsvtav1",
        _ => "libx264",
    }
    .to_owned()
}

pub use encoder::{
    CopiedPrefix, ExportCapability, ExportEncodeError, ExportWriterOptions, FfmpegExportProfile,
    FfmpegExportWriter, FfmpegSoftwareExportWriter, MatroskaFfv1PcmS16leWriter, PreviewOpusOptions,
    SoftwareExportProfile, Yuv10EncoderLayout, check_export_destination, container_is_writable,
    copy_packets_until, describe_export_capability, encode_ogg_opus, encode_ogg_opus_with_options,
    encoder_probe_table, keyframe_interval_frames, probe_h264_encoders,
};
pub use gif::{
    GifAnimation, GifConversion, GifConvertOptions, GifError, GifOutputFormat,
    convert_animation as convert_gif_animation, convert_bytes as convert_gif_bytes,
    convert_file as convert_gif_file, decode as decode_gif, matroska_alpha_supported,
    resolve_output_format as resolve_gif_output_format, webm_alpha_supported,
};
pub use sequence_export::{
    PngSequenceExportWriter, SequenceContents, check_sequence_destination,
    check_sequence_refresh_destination, inspect_sequence, sequence_refreshes_in_place,
    write_png_frame_file,
};
pub use snapshot_queue::{SnapshotItem, SnapshotQueue, SnapshotQueueSendError};

pub use probe::probe_media_path;

/// The linked FFmpeg runtime, presented as `or_core`'s in-process probe reader.
struct LinkedRuntimeProbe;

impl or_core::InProcessProbe for LinkedRuntimeProbe {
    fn probe(&self, path: &std::path::Path) -> Result<Vec<u8>, String> {
        probe_media_path(path).map_err(|error| error.to_string())
    }
}

/// Makes this process read media metadata in-process instead of by helper process.
///
/// `ffprobe` is a separate program that has to be installed, found on `PATH` and
/// trusted to describe the file the same way the runtime this process links
/// would. On a host whose `PATH` carries another FFmpeg release it answers with
/// that release's behaviour, so a file can be admitted here and fail at the
/// first decode. Installing this reader removes the disagreement and the
/// external dependency together. It is idempotent and safe to call from every
/// entry point; the first call wins.
pub fn install_in_process_probe() {
    or_core::install_in_process_probe(std::sync::Arc::new(LinkedRuntimeProbe));
}

/// The linked runtime, presented as `or_core`'s in-process picture writer.
struct LinkedRuntimeArtifacts;

impl or_core::InProcessArtifacts for LinkedRuntimeArtifacts {
    fn picture(
        &self,
        source: &std::path::Path,
        kind: or_core::CacheArtifactKind,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, String> {
        let drawn = match kind {
            or_core::CacheArtifactKind::Thumbnail => artifacts::thumbnail_png(source, cancelled),
            or_core::CacheArtifactKind::Waveform => artifacts::waveform_png(source, cancelled),
            // A proxy is a transcode with its own writer and is not a picture;
            // the service routes it separately.
            or_core::CacheArtifactKind::Proxy => {
                return Err("a proxy is not a picture".to_owned());
            }
        };
        drawn.map_err(|error| error.to_string())
    }
}

/// Makes this process draw the library's thumbnails and waveforms in-process
/// instead of through an `ffmpeg` executable.
pub fn install_in_process_artifacts() {
    or_core::install_in_process_artifacts(std::sync::Arc::new(LinkedRuntimeArtifacts));
}

/// The linked runtime, presented as `or_core`'s in-process noise reducer.
struct LinkedRuntimeAudioCleanup;

impl or_core::InProcessAudioCleanup for LinkedRuntimeAudioCleanup {
    fn clean(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
        noise_floor_db: i32,
        reduction_db: u32,
    ) -> Result<(), String> {
        denoise::denoise_to_wav(source, destination, noise_floor_db, reduction_db)
            .map_err(|error| error.to_string())
    }

    fn window_levels(&self, source: &std::path::Path) -> Result<Vec<f64>, String> {
        let samples = denoise::decode_mono(source).map_err(|error| error.to_string())?;
        Ok(denoise::window_levels(&samples))
    }
}

/// Makes this process reduce noise and measure a floor in-process instead of
/// through an `ffmpeg` executable.
///
/// The helper path kept this feature behind an installation and made the result
/// depend on which FFmpeg the host happened to carry: a build without the
/// `afftdn` filter could measure a floor and then fail to reduce by it. The
/// algorithm now lives in [`denoise`], so the measurement and the reduction are
/// the same code on every host.
pub fn install_in_process_audio_cleanup() {
    or_core::install_in_process_audio_cleanup(std::sync::Arc::new(LinkedRuntimeAudioCleanup));
}

/// The linked runtime, presented as `or_core`'s export inventory.
struct LinkedRuntimeExportInventory;

impl or_core::InProcessExportInventory for LinkedRuntimeExportInventory {
    fn muxers(&self) -> Vec<String> {
        inventory::muxer_names()
    }

    fn encoders(&self) -> Vec<String> {
        inventory::encoder_names()
    }
}

/// Makes this process answer "what can this build write" from the libraries it
/// links, instead of from an `ffmpeg` program on the host.
pub fn install_in_process_export_inventory() {
    or_core::install_in_process_export_inventory(std::sync::Arc::new(LinkedRuntimeExportInventory));
}

/// Installs every backend this process can serve from the runtime it links.
///
/// Entry points call this once before any media work. It exists so a caller
/// cannot install one backend and forget the other, which would leave a host
/// with no `ffmpeg` capable of importing a file but unable to show it.
pub fn install_linked_runtime() {
    install_in_process_probe();
    install_in_process_artifacts();
    install_in_process_audio_cleanup();
    install_in_process_export_inventory();
}

/// Probes a seekable Android document through the file descriptor the SAF
/// capability hands over. It is Unix-only because the capability itself is.
#[cfg(unix)]
pub fn probe_seekable_media(
    capability: &SeekableMediaIoCapability,
) -> Result<Vec<u8>, ffmpeg_the_third::Error> {
    seekable_io::probe(capability)
}

/// Whether this build carries a decoder for `codec_name` (an FFmpeg codec name
/// such as `h264` or `hevc`).
///
/// The release bundle and a local debug build link different FFmpeg builds, so
/// the import matrix cannot know what this particular process can actually
/// play. The bridge asks this question before admitting a file.
pub fn decoder_available(codec_name: &str) -> bool {
    ffmpeg_the_third::codec::decoder::find_by_name(codec_name).is_some()
}

/// Initializes the dynamically linked FFmpeg runtime and verifies its license.
pub fn verify_ffmpeg_runtime() -> bool {
    ffmpeg_runtime_problem().is_none()
}

/// Explains why the linked runtime is not the approved LGPL build. A caller
/// that refuses a request because of this returns the reason, so a packaged
/// failure says what actually went wrong instead of only that it did.
pub fn ffmpeg_runtime_problem() -> Option<String> {
    if let Err(error) = ffmpeg_the_third::init() {
        return Some(format!("the library refused to initialise: {error}"));
    }
    let license = ffmpeg_the_third::util::license();
    if approved_license(license) {
        None
    } else {
        Some(format!(
            "the library reports {license:?} instead of the approved LGPL build (loaded {})",
            loaded_avutil_path().unwrap_or_else(|| "an unknown library".to_owned())
        ))
    }
}

/// Whether the runtime reports a licence this build may ship. Every platform
/// ships LGPL; the Linux delivery build links x264, so a GPL-2 build is the
/// approved runtime there (ADR 0011). Version 3 and nonfree stay refused
/// everywhere, because they report a different string.
fn approved_license(license: &str) -> bool {
    if license == "LGPL version 2.1 or later" {
        return true;
    }
    or_platform::host().identity().os == or_platform::OsFamily::Linux
        && license == "GPL version 2 or later"
}

/// The libavutil this process actually mapped, so a licence refusal names the
/// file instead of only the verdict.
///
/// The loaded path is `libavutil.so.62` on Linux and `libavutil.60.dylib` on
/// macOS; asking for `libavutil` finds either.
fn loaded_avutil_path() -> Option<String> {
    or_platform::host()
        .loader_hints(Some("libavutil"))
        .loaded_library_path
}

/// Decodes the first frame of `source`, proving this host can actually play it.
///
/// `decoder_available` only proves the linked build carries a decoder. Some
/// decoders are unusable on a host anyway: the AV1 decoder in the pinned LGPL
/// build hands frames to VideoToolbox and fails on a machine without AV1
/// hardware decode. Import asks this question once so a file is never admitted
/// and then found unplayable at the first preview frame.
pub fn video_frame_decodes(source: &or_core::MediaSourceRef) -> Result<(), String> {
    // One session and its first frame are two in-flight leases, and the decode
    // itself wants room for a decoded frame, so a single-lease budget refuses
    // its own open. These limits match the decode tests: four leases and 64 MiB
    // are enough to prove one frame without charging the machine allowance a
    // playing preview draws on: an import probe must not crowd out playback,
    // and a bounded one-shot decode is the right place for private counters.
    let limits = or_runtime::BudgetLimits::new(4, 64 * 1024 * 1024)
        .map_err(|error| format!("decode budget is invalid: {error}"))?;
    let budgets = or_runtime::RuntimeBudgets::new(limits, limits, limits);
    let decoder = SoftwareMediaDecoder::new(source, budgets).map_err(|error| error.to_string())?;
    let cancellation = or_runtime::CancellationToken::new();
    let mut session = decoder
        .open_video_session(&cancellation)
        .map_err(|error| error.to_string())?;
    session
        .frame_at(or_core::RationalTime::ZERO, &cancellation)
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Installs the host adapter for this target in a test binary.
///
/// The encoder probe table is a process-wide `OnceLock`; whichever test reaches
/// it first fixes the candidate list for the whole binary. Every test that
/// probes encoders calls this first so a macOS test run probes VideoToolbox, not
/// the Linux `libx264` list.
#[cfg(test)]
pub(crate) fn install_test_host() {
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

#[cfg(test)]
mod tests {
    #[test]
    fn hardware_decode_can_be_disabled_by_the_environment_flag() {
        // SAFETY: this test binary's only reader of the variable is this
        // function, and the two cases run back-to-back on one thread.
        let previous = std::env::var_os("OR_DISABLE_HW_DECODE");
        // SAFETY: this test binary's only reader of the variable is this
        // function, and the two cases run back-to-back on one thread.
        unsafe { std::env::remove_var("OR_DISABLE_HW_DECODE") };
        assert!(super::hardware_decode_enabled());
        // SAFETY: same test-local variable, single thread.
        unsafe { std::env::set_var("OR_DISABLE_HW_DECODE", "1") };
        assert!(!super::hardware_decode_enabled());
        // SAFETY: same test-local variable, single thread.
        unsafe { std::env::set_var("OR_DISABLE_HW_DECODE", "0") };
        assert!(super::hardware_decode_enabled());
        match previous {
            // SAFETY: same test-local variable, single thread.
            Some(value) => unsafe { std::env::set_var("OR_DISABLE_HW_DECODE", value) },
            // SAFETY: same test-local variable, single thread.
            None => unsafe { std::env::remove_var("OR_DISABLE_HW_DECODE") },
        }
    }

    #[test]
    fn the_linked_ffmpeg_runtime_is_an_approved_build() {
        assert!(
            super::verify_ffmpeg_runtime(),
            "the linked FFmpeg runtime must report an approved licence: {:?}",
            ffmpeg_the_third::util::license()
        );
    }

    #[test]
    fn the_loaded_avutil_needle_finds_the_dylib_or_so_name() {
        // The loaded path is `libavutil.so.*` on Linux and `libavutil.*.dylib`
        // on macOS; the lookup must not depend on the Linux suffix.
        if let Some(path) = super::loaded_avutil_path() {
            assert!(path.contains("libavutil"), "{path}");
        }
    }
}
