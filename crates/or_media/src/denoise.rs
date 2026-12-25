//! Noise reduction, as a filter the product owns rather than a program it runs.
//!
//! The clean-up used to shell out to `ffmpeg -af afftdn`. That put the feature
//! behind an installation, made the result depend on which FFmpeg the host
//! happened to carry, and left the editor with no control over the algorithm.
//! This module is the same idea implemented here: a short-time Fourier
//! transform, a noise estimate that follows the quietest part of each band, and
//! a Wiener gain derived from a decision-directed estimate of the signal-to-noise
//! ratio — the estimator that keeps speech from sounding "underwater" where a
//! plain spectral subtraction would eat its consonants.
//!
//! It runs at the source's own rate and channel count, so a clean-up is not
//! silently a resample.

use ffmpeg::{
    ChannelLayout, codec,
    format::{self, Sample, sample::Type as SampleType},
    frame, media,
    software::resampling,
};
use ffmpeg_the_third as ffmpeg;
use std::io::Write;
use std::path::Path;

/// The analysis window, in samples. 21 ms at 48 kHz: several pitches of a voice
/// per window, short enough that the noise estimate can follow a door closing.
const FRAME_SAMPLES: usize = 1024;

/// Samples between windows. A quarter of the window is the usual overlap: the
/// Hann window and its square sum to a constant at this hop, so the
/// reconstruction is unity gain without a correction pass per sample.
const HOP_SAMPLES: usize = FRAME_SAMPLES / 4;

/// How fast the noise estimate may rise, as a per-frame factor. A floor that can
/// only fall tracks a steady hiss; a floor that may rise slowly re-opens after a
/// loud passage instead of treating it as noise forever.
const NOISE_RISE: f32 = 1.0008;

/// The minimum-tracking bias. A running minimum of a noisy power spectrum sits
/// below the true mean, and a Wiener gain computed from it over-subtracts; this
/// is the usual correction.
const MINIMUM_BIAS: f32 = 1.6;

/// How much of the previous short-term average a new frame keeps. Five frames of
/// memory is enough to make the tracked minimum sit at the true floor instead of
/// at the deepest single-frame excursion.
const TIME_SMOOTHING: f32 = 0.8;

/// The decision-directed weight. 0.98 is the value the speech-enhancement
/// literature settled on: high enough to smooth pitch harmonics, low enough to
/// follow an onset within a few frames.
const DECISION_DIRECTED: f32 = 0.98;

/// How far the gain may be smoothed across neighbouring bands, to keep a narrow
/// noise line from becoming a single screaming partial.
const FREQUENCY_SMOOTHING: f32 = 0.25;

/// Why a clean-up could not run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DenoiseError {
    /// The media runtime refused to initialise.
    Runtime,
    /// The source could not be opened.
    Unreadable,
    /// The source carries no audio stream.
    MissingAudio,
    /// A decode step failed.
    Decode,
    /// The destination could not be written.
    Write,
}

impl std::fmt::Display for DenoiseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Runtime => "the media runtime could not start",
            Self::Unreadable => "the media file could not be opened",
            Self::MissingAudio => "the media file carries no audio stream",
            Self::Decode => "the audio could not be decoded",
            Self::Write => "the cleaned audio could not be written",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for DenoiseError {}

/// Decoded samples of one recording, at its own rate and channel count.
pub struct Pcm {
    pub sample_rate: u32,
    /// One vector per channel, all the same length.
    pub channels: Vec<Vec<f32>>,
}

