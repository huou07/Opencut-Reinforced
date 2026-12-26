//! An audio-only export: one WAV file, no picture.
//!
//! This is a **stem**, not a video file with the frames thrown away. The caller
//! never renders a frame, so exporting a ten-minute timeline's audio costs the
//! mix and one PCM encode — not 18 000 composited pictures. That distinction is
//! the whole point of the profile, and it is why this is a separate writer
//! rather than a flag on the video one: the video writer owns a scaler, an
//! encoder plan and a hardware frame pool, all of which would be dead weight
//! here, and a "skip the frames" branch through that state is the kind of
//! conditional that rots.
//!
//! The container and codec are the ones this build is measured to carry: the
//! `wav` muxer with `pcm_s16le`, both present in the pinned FFmpeg on every
//! host (see `scripts/stage_macos_ffmpeg.sh`). Nothing here depends on a lossy
//! encoder, so a stem never silently degrades.

use ffmpeg::{
    codec::{self, encoder::audio::Encoder as AudioEncoder},
    format::{self, Sample},
    frame,
    software::resampling,
    util::format::sample::Type,
};
use ffmpeg_the_third as ffmpeg;
use std::{
    collections::VecDeque,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use crate::ExportEncodeError;
use crate::encoder::{StagingDirectoryGuard, create_staging_directory, publish_completed_export};

/// What a stem file says about itself, for a receipt a person reads.
pub const STEM_FORMAT_DESCRIPTION: &str = "48000 Hz stereo 16-bit PCM";

/// The sample rate every export mixes at. A stem keeps it, so a stem laid back
/// against the picture needs no resampling.
pub const STEM_SAMPLE_RATE: u32 = 48_000;

/// How many stereo frames one submitted PCM block carries.
///
/// A PCM encoder accepts any frame size, so this is a throughput choice rather
/// than a codec constraint: 1024 frames is 4 KiB per channel, small enough that
/// a cancelled export stops promptly and large enough that the call overhead
/// disappears.
const STEM_BLOCK_FRAMES: usize = 1024;

/// Writes one uncompressed WAV whose samples the caller mixes.
pub struct WavPcmExportWriter {
    destination: PathBuf,
    staging_directory: PathBuf,
    staging_file: PathBuf,
    output: Option<format::context::Output>,
    encoder: AudioEncoder,
    stream: usize,
    time_base: ffmpeg::Rational,
    sample_rate: u32,
    channels: usize,
    format: Sample,
    layout: ffmpeg::ChannelLayout<'static>,
    layout_mask: ffmpeg::ChannelLayoutMask,
    /// Canonical interleaved F32 samples at the target rate/channel count.
    pending: VecDeque<f32>,
    resampler: Option<resampling::Context>,
    frames_encoded: u64,
    committed: bool,
}

impl WavPcmExportWriter {
    /// Opens a WAV destination (historical 48 kHz stereo 16-bit PCM).
    pub fn create(destination: impl AsRef<Path>) -> Result<Self, ExportEncodeError> {
        Self::create_with_settings(destination, &or_core::ExportSettings::default())
    }

    /// Opens a WAV destination with the chosen sample rate, bit depth and channels.
    pub fn create_with_settings(
        destination: impl AsRef<Path>,
        settings: &or_core::ExportSettings,
    ) -> Result<Self, ExportEncodeError> {
        ffmpeg::init().map_err(ExportEncodeError::from)?;
        if settings
            .audio_codec
            .as_deref()
            .is_some_and(|codec| codec.eq_ignore_ascii_case("none"))
        {
            return Err(ExportEncodeError::from_message(
                "WAV needs PCM audio; choose PCM or another profile",
            ));
        }
        if settings
            .audio_codec
            .as_deref()
            .is_some_and(|codec| codec.eq_ignore_ascii_case("flac"))
        {
            return Err(ExportEncodeError::from_message(
                "audio-only FLAC is not offered by this build; choose Matroska for FLAC audio",
            ));
        }
        let destination = destination.as_ref().to_path_buf();
        if destination.is_dir() {
            return Err(ExportEncodeError::from_message(
                crate::encoder::EXPORT_DESTINATION_IS_A_FOLDER,
            ));
        }
        let sample_rate = match settings.audio_sample_rate {
            44_100 | 48_000 | 96_000 | 192_000 => settings.audio_sample_rate,
            0 => STEM_SAMPLE_RATE,
            other => other.clamp(8_000, 192_000),
        };
        let channels = usize::try_from(settings.audio_channels_checked()).unwrap_or(2);
        let (layout, layout_mask): (ffmpeg::ChannelLayout<'static>, _) = if channels == 1 {
            (ffmpeg::ChannelLayout::MONO, ffmpeg::ChannelLayoutMask::MONO)
        } else {
            (
                ffmpeg::ChannelLayout::STEREO,
                ffmpeg::ChannelLayoutMask::STEREO,
            )
        };
        let (codec_id, sample_format, sample_bits) = match settings.audio_bit_depth.as_str() {
            "24" => (codec::Id::PCM_S24LE, Sample::I32(Type::Packed), 24),
            "32f" => (codec::Id::PCM_F32LE, Sample::F32(Type::Packed), 32),
            _ => (codec::Id::PCM_S16LE, Sample::I16(Type::Packed), 16),
        };
        let codec = codec::encoder::find(codec_id).ok_or_else(|| {
            ExportEncodeError::from_message(format!("linked FFmpeg has no {codec_id:?} encoder"))
        })?;
        let _ = sample_bits;
        let staging_directory = create_staging_directory(&destination)?;
        let mut staging_guard = StagingDirectoryGuard::new(staging_directory.clone());
        let staging_file = staging_directory.join("output.wav");
        let mut output =
            format::output_as(&staging_file, "wav").map_err(ExportEncodeError::from)?;
        let time_base = ffmpeg::Rational::new(
            1,
            i32::try_from(sample_rate).map_err(|_| {
                ExportEncodeError::from_message("the stem sample rate is out of range")
            })?,
        );
        let mut context = codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .map_err(ExportEncodeError::from)?;
        context.set_rate(i32::try_from(sample_rate).map_err(|_| {
            ExportEncodeError::from_message("the stem sample rate is out of range")
        })?);
        context.set_format(sample_format);
        context.set_ch_layout(layout.clone());
        context.set_time_base(time_base);
        let encoder = context.open_as(codec).map_err(ExportEncodeError::from)?;
        let stream = {
            let mut stream = output.add_stream(codec).map_err(ExportEncodeError::from)?;
            let index = stream.index();
            stream.set_time_base(time_base);
            stream.set_parameters(codec::Parameters::from(&encoder));
            index
        };
        output.write_header().map_err(ExportEncodeError::from)?;
        staging_guard.keep();
        let resampler = if sample_rate == STEM_SAMPLE_RATE && channels == 2 {
            None
        } else {
            Some(
                resampling::Context::get2(
                    Sample::I16(Type::Packed),
                    ffmpeg::ChannelLayout::STEREO,
                    STEM_SAMPLE_RATE,
                    Sample::F32(Type::Packed),
                    layout.clone(),
                    sample_rate,
                )
                .map_err(ExportEncodeError::from)?,
            )
        };
        Ok(Self {
            destination,
            staging_directory,
            staging_file,
            output: Some(output),
            encoder,
            stream,
            time_base,
            sample_rate,
            channels,
            format: sample_format,
            layout,
            layout_mask,
            pending: VecDeque::new(),
            resampler,
            frames_encoded: 0,
            committed: false,
        })
    }

    /// Submits interleaved stereo samples at 48 kHz from the timeline mixer.
    pub fn write_audio_frames(&mut self, samples: &[i16]) -> Result<(), ExportEncodeError> {
        if !samples.len().is_multiple_of(2) {
            return Err(ExportEncodeError::from_message(
                "stereo audio requires pairs of samples",
            ));
        }
        if samples.is_empty() {
            return Ok(());
        }
        if self.resampler.is_none() {
            for pair in samples.chunks_exact(2) {
                self.pending.push_back(f32::from(pair[0]) / 32768.0);
                self.pending.push_back(f32::from(pair[1]) / 32768.0);
            }
            return self.drain_blocks(false);
        }
        for chunk in samples.chunks(8_192 * 2) {
            let frames = chunk.len() / 2;
            let mut input = frame::Audio::new(
                Sample::I16(Type::Packed),
                frames,
                ffmpeg::ChannelLayoutMask::STEREO,
            );
            input.set_rate(STEM_SAMPLE_RATE);
            {
                let data = input.data_mut(0);
                for (index, sample) in chunk.iter().enumerate() {
                    data[index * 2..index * 2 + 2].copy_from_slice(&sample.to_le_bytes());
                }
            }
            let capacity = ((frames as u64 * self.sample_rate as u64) / STEM_SAMPLE_RATE as u64
                + 1024) as usize;
            let mut output =
                frame::Audio::new(Sample::F32(Type::Packed), capacity, self.layout_mask);
            output.set_rate(self.sample_rate);
            let resampler = self.resampler.as_mut().expect("resampler exists");
            resampler
                .run(&input, &mut output)
                .map_err(ExportEncodeError::from)?;
            self.append_f32_output(&output);
        }
        self.drain_blocks(false)
    }

    fn append_f32_output(&mut self, output: &frame::Audio) {
        let frames = output.samples();
        if frames == 0 {
            return;
        }
        let values = frames * self.channels;
        let bytes = values * std::mem::size_of::<f32>();
        let data = output.data(0);
        if data.len() < bytes {
            return;
        }
        for chunk in data[..bytes].chunks_exact(4) {
            self.pending
                .push_back(f32::from_ne_bytes(chunk.try_into().unwrap()));
        }
    }

    fn drain_blocks(&mut self, final_block: bool) -> Result<(), ExportEncodeError> {
        loop {
            let available = self.pending.len() / self.channels;
            if available == 0 || (available < STEM_BLOCK_FRAMES && !final_block) {
                break;
            }
            let count = available.min(STEM_BLOCK_FRAMES);
            let samples: Vec<f32> = self.pending.drain(..count * self.channels).collect();
            let pts = i64::try_from(self.frames_encoded).map_err(|_| {
                ExportEncodeError::from_message("stem audio length exceeds the sample clock")
            })?;
            self.frames_encoded = self
                .frames_encoded
                .checked_add(count as u64)
                .ok_or_else(|| ExportEncodeError::from_message("stem audio length overflowed"))?;
            let mut encoded = match self.format {
                Sample::I16(Type::Packed) => {
                    let mut frame =
                        frame::Audio::new(Sample::I16(Type::Packed), count, self.layout_mask);
                    frame.set_rate(self.sample_rate);
                    let data = frame.data_mut(0);
                    for (index, value) in samples.iter().enumerate() {
                        let sample = (value.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
                        data[index * 2..index * 2 + 2].copy_from_slice(&sample.to_le_bytes());
                    }
                    frame
                }
                Sample::I32(Type::Packed) => {
                    let mut frame =
                        frame::Audio::new(Sample::I32(Type::Packed), count, self.layout_mask);
                    frame.set_rate(self.sample_rate);
                    let data = frame.data_mut(0);
                    for (index, value) in samples.iter().enumerate() {
                        let sample = (value.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                        data[index * 4..index * 4 + 4].copy_from_slice(&sample.to_le_bytes());
                    }
                    frame
                }
                _ => {
                    let mut frame =
                        frame::Audio::new(Sample::F32(Type::Packed), count, self.layout_mask);
                    frame.set_rate(self.sample_rate);
                    let data = frame.data_mut(0);
                    for (index, value) in samples.iter().enumerate() {
                        data[index * 4..index * 4 + 4]
                            .copy_from_slice(&value.clamp(-1.0, 1.0).to_ne_bytes());
                    }
                    frame
                }
            };
            encoded.set_pts(Some(pts));
            self.encoder
                .send_frame(&encoded)
                .map_err(ExportEncodeError::from)?;
            self.drain_packets()?;
            let _ = &self.layout;
        }
        Ok(())
    }

    fn drain_packets(&mut self) -> Result<(), ExportEncodeError> {
        loop {
            let mut packet = ffmpeg::Packet::empty();
            match self.encoder.receive_packet(&mut packet) {
                Ok(()) => {
                    packet.set_stream(self.stream);
                    packet.rescale_ts(
                        self.time_base,
                        self.output
                            .as_ref()
                            .and_then(|output| output.stream(self.stream))
                            .map(|stream| stream.time_base())
                            .ok_or_else(|| {
                                ExportEncodeError::from_message("FFmpeg audio stream disappeared")
                            })?,
                    );
                    packet
                        .write_interleaved(self.output.as_mut().expect("stem output is open"))
                        .map_err(ExportEncodeError::from)?;
                }
                Err(ffmpeg::Error::Eof) => break,
                Err(_) => break,
            }
        }
        Ok(())
    }

    /// Flushes the tail and atomically replaces the chosen destination.
    pub fn finish(mut self) -> Result<(), ExportEncodeError> {
        if let Some(mut resampler) = self.resampler.take() {
            loop {
                let capacity = (self.sample_rate as usize / 4).max(256);
                let mut output =
                    frame::Audio::new(Sample::F32(Type::Packed), capacity, self.layout_mask);
                output.set_rate(self.sample_rate);
                let produced = resampler
                    .flush(&mut output)
                    .map_err(ExportEncodeError::from)?;
                let samples = output.samples();
                if samples > 0 {
                    self.append_f32_output(&output);
                }
                if samples == 0 || produced.is_none() {
                    break;
                }
            }
        }
        self.drain_blocks(true)?;
        self.encoder.send_eof().map_err(ExportEncodeError::from)?;
        self.drain_packets()?;
        let mut output = self.output.take().expect("stem output is open");
        output.write_trailer().map_err(ExportEncodeError::from)?;
        drop(output);
        publish_completed_export(&self.staging_file, &self.destination)?;
        self.committed = true;
        match fs::remove_dir(&self.staging_directory) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => {}
        }
        Ok(())
    }
}

/// Whether this build can write a stem at all.
pub fn stem_export_available() -> bool {
    if ffmpeg::init().is_err() {
        return false;
    }
    codec::encoder::find(codec::Id::PCM_S16LE).is_some()
}
