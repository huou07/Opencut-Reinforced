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
    util::format::sample::Type,
};
use ffmpeg_the_third as ffmpeg;
use std::{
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

/// Writes one uncompressed stereo WAV whose samples the caller mixes.
pub struct WavPcmExportWriter {
    destination: PathBuf,
    staging_directory: PathBuf,
    staging_file: PathBuf,
    output: Option<format::context::Output>,
    encoder: AudioEncoder,
    stream: usize,
    time_base: ffmpeg::Rational,
    /// Samples accepted but not yet handed to the encoder, interleaved L,R.
    pending: Vec<i16>,
    /// How many sample frames have been encoded, which is also the next frame's
    /// presentation timestamp.
    frames_encoded: u64,
    committed: bool,
}

impl WavPcmExportWriter {
    /// Opens a WAV destination.
    pub fn create(destination: impl AsRef<Path>) -> Result<Self, ExportEncodeError> {
        ffmpeg::init().map_err(ExportEncodeError::from)?;
        let destination = destination.as_ref().to_path_buf();
        if destination.is_dir() {
            return Err(ExportEncodeError::from_message(
                "Export destination is a folder. Choose a file name and try again.",
            ));
        }
        let staging_directory = create_staging_directory(&destination)?;
        let mut staging_guard = StagingDirectoryGuard::new(staging_directory.clone());
        let staging_file = staging_directory.join("output.wav");
        let mut output =
            format::output_as(&staging_file, "wav").map_err(ExportEncodeError::from)?;

        let codec = codec::encoder::find(codec::Id::PCM_S16LE).ok_or_else(|| {
            ExportEncodeError::from_message("linked FFmpeg has no PCM S16LE encoder")
        })?;
        let mut context = codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .map_err(ExportEncodeError::from)?;
        context.set_rate(i32::try_from(STEM_SAMPLE_RATE).map_err(|_| {
            ExportEncodeError::from_message("the stem sample rate is out of range")
        })?);
        context.set_format(Sample::I16(Type::Packed));
        context.set_ch_layout(ffmpeg::ChannelLayout::STEREO);
        let time_base = ffmpeg::Rational::new(
            1,
            i32::try_from(STEM_SAMPLE_RATE).map_err(|_| {
                ExportEncodeError::from_message("the stem sample rate is out of range")
            })?,
        );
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
        Ok(Self {
            destination,
            staging_directory,
            staging_file,
            output: Some(output),
            encoder,
            stream,
            time_base,
            pending: Vec::new(),
            frames_encoded: 0,
            committed: false,
        })
    }

    /// The sample rate and channel layout the file will carry.
    pub const fn format_description(&self) -> &'static str {
        "48000 Hz stereo 16-bit PCM"
    }

    /// Submits interleaved stereo samples.
    ///
    /// The caller may hand over any block size: this buffers to a whole frame
    /// before encoding, so the audio a caller mixes and the audio in the file
    /// are the same samples regardless of how the mixing loop chunked them.
    pub fn write_audio_frames(&mut self, samples: &[i16]) -> Result<(), ExportEncodeError> {
        if !samples.len().is_multiple_of(2) {
            return Err(ExportEncodeError::from_message(
                "stereo audio requires pairs of samples",
            ));
        }
        self.pending.extend_from_slice(samples);
        while self.pending.len() / 2 >= STEM_BLOCK_FRAMES {
            self.encode_block(STEM_BLOCK_FRAMES)?;
        }
        Ok(())
    }

    fn encode_block(&mut self, frame_count: usize) -> Result<(), ExportEncodeError> {
        let sample_count = frame_count
            .checked_mul(2)
            .ok_or_else(|| ExportEncodeError::from_message("stem audio block size overflowed"))?;
        if self.pending.len() < sample_count {
            return Err(ExportEncodeError::from_message(
                "internal: a stem block was requested that has not been buffered",
            ));
        }
        let mut encoded = frame::Audio::new(
            Sample::I16(Type::Packed),
            frame_count,
            ffmpeg::ChannelLayoutMask::STEREO,
        );
        // A frame's rate setter returns nothing; the encoder is what would
        // reject a bad rate, and `STEM_SAMPLE_RATE` is a constant this module
        // owns, so there is no value here to check.
        encoded.set_rate(STEM_SAMPLE_RATE);
        let byte_count = sample_count * std::mem::size_of::<i16>();
        let data = encoded.data_mut(0);
        if data.len() < byte_count {
            return Err(ExportEncodeError::from_message(
                "FFmpeg allocated a short PCM frame",
            ));
        }
        let (sample_bytes, _) = data[..byte_count].as_chunks_mut::<2>();
        for (sample, bytes) in self.pending.drain(..sample_count).zip(sample_bytes) {
            bytes.copy_from_slice(&sample.to_le_bytes());
        }
        encoded.set_pts(Some(i64::try_from(self.frames_encoded).map_err(|_| {
            ExportEncodeError::from_message("stem audio length exceeds the sample clock")
        })?));
        self.frames_encoded = self
            .frames_encoded
            .checked_add(frame_count as u64)
            .ok_or_else(|| ExportEncodeError::from_message("stem audio length overflowed"))?;
        self.encoder
            .send_frame(&encoded)
            .map_err(ExportEncodeError::from)?;
        self.drain_packets()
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
                // EAGAIN-style: the encoder wants more input before it can
                // produce another packet, which is the normal end of a drain.
                Err(_) => break,
            }
        }
        Ok(())
    }

    /// Flushes the tail and atomically replaces the chosen destination.
    pub fn finish(mut self) -> Result<(), ExportEncodeError> {
        // A tail shorter than one block is still audio: without this, a stem
        // whose length is not a multiple of 1024 frames loses its last samples.
        let remaining = self.pending.len() / 2;
        if remaining > 0 {
            self.encode_block(remaining)?;
        }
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
            Err(_) => {
                // A directory left behind is untidy, not a failed export: the
                // file is already published and playable.
            }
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