impl Pcm {
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    pub fn frame_count(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
}

/// Decodes `source` to planar `f32` at its own rate and channel count.
pub fn decode_pcm(source: &Path) -> Result<Pcm, DenoiseError> {
    decode(source, None)
}

/// Decodes `source` to mono `f32` at [`MONO_SAMPLE_RATE`], which is the shape the
/// noise-floor measurement wants.
pub fn decode_mono(source: &Path) -> Result<Vec<f32>, DenoiseError> {
    decode(source, Some((ChannelLayout::MONO, MONO_SAMPLE_RATE)))
        .map(|pcm| pcm.channels.into_iter().next().unwrap_or_default())
}

/// Decodes `source` to mono `f32` at an explicit rate (e.g. Beat This! 22050 Hz).
pub fn decode_mono_at(source: &Path, rate: u32) -> Result<Vec<f32>, DenoiseError> {
    decode(source, Some((ChannelLayout::MONO, rate)))
        .map(|pcm| pcm.channels.into_iter().next().unwrap_or_default())
}

/// The rate a noise floor is measured at.
pub const MONO_SAMPLE_RATE: u32 = 48_000;

fn decode(source: &Path, target: Option<(ChannelLayout, u32)>) -> Result<Pcm, DenoiseError> {
    ffmpeg::init().map_err(|_| DenoiseError::Runtime)?;
    let mut input = format::input(source).map_err(|_| DenoiseError::Unreadable)?;
    let (stream_index, context) = {
        let stream = input
            .streams()
            .best(media::Type::Audio)
            .ok_or(DenoiseError::MissingAudio)?;
        let context = codec::context::Context::from_parameters(stream.parameters())
            .map_err(|_| DenoiseError::Decode)?;
        (stream.index(), context)
    };
    let mut decoder = context
        .decoder()
        .audio()
        .map_err(|_| DenoiseError::Decode)?;

    let mut pcm = Pcm {
        sample_rate: target.as_ref().map_or(0, |(_, rate)| *rate),
        channels: Vec::new(),
    };
    // The converter is configured from the FIRST decoded frame, not from the
    // decoder's own description of itself. A PCM WAV's decoder reports its
    // stream parameters while its frames carry their own, and a converter built
    // from the former answers `Input changed` on every frame of the latter.
    let mut resampler: Option<resampling::Context> = None;
    let mut decoded = frame::Audio::empty();

    let mut drain = |decoder: &mut ffmpeg::decoder::Audio,
                     resampler: &mut Option<resampling::Context>,
                     pcm: &mut Pcm|
     -> Result<(), DenoiseError> {
        while decoder.receive_frame(&mut decoded).is_ok() {
            normalise_layout(&mut decoded);
            if resampler.is_none() {
                let (converter, rate) = build_converter(&decoded, &target)?;
                pcm.sample_rate = rate;
                *resampler = Some(converter);
            }
            let mut converted = frame::Audio::empty();
            let Some(converter) = resampler.as_mut() else {
                return Err(DenoiseError::Decode);
            };
            let mut result = converter.run(&decoded, &mut converted);
            if result.is_err() {
                // A later frame may describe itself differently from the first
                // (a mid-stream format change). Rebuild once from this frame
                // rather than dropping the rest of the recording.
                let (converter, rate) = build_converter(&decoded, &target)?;
                pcm.sample_rate = rate;
                *resampler = Some(converter);
                converted = frame::Audio::empty();
                let Some(converter) = resampler.as_mut() else {
                    return Err(DenoiseError::Decode);
                };
                result = converter.run(&decoded, &mut converted);
            }
            if result.is_err() {
                continue;
            }
            let planes = converted.planes();
            if pcm.channels.len() < planes {
                pcm.channels.resize(planes, Vec::new());
            }
            for (index, channel) in pcm.channels.iter_mut().enumerate().take(planes) {
                channel.extend_from_slice(converted.plane::<f32>(index));
            }
        }
        Ok(())
    };

    for packet in input.packets() {
        let (stream, packet) = packet.map_err(|_| DenoiseError::Decode)?;
        if stream.index() != stream_index {
            continue;
        }
        if let Err(e) = decoder.send_packet(&packet) {
            eprintln!("DBG send err {e:?}");
            continue;
        }
        drain(&mut decoder, &mut resampler, &mut pcm)?;
    }
    let _ = decoder.send_eof();
    drain(&mut decoder, &mut resampler, &mut pcm)?;

    if pcm.channels.is_empty() {
        return Err(DenoiseError::MissingAudio);
    }
    let shortest = pcm.channels.iter().map(Vec::len).min().unwrap_or(0);
    for channel in &mut pcm.channels {
        channel.truncate(shortest);
    }
    Ok(pcm)
}

/// Gives a frame a named channel layout when its decoder left it unspecified.
///
/// A PCM WAV's frames describe themselves as "1 channels" — a layout with no
/// mask — and a converter rejects every such frame with `Input changed`. The
/// samples are already in channel order, so naming the layout is all that is
/// missing.
fn normalise_layout(frame: &mut frame::Audio) {
    let layout = frame.ch_layout().clone();
    if layout.mask().is_some() {
        return;
    }
    let channels = layout.channels().max(1);
    frame.set_ch_layout(ChannelLayout::default_for_channels(channels));
}

/// Builds a converter from one frame's own parameters to the requested shape,
/// returning the converter and the rate its output will arrive at.
fn build_converter(
    decoded: &frame::Audio,
    target: &Option<(ChannelLayout, u32)>,
) -> Result<(resampling::Context, u32), DenoiseError> {
    let mut layout = decoded.ch_layout().clone();
    if layout.mask().is_none() {
        layout = ChannelLayout::default_for_channels(layout.channels().max(1));
    }
    if layout.mask().is_none() {
        return Err(DenoiseError::Decode);
    }
    let rate = decoded.rate().max(1);
    let (output_layout, output_rate) = match target {
        Some((requested, rate)) => (requested.clone(), *rate),
        None => (layout.clone(), rate),
    };
    let converter = resampling::Context::get2(
        decoded.format(),
        layout,
        rate,
        Sample::F32(SampleType::Planar),
        output_layout,
        output_rate,
    )
    .map_err(|_| DenoiseError::Decode)?;
    Ok((converter, output_rate))
}

/// Reduces noise in `source` and writes the result to `destination` as a
/// 16-bit PCM WAV at the source's own rate and channel count.
///
/// `noise_floor_db` is the measured floor in dBFS and `reduction_db` the most
/// attenuation the caller will accept. Both are bounds, not switches: the
/// estimate follows the material, the floor keeps it from trusting a band that
/// is already quiet, and the reduction is the ceiling on how far a band is
/// pushed down.
pub fn denoise_to_wav(
    source: &Path,
    destination: &Path,
    noise_floor_db: i32,
    reduction_db: u32,
) -> Result<(), DenoiseError> {
    let pcm = decode_pcm(source)?;
    if pcm.frame_count() == 0 {
        return Err(DenoiseError::MissingAudio);
    }
    let settings = Settings {
        floor_power: db_to_power(noise_floor_db as f32),
        minimum_gain: db_to_gain(-(reduction_db.min(96) as f32)),
    };
    let sample_rate = pcm.sample_rate;
    let channel_count = pcm.channel_count();
    let mut cleaned = Vec::with_capacity(pcm.channels.len());
    for channel in &pcm.channels {
        cleaned.push(reduce_noise(channel, &settings));
    }
    // The source samples are dead once every channel has been cleaned, and they
    // are the largest thing this function owns; holding them through the write
    // would keep a whole recording in memory for nothing.
    drop(pcm);
    write_wav_pcm16(destination, sample_rate, channel_count, &cleaned)
}

/// The two bounds a clean-up works inside.
pub struct Settings {
    /// Full-scale-relative noise power from the caller's measurement.
    floor_power: f32,
    /// The smallest gain any band may receive.
    minimum_gain: f32,
}

impl Settings {
    /// The bounds a request asks for, in the units the request speaks: a floor
    /// in dBFS and a ceiling in dB of reduction.
    pub fn for_test(noise_floor_db: i32, reduction_db: u32) -> Self {
        Self {
            floor_power: db_to_power(noise_floor_db as f32),
            minimum_gain: db_to_gain(-(reduction_db.min(96) as f32)),
        }
    }
}

fn db_to_power(db: f32) -> f32 {
    10_f32.powf(db / 10.0)
}

fn db_to_gain(db: f32) -> f32 {
    10_f32.powf(db / 20.0)
}

fn power_to_db(power: f32) -> f32 {
    10.0 * power.max(1e-20).log10()
}

/// Removes noise from one channel.
pub fn reduce_noise(samples: &[f32], settings: &Settings) -> Vec<f32> {
    let mut output = vec![0.0_f32; samples.len()];
    if samples.is_empty() {
        return output;
    }
    let mut window = vec![0.0_f32; FRAME_SAMPLES];
    hann_window(&mut window);
    let bins = FRAME_SAMPLES / 2 + 1;
    let mut noise = vec![1e-12_f32; bins];
    // A short-term average of each band's power, which is what the minimum
    // tracking follows. A single frame's periodogram has so much variance that
    // its minimum over a second sits far below the true floor, and a Wiener gain
    // built on that under-estimate barely attenuates anything at all.
    let mut smoothed = vec![0.0_f32; bins];
    let mut previous_gain = vec![1.0_f32; bins];
    let mut previous_snr = vec![0.0_f32; bins];
    let mut spectrum = vec![Complex::ZERO; FRAME_SAMPLES];
    let fft = Fft::new(FRAME_SAMPLES);
    // The caller's floor is a lower bound on the estimated noise in any band:
    // a floor measured from the quietest windows is what the bands must not be
    // told is quieter than it is. A full-band power becomes a per-bin power
    // through the window's own energy, because the transform was not scaled and
    // the two would otherwise differ by the window's power sum.
    // An unscaled transform puts about `power * window_energy / 2` into each of
    // a real signal's bins, independent of the frame length — not `power / bins`.
    let window_power: f32 = window.iter().map(|value| value * value).sum();
    let floor_per_bin = (settings.floor_power * window_power / 2.0).max(1e-12);

    let mut start = 0;
    let mut first = true;
    while start < samples.len() {
        let mut frame = vec![Complex::ZERO; FRAME_SAMPLES];
        for offset in 0..FRAME_SAMPLES {
            let index = start + offset;
            let sample = if index < samples.len() {
                samples[index]
            } else {
                0.0
            };
            frame[offset] = Complex::new(sample * window[offset], 0.0);
        }
        spectrum.copy_from_slice(&frame);
        fft.forward(&mut spectrum);

        let mut gains = vec![0.0_f32; bins];
        for bin in 0..bins {
            let power = spectrum[bin].norm_squared();
            smoothed[bin] = if first {
                power
            } else {
                smoothed[bin] * TIME_SMOOTHING + power * (1.0 - TIME_SMOOTHING)
            };
            let trackable = smoothed[bin];
            if first {
                noise[bin] = trackable;
            } else if trackable < noise[bin] {
                // A quieter band is evidence of the floor, so follow it down at
                // once rather than waiting for the average to notice.
                noise[bin] = trackable;
            } else {
                noise[bin] *= NOISE_RISE;
            }
            // The bias corrects the estimate when it is USED. Storing it back
            // would compound it every frame, which suppresses the material the
            // recording is of within a second.
            let estimate = noise[bin].max(floor_per_bin) * MINIMUM_BIAS;
            let gamma = power / estimate.max(1e-20);
            let prior = DECISION_DIRECTED * previous_snr[bin]
                + (1.0 - DECISION_DIRECTED) * (gamma - 1.0).max(0.0);
            let prior = prior.max(0.0);
            let gain = (prior / (1.0 + prior)).clamp(settings.minimum_gain, 1.0);
            previous_gain[bin] = gain;
            previous_snr[bin] = gain * gain * gamma;
            gains[bin] = gain;
        }
        first = false;
        smooth_gains(&mut gains);

        // Apply the gain to both halves of the symmetric spectrum, so the
        // inverse transform of a real signal stays real.
        for bin in 0..bins {
            spectrum[bin] = spectrum[bin].scale(gains[bin]);
            if bin > 0 && bin < FRAME_SAMPLES / 2 {
                spectrum[FRAME_SAMPLES - bin] = spectrum[FRAME_SAMPLES - bin].scale(gains[bin]);
            }
        }
        fft.inverse(&mut spectrum);
        // `inverse` already divides by the transform size, so the only weighting
        // left is the synthesis window; the overlap-add normalisation below is
        // what returns the level to unity.
        for offset in 0..FRAME_SAMPLES {
            let index = start + offset;
            if index >= samples.len() {
                break;
            }
            output[index] += spectrum[offset].re * window[offset];
        }
        start += HOP_SAMPLES;
    }

    let weights = OverlapAdd::new(&window, samples.len());
    for (index, sample) in output.iter_mut().enumerate() {
        let weight = weights.synthesis_weight(index);
        if weight > 1e-6 {
            *sample /= weight;
        }
        *sample = sample.clamp(-1.0, 1.0);
    }
    output
}

/// How much synthesis-window weight each sample of an overlap-add receives.
///
/// The weight has to be divided out, or a sample covered by four frames comes
/// back four times as loud as one covered by a single frame at the ends. It is
/// the summed square of the windows of every frame that covers the sample.
///
/// Only ONE HOP of that sum is stored. Every frame starts on a hop boundary, so
/// once all of a sample's covering frames exist the weight is the same for every
/// sample with the same offset in its hop, and only the head and the tail differ.
/// A full-length accumulator would be the size of the audio again — an hour of
/// stereo is another 691 MB per channel — for a number that repeats every 256
/// samples.
struct OverlapAdd {
    window_squared: Vec<f32>,
    steady: Vec<f32>,
    last_start: usize,
}

impl OverlapAdd {
    fn new(window: &[f32], length: usize) -> Self {
        let mut steady = vec![0.0_f32; HOP_SAMPLES];
        for (offset, value) in window.iter().enumerate() {
            steady[offset % HOP_SAMPLES] += value * value;
        }
        Self {
            window_squared: window.iter().map(|value| value * value).collect(),
            steady,
            // The loop that fills the signal starts a frame at every hop while it
            // is still inside the signal, so this is the last frame there is.
            last_start: length.saturating_sub(1) / HOP_SAMPLES * HOP_SAMPLES,
        }
    }

    fn synthesis_weight(&self, index: usize) -> f32 {
        if index >= FRAME_SAMPLES - 1 && index <= self.last_start {
            return self.steady[index % HOP_SAMPLES];
        }
        self.covering_weight(index)
    }

    /// The weight at a sample whose covering frames may be missing, which is
    /// true only within one frame of either end of the signal.
    fn covering_weight(&self, index: usize) -> f32 {
        let mut weight = 0.0;
        // The first frame that can cover this sample starts no earlier than
        // `index + 1 - FRAME_SAMPLES`, and frames start on hop boundaries, so the
        // first candidate is that bound rounded UP to the next boundary. Rounding
        // down instead would begin one offset past the frame's end.
        let earliest = index.saturating_sub(FRAME_SAMPLES - 1);
        let mut start = earliest.div_ceil(HOP_SAMPLES) * HOP_SAMPLES;
        while start <= index && start <= self.last_start {
            let offset = index - start;
            if offset < FRAME_SAMPLES {
                weight += self.window_squared[offset];
            }
            start += HOP_SAMPLES;
        }
        weight
    }
}

/// Averages each band's gain with its neighbours, which is what stops a single
/// noise spike from ringing as a tone of its own.
fn smooth_gains(gains: &mut [f32]) {
    let mut smoothed = gains.to_vec();
    for bin in 1..gains.len().saturating_sub(1) {
        let neighbours = (gains[bin - 1] + gains[bin] + gains[bin + 1]) / 3.0;
        smoothed[bin] = gains[bin] * (1.0 - FREQUENCY_SMOOTHING) + neighbours * FREQUENCY_SMOOTHING;
    }
    gains.copy_from_slice(&smoothed);
}

fn hann_window(window: &mut [f32]) {
    let length = window.len();
    for (index, value) in window.iter_mut().enumerate() {
        let phase = std::f32::consts::TAU * index as f32 / length as f32;
        *value = 0.5 - 0.5 * phase.cos();
    }
}

/// Writes interleaved 16-bit PCM into a WAV container.
fn write_wav_pcm16(
    destination: &Path,
    sample_rate: u32,
    channel_count: usize,
    channels: &[Vec<f32>],
) -> Result<(), DenoiseError> {
    let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
    let channel_count = channel_count.max(1) as u16;
    let bytes_per_frame = u32::from(channel_count) * 2;
    let data_bytes = (frames as u32).saturating_mul(bytes_per_frame);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16_u32.to_le_bytes());
    header.extend_from_slice(&1_u16.to_le_bytes());
    header.extend_from_slice(&channel_count.to_le_bytes());
    header.extend_from_slice(&sample_rate.to_le_bytes());
    header.extend_from_slice(&(sample_rate * bytes_per_frame).to_le_bytes());
    header.extend_from_slice(&(bytes_per_frame as u16).to_le_bytes());
    header.extend_from_slice(&16_u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    let file = std::fs::File::create(destination).map_err(|_| DenoiseError::Write)?;
    let mut writer = std::io::BufWriter::with_capacity(64 * 1024, file);
    writer.write_all(&header).map_err(|_| DenoiseError::Write)?;
    // The interleaved body is produced one chunk at a time. Building it whole
    // doubles the size of the delivery in peak memory — an hour of stereo would
    // need a 1.4 GB buffer beside the samples it was made from — for a file that
    // can be written as it is quantised.
    const CHUNK_FRAMES: usize = 16 * 1024;
    let mut bytes = Vec::with_capacity(CHUNK_FRAMES * usize::from(channel_count) * 2);
    let mut frame = 0;
    while frame < frames {
        let end = (frame + CHUNK_FRAMES).min(frames);
        bytes.clear();
        for index in frame..end {
            for channel in channels {
                let sample = channel.get(index).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                let quantised = (sample * f32::from(i16::MAX)).round() as i16;
                bytes.extend_from_slice(&quantised.to_le_bytes());
            }
        }
        writer.write_all(&bytes).map_err(|_| DenoiseError::Write)?;
        frame = end;
    }
    writer.flush().map_err(|_| DenoiseError::Write)
}

/// The RMS level in dBFS of every 100 ms window of `samples` at
/// [`MONO_SAMPLE_RATE`].
///
/// Windows whose mean power is zero are dropped rather than reported as negative
/// infinity: a silent window carries no measurement, and including it would drag
/// the floor percentile toward a number the material does not have.
pub fn window_levels(samples: &[f32]) -> Vec<f64> {
    let window = MONO_SAMPLE_RATE as usize / 10;
    samples
        .chunks(window)
        .filter(|chunk| !chunk.is_empty())
        .filter_map(|chunk| {
            let mean = chunk.iter().map(|sample| sample * sample).sum::<f32>() / chunk.len() as f32;
            if mean <= 0.0 {
                return None;
            }
            Some(10.0 * f64::from(mean).log10())
        })
        .collect()
}

/// The mean square of `samples`, in dBFS.
pub fn power_dbfs(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return -120.0;
    }
    let mean = samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    power_to_db(mean)
}

#[derive(Clone, Copy, Debug)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    const ZERO: Self = Self { re: 0.0, im: 0.0 };

    const fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    fn norm_squared(self) -> f32 {
        self.re * self.re + self.im * self.im
    }

    fn scale(self, factor: f32) -> Self {
        Self {
            re: self.re * factor,
            im: self.im * factor,
        }
    }
}

/// An in-place radix-2 Cooley-Tukey transform.
///
/// The product needs one fixed-size forward and inverse transform per frame, so
/// a plan is built once and reused for every frame of every channel.
struct Fft {
    size: usize,
    reversed: Vec<usize>,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    fn new(size: usize) -> Self {
        assert!(
            size.is_power_of_two(),
            "the transform size must be a power of two"
        );
        let bits = size.trailing_zeros() as usize;
        let reversed = (0..size)
            .map(|index| {
                let mut value = 0;
                for bit in 0..bits {
                    if index & (1 << bit) != 0 {
                        value |= 1 << (bits - 1 - bit);
                    }
                }
                value
            })
            .collect();
        let half = size / 2;
        let cos = (0..half)
            .map(|index| (std::f32::consts::TAU * index as f32 / size as f32).cos())
            .collect();
        let sin = (0..half)
            .map(|index| -(std::f32::consts::TAU * index as f32 / size as f32).sin())
            .collect();
        Self {
            size,
            reversed,
            cos,
            sin,
        }
    }

    fn forward(&self, values: &mut [Complex]) {
        self.transform(values, false);
    }

    fn inverse(&self, values: &mut [Complex]) {
        self.transform(values, true);
    }

    fn transform(&self, values: &mut [Complex], conjugate: bool) {
        let size = self.size;
        debug_assert_eq!(values.len(), size);
        for index in 0..size {
            let reversed = self.reversed[index];
            if reversed > index {
                values.swap(index, reversed);
            }
        }
        let sign = if conjugate { -1.0 } else { 1.0 };
        let mut span = 2;
        while span <= size {
            let half = span / 2;
            let step = size / span;
            for start in (0..size).step_by(span) {
                for offset in 0..half {
                    let twiddle =
                        Complex::new(self.cos[offset * step], sign * self.sin[offset * step]);
                    let even = values[start + offset];
                    let odd = values[start + offset + half];
                    let rotated = Complex::new(
                        odd.re * twiddle.re - odd.im * twiddle.im,
                        odd.re * twiddle.im + odd.im * twiddle.re,
                    );
                    values[start + offset] =
                        Complex::new(even.re + rotated.re, even.im + rotated.im);
                    values[start + offset + half] =
                        Complex::new(even.re - rotated.re, even.im - rotated.im);
                }
            }
            span *= 2;
        }
        if conjugate {
            let scale = 1.0 / size as f32;
            for value in values.iter_mut() {
                value.re *= scale;
                value.im *= scale;
            }
        }
    }
}

#[cfg(test)]
mod overlap_add {
    use super::{FRAME_SAMPLES, HOP_SAMPLES, OverlapAdd, hann_window};

    /// Every frame start the synthesis loop really uses.
    fn frame_starts(length: usize) -> impl Iterator<Item = usize> {
        (0..length).step_by(HOP_SAMPLES)
    }

    /// The answer, computed with no shortcut: add every window square of every
    /// frame that covers the sample.
    fn reference(window: &[f32], length: usize, index: usize) -> f32 {
        frame_starts(length)
            .filter(|start| *start <= index && index - *start < FRAME_SAMPLES)
            .map(|start| {
                let value = window[index - start];
                value * value
            })
            .sum()
    }

    /// The one-hop shortcut is only correct if it agrees with the full sum at
    /// every sample of every length — including a signal shorter than a frame,
    /// one that ends exactly on a hop, and one that stops part way through.
    #[test]
    fn the_stored_hop_agrees_with_the_full_sum() {
        let mut window = vec![0.0_f32; FRAME_SAMPLES];
        hann_window(&mut window);
        for length in [
            1,
            2,
            HOP_SAMPLES - 1,
            HOP_SAMPLES,
            FRAME_SAMPLES - 1,
            FRAME_SAMPLES,
            FRAME_SAMPLES + 1,
            3 * FRAME_SAMPLES + 77,
            10_000,
        ] {
            let weights = OverlapAdd::new(&window, length);
            for index in 0..length {
                let stored = weights.synthesis_weight(index);
                let expected = reference(&window, length, index);
                assert!(
                    (stored - expected).abs() < 1e-6,
                    "length {length}, sample {index}: stored {stored}, full sum {expected}"
                );
            }
        }
    }

    /// The interior must be a constant 1.5 for a Hann window at 75 % overlap;
    /// if that stopped holding, the level of every cleaned file would move.
    #[test]
    fn the_interior_weight_is_the_cola_constant() {
        let mut window = vec![0.0_f32; FRAME_SAMPLES];
        hann_window(&mut window);
        let weights = OverlapAdd::new(&window, 64 * FRAME_SAMPLES);
        for index in FRAME_SAMPLES..32 * FRAME_SAMPLES {
            let weight = weights.synthesis_weight(index);
            assert!(
                (weight - 1.5).abs() < 1e-5,
                "sample {index} of a Hann overlap-add weighs {weight}, not 1.5"
            );
        }
    }
}
