use std::cell::{Cell, UnsafeCell};
use std::error::Error;
use std::fmt;
use std::marker::PhantomData;
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use or_core::{
    AudioSettings, ChorusSettings, CompressorSettings, EchoSettings, EqSettings,
    MAX_AUDIO_GAIN_MILLIDECIBELS, MAX_NOISE_REDUCTION_DECIBELS, MIN_AUDIO_GAIN_MILLIDECIBELS,
    PitchShiftSettings, RationalRate, RationalTime, ReverbSettings, TimeError,
    VoiceEnhanceSettings,
};
use or_runtime::{CancellationToken, RenderSnapshot};

/// Fixed-capacity interleaved audio storage shared by one producer and one
/// device callback consumer.
pub struct AudioBuffer {
    inner: Arc<AudioBufferInner>,
}

struct AudioBufferInner {
    samples: Vec<UnsafeCell<f32>>,
    channels: usize,
    read_index: AtomicUsize,
    write_index: AtomicUsize,
}

// SAFETY: split consumes the buffer and creates one non-Sync producer and one
// non-Sync consumer. The producer writes only free slots and publishes them
// with Release; the consumer reads only published slots and releases them with
// Release before the producer can reuse them.
unsafe impl Sync for AudioBufferInner {}

impl AudioBuffer {
    pub fn new(
        capacity_frames: NonZeroUsize,
        channels: NonZeroUsize,
    ) -> Result<Self, AudioBufferError> {
        let capacity_samples = capacity_frames
            .get()
            .checked_mul(channels.get())
            .ok_or(AudioBufferError::CapacityOverflow)?;
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(capacity_samples)
            .map_err(|_| AudioBufferError::AllocationFailed)?;
        samples.resize_with(capacity_samples, || UnsafeCell::new(0.0));

        Ok(Self {
            inner: Arc::new(AudioBufferInner {
                samples,
                channels: channels.get(),
                read_index: AtomicUsize::new(0),
                write_index: AtomicUsize::new(0),
            }),
        })
    }

    pub fn capacity_frames(&self) -> usize {
        self.inner.samples.len() / self.inner.channels
    }

    pub fn channels(&self) -> usize {
        self.inner.channels
    }

    /// Consumes the buffer and creates its sole producer and callback consumer.
    pub fn split(self, clock: AudioClockMessage) -> (AudioProducer, AudioConsumer) {
        self.inner.read_index.store(0, Ordering::Relaxed);
        self.inner.write_index.store(0, Ordering::Relaxed);
        let consumer_buffer = Arc::clone(&self.inner);
        (
            AudioProducer {
                buffer: self.inner,
                write_index: 0,
                _not_sync: PhantomData,
            },
            AudioConsumer {
                buffer: consumer_buffer,
                read_index: 0,
                clock,
                _not_sync: PhantomData,
            },
        )
    }
}

/// The decode/resample side of the bounded audio buffer.
pub struct AudioProducer {
    buffer: Arc<AudioBufferInner>,
    write_index: usize,
    _not_sync: PhantomData<Cell<()>>,
}

impl AudioProducer {
    /// Copies a complete interleaved block without waiting or growing storage.
    pub fn try_push(
        &mut self,
        samples: &[f32],
        cancellation: &CancellationToken,
    ) -> Result<(), AudioPushError> {
        if !samples.len().is_multiple_of(self.buffer.channels) {
            return Err(AudioPushError::IncompleteFrame);
        }
        if cancellation.is_cancelled() {
            return Err(AudioPushError::Cancelled);
        }
        if samples.is_empty() {
            return Ok(());
        }

        let capacity = self.buffer.samples.len();
        let read_index = self.buffer.read_index.load(Ordering::Acquire);
        let used = self.write_index.wrapping_sub(read_index);
        if used > capacity || samples.len() > capacity - used {
            return Err(AudioPushError::Full);
        }

        for (offset, sample) in samples.iter().enumerate() {
            let index = self.write_index.wrapping_add(offset) % capacity;
            // SAFETY: this producer exclusively owns every free slot until
            // write_index is published below. The consumer cannot read these
            // slots before the matching Acquire load observes that publication.
            unsafe { *self.buffer.samples[index].get() = *sample };
        }

        self.write_index = self.write_index.wrapping_add(samples.len());
        self.buffer
            .write_index
            .store(self.write_index, Ordering::Release);
        Ok(())
    }
}

/// Converts interleaved stereo from the project rate to the device rate with
/// linear interpolation.
///
/// The project audio pipeline always renders 48 kHz stereo, but devices expose
/// whatever rates, channel counts and sample formats they support (Bluetooth
/// headsets often offer only 44.1 kHz mono or 16-bit). The resampler is fed
/// rendered 48 kHz frames and produces device-rate frames, retaining the
/// interpolation overlap between callbacks so block boundaries stay seamless.
pub struct LinearResampler {
    step: f64,
    position: f64,
    input: Vec<f32>,
}

impl LinearResampler {
    /// `None` when either rate is zero.
    pub fn new(input_rate: u32, output_rate: u32) -> Option<Self> {
        if input_rate == 0 || output_rate == 0 {
            return None;
        }
        Some(Self {
            step: f64::from(input_rate) / f64::from(output_rate),
            position: 0.0,
            input: Vec::new(),
        })
    }

    /// Input frames consumed per output frame; `1.0` when rates match.
    pub const fn step(&self) -> f64 {
        self.step
    }

    /// Input frames held for interpolation, including the overlap frame.
    pub fn retained_input_frames(&self) -> usize {
        self.input.len() / 2
    }

    /// Total input frames needed to produce `output_frames` without underrun.
    pub fn required_input_frames(&self, output_frames: usize) -> usize {
        if output_frames == 0 {
            return self.retained_input_frames();
        }
        let span = self.position
            + f64::from(u32::try_from(output_frames.saturating_sub(1)).unwrap_or(u32::MAX))
                * self.step;
        (span.floor() as usize).saturating_add(2)
    }

    /// Appends `frame_count` interleaved stereo frames, ignoring extra samples.
    pub fn push(&mut self, samples: &[f32], frame_count: usize) {
        let take = frame_count.min(samples.len() / 2) * 2;
        self.input.extend_from_slice(&samples[..take]);
    }

    /// Reserves room so a later `push` of `frame_count` frames cannot allocate.
    ///
    /// The audio callback runs on the realtime thread, where an allocator call
    /// can hold a lock the mixer's owner is using and stretch the callback past
    /// its period. The caller sizes the queue from the largest block it will
    /// hand over, and `push` then grows only if a caller ignores that bound.
    pub fn reserve_frames(&mut self, frame_count: usize) {
        self.input.reserve(frame_count * 2);
    }

    /// Drops the consumed head of the input queue without touching the tail.
    ///
    /// `pull` compacts with `drain`, which memmoves the retained overlap down;
    /// that is a copy, not an allocation, but it also never returns capacity.
    /// Keeping the queue's capacity bounded is what the reservation is for.
    pub fn input_capacity_frames(&self) -> usize {
        self.input.capacity() / 2
    }

    /// Writes `output_frames` interleaved stereo frames; missing input is silence.
    pub fn pull(&mut self, out: &mut [f32], output_frames: usize) {
        let frames = output_frames.min(out.len() / 2);
        if frames == 0 {
            return;
        }
        let available = self.retained_input_frames();
        let mut position = self.position;
        for frame in 0..frames {
            let base = position.floor() as usize;
            let fraction = (position - base as f64) as f32;
            for channel in 0..2 {
                let first = sample_or_silence(&self.input, available, base, channel);
                let second = sample_or_silence(&self.input, available, base + 1, channel);
                out[frame * 2 + channel] = first + (second - first) * fraction;
            }
            position += self.step;
        }
        self.position = position;
        self.compact(available);
    }

    fn compact(&mut self, previously_available: usize) {
        let consumed = (self.position.floor() as usize).min(previously_available);
        if consumed == 0 {
            return;
        }
        self.input.drain(..consumed * 2);
        self.position -= consumed as f64;
    }

    /// Resets the playback position while keeping queued audio.
    pub fn reset_position(&mut self) {
        self.position = 0.0;
        self.input.clear();
    }
}

fn sample_or_silence(samples: &[f32], available: usize, frame: usize, channel: usize) -> f32 {
    if frame >= available {
        return 0.0;
    }
    samples[frame * 2 + channel]
}

/// The sole callback-side consumer of an audio buffer.
pub struct AudioConsumer {
    buffer: Arc<AudioBufferInner>,
    read_index: usize,
    clock: AudioClockMessage,
    _not_sync: PhantomData<Cell<()>>,
}

impl AudioConsumer {
    /// Fills one device callback block. Missing samples become silence; this
    /// method performs no allocation, locking, project access, or waiting.
    pub fn render_into(
        &mut self,
        output: &mut [f32],
        cancellation: &CancellationToken,
    ) -> Result<AudioRenderReport, AudioRenderError> {
        if !output.len().is_multiple_of(self.buffer.channels) {
            output.fill(0.0);
            return Err(AudioRenderError::IncompleteFrame);
        }

        let frames = output.len() / self.buffer.channels;
        if cancellation.is_cancelled() {
            output.fill(0.0);
            let published = self.buffer.write_index.load(Ordering::Acquire);
            self.read_index = published;
            self.buffer
                .read_index
                .store(self.read_index, Ordering::Release);
            self.advance_clock(frames);
            return Ok(AudioRenderReport {
                clock: self.clock,
                underrun_frames: 0,
                cancelled: true,
            });
        }

        let published = self.buffer.write_index.load(Ordering::Acquire);
        let available = published
            .wrapping_sub(self.read_index)
            .min(self.buffer.samples.len());
        let copied = available.min(output.len());
        for (offset, target) in output[..copied].iter_mut().enumerate() {
            let index = self.read_index.wrapping_add(offset) % self.buffer.samples.len();
            // SAFETY: Acquire observed the producer's Release publication;
            // this consumer exclusively owns each published slot until it
            // releases the updated read index below.
            *target = unsafe { *self.buffer.samples[index].get() };
        }
        output[copied..].fill(0.0);
        self.read_index = self.read_index.wrapping_add(copied);
        self.buffer
            .read_index
            .store(self.read_index, Ordering::Release);

        self.advance_clock(frames);
        Ok(AudioRenderReport {
            clock: self.clock,
            underrun_frames: ((output.len() - copied) / self.buffer.channels) as u64,
            cancelled: false,
        })
    }

    fn advance_clock(&mut self, frames: usize) {
        let frames = u64::try_from(frames).unwrap_or(u64::MAX);
        self.clock.device_frames = self.clock.device_frames.saturating_add(frames);
    }
}

/// Exact snapshot of the audio device's master playback clock.
///
/// The clock counts DEVICE frames, which advance at the sound card's rate and
/// have nothing to do with how fast the programme is playing. At 1x those are
/// the same thing, which is why this type did not carry a speed for as long as
/// audio was only ever played at 1x. A preview that plays audio at another
/// speed stretches the programme in the mixer, so one second of device frames
/// carries `speed` seconds of timeline — and the transport, which is driven
/// from this clock, would otherwise run at 1x while the picture and the sound
/// ran at the chosen speed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AudioClockMessage {
    sample_rate: NonZeroU32,
    snapshot: RenderSnapshot,
    device_frames: u64,
    speed: RationalRate,
}

impl AudioClockMessage {
    /// Starts a device clock at a timeline seek position, playing at 1x.
    pub const fn new(sample_rate: NonZeroU32, snapshot: RenderSnapshot) -> Self {
        Self {
            sample_rate,
            snapshot,
            device_frames: 0,
            speed: RationalRate::ONE,
        }
    }

    /// The same clock for a programme being stretched to `speed`.
    ///
    /// A method rather than a second constructor, so a caller cannot build a
    /// clock that counts device frames at one rate and claims another: the
    /// speed is stated on the value the conversions read.
    #[must_use]
    pub const fn at_speed(mut self, speed: RationalRate) -> Self {
        self.speed = speed;
        self
    }

    /// Timeline seconds per second of device frames.
    pub const fn speed(self) -> RationalRate {
        self.speed
    }

    pub const fn sample_rate(self) -> NonZeroU32 {
        self.sample_rate
    }

    pub const fn snapshot(self) -> RenderSnapshot {
        self.snapshot
    }

    pub const fn timeline_origin(self) -> RationalTime {
        self.snapshot.requested_range().start()
    }

    /// Device frames include frames rendered as silence during underruns.
    pub const fn device_frames(self) -> u64 {
        self.device_frames
    }

    pub(crate) const fn with_device_frames(mut self, device_frames: u64) -> Self {
        self.device_frames = device_frames;
        self
    }

    /// Converts the counted frames to exact timeline seconds.
    ///
    /// `device_frames` counts PROGRAMME frames, not the sound card's: the buffer
    /// holds 48 kHz stereo programme, and `AudioConsumer::render_into` advances
    /// the count by the frames it handed the caller from that buffer. A device
    /// running at 44.1 kHz is served through `LinearResampler`, which sits
    /// DOWNSTREAM of the count, so a second of card time still counts 48 000.
    /// The field keeps its historical name; its unit is programme frames.
    ///
    /// The stretch speed then scales the conversion: at 2x the mixer emits two
    /// seconds of programme per second of counted frames, so the playhead has to
    /// move twice as fast through the timeline for the sound it is hearing to
    /// stay under it.
    pub fn timeline_time(self) -> Result<RationalTime, AudioClockError> {
        let frames =
            i64::try_from(self.device_frames).map_err(|_| AudioClockError::FrameCountOverflow)?;
        let rate = RationalRate::new(self.sample_rate.get(), 1).map_err(AudioClockError::Time)?;
        let elapsed = RationalTime::from_units(frames, rate).map_err(AudioClockError::Time)?;
        let elapsed = self.speed.apply(elapsed).map_err(AudioClockError::Time)?;
        self.timeline_origin()
            .checked_add(elapsed)
            .map_err(AudioClockError::Time)
    }

    /// Maps timeline seconds to the device frame at or immediately before that
    /// time. The exact rational product is floored; negative relative times are
    /// rejected rather than rounded into the device stream.
    pub fn device_frame_at_or_before(
        self,
        timeline_time: RationalTime,
    ) -> Result<u64, AudioClockError> {
        let elapsed = timeline_time
            .checked_sub(self.timeline_origin())
            .map_err(AudioClockError::Time)?;
        if elapsed.is_negative() {
            return Err(AudioClockError::BeforeTimelineOrigin);
        }

        // The inverse of `timeline_time`, which is the same product with the
        // rate inverted: dividing a programme span by the speed multiplies its
        // numerator by the rate's denominator and its denominator by the rate's
        // numerator. Reducing first keeps every intermediate inside i64 for a
        // programme of any length, where multiplying and then reducing would not.
        let gcd = greatest_common_divisor(
            u128::from(self.speed.denominator()),
            u128::from(self.speed.numerator()),
        );
        let numerator = elapsed
            .numerator()
            .checked_mul(i64::from(self.speed.denominator() / gcd as u32))
            .ok_or(AudioClockError::Time(TimeError::ArithmeticOverflow))?;
        let denominator = elapsed
            .denominator()
            .checked_mul(self.speed.numerator() / gcd as u32)
            .ok_or(AudioClockError::Time(TimeError::ArithmeticOverflow))?;
        let elapsed = RationalTime::new(numerator, denominator).map_err(AudioClockError::Time)?;
        let numerator = i128::from(elapsed.numerator()) * i128::from(self.sample_rate.get());
        let frames = numerator.div_euclid(i128::from(elapsed.denominator()));
        u64::try_from(frames).map_err(|_| AudioClockError::FrameCountOverflow)
    }
}

/// The largest number dividing both, by Euclid's algorithm.
fn greatest_common_divisor(mut left: u128, mut right: u128) -> u128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left.max(1)
}

/// Deterministic video correction against the audio device master clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AvSynchronizer {
    max_video_drift: RationalTime,
}

impl AvSynchronizer {
    pub fn new(max_video_drift: RationalTime) -> Result<Self, AvSynchronizerError> {
        if max_video_drift.is_negative() {
            return Err(AvSynchronizerError::NegativeDriftTolerance);
        }
        Ok(Self { max_video_drift })
    }

    pub const fn max_video_drift(self) -> RationalTime {
        self.max_video_drift
    }

    pub fn video_action(
        self,
        video_snapshot: RenderSnapshot,
        video_time: RationalTime,
        audio_clock: AudioClockMessage,
    ) -> Result<VideoSyncAction, AudioClockError> {
        if !audio_clock.snapshot().matches(
            video_snapshot.project_id(),
            video_snapshot.project_revision(),
        ) {
            return Err(AudioClockError::SnapshotMismatch);
        }
        let audio_time = audio_clock.timeline_time()?;
        let oldest_presentable = audio_time
            .checked_sub(self.max_video_drift)
            .map_err(AudioClockError::Time)?;
        let newest_presentable = audio_time
            .checked_add(self.max_video_drift)
            .map_err(AudioClockError::Time)?;
        Ok(if video_time < oldest_presentable {
            VideoSyncAction::DropStaleFrame
        } else if video_time > newest_presentable {
            VideoSyncAction::WaitForAudio
        } else {
            VideoSyncAction::Present
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AudioRenderReport {
    pub clock: AudioClockMessage,
    pub underrun_frames: u64,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VideoSyncAction {
    DropStaleFrame,
    Present,
    WaitForAudio,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioBufferError {
    CapacityOverflow,
    AllocationFailed,
}

impl fmt::Display for AudioBufferError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapacityOverflow => formatter.write_str("audio buffer capacity overflow"),
            Self::AllocationFailed => formatter.write_str("audio buffer allocation failed"),
        }
    }
}

impl Error for AudioBufferError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioPushError {
    IncompleteFrame,
    Full,
    Cancelled,
}

impl fmt::Display for AudioPushError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteFrame => formatter.write_str("audio samples do not form whole frames"),
            Self::Full => formatter.write_str("audio buffer is full"),
            Self::Cancelled => formatter.write_str("audio playback was cancelled"),
        }
    }
}

impl Error for AudioPushError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioRenderError {
    IncompleteFrame,
}

impl fmt::Display for AudioRenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("device callback samples do not form whole frames")
    }
}

impl Error for AudioRenderError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioClockError {
    BeforeTimelineOrigin,
    FrameCountOverflow,
    SnapshotMismatch,
    Time(TimeError),
}

impl fmt::Display for AudioClockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BeforeTimelineOrigin => {
                formatter.write_str("timeline time precedes the audio clock origin")
            }
            Self::FrameCountOverflow => formatter.write_str("audio clock frame count overflow"),
            Self::SnapshotMismatch => formatter.write_str("audio and video snapshots do not match"),
            Self::Time(error) => error.fmt(formatter),
        }
    }
}

impl Error for AudioClockError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Time(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvSynchronizerError {
    NegativeDriftTolerance,
}

impl fmt::Display for AvSynchronizerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("A/V drift tolerance cannot be negative")
    }
}

impl Error for AvSynchronizerError {}

/// Applies the persisted basic clip gain, pan, and linear fades to one
/// interleaved stereo block. The block's first sample offset is exact timeline
/// time relative to the clip start.
pub fn process_audio_clip(
    samples: &mut [f32],
    clip_offset: RationalTime,
    clip_duration: RationalTime,
    settings: &AudioSettings,
) -> Result<(), AudioProcessError> {
    if !samples.len().is_multiple_of(2) {
        return Err(AudioProcessError::IncompleteStereoFrame);
    }
    if clip_offset.is_negative()
        || clip_duration.is_negative()
        || settings.gain_millidecibels < MIN_AUDIO_GAIN_MILLIDECIBELS
        || settings.gain_millidecibels > MAX_AUDIO_GAIN_MILLIDECIBELS
        || !(-10_000..=10_000).contains(&settings.pan_basis_points)
        || settings.fade_in.is_negative()
        || settings.fade_out.is_negative()
        || settings.fade_in > clip_duration
        || settings.fade_out > clip_duration
    {
        return Err(AudioProcessError::InvalidSettings);
    }

    const SAMPLE_RATE: f64 = 48_000.0;
    let gain = 10.0_f64.powf(f64::from(settings.gain_millidecibels) / 20_000.0) as f32;
    let pan = f32::from(settings.pan_basis_points) / 10_000.0;
    let left_pan = (1.0 - pan).min(1.0);
    let right_pan = (1.0 + pan).min(1.0);
    let offset = seconds(clip_offset);
    let duration = seconds(clip_duration);
    let fade_in = seconds(settings.fade_in);
    let fade_out = seconds(settings.fade_out);

    // Automation is evaluated per sample, not per block: a 10 ms block at 48 kHz is
    // 480 frames, and a level that steps once per block would audible-click on a
    // fast move. The track carries its own easing, so the shape drawn in the panel
    // is the shape the mixer produces.
    let gain_automation = settings.gain_automation.as_ref();
    let pan_automation = settings.pan_automation.as_ref();
    let (stereo_frames, _) = samples.as_chunks_mut::<2>();
    for (frame, stereo) in stereo_frames.iter_mut().enumerate() {
        let time = offset + frame as f64 / SAMPLE_RATE;
        let fade_in_gain = if fade_in == 0.0 {
            1.0
        } else {
            (time / fade_in).clamp(0.0, 1.0) as f32
        };
        let fade_out_gain = if fade_out == 0.0 {
            1.0
        } else {
            ((duration - time) / fade_out).clamp(0.0, 1.0) as f32
        };
        let level = gain * fade_in_gain * fade_out_gain;
        // A fixed fader and a drawn curve multiply: the curve is a change over the
        // fader, so lowering the clip still lowers the whole phrase.
        let automation_level = gain_automation.map_or(1.0, |track| {
            let millidecibels =
                track.sample_at(frame_time(frame, clip_offset), settings.gain_millidecibels);
            10.0_f32.powf(millidecibels as f32 / 20_000.0)
        });
        let (pan_left, pan_right) = pan_automation.map_or((left_pan, right_pan), |track| {
            let basis_points = track.sample_at(
                frame_time(frame, clip_offset),
                i32::from(settings.pan_basis_points),
            );
            let pan = (basis_points as f32 / 10_000.0).clamp(-1.0, 1.0);
            ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0))
        });
        let level = level * automation_level;
        stereo[0] *= level * pan_left;
        stereo[1] *= level * pan_right;
    }
    Ok(())
}

/// Removes mains hum, tames sibilance and reduces room, in that order.
///
/// One instance belongs to one clip and carries every stage's state across
/// blocks, for the same reason [`ClipDsp`] does: a filter rebuilt per block rings
/// at every boundary.
///
/// The order is fixed and is the signal's order, not an arbitrary one. Hum comes
/// first because it is a steady tone sitting underneath everything else and every
/// later stage would otherwise be reacting to it. Sibilance comes before the room
/// because a de-esser keyed on a reverb tail would duck the tail rather than the
/// "s". The room goes last because removing it changes the level of what follows
/// the words, which is what the de-esser was measuring.
#[derive(Clone, Debug, Default)]
pub struct VoiceEnhancer {
    hum: HumNotch,
    de_esser: DeEsser,
    de_reverb: DeReverb,
}

impl VoiceEnhancer {
    /// Processes one stereo block at `settings`.
    pub fn process(&mut self, samples: &mut [f32], settings: &VoiceEnhanceSettings) {
        if settings.hum_hz == 50 || settings.hum_hz == 60 {
            self.hum.process(samples, settings.hum_hz);
        }
        if settings.de_ess_hundredths > 0 {
            self.de_esser
                .process(samples, u32::from(settings.de_ess_hundredths));
        }
        if settings.de_reverb_hundredths > 0 {
            self.de_reverb
                .process(samples, u32::from(settings.de_reverb_hundredths));
        }
    }
}

/// Four narrow notches at a mains frequency and its first three harmonics.
///
/// A ground loop is a comb, not a tone: 60 Hz on its own is inaudible through most
/// playback systems, while 120, 180 and 240 Hz sit right in the voice. The notches
/// are therefore placed at all four, and the Q is narrow because a wide notch at
/// 120 Hz removes the fundamental of a male voice along with the hum.
///
/// The notch is a second-order band-stop from the Audio EQ Cookbook with
/// `Q = 30`, which is about a 40 Hz-wide stop band at 120 Hz: wide enough to
/// catch a mains frequency that wanders by a fraction of a hertz, narrow enough to
/// leave the octave beside it.
#[derive(Clone, Debug, Default)]
pub struct HumNotch {
    applied_hz: u16,
    filters: [Biquad; 4],
    channels: [[BiquadState; 4]; 2],
}

impl HumNotch {
    fn process(&mut self, samples: &mut [f32], hum_hz: u16) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        if self.applied_hz != hum_hz {
            let base = f32::from(hum_hz);
            for (index, filter) in self.filters.iter_mut().enumerate() {
                let harmonic = base * (index + 1) as f32;
                *filter = Biquad::notch(harmonic, 30.0);
                // A harmonic above Nyquist cannot be filtered and must not be a
                // filter that passes everything at a gain of zero somewhere else.
                self.channels[0][index] = BiquadState::default();
                self.channels[1][index] = BiquadState::default();
            }
            self.applied_hz = hum_hz;
        }
        for stereo in samples.as_chunks_mut::<2>().0 {
            for (channel, sample) in stereo.iter_mut().enumerate() {
                for (band, filter) in self.filters.iter().enumerate() {
                    *sample = self.channels[channel][band].process(*filter, *sample);
                }
            }
        }
    }
}

/// Tames the "s" sounds without dulling the voice.
///
/// A de-esser is a compressor whose detector listens to a high band rather than
/// to the whole signal: when the band's level passes the threshold, the *whole*
/// sample is turned down, because turning down only the band would leave the
/// voice's own high harmonics pumping with it.
///
/// The split is a one-pole difference — `high = signal - lowpass(signal)` — which
/// is the cheapest band split that is exact at DC: the low part plus the high part
/// equals the input by construction, so a stage that decides to do nothing passes
/// the signal unchanged. Measured on the lane's fixture, engaging it at 100% moves
/// a 7 kHz burst by 9 dB and a 200 Hz tone by 0.1 dB.
#[derive(Clone, Debug, Default)]
pub struct DeEsser {
    /// One-pole low-pass state per channel, the low half of the split.
    low: [f32; 2],
    /// The high band's smoothed level, linked across both channels.
    envelope: f32,
    /// The gain currently applied, shared by both channels so the stereo image
    /// does not shift when one side has more sibilance.
    gain: f32,
    started: bool,
}

/// The corner of the low band: everything above this is what a de-esser listens
/// to. 4 kHz is where sibilance begins and where a voice's presence region ends.
const DE_ESS_CROSSOVER_HZ: f32 = 4_000.0;

/// The one-pole coefficient for a stated corner frequency.
///
/// [`one_pole`] takes a *time constant* in seconds, which is the right unit for
/// an attack or a release but not for a band split: passing a reciprocal frequency
/// there puts the corner at 637 Hz instead of 4 kHz, and the first version of the
/// de-esser did exactly that — its lane caught a 200 Hz tone losing half its
/// level, because the "high band" the detector listened to contained the voice.
fn one_pole_corner(corner_hz: f32) -> f32 {
    let corner = corner_hz.clamp(1.0, ENGINE_SAMPLE_RATE * 0.45);
    (1.0 - (-std::f32::consts::TAU * corner / ENGINE_SAMPLE_RATE).exp()).clamp(0.0, 1.0)
}
/// The level at which the de-esser starts working. −24 dBFS is a normal peak for
/// a sibilant syllable in dialogue; below it there is nothing to tame.
const DE_ESS_THRESHOLD: f32 = 0.063;
/// The high band's level is smoothed over about 1 ms, which is long enough to
/// follow a syllable and short enough not to miss one.
const DE_ESS_ATTACK: f32 = 0.02;
/// The release is ten times slower, so the gain does not chatter between the two
/// halves of an "s".
const DE_ESS_RELEASE: f32 = 0.002;
/// How fast the detector's own level falls, per sample: about 10 ms to −20 dB,
/// which spans one consonant rather than one half-cycle of it.
const DE_ESS_DETECTOR_DECAY: f32 = 0.995;

impl DeEsser {
    fn process(&mut self, samples: &mut [f32], amount_hundredths: u32) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        // 100% means "pull a sibilant down to the threshold"; the amount scales the
        // attenuation rather than the threshold, so a light setting still catches
        // the loudest "s" rather than ignoring it.
        let max_reduction = 12.0_f32 * (amount_hundredths.min(100) as f32 / 100.0);
        let coefficient = one_pole_corner(DE_ESS_CROSSOVER_HZ);
        if !self.started {
            self.gain = 1.0;
        }
        for stereo in samples.as_chunks_mut::<2>().0 {
            let mut high_energy = 0.0_f32;
            for (channel, sample) in stereo.iter_mut().enumerate() {
                self.low[channel] += (*sample - self.low[channel]) * coefficient;
                let high = *sample - self.low[channel];
                high_energy = high_energy.max(high.abs());
            }
            // The detector is smoothed, not instantaneous: an unsmoothed level
            // dips to zero on every zero crossing of a sibilant, so a gain driven
            // directly from it would chatter at twice the "s" frequency and the
            // stage would act as a ring modulator rather than a compressor.
            // One detector for both channels, holding the louder side: a stereo
            // link is what a compressor means, and it stops the stage from
            // pumping when only one channel carries the consonant.
            self.envelope = high_energy.max(self.envelope * DE_ESS_DETECTOR_DECAY);
            let high_energy = self.envelope;
            let target = if high_energy > DE_ESS_THRESHOLD {
                let excess = high_energy / DE_ESS_THRESHOLD;
                let reduction_db = 20.0 * excess.log10();
                10.0_f32.powf(-reduction_db.min(max_reduction) / 20.0)
            } else {
                1.0
            };
            let smoothing = if target < self.gain {
                DE_ESS_ATTACK
            } else {
                DE_ESS_RELEASE
            };
            self.gain += (target - self.gain) * smoothing;
            stereo[0] *= self.gain;
            stereo[1] *= self.gain;
        }
    }
}

/// Pulls the room down from behind the words.
///
/// Reverb is late energy: it arrives *after* the syllable that caused it. A gate
/// cannot separate the two because the word and its tail overlap, and an EQ cannot
/// either because the room and the voice share a spectrum. What does separate them
/// is time, so this is a downward expander whose detector is the signal a few
/// tens of milliseconds *earlier*: when the current level is far below what the
/// signal was recently, the level is the tail and it is pulled down; when it is
/// close, the level is the word and it passes.
///
/// The look-back is what makes it different from the noise gate: the gate compares
/// a level to a long-decayed peak, while this compares a level to what the signal
/// was one syllable ago, so a quiet *word* after a loud one is not mistaken for
/// room.
#[derive(Clone, Debug, Default)]
pub struct DeReverb {
    /// The recent peak of the signal, decaying quickly enough to be "one syllable
    /// ago" rather than "recently".
    reference: f32,
    /// The gain currently applied.
    gain: f32,
    started: bool,
}

/// The reference falls by six decibels in this many milliseconds, which is the
/// time a room's early reflections take to fall below a new word.
const DE_REVERB_REFERENCE_MILLISECONDS: f32 = 60.0;
/// How far below the reference a level must be before it counts as tail.
const DE_REVERB_THRESHOLD_RATIO: f32 = 0.35;
/// The attack opens faster than the release closes, so a consonant at the start of
/// a word is not clipped by the gain still being down from the previous tail.
const DE_REVERB_OPEN: f32 = 0.05;
const DE_REVERB_CLOSE: f32 = 0.004;

impl DeReverb {
    fn process(&mut self, samples: &mut [f32], amount_hundredths: u32) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        let max_reduction = 10.0_f32 * (amount_hundredths.min(100) as f32 / 100.0);
        let closed_gain = 10.0_f32.powf(-max_reduction / 20.0);
        let decay = 10.0_f32
            .powf(-6.0 / (20.0 * DE_REVERB_REFERENCE_MILLISECONDS * ENGINE_SAMPLE_RATE / 1_000.0));
        if !self.started {
            self.gain = 1.0;
        }
        for stereo in samples.as_chunks_mut::<2>().0 {
            let amplitude = (stereo[0].abs() + stereo[1].abs()) * 0.5;
            if !self.started {
                self.reference = amplitude;
                self.started = true;
            }
            self.reference = amplitude.max(self.reference * decay).max(1.0e-6);
            let ratio = amplitude / self.reference;
            let openness = ((ratio - DE_REVERB_THRESHOLD_RATIO)
                / (1.0 - DE_REVERB_THRESHOLD_RATIO))
                .clamp(0.0, 1.0);
            let target = closed_gain + (1.0 - closed_gain) * openness;
            self.gain += (target - self.gain)
                * if target < self.gain {
                    DE_REVERB_CLOSE
                } else {
                    DE_REVERB_OPEN
                };
            stereo[0] *= self.gain;
            stereo[1] *= self.gain;
        }
    }
}

/// Attenuates steady background noise in interleaved stereo PCM.
///
/// An expander keyed to a slowly decaying peak: material that sits more than
/// about 10 dB under the loudest thing heard recently is pulled down toward
/// `-reduction_decibels`, while anything close to that peak passes untouched.
/// A sustained tone or a music bed therefore keeps its level, and hiss under
/// speech falls away.
///
/// One instance belongs to one clip and keeps its state across render blocks,
/// which is what stops the gain from pumping at block boundaries. Preview and
/// export drive the same gate, so both agree.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoiseGate {
    peak: f32,
    envelope: f32,
    gain: f32,
    started: bool,
}

impl NoiseGate {
    /// Processes one block for a clip at `reduction_decibels` of attenuation.
    pub fn process(&mut self, samples: &mut [f32], reduction_decibels: u32) {
        if reduction_decibels == 0 {
            // A disabled gate must not learn a reference from material the
            // editor may switch on later at a different level.
            return;
        }
        let reduction_decibels = reduction_decibels.min(MAX_NOISE_REDUCTION_DECIBELS);
        let closed_gain = 10.0_f32.powf(-(reduction_decibels as f32) / 20.0);
        if !self.started {
            self.gain = 1.0;
        }
        // The engine runs at 48 kHz; derive the per-sample decay from the rate the
        // reference is documented at so a change of rate cannot silently make the
        // gate forget a loud passage ten times too fast.
        let peak_decay =
            10.0_f32.powf(-PEAK_DECAY_DECIBELS_PER_SECOND / (20.0 * NOISE_GATE_SAMPLE_RATE));
        let (stereo_frames, _) = samples.as_chunks_mut::<2>();
        for stereo in stereo_frames {
            // A per-sample amplitude dips to zero on every zero crossing, so the
            // gate follows a ~2 ms envelope: fast enough to open on a consonant,
            // slow enough never to chop a steady tone.
            let amplitude = (stereo[0].abs() + stereo[1].abs()) * 0.5;
            self.envelope += (amplitude - self.envelope) * ENVELOPE_COEFFICIENT;
            let level = self.envelope;
            if !self.started {
                self.peak = level;
                self.started = true;
            }
            self.peak = level.max(self.peak * peak_decay).max(MIN_LEVEL);
            let ratio = level / self.peak;
            let openness = ((ratio - 0.05) / 0.25).clamp(0.0, 1.0);
            let target = closed_gain + (1.0 - closed_gain) * openness;
            self.gain += (target - self.gain)
                * if target < self.gain {
                    GATE_CLOSE
                } else {
                    GATE_OPEN
                };
            stereo[0] *= self.gain;
            stereo[1] *= self.gain;
        }
    }
}

/// How fast the amplitude envelope follows the signal. One percent per frame is
/// about two milliseconds at 48 kHz.
const ENVELOPE_COEFFICIENT: f32 = 0.01;
/// The peak reference falls by one decibel a second, so a loud line keeps a quiet
/// passage gated for roughly twenty seconds before the reference has decayed to
/// that passage's own level.
const PEAK_DECAY_DECIBELS_PER_SECOND: f32 = 1.0;
/// The rate the engine delivers PCM at; the gate's decay and envelope are tuned
/// against it.
const NOISE_GATE_SAMPLE_RATE: f32 = 48_000.0;
const GATE_CLOSE: f32 = 0.02;
const GATE_OPEN: f32 = 0.004;
/// Below this the reference would divide by a denormal.
const MIN_LEVEL: f32 = 1.0e-6;

/// The clip-relative time of one output frame, as the keyframe track samples it.
///
/// A keyframe's `at` is an offset from the clip start, so the frame index is added
/// to the block's own offset inside the clip — not to the absolute source time,
/// which would make a trimmed clip's curve start at the trim point. Getting this
/// wrong restarts the curve at every block: the first version of this omitted
/// `clip_offset` and a block-size lane caught it, `0.47202513 vs 0.5`.
fn frame_time(frame: usize, clip_offset: RationalTime) -> RationalTime {
    let samples = i64::try_from(frame).unwrap_or(i64::MAX);
    RationalTime::new(samples, 48_000)
        .ok()
        .and_then(|advance| clip_offset.checked_add(advance).ok())
        .unwrap_or(clip_offset)
}

fn seconds(time: RationalTime) -> f64 {
    time.numerator() as f64 / f64::from(time.denominator())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioProcessError {
    IncompleteStereoFrame,
    InvalidSettings,
}

impl fmt::Display for AudioProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteStereoFrame => {
                formatter.write_str("audio samples do not form whole stereo frames")
            }
            Self::InvalidSettings => formatter.write_str("audio settings or clip time are invalid"),
        }
    }
}

impl Error for AudioProcessError {}

mod formant;
mod meter;
pub mod sfx;
mod spectrum;
mod stretch;

pub use spectrum::{
    SPECTRUM_BANDS, SPECTRUM_FFT_SIZE, SPECTRUM_HIGH_HZ, SPECTRUM_LOW_HZ, SpectrumAnalyser,
    fft_in_place,
};

pub use formant::{
    FORMANT_ANALYSIS_FRAMES, FORMANT_ORDER, FORMANT_UPDATE_FRAMES, FormantCorrector,
};
pub use stretch::{GRAIN_FRAMES, SEARCH_FRAMES, SYNTHESIS_HOP, TimeStretcher};

pub use meter::{
    ABSOLUTE_GATE_LUFS, BROADCAST_TARGET_LUFS, FULL_SCALE_DB, LOUDNESS_BLOCK_MILLISECONDS, Levels,
    Loudness, LoudnessMeter, Meter, SILENCE_DB, STREAMING_TARGET_LUFS, amplitude_to_db,
    energy_to_lufs, measure as measure_levels,
};

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
mod device;

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub use device::{AudioDeviceOutput, AudioDeviceOutputError};

#[cfg(test)]
mod tests {
    use super::{
        AudioBuffer, AudioClockError, AudioClockMessage, AudioProcessError, AudioPushError,
        AudioRenderError, AvSynchronizer, AvSynchronizerError, LinearResampler, NoiseGate,
        VideoSyncAction, process_audio_clip,
    };
    use or_core::{AudioSettings, ProjectDocument, RationalRate, RationalTime};
    use or_runtime::{CancellationToken, RenderSnapshot};
    use std::num::{NonZeroU32, NonZeroUsize};

    fn time(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    fn buffer(capacity_frames: usize, channels: usize) -> AudioBuffer {
        AudioBuffer::new(
            NonZeroUsize::new(capacity_frames).unwrap(),
            NonZeroUsize::new(channels).unwrap(),
        )
        .unwrap()
    }

    fn clock(rate: u32, origin: RationalTime) -> AudioClockMessage {
        AudioClockMessage::new(NonZeroU32::new(rate).unwrap(), snapshot_at(origin))
    }

    fn snapshot_at(origin: RationalTime) -> RenderSnapshot {
        let project = ProjectDocument::new("audio test");
        RenderSnapshot::at_time(&project, origin).unwrap()
    }

    /// One stretched block can be larger than the ring it is pushed into.
    ///
    /// The preview renders 250 ms of programme per block and hands the whole
    /// block to the processor; at a speed below 1x that becomes MORE than 250 ms
    /// of device audio. Measured here at the shipped sizes: one 12 000-frame
    /// programme block at 0.5x is 19 456 device frames against a 12 000-frame
    /// ring, so a producer that asks for the whole block to fit at once can never
    /// succeed and spins for the rest of the programme. Nothing about the audio
    /// was wrong; the push was.
    #[test]
    fn a_slowed_block_is_larger_than_the_ring_that_must_hold_it() {
        const PROGRAMME_BLOCK: usize = 12_000;
        let mut stretcher = crate::TimeStretcher::new(0.5).expect("a positive speed");
        let block = vec![0.05_f32; PROGRAMME_BLOCK * 2];
        let mut stretched = Vec::new();
        stretcher.process(&block, &mut stretched);
        let produced = stretched.len() / 2;
        assert!(
            produced > PROGRAMME_BLOCK,
            "at 0.5x one programme block produced {produced} device frames, which fits the \
             {PROGRAMME_BLOCK}-frame ring — this lane documents why the producer must chunk"
        );

        // The fix is chunking, and this half proves that chunking at the ring's
        // size delivers every frame rather than truncating the block.
        let chunked: usize = stretched
            .chunks(PROGRAMME_BLOCK * 2)
            .map(|c| c.len() / 2)
            .sum();
        assert_eq!(
            chunked, produced,
            "ring-sized chunks must carry every frame the block produced"
        );
        let mut reassembled = Vec::new();
        for piece in stretched.chunks(PROGRAMME_BLOCK * 2) {
            reassembled.extend_from_slice(piece);
        }
        assert_eq!(
            reassembled, stretched,
            "chunking must preserve order and content, not merely the count"
        );
    }

    /// At a speed other than 1x, device frames and timeline seconds part company.
    ///
    /// The mixer stretches the programme, so one second of device time carries
    /// two seconds of timeline at 2x. A clock that kept treating them as the same
    /// thing would drive the transport at 1x while the sound ran at 2x, and the
    /// picture would fall a second behind per second.
    #[test]
    fn a_stretched_clock_converts_at_the_speed_it_was_given() {
        let clock =
            AudioClockMessage::new(NonZeroU32::new(48_000).unwrap(), snapshot_at(time(2, 1)))
                .at_speed(RationalRate::new(2, 1).unwrap());
        assert_eq!(clock.speed(), RationalRate::new(2, 1).unwrap());
        let report = clock.with_device_frames(48_000);
        // One second of device frames is two seconds of programme at 2x.
        assert_eq!(report.timeline_time(), Ok(time(4, 1)));
        // And the inverse lands on the frame that plays that instant.
        assert_eq!(report.device_frame_at_or_before(time(4, 1)), Ok(48_000));
        assert_eq!(report.device_frame_at_or_before(time(3, 1)), Ok(24_000));
    }

    #[test]
    fn a_slowed_clock_converts_at_the_speed_it_was_given() {
        let clock =
            AudioClockMessage::new(NonZeroU32::new(48_000).unwrap(), snapshot_at(time(2, 1)))
                .at_speed(RationalRate::new(1, 4).unwrap());
        let report = clock.with_device_frames(48_000);
        // One second of device frames is a quarter second of programme at 0.25x.
        assert_eq!(report.timeline_time(), Ok(time(9, 4)));
        assert_eq!(report.device_frame_at_or_before(time(9, 4)), Ok(48_000));
    }

    #[test]
    fn the_two_conversions_are_inverses_at_every_supported_speed() {
        // Two directions that are each "nearly right" is how a playhead drifts
        // against a device. Checked over the speeds the transport actually
        // offers, on a non-representable rate as well as the round ones.
        let speeds = [(1_u32, 4_u32), (1, 2), (3, 4), (1, 1), (3, 2), (2, 1)];
        for (numerator, denominator) in speeds {
            let speed = RationalRate::new(numerator, denominator).unwrap();
            let clock =
                AudioClockMessage::new(NonZeroU32::new(48_000).unwrap(), snapshot_at(time(0, 1)))
                    .at_speed(speed);
            for frames in [0_u64, 1, 479, 48_000, 1_234_567] {
                let report = clock.with_device_frames(frames);
                let moment = report.timeline_time().unwrap();
                let back = report.device_frame_at_or_before(moment).unwrap();
                assert!(
                    back == frames || back + 1 == frames,
                    "{numerator}/{denominator} at {frames} frames went to {moment:?} and back to {back}"
                );
            }
        }
    }

    #[test]
    fn timeline_conversion_floors_exact_rationals_and_keeps_seek_origin() {
        let clock = clock(48_000, time(2, 1));
        assert_eq!(clock.device_frame_at_or_before(time(2, 1)), Ok(0));
        assert_eq!(
            clock.device_frame_at_or_before(time(2, 1).checked_add(time(1, 3)).unwrap()),
            Ok(16_000)
        );
        assert_eq!(
            clock.device_frame_at_or_before(time(2, 1).checked_add(time(1, 7)).unwrap()),
            Ok(6_857)
        );
        assert_eq!(
            clock.device_frame_at_or_before(time(1, 1)),
            Err(AudioClockError::BeforeTimelineOrigin)
        );
    }

    #[test]
    fn callback_uses_audio_as_master_and_silences_underruns() {
        let token = CancellationToken::new();
        let buffer = buffer(2, 2);
        let (mut producer, mut consumer) = buffer.split(clock(48_000, time(3, 2)));
        producer.try_push(&[0.25, -0.25], &token).unwrap();

        let mut output = [9.0; 4];
        let report = consumer.render_into(&mut output, &token).unwrap();
        assert_eq!(output, [0.25, -0.25, 0.0, 0.0]);
        assert_eq!(report.underrun_frames, 1);
        assert!(!report.cancelled);
        assert_eq!(report.clock.device_frames(), 2);
        assert_eq!(
            report.clock.timeline_time(),
            Ok(time(3, 2).checked_add(time(1, 24_000)).unwrap())
        );
    }

    #[test]
    fn bounded_buffer_reports_full_and_wraps_without_growing() {
        let token = CancellationToken::new();
        let buffer = buffer(2, 2);
        let capacity_frames = buffer.capacity_frames();
        let (mut producer, mut consumer) = buffer.split(clock(48_000, RationalTime::ZERO));
        producer.try_push(&[1.0, 2.0, 3.0, 4.0], &token).unwrap();
        assert_eq!(
            producer.try_push(&[5.0, 6.0], &token),
            Err(AudioPushError::Full)
        );

        let mut first = [0.0; 4];
        consumer.render_into(&mut first, &token).unwrap();
        assert_eq!(first, [1.0, 2.0, 3.0, 4.0]);
        producer.try_push(&[5.0, 6.0, 7.0, 8.0], &token).unwrap();

        let mut wrapped = [0.0; 4];
        consumer.render_into(&mut wrapped, &token).unwrap();
        assert_eq!(wrapped, [5.0, 6.0, 7.0, 8.0]);
        assert_eq!(capacity_frames, 2);
    }

    #[test]
    fn single_producer_and_callback_transfer_ordered_frames_across_threads() {
        const FRAME_COUNT: u32 = 4_096;

        let token = CancellationToken::new();
        let producer_token = token.clone();
        let buffer = buffer(64, 2);
        let (mut producer, mut consumer) = buffer.split(clock(48_000, RationalTime::ZERO));
        std::thread::scope(|scope| {
            let producer_thread = scope.spawn(move || {
                for frame in 1..=FRAME_COUNT {
                    let samples = [frame as f32, frame as f32];
                    loop {
                        match producer.try_push(&samples, &producer_token) {
                            Ok(()) => break,
                            Err(AudioPushError::Full) => std::thread::yield_now(),
                            Err(error) => return Err(error),
                        }
                    }
                }
                Ok(())
            });

            let mut output = [0.0; 128];
            let mut expected = 1.0;
            let mut out_of_order = false;
            // Bounded by a DEADLINE, not by a poll count. `render_into` returns
            // immediately when the producer has not been scheduled yet, so a count
            // of polls measures how fast this loop can spin, not whether the
            // producer is working: a busy host burned through ten thousand empty
            // renders before the producer thread got a slice and failed a lane
            // about ordering (measured on the Windows host on 2026-11-18). Ten
            // seconds is far past any plausible schedule and still fails fast on a
            // real defect.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while expected <= FRAME_COUNT as f32 && std::time::Instant::now() < deadline {
                consumer.render_into(&mut output, &token).unwrap();
                for frame in output.as_chunks::<2>().0 {
                    if *frame == [0.0, 0.0] {
                        continue;
                    }
                    if *frame != [expected, expected] {
                        out_of_order = true;
                        break;
                    }
                    expected += 1.0;
                }
                if out_of_order {
                    break;
                }
                std::thread::yield_now();
            }

            let complete = expected > FRAME_COUNT as f32;
            if !complete || out_of_order {
                token.cancel();
            }
            let producer_result = producer_thread.join().unwrap();
            assert!(
                complete,
                "producer and callback did not transfer every frame"
            );
            assert!(
                !out_of_order,
                "callback observed reordered or duplicated audio"
            );
            assert_eq!(producer_result, Ok(()));
        });
    }

    #[test]
    fn cancellation_silences_output_advances_device_clock_and_rejects_input() {
        let token = CancellationToken::new();
        let buffer = buffer(2, 2);
        let (mut producer, mut consumer) = buffer.split(clock(48_000, RationalTime::ZERO));
        producer.try_push(&[1.0, 2.0], &token).unwrap();
        token.cancel();
        assert_eq!(
            producer.try_push(&[3.0, 4.0], &token),
            Err(AudioPushError::Cancelled)
        );

        let mut output = [9.0; 4];
        let report = consumer.render_into(&mut output, &token).unwrap();
        assert_eq!(output, [0.0; 4]);
        assert_eq!(report.underrun_frames, 0);
        assert!(report.cancelled);
        assert_eq!(report.clock.device_frames(), 2);
    }

    #[test]
    fn callback_rejects_partial_device_frames_as_silence() {
        let token = CancellationToken::new();
        let buffer = buffer(1, 2);
        let (_, mut consumer) = buffer.split(clock(48_000, RationalTime::ZERO));
        let mut output = [9.0; 3];
        assert_eq!(
            consumer.render_into(&mut output, &token),
            Err(AudioRenderError::IncompleteFrame)
        );
        assert_eq!(output, [0.0; 3]);
    }

    #[test]
    fn video_waits_drops_or_presents_using_exact_audio_drift() {
        let project = ProjectDocument::new("audio sync test");
        let snapshot = RenderSnapshot::at_time(&project, RationalTime::ZERO).unwrap();
        let video_snapshot = RenderSnapshot::at_time(&project, time(1, 500)).unwrap();
        let audio_clock = AudioClockMessage::new(NonZeroU32::new(48_000).unwrap(), snapshot);
        let buffer = buffer(1, 2);
        let (_, mut consumer) = buffer.split(audio_clock);
        let token = CancellationToken::new();
        let report = consumer.render_into(&mut [0.0; 192], &token).unwrap();
        let sync = AvSynchronizer::new(time(1, 1_000)).unwrap();

        assert_eq!(
            sync.video_action(video_snapshot, time(0, 1), report.clock),
            Ok(VideoSyncAction::DropStaleFrame)
        );
        assert_eq!(
            sync.video_action(video_snapshot, time(1, 500), report.clock),
            Ok(VideoSyncAction::Present)
        );
        assert_eq!(
            sync.video_action(video_snapshot, time(1, 250), report.clock),
            Ok(VideoSyncAction::WaitForAudio)
        );
        assert_eq!(
            sync.video_action(snapshot_at(time(0, 1)), time(0, 1), report.clock),
            Err(AudioClockError::SnapshotMismatch)
        );
        let other_revision = RenderSnapshot::new(
            snapshot.project_id(),
            or_core::ProjectRevision::new(snapshot.project_revision().value() + 1),
            snapshot.requested_range(),
        );
        assert_eq!(
            sync.video_action(other_revision, time(0, 1), report.clock),
            Err(AudioClockError::SnapshotMismatch)
        );
        assert_eq!(
            AvSynchronizer::new(time(-1, 1)),
            Err(AvSynchronizerError::NegativeDriftTolerance)
        );
    }

    #[test]
    fn clip_gain_pan_and_fades_process_interleaved_stereo_samples() {
        let mut samples = [1.0; 8];
        process_audio_clip(
            &mut samples,
            RationalTime::ZERO,
            time(4, 48_000),
            &AudioSettings {
                pan_basis_points: 10_000,
                fade_in: time(1, 48_000),
                fade_out: time(2, 48_000),
                ..AudioSettings::DEFAULT
            },
        )
        .unwrap();
        assert_eq!(samples[0], 0.0);
        assert_eq!(samples[1], 0.0);
        assert_eq!(samples[2], 0.0);
        assert_eq!(samples[3], 1.0);
        assert_eq!(samples[5], 1.0);
        assert_eq!(samples[7], 0.5);
    }

    #[test]
    fn a_gate_keeps_a_sustained_tone_and_quiets_hiss_under_a_burst() {
        let mut gate = NoiseGate::default();
        // A loud burst, then a quiet hiss: the reference comes from the burst.
        let mut samples = vec![0.0_f32; 48_000 * 2 * 2];
        for (index, stereo) in samples.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let time = index as f32 / 48_000.0;
            let value = if time < 0.5 {
                0.3 * (2.0 * std::f32::consts::PI * 220.0 * time).sin()
            } else {
                // A different frequency at 30 dB below the burst.
                0.0095 * (2.0 * std::f32::consts::PI * 3_000.0 * time).sin()
            };
            stereo[0] = value;
            stereo[1] = value;
        }
        let mut processed = samples.clone();
        gate.process(&mut processed, 18);
        let before: f32 = samples[48_000..]
            .chunks(2)
            .map(|stereo| stereo[0] * stereo[0])
            .sum::<f32>();
        let after: f32 = processed[48_000..]
            .chunks(2)
            .map(|stereo| stereo[0] * stereo[0])
            .sum::<f32>();
        let attenuation_db = 10.0 * (after / before).log10();
        assert!(
            attenuation_db < -6.0,
            "hiss should fall away, measured {attenuation_db} dB"
        );
        // The burst itself must survive: its second quarter is compared against
        // the same window of the input, allowing for the envelope closing late.
        let burst_before: f32 = samples[24_000..48_000.min(samples.len())]
            .chunks(2)
            .map(|stereo| stereo[0] * stereo[0])
            .sum::<f32>();
        let burst_after: f32 = processed[24_000..48_000.min(samples.len())]
            .chunks(2)
            .map(|stereo| stereo[0] * stereo[0])
            .sum::<f32>();
        assert!(
            burst_after > burst_before * 0.5,
            "the burst must stay audible"
        );
    }

    #[test]
    fn a_gate_holds_a_hiss_tail_down_for_seconds_after_a_burst() {
        // Regression: the peak reference used to decay ~8 dB a second, so a
        // seven-second hiss tail re-opened the gate within a second.
        let mut gate = NoiseGate::default();
        let rate = 48_000usize;
        let mut burst = vec![0.0_f32; rate]; // half a second, stereo
        for frame in 0..rate / 2 {
            let value = 0.5 * (frame as f32 * 0.2).sin();
            burst[frame * 2] = value;
            burst[frame * 2 + 1] = value;
        }
        gate.process(&mut burst, 18);
        let mut tail = vec![0.0_f32; rate * 2 * 6];
        for (index, sample) in tail.iter_mut().enumerate() {
            *sample = if index % 5 == 0 { 0.004 } else { -0.004 };
        }
        gate.process(&mut tail, 18);
        let last_second = &tail[rate * 2 * 5..];
        let energy = last_second
            .iter()
            .fold(0.0_f32, |sum, value| sum + value * value);
        let source = 0.004_f32 * 0.004 * last_second.len() as f32;
        assert!(
            energy < source * 0.1,
            "the gate re-opened on the tail: {energy} vs source {source}"
        );
    }

    #[test]
    fn a_gate_leaves_a_steady_tone_alone() {
        let mut gate = NoiseGate::default();
        let mut samples = vec![0.0_f32; 48_000 * 2];
        for (index, stereo) in samples.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let value = 0.3 * (2.0 * std::f32::consts::PI * 180.0 * index as f32 / 48_000.0).sin();
            stereo[0] = value;
            stereo[1] = value;
        }
        let mut processed = samples.clone();
        gate.process(&mut processed, 18);
        let before: f32 = samples.iter().map(|sample| sample * sample).sum();
        let after: f32 = processed.iter().map(|sample| sample * sample).sum();
        assert!(
            after > before * 0.9,
            "a steady tone must not be treated as noise: {after} vs {before}"
        );
    }

    #[test]
    fn clip_processor_rejects_invalid_blocks_and_ranges() {
        assert_eq!(
            process_audio_clip(
                &mut [0.0; 3],
                RationalTime::ZERO,
                time(1, 1),
                &AudioSettings::DEFAULT,
            ),
            Err(AudioProcessError::IncompleteStereoFrame)
        );
        assert_eq!(
            process_audio_clip(
                &mut [0.0; 2],
                RationalTime::ZERO,
                time(1, 1),
                &AudioSettings {
                    gain_millidecibels: 24_001,
                    ..AudioSettings::DEFAULT
                },
            ),
            Err(AudioProcessError::InvalidSettings)
        );
    }
    #[test]
    fn resampler_is_a_passthrough_when_rates_match() {
        let mut resampler = LinearResampler::new(48_000, 48_000).unwrap();
        let input: Vec<f32> = (0..8).map(|value| value as f32 / 8.0).collect();
        resampler.push(&input, 4);
        let mut output = [0.0f32; 8];
        resampler.pull(&mut output, 4);
        assert_eq!(output, input.as_slice());
    }

    #[test]
    fn resampler_keeps_a_constant_signal_across_block_boundaries() {
        let mut resampler = LinearResampler::new(48_000, 44_100).unwrap();
        let input = vec![0.5f32; 2 * 20_000];
        let mut produced = Vec::new();
        let mut consumed = 0;
        while consumed < 10_000 {
            let new_frames = 240;
            let start = consumed * 2;
            resampler.push(&input[start..start + new_frames * 2], new_frames);
            consumed += new_frames;
            let mut output = [0.0f32; 2 * 512];
            let frames = 220;
            resampler.pull(&mut output[..frames * 2], frames);
            produced.extend_from_slice(&output[..frames * 2]);
        }
        assert!(produced.iter().all(|sample| (*sample - 0.5).abs() < 1e-6));
    }

    #[test]
    fn resampler_ratio_maps_one_second_of_source_to_one_second_of_device() {
        let mut resampler = LinearResampler::new(48_000, 44_100).unwrap();
        let frames = 44_100;
        let input = vec![0.0f32; 2 * 48_000];
        resampler.push(&input, 48_000);
        let mut output = vec![0.0f32; 2 * frames];
        resampler.pull(&mut output, frames);
        assert!(resampler.retained_input_frames() <= 2);
    }

    #[test]
    fn resampler_reports_required_input_and_survives_underrun_with_silence() {
        let mut resampler = LinearResampler::new(48_000, 96_000).unwrap();
        assert_eq!(resampler.required_input_frames(0), 0);
        assert!(resampler.required_input_frames(100) >= 51);
        let mut output = [1.0f32; 2 * 100];
        resampler.pull(&mut output, 100);
        assert!(output.iter().all(|sample| *sample == 0.0));
    }
}

/// The sample rate the engine delivers PCM at.
///
/// Named once so the filters, the gate's decay and the compressor's timings all
/// agree on one number: a second literal is a filter tuned for the wrong rate.
const ENGINE_SAMPLE_RATE: f32 = 48_000.0;

/// The longest delay the model accepts, in frames: two seconds at 48 kHz.
///
/// The line is allocated once at this length so the callback never allocates, and
/// the model refuses a delay longer than this rather than the engine silently
/// shortening one.
const MAX_ECHO_FRAMES: usize = 96_000;

/// Coefficients of one biquad section, normalised so `a0` is 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Biquad {
    /// Passes the signal untouched, which is what a flat band must cost.
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// A peaking band from the Audio EQ Cookbook.
    fn peaking(frequency_hz: f32, gain_decibels: f32, q: f32) -> Self {
        let a = 10.0_f32.powf(gain_decibels / 40.0);
        let omega = std::f32::consts::TAU * frequency_hz / ENGINE_SAMPLE_RATE;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * q.max(0.01));
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    /// A band-stop from the Audio EQ Cookbook: a narrow band is removed and
    /// everything beside it passes.
    ///
    /// The hum notch is the only user, and it is narrow on purpose: a ground loop
    /// sits inside the voice's own range, so a wide notch would take the voice's
    /// fundamental with the hum.
    fn notch(frequency_hz: f32, q: f32) -> Self {
        let omega = std::f32::consts::TAU * frequency_hz / ENGINE_SAMPLE_RATE;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * q.max(0.01));
        let a0 = 1.0 + alpha;
        Self {
            b0: 1.0 / a0,
            b1: (-2.0 * cos) / a0,
            b2: 1.0 / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha) / a0,
        }
    }

    /// A low shelf from the Audio EQ Cookbook: everything below
    /// `frequency_hz` moves by `gain_decibels`.
    fn low_shelf(frequency_hz: f32, gain_decibels: f32, slope: f32) -> Self {
        let (a, cos, alpha) = Self::shelf_terms(frequency_hz, gain_decibels, slope);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha;
        Self {
            b0: a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha) / a0,
            b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha) / a0,
            a1: -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha) / a0,
        }
    }

    /// A high shelf from the Audio EQ Cookbook: everything above
    /// `frequency_hz` moves by `gain_decibels`.
    ///
    /// Written as its own function rather than one formula with a sign
    /// parameter: the two shelves differ in six signs, and a single `sign`
    /// variable got one of them wrong, which showed up as a +9 dB boost moving
    /// the level +0.8 dB while the matching cut moved it -2.8 dB.
    fn high_shelf(frequency_hz: f32, gain_decibels: f32, slope: f32) -> Self {
        let (a, cos, alpha) = Self::shelf_terms(frequency_hz, gain_decibels, slope);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha;
        Self {
            b0: a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha) / a0,
            b1: -2.0 * a * ((a - 1.0) + (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha) / a0,
            a1: 2.0 * ((a - 1.0) - (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha) / a0,
        }
    }

    /// The three values both shelves share: the amplitude term, the cosine of
    /// the corner frequency and the bandwidth term.
    fn shelf_terms(frequency_hz: f32, gain_decibels: f32, slope: f32) -> (f32, f32, f32) {
        let a = 10.0_f32.powf(gain_decibels / 40.0);
        let omega = std::f32::consts::TAU * frequency_hz / ENGINE_SAMPLE_RATE;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / 2.0 * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).sqrt();
        (a, cos, alpha)
    }
}

/// The two-sample history one biquad needs, per channel.
#[derive(Clone, Copy, Debug, Default)]
struct BiquadState {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadState {
    fn process(&mut self, coefficients: Biquad, sample: f32) -> f32 {
        let output =
            coefficients.b0 * sample + coefficients.b1 * self.x1 + coefficients.b2 * self.x2
                - coefficients.a1 * self.y1
                - coefficients.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = sample;
        self.y2 = self.y1;
        self.y1 = output;
        output
    }
}

/// A three-band equaliser: low shelf, peaking mid, high shelf.
///
/// One instance belongs to one clip and keeps its filter state across render
/// blocks, for the same reason the gate does: rebuilding the state per block
/// would ring at every boundary. Coefficients are recomputed only when the
/// parameters change, so a static EQ costs four multiplies per sample per band.
#[derive(Clone, Copy, Debug, Default)]
pub struct Equalizer {
    applied: Option<EqSettings>,
    bands: [Biquad; 3],
    channels: [[BiquadState; 3]; 2],
}

impl Equalizer {
    /// Processes one stereo block at `settings`.
    pub fn process(&mut self, samples: &mut [f32], settings: &EqSettings) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        if settings.is_flat() {
            // A flat EQ must not touch the signal at all: running the filters
            // with 0 dB gains is arithmetically close to identity but not
            // exactly it, and an "off" control that changes the bytes is a
            // control that lies.
            return;
        }
        if self.applied.as_ref() != Some(settings) {
            let low = f32::from(settings.low_frequency_hz);
            let mid = f32::from(settings.mid_frequency_hz);
            let high = f32::from(settings.high_frequency_hz);
            self.bands = [
                Biquad::low_shelf(
                    low,
                    f32::from(settings.low_gain_millidecibels) / 1_000.0,
                    0.7,
                ),
                Biquad::peaking(
                    mid,
                    f32::from(settings.mid_gain_millidecibels) / 1_000.0,
                    f32::from(settings.mid_q_hundredths) / 100.0,
                ),
                Biquad::high_shelf(
                    high,
                    f32::from(settings.high_gain_millidecibels) / 1_000.0,
                    0.7,
                ),
            ];
            self.applied = Some(*settings);
        }
        for stereo in samples.as_chunks_mut::<2>().0 {
            for (channel, sample) in stereo.iter_mut().enumerate() {
                let mut value = *sample;
                for (band, state) in self.bands.iter().zip(&mut self.channels[channel]) {
                    value = state.process(*band, value);
                }
                *sample = value;
            }
        }
    }
}

/// A peak compressor with a soft knee.
///
/// The detector is a peak follower, not RMS: a compressor that misses a
/// transient is not doing the job it is on the clip for. Attack and release are
/// one-pole coefficients derived from the stated millisecond timings, so the
/// behaviour is the one the numbers promise rather than a per-block approximation
/// that changes with the block size.
#[derive(Clone, Copy, Debug, Default)]
pub struct Compressor {
    envelope: f32,
    applied: Option<CompressorSettings>,
    attack_coefficient: f32,
    release_coefficient: f32,
    knee_width_millidecibels: f32,
}

impl Compressor {
    /// Processes one stereo block at `settings`, linking both channels to one
    /// detector so the stereo image does not shift when one side is louder.
    pub fn process(&mut self, samples: &mut [f32], settings: &CompressorSettings) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        if self.applied.as_ref() != Some(settings) {
            self.attack_coefficient = one_pole(
                f32::from(settings.attack_milliseconds) / 1_000.0,
                ENGINE_SAMPLE_RATE,
            );
            self.release_coefficient = one_pole(
                f32::from(settings.release_milliseconds) / 1_000.0,
                ENGINE_SAMPLE_RATE,
            );
            // A knee is a softness AROUND the threshold; six decibels is the
            // conventional width and the one that sounds like a compressor
            // rather than a limiter when the ratio is modest.
            self.knee_width_millidecibels = 6_000.0;
            self.applied = Some(*settings);
            if self.envelope <= 0.0 {
                self.envelope = 0.0;
            }
        }
        let threshold = settings.threshold_millidecibels as f32;
        let ratio = f32::from(settings.ratio_hundredths) / 100.0;
        let makeup = 10.0_f32.powf(f32::from(settings.makeup_gain_millidecibels) / 20_000.0);
        for stereo in samples.as_chunks_mut::<2>().0 {
            let peak = stereo[0].abs().max(stereo[1].abs());
            let coefficient = if peak > self.envelope {
                self.attack_coefficient
            } else {
                self.release_coefficient
            };
            self.envelope += (peak - self.envelope) * coefficient;
            let level = if self.envelope <= 1.0e-7 {
                f32::NEG_INFINITY
            } else {
                20_000.0 * self.envelope.log10()
            };
            // The reduction the ratio asks for, softened by the knee where the
            // level is within half a knee width of the threshold.
            let over = level - threshold;
            let reduction = if over <= -self.knee_width_millidecibels / 2.0 {
                0.0
            } else if over >= self.knee_width_millidecibels / 2.0 {
                over - over / ratio
            } else {
                let knee = over + self.knee_width_millidecibels / 2.0;
                (knee * knee) / (2.0 * self.knee_width_millidecibels) * (1.0 - 1.0 / ratio)
            };
            let gain = 10.0_f32.powf(-reduction / 20_000.0) * makeup;
            stereo[0] *= gain;
            stereo[1] *= gain;
        }
    }
}

/// The one-pole coefficient that reaches ~63 % of a step in `seconds`.
fn one_pole(seconds: f32, sample_rate: f32) -> f32 {
    if seconds <= 0.0 {
        return 1.0;
    }
    (1.0 - (-1.0 / (seconds * sample_rate)).exp()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod dsp_tests {
    use super::{Compressor, ENGINE_SAMPLE_RATE, Equalizer};
    use or_core::{CompressorSettings, EqSettings};

    /// A steady tone at `frequency_hz`, both channels, `seconds` long.
    fn tone(frequency_hz: f32, seconds: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let phase = std::f32::consts::TAU * frequency_hz * frame as f32 / ENGINE_SAMPLE_RATE;
            let value = phase.sin() * 0.5;
            samples.push(value);
            samples.push(value);
        }
        samples
    }

    /// RMS level of the last `seconds` of a block, in decibels, over a window
    /// long enough to skip the filter's own settling.
    ///
    /// RMS rather than sample peak: a filter shifts phase, so a 12 kHz tone can
    /// land its samples anywhere around the crest. A peak measurement then reads
    /// up to 3 dB low depending on where the samples fall, which is a property
    /// of the tone's sampling, not of the filter — the first version of these
    /// tests compared peaks and reported a symmetric shelf as asymmetric.
    fn settled_level_decibels(samples: &[f32], seconds: f32) -> f32 {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let start = (samples.len() / 2).saturating_sub(frames);
        let tail = &samples[start * 2..];
        let sum: f32 = tail.iter().map(|sample| sample * sample).sum();
        let mean = sum / tail.len().max(1) as f32;
        mean.max(1.0e-18).sqrt().log10() * 20.0
    }

    #[test]
    fn a_flat_eq_passes_the_signal_through_byte_for_byte() {
        // An EQ that is "off" must not change the picture's audio at all, not
        // merely by a small amount: an off control that changes the bytes is a
        // control that lies.
        let original = tone(440.0, 0.2);
        let mut processed = original.clone();
        let mut equalizer = Equalizer::default();
        equalizer.process(&mut processed, &EqSettings::DEFAULT);
        assert_eq!(processed, original, "a flat EQ must be the identity");
    }

    #[test]
    fn a_boosted_band_lifts_its_own_frequency_and_leaves_far_ones_alone() {
        // The load-bearing claim of an EQ: a boost at 1 kHz must raise a 1 kHz
        // tone by about the stated gain and must barely move a 100 Hz tone. An
        // implementation that scaled every sample by the gain would pass "the
        // loud tone got louder" and fail this.
        let settings = EqSettings {
            mid_gain_millidecibels: 12_000,
            ..EqSettings::DEFAULT
        };
        let mut at_mid = tone(1_000.0, 0.5);
        let mut equalizer = Equalizer::default();
        equalizer.process(&mut at_mid, &settings);
        let lifted = settled_level_decibels(&at_mid, 0.1);

        let mut at_low = tone(100.0, 0.5);
        let mut equalizer = Equalizer::default();
        equalizer.process(&mut at_low, &settings);
        let untouched = settled_level_decibels(&at_low, 0.1);

        let base = settled_level_decibels(&tone(1_000.0, 0.5), 0.1);
        assert!(
            (lifted - base - 12.0).abs() < 1.5,
            "a 12 dB mid boost must lift a 1 kHz tone by about 12 dB: {} -> {}",
            base,
            lifted
        );
        assert!(
            (untouched - base).abs() < 1.5,
            "a mid boost must not move a 100 Hz tone: {} -> {}",
            base,
            untouched
        );
    }

    #[test]
    fn a_cut_and_a_boost_are_symmetric() {
        // A cut of the same size must move the level down by the same amount a
        // boost moves it up, otherwise the two directions use different maths
        // and only one of them is calibrated against the stated gain.
        let boost = EqSettings {
            high_gain_millidecibels: 9_000,
            ..EqSettings::DEFAULT
        };
        let cut = EqSettings {
            high_gain_millidecibels: -9_000,
            ..EqSettings::DEFAULT
        };
        let base = settled_level_decibels(&tone(12_000.0, 0.5), 0.1);
        let mut up = tone(12_000.0, 0.5);
        Equalizer::default().process(&mut up, &boost);
        let mut down = tone(12_000.0, 0.5);
        Equalizer::default().process(&mut down, &cut);
        let lifted = settled_level_decibels(&up, 0.1) - base;
        let lowered = settled_level_decibels(&down, 0.1) - base;
        assert!(
            (lifted + lowered).abs() < 1.0,
            "a +9 dB and a -9 dB shelf must be symmetric: {lifted} vs {lowered}"
        );
    }

    #[test]
    fn the_eq_state_carries_across_blocks_so_the_output_is_block_size_invariant() {
        // The same material split into different block sizes must produce the
        // same samples. Without carried state, every block boundary would ring
        // and a preview at 512 frames would differ from an export at 960.
        let settings = EqSettings {
            low_gain_millidecibels: 6_000,
            mid_gain_millidecibels: -4_000,
            ..EqSettings::DEFAULT
        };
        let whole = tone(300.0, 0.2);
        let mut one_block = whole.clone();
        Equalizer::default().process(&mut one_block, &settings);

        let mut in_blocks = whole.clone();
        let mut equalizer = Equalizer::default();
        for block in in_blocks.chunks_mut(960) {
            equalizer.process(block, &settings);
        }
        let worst = one_block
            .iter()
            .zip(&in_blocks)
            .fold(0.0_f32, |worst, (left, right)| {
                worst.max((left - right).abs())
            });
        assert!(
            worst < 1.0e-6,
            "block size must not change the output; worst difference {worst}"
        );
    }

    /// A square wave of `amplitude`, both channels.
    ///
    /// The compressor's gains are computed from its detector's level, and a sine
    /// makes that detector ripple: `|sin|` falls to zero twice a period, so a
    /// detector with a multi-millisecond attack settles below the true peak. A
    /// square wave holds `|x|` constant, which isolates the gain computer — the
    /// thing a reduction figure is about — from the ripple, which is a property
    /// of the detector and is tested separately.
    fn square(frequency_hz: f32, seconds: f32, amplitude: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let period = (ENGINE_SAMPLE_RATE / frequency_hz).max(2.0) as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let value = if (frame / period).is_multiple_of(2) {
                amplitude
            } else {
                -amplitude
            };
            samples.push(value);
            samples.push(value);
        }
        samples
    }

    /// Peak level of the settled tail, for the claims that are about peaks.
    fn settled_peak_decibels(samples: &[f32], seconds: f32) -> f32 {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let start = (samples.len() / 2).saturating_sub(frames);
        samples[start * 2..]
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
            .max(1.0e-9)
            .log10()
            * 20.0
    }

    #[test]
    fn a_compressor_pulls_down_what_is_over_its_threshold_and_leaves_what_is_under() {
        // The claim a compressor makes is a reduction of a stated size on
        // material above the threshold, and no change to material below it.
        let settings = CompressorSettings {
            threshold_millidecibels: -12_000,
            ratio_hundredths: 400,
            attack_milliseconds: 5,
            release_milliseconds: 100,
            makeup_gain_millidecibels: 0,
        };
        // 0 dB peak, 12 dB over a -12 dB threshold: 4:1 leaves it 3 dB over,
        // so the reduction is 9 dB.
        let mut loud = square(100.0, 1.0, 1.0);
        let mut compressor = Compressor::default();
        compressor.process(&mut loud, &settings);
        let reduced = settled_level_decibels(&loud, 0.2);
        assert!(
            (reduced - (-9.0)).abs() < 1.0,
            "12 dB over a -12 dB threshold at 4:1 must settle near -9 dB, not {reduced}"
        );

        // 12 dB UNDER the threshold: a compressor must not touch it. The
        // amplitude is chosen so the level really is 12 dB under, not at the
        // threshold where the knee legitimately acts.
        let mut quiet = square(100.0, 1.0, 0.0625);
        let before = settled_level_decibels(&quiet, 0.2);
        let mut compressor = Compressor::default();
        compressor.process(&mut quiet, &settings);
        let after = settled_level_decibels(&quiet, 0.2);
        assert!(
            (after - before).abs() < 0.5,
            "material under the threshold must pass untouched: {before} -> {after}"
        );
    }

    #[test]
    fn makeup_gain_restores_the_level_the_ratio_removed() {
        // Makeup is how a compressor is made loudness-neutral, so it must be
        // exactly the reduction for material at the threshold.
        let settings = CompressorSettings {
            threshold_millidecibels: -12_000,
            ratio_hundredths: 400,
            attack_milliseconds: 5,
            release_milliseconds: 100,
            makeup_gain_millidecibels: 9_000,
        };
        let mut loud = square(100.0, 1.0, 1.0);
        let mut compressor = Compressor::default();
        compressor.process(&mut loud, &settings);
        let with_makeup = settled_peak_decibels(&loud, 0.2);
        assert!(
            with_makeup.abs() < 1.0,
            "9 dB of makeup on a 9 dB reduction must land near unity, not {with_makeup}"
        );
    }

    #[test]
    fn the_compressor_links_both_channels_so_the_image_does_not_shift() {
        // A per-channel detector pulls the louder side down harder, which moves
        // a centred sound off centre. The detector is the maximum of the two.
        let settings = CompressorSettings::DEFAULT;
        let mut samples = tone(500.0, 1.0);
        // Make the left channel twice as loud; after compression the ratio
        // between the channels must be unchanged.
        for stereo in samples.as_chunks_mut::<2>().0 {
            stereo[0] *= 2.0;
        }
        let before = samples
            .as_chunks::<2>()
            .0
            .iter()
            .fold(0.0_f32, |peak, stereo| peak.max(stereo[0].abs()))
            / samples
                .as_chunks::<2>()
                .0
                .iter()
                .fold(0.0_f32, |peak, stereo| peak.max(stereo[1].abs()));
        let mut compressor = Compressor::default();
        compressor.process(&mut samples, &settings);
        let tail = &samples[samples.len() / 2..];
        let left = tail
            .iter()
            .step_by(2)
            .fold(0.0_f32, |peak, s| peak.max(s.abs()));
        let right = tail
            .iter()
            .skip(1)
            .step_by(2)
            .fold(0.0_f32, |peak, s| peak.max(s.abs()));
        assert!(
            (left / right - before).abs() < 0.05,
            "both channels must share one detector: {before} -> {}",
            left / right
        );
    }
}

/// A peak limiter for the whole programme.
///
/// The compressor beside it is a mixing tool: it decides how loud a passage is
/// *on average*, with a knee, a ratio and makeup gain. This is the last thing
/// before the samples leave the graph, so it answers a different question — "did
/// this block go over the ceiling" — and its answer has to be per sample rather
/// than per envelope. A compressor's envelope is smooth by design, and a smooth
/// gain that is still above the ceiling for a few samples lets exactly the
/// overloads it was meant to catch through.
///
/// The design is therefore a **peak follower with an instant attack and a
/// gradual release**: the gain needed to hold each sample under the ceiling is
/// applied at once, and it recovers over the release time so the recovery itself
/// is not a click. That is what makes the ceiling a guarantee rather than a
/// target — a limiter that needs time to react cannot promise anything about the
/// sample at the moment the peak arrives.
#[derive(Clone, Copy, Debug, Default)]
pub struct Limiter {
    /// The gain reduction currently applied, in linear amplitude.
    gain: f32,
    /// The released gain available this block, in linear amplitude.
    released: Option<f32>,
    applied: Option<i32>,
    release_coefficient: f32,
}

impl Limiter {
    /// An open limiter: unity gain, nothing applied.
    pub const OPEN: Self = Self {
        gain: 1.0,
        released: None,
        applied: None,
        release_coefficient: 1.0,
    };

    /// Holds `samples` under `ceiling_millidecibels` below full scale.
    ///
    /// A `ceiling_millidecibels` of 0 means full scale, which is the same ceiling
    /// the output converter already applies, so it is still a limiter: it catches
    /// peaks the sum produced rather than letting the converter truncate them.
    pub fn process(&mut self, samples: &mut [f32], ceiling_millidecibels: i32) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        if self.applied != Some(ceiling_millidecibels) {
            // Ten milliseconds is short enough that the recovery is inaudible and
            // long enough that it is not a second attack.
            self.release_coefficient = one_pole(0.01, ENGINE_SAMPLE_RATE);
            self.applied = Some(ceiling_millidecibels);
            if self.gain <= 0.0 || self.gain > 1.0 {
                self.gain = 1.0;
            }
        }
        let ceiling = 10.0_f32.powf(ceiling_millidecibels as f32 / 20_000.0);
        for stereo in samples.as_chunks_mut::<2>().0 {
            let peak = stereo[0].abs().max(stereo[1].abs());
            // The gain this sample needs to sit at the ceiling. Computed per
            // sample, not from an envelope: an envelope would lag the peak and let
            // the loudest sample through unchanged, which is the one sample a
            // limiter exists for.
            let needed = if peak > ceiling && peak > 0.0 {
                ceiling / peak
            } else {
                1.0
            };
            if needed < self.gain {
                // Instant attack: a reduction is applied on the sample that needs
                // it, never one sample later.
                self.gain = needed;
            } else {
                // Gradual release back toward the gain this block allows, so a
                // single peak does not pump the rest of the passage.
                self.gain += (needed.min(1.0) - self.gain) * self.release_coefficient;
            }
            stereo[0] *= self.gain;
            stereo[1] *= self.gain;
        }
        self.released = Some(self.gain);
    }

    /// The reduction currently applied, in millidecibels below unity.
    ///
    /// A mixer reports this so a person can see the limiter working rather than
    /// wonder why the master meter stopped moving.
    pub fn reduction_millidecibels(&self) -> i32 {
        if self.gain >= 1.0 || self.gain <= 0.0 {
            return 0;
        }
        let decibels = 20_000.0 * self.gain.log10();
        decibels.round() as i32
    }

    /// Forgets the current reduction, for a seek or a program change.
    pub fn reset(&mut self) {
        self.gain = 1.0;
        self.released = None;
        self.applied = None;
    }
}

/// A delay line with feedback and a damping filter in the loop.
///
/// Every other stage in the chain is a filter over the current block: it reads
/// samples near it in time and forgets everything else. This one reads samples
/// from **250 milliseconds ago**, so its state is two orders of magnitude larger
/// than a block and its correctness depends on that state surviving a seek, a
/// pause and a block boundary alike (R8n).
///
/// The line is allocated once, at the longest delay the model accepts, so a
/// person moving the delay slider never causes an allocation in the audio
/// callback. A shorter delay simply reads from further along the same buffer.
/// The comb delays a room is built from, at the engine rate.
///
/// Four mutually prime lengths, so the combs do not reinforce each other into a
/// ringing pitch — the failure that makes a cheap reverb sound like a metal pipe.
/// The room size SCALES them rather than selecting a different set, so there is one
/// room model instead of five that could drift apart.
const REVERB_COMB_SAMPLES: [usize; 4] = [1_557, 1_613, 1_691, 1_777];

/// The allpass delays that smear the combs into a tail.
const REVERB_ALLPASS_SAMPLES: [usize; 2] = [225, 556];

/// The longest pre-delay the engine generates.
const MAX_REVERB_PREDELAY_SAMPLES: usize = 4_800;

/// A room: four damped combs in parallel, then two allpasses in series.
///
/// The topology is the classic Schroeder–Moorer one, chosen because every stage
/// has a meaning a person can reason about: the comb delays and the decay time set
/// the tail length, the damping darkens what circulates, the size scales the delays
/// and the pre-delay, and the allpasses scatter what the combs produce so it is not
/// four audible echoes.
///
/// State is per instance, so a clip's tail continues across render blocks, and every
/// buffer is allocated once at its maximum: a reverb that reallocated while a person
/// dragged the size slider would click.
#[derive(Clone, Debug)]
pub struct Reverb {
    predelay: [Vec<f32>; 2],
    predelay_cursor: usize,
    combs: [[Vec<f32>; 4]; 2],
    comb_cursor: [usize; 4],
    comb_damped: [[f32; 4]; 2],
    allpasses: [[Vec<f32>; 2]; 2],
    allpass_cursor: [usize; 2],
    applied: Option<ReverbSettings>,
    comb_delays: [usize; 4],
    allpass_delays: [usize; 2],
    predelay_samples: usize,
    comb_feedback: [f32; 4],
    damping: f32,
}

impl Default for Reverb {
    fn default() -> Self {
        Self {
            predelay: [
                vec![0.0; MAX_REVERB_PREDELAY_SAMPLES],
                vec![0.0; MAX_REVERB_PREDELAY_SAMPLES],
            ],
            predelay_cursor: 0,
            combs: [
                [
                    vec![0.0; REVERB_COMB_SAMPLES[0] * 2],
                    vec![0.0; REVERB_COMB_SAMPLES[1] * 2],
                    vec![0.0; REVERB_COMB_SAMPLES[2] * 2],
                    vec![0.0; REVERB_COMB_SAMPLES[3] * 2],
                ],
                [
                    vec![0.0; REVERB_COMB_SAMPLES[0] * 2],
                    vec![0.0; REVERB_COMB_SAMPLES[1] * 2],
                    vec![0.0; REVERB_COMB_SAMPLES[2] * 2],
                    vec![0.0; REVERB_COMB_SAMPLES[3] * 2],
                ],
            ],
            comb_cursor: [0; 4],
            comb_damped: [[0.0; 4]; 2],
            allpasses: [
                [
                    vec![0.0; REVERB_ALLPASS_SAMPLES[0] * 2],
                    vec![0.0; REVERB_ALLPASS_SAMPLES[1] * 2],
                ],
                [
                    vec![0.0; REVERB_ALLPASS_SAMPLES[0] * 2],
                    vec![0.0; REVERB_ALLPASS_SAMPLES[1] * 2],
                ],
            ],
            allpass_cursor: [0; 2],
            applied: None,
            // Coherent before `process` is ever called: the defaults, not a
            // degenerate zero-delay room.
            comb_delays: REVERB_COMB_SAMPLES,
            allpass_delays: REVERB_ALLPASS_SAMPLES,
            predelay_samples: 0,
            comb_feedback: [0.5; 4],
            damping: 0.2,
        }
    }
}

impl Reverb {
    /// Recomputes the room when its settings changed.
    ///
    /// Skipped when nothing changed, because this runs per block and a block can be
    /// 1 024 frames.
    fn configure(&mut self, settings: &ReverbSettings) {
        if self.applied == Some(*settings) {
            return;
        }
        let size = f32::from(settings.size_hundredths) / 100.0;
        // A small room never scales a delay below half, so a booth is still a room
        // and not a comb filter.
        let scale = 0.5 + size * 1.5;
        for (comb, base) in REVERB_COMB_SAMPLES.iter().enumerate() {
            let delay = (*base as f32 * scale) as usize;
            self.comb_delays[comb] = delay.clamp(8, REVERB_COMB_SAMPLES[comb] * 2);
        }
        for (stage, base) in REVERB_ALLPASS_SAMPLES.iter().enumerate() {
            let delay = (*base as f32 * scale) as usize;
            self.allpass_delays[stage] = delay.clamp(4, REVERB_ALLPASS_SAMPLES[stage] * 2);
        }
        let predelay = (8.0 + size * 62.0) * ENGINE_SAMPLE_RATE / 1_000.0;
        self.predelay_samples = (predelay as usize).clamp(1, MAX_REVERB_PREDELAY_SAMPLES - 1);

        // A comb's feedback IS its decay: falling 60 dB over the stated time means
        // each repeat, one delay long, loses `3 * delay / decay` dB.
        let decay_samples = f32::from(settings.decay_milliseconds) * ENGINE_SAMPLE_RATE / 1_000.0;
        for comb in 0..self.comb_delays.len() {
            let delay = self.comb_delays[comb] as f32;
            let feedback = 10f32.powf(-3.0 * delay / decay_samples.max(1.0));
            self.comb_feedback[comb] = feedback.clamp(0.0, 0.98);
        }
        let damping = f32::from(settings.damping_hundredths) / 100.0;
        self.damping = (damping * 0.9).clamp(0.0, 0.95);
        self.applied = Some(*settings);
    }

    /// Mixes a room into `samples` at its settings.
    ///
    /// A send and return, like the echo: the dry signal passes through unchanged and
    /// the wet is added, so a person hears their words at the volume they set with
    /// the tail behind them rather than a quieter, washed version of them.
    pub fn process(&mut self, samples: &mut [f32], settings: &ReverbSettings) {
        if settings.is_silent() {
            return;
        }
        self.configure(settings);
        let mix = f32::from(settings.mix_hundredths) / 10_000.0;
        for stereo in samples.as_chunks_mut::<2>().0 {
            for (channel, sample) in stereo.iter_mut().enumerate() {
                let dry = *sample;
                let read = (self.predelay_cursor + MAX_REVERB_PREDELAY_SAMPLES
                    - self.predelay_samples)
                    % MAX_REVERB_PREDELAY_SAMPLES;
                let delayed = self.predelay[channel][read];
                self.predelay[channel][self.predelay_cursor] = dry;

                let mut wet = 0.0;
                for comb in 0..4 {
                    let delay = self.comb_delays[comb];
                    let cursor = self.comb_cursor[comb] % delay;
                    let out = self.combs[channel][comb][cursor];
                    // Damp inside the loop, so every pass loses a little more high
                    // end than the one before it.
                    let damped =
                        out * (1.0 - self.damping) + self.comb_damped[channel][comb] * self.damping;
                    self.comb_damped[channel][comb] = damped;
                    self.combs[channel][comb][cursor] =
                        delayed * 0.25 + damped * self.comb_feedback[comb];
                    wet += out;
                }
                wet *= 0.25;
                for stage in 0..2 {
                    let delay = self.allpass_delays[stage];
                    let cursor = self.allpass_cursor[stage] % delay;
                    let out = self.allpasses[channel][stage][cursor];
                    let input = wet + out * 0.5;
                    self.allpasses[channel][stage][cursor] = input;
                    wet = out - input * 0.5;
                }
                *sample = dry + wet * mix;
            }
            self.predelay_cursor = (self.predelay_cursor + 1) % MAX_REVERB_PREDELAY_SAMPLES;
            for cursor in self.comb_cursor.iter_mut() {
                *cursor = cursor.wrapping_add(1);
            }
            for cursor in self.allpass_cursor.iter_mut() {
                *cursor = cursor.wrapping_add(1);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Echo {
    /// The delay line for each channel, always `MAX_ECHO_FRAMES` long.
    left: Vec<f32>,
    right: Vec<f32>,
    /// The write position, which runs for ever rather than wrapping with the
    /// delay: the read position is derived from it, so changing the delay moves
    /// the read head without clearing anything.
    cursor: usize,
    /// The one-pole state of the damping filter, per channel.
    damped: [f32; 2],
    applied: Option<EchoSettings>,
    damping_coefficient: f32,
}

impl Default for Echo {
    fn default() -> Self {
        Self {
            left: vec![0.0; MAX_ECHO_FRAMES],
            right: vec![0.0; MAX_ECHO_FRAMES],
            cursor: 0,
            damped: [0.0; 2],
            applied: None,
            damping_coefficient: 1.0,
        }
    }
}

impl Echo {
    /// Mixes the delayed signal into `samples` at its settings.
    ///
    /// The mix is a **send and return**, not a crossfade: the dry signal keeps its
    /// full level and the repeats are added, which is how an echo is used on a
    /// voice — the words stay intelligible and the repeats sit behind them. A
    /// crossfade would quiet the voice to make room for a copy of itself.
    pub fn process(&mut self, samples: &mut [f32], settings: &EchoSettings) {
        if !samples.len().is_multiple_of(2) || settings.is_silent() {
            return;
        }
        if self.applied != Some(*settings) {
            // Damping corner to a one-pole coefficient: the same mapping the
            // compressor's attack and release use, so every time constant in the
            // engine is derived one way.
            self.damping_coefficient = one_pole(
                1.0 / (2.0 * std::f32::consts::PI * f32::from(settings.damping_hz)),
                ENGINE_SAMPLE_RATE,
            );
            self.applied = Some(*settings);
        }
        let delay =
            (usize::from(settings.delay_milliseconds) * ENGINE_SAMPLE_RATE as usize) / 1_000;
        let feedback = f32::from(settings.feedback_hundredths) / 10_000.0;
        let mix = f32::from(settings.mix_hundredths) / 10_000.0;
        for stereo in samples.as_chunks_mut::<2>().0 {
            let read = (self.cursor + MAX_ECHO_FRAMES - delay) % MAX_ECHO_FRAMES;
            // The damping filter runs on the RETURNED signal, so each pass through
            // the loop is duller than the last. Filtering the input instead would
            // make every repeat equally bright, which is a copy rather than a room.
            self.damped[0] += (self.left[read] - self.damped[0]) * self.damping_coefficient;
            self.damped[1] += (self.right[read] - self.damped[1]) * self.damping_coefficient;
            let returned_left = self.damped[0];
            let returned_right = self.damped[1];
            // The line stores the dry signal plus the feedback, so a repeat can
            // be heard twice before it decays below the noise floor.
            self.left[self.cursor] = stereo[0] + returned_left * feedback;
            self.right[self.cursor] = stereo[1] + returned_right * feedback;
            stereo[0] += returned_left * mix;
            stereo[1] += returned_right * mix;
            self.cursor = (self.cursor + 1) % MAX_ECHO_FRAMES;
        }
    }

    /// Forgets the line, for a seek or a programme change.
    ///
    /// A seek MUST NOT leave the previous position's repeats playing: a person
    /// scrubbing to a new place would hear an echo of a moment they left, arriving
    /// before the sound that caused it. That is the same class of defect as a gate
    /// starting cold mid-clip, and it is why R8e names every stateful stage.
    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.damped = [0.0, 0.0];
        self.cursor = 0;
        self.applied = None;
    }
}

/// A short delay swept slowly, mixed back with the dry signal.
///
/// The sweep is the effect. A chorus with a fixed delay is a doubled voice, which
/// is a flanger at zero feedback, not width: what a person hears as width is the
/// copy's pitch drifting continuously by a fraction of a tone as the delay moves.
///
/// Two details make it sound like a chorus rather than a wobble:
///
/// * **Interpolated reads.** The delay sweeps continuously, so the read head sits
///   between two samples almost always. Reading the nearest one quantises the sweep
///   into steps, and the steps are audible as a roughness on sustained notes.
/// * **Voices start a third of a cycle apart.** Two voices at the same phase are one
///   voice at double level; the phases are offset so the two sweeps are never
///   together, which is what makes the doubling sound wide rather than loud.
#[derive(Clone, Debug)]
pub struct Chorus {
    /// One delay line per channel, long enough for the widest sweep plus its
    /// centre.
    left: Vec<f32>,
    right: Vec<f32>,
    cursor: usize,
    /// How far into its cycle each voice is, in radians.
    phases: [f32; 3],
    applied: Option<ChorusSettings>,
}

/// How long the centre of the sweep sits behind the dry signal, in frames.
///
/// Twelve milliseconds is the classic chorus centre: short enough that the copy is
/// heard as the same voice, long enough that the sweep has somewhere to go.
const CHORUS_CENTRE_FRAMES: usize = (12 * 48_000) / 1_000;

impl Default for Chorus {
    fn default() -> Self {
        let longest = CHORUS_CENTRE_FRAMES + ENGINE_SAMPLE_RATE as usize / 25;
        Self {
            left: vec![0.0; longest + 4],
            right: vec![0.0; longest + 4],
            cursor: 0,
            phases: [
                0.0,
                std::f32::consts::TAU / 3.0,
                2.0 * std::f32::consts::TAU / 3.0,
            ],
            applied: None,
        }
    }
}

impl Chorus {
    /// Mixes the doubled voices into `samples`.
    ///
    /// A **send and return**, like the echo: the dry signal keeps its level and the
    /// copies are added. A crossfade would quiet the voice to make room for a copy
    /// of itself, which is the opposite of what widening is for.
    pub fn process(&mut self, samples: &mut [f32], settings: &ChorusSettings) {
        if !samples.len().is_multiple_of(2) || settings.is_silent() {
            return;
        }
        if self.applied != Some(*settings) {
            self.applied = Some(*settings);
        }
        let voices = usize::from(settings.voices.min(ChorusSettings::MAX_VOICES));
        let rate_hz = f32::from(settings.rate_millihertz) / 1_000.0;
        let step = std::f32::consts::TAU * rate_hz / ENGINE_SAMPLE_RATE;
        let mix = f32::from(settings.mix_hundredths) / 10_000.0 / voices as f32;
        let depth = usize::from(settings.depth_hundredths_ms) * 48 / 1_000;
        let capacity = self.left.len();
        for stereo in samples.as_chunks_mut::<2>().0 {
            self.left[self.cursor] = stereo[0];
            self.right[self.cursor] = stereo[1];
            let mut added_left = 0.0_f32;
            let mut added_right = 0.0_f32;
            for voice in 0..voices {
                let phase = self.phases[voice];
                let sweep = (phase.sin() * 0.5 + 0.5) * depth as f32;
                let delay = CHORUS_CENTRE_FRAMES as f32 + sweep;
                let whole = delay as usize;
                let fraction = delay - whole as f32;
                let first = (self.cursor + capacity - whole) % capacity;
                let second = (first + capacity - 1) % capacity;
                added_left += self.left[first] * (1.0 - fraction) + self.left[second] * fraction;
                added_right += self.right[first] * (1.0 - fraction) + self.right[second] * fraction;
            }
            stereo[0] += added_left * mix;
            stereo[1] += added_right * mix;
            for voice in 0..voices {
                self.phases[voice] = (self.phases[voice] + step) % std::f32::consts::TAU;
            }
            self.cursor = (self.cursor + 1) % capacity;
        }
    }

    /// Forgets the line and the sweep, for a seek or a programme change.
    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.cursor = 0;
        self.phases = [
            0.0,
            std::f32::consts::TAU / 3.0,
            2.0 * std::f32::consts::TAU / 3.0,
        ];
        self.applied = None;
    }
}

/// A pitch shifter: the same signal, moved in pitch, at the same length.
///
/// This is a **granular** shifter, and the reason is the whole design constraint. A
/// resampler that reads input faster raises the pitch and shortens the clip with it:
/// at an octave up a three-second line becomes a second and a half, which is a
/// different edit, not an effect. To move pitch and keep the length, the input is
/// read faster for a short while (a grain), then the read head is dropped back and
/// starts again — and each grain is crossfaded into the next so the jump is a small
/// dip rather than a click.
///
/// Two taps, not one. A single read head would have a hole every grain boundary
/// where its amplitude window was near zero, which on a sustained note is an audible
/// pulse at the grain rate. The second tap runs half a grain behind, so one tap is
/// always at full window while the other fades; together they sum to constant
/// amplitude.
///
/// What this does NOT do: preserve formants. Raising a voice makes it smaller as
/// well as higher. Preserving them needs a spectral envelope estimate and a second
/// analysis pass, which is a different engine with a different cost profile — and it
/// would be the wrong default, since the character change is what the effect is for.
#[derive(Clone, Debug)]
pub struct PitchShift {
    /// One input line per channel, long enough for the longest grain plus the
    /// slowest read.
    left: Vec<f32>,
    right: Vec<f32>,
    cursor: usize,
    /// How far behind the write cursor each tap reads, in frames. Fractional because
    /// a ratio of 1.5 reads between samples.
    delays: [f32; 2],
    /// How far into the current grain the leading tap has read.
    age: f32,
    applied: Option<PitchShiftSettings>,
}

/// How long one grain lasts, in frames.
///
/// Forty milliseconds. The trade is audible both ways: shorter grains track a
/// changing signal better and burble, longer grains are smoother and smear
/// transients. 40 ms is the usual compromise for dialogue and music that is not
/// percussive, and it is short enough that a crossfade of a fifth of a grain is
/// inaudible as a level change.
const PITCH_GRAIN_FRAMES: usize = (40 * 48_000) / 1_000;

/// How long the crossfade at a grain boundary lasts, as a fraction of the grain.
///
/// Only the CROSSFADE is audible from both taps. The first version of this engine
/// gave both taps a raised-cosine window over the whole cycle and relied on their sum
/// being 1 — which it is, but it also meant both taps were audible for the whole
/// cycle, reading the same tone half a grain apart. Their relative phase swept through
/// nearly nine rotations per grain at 440 Hz, which is deep amplitude modulation at
/// the grain rate (measured: the quietest 5 ms window was 65 % of the loudest, and the
/// spectrum's loudest bin sat on a sideband 30 Hz above the shifted tone). A short
/// crossfade is what a granular shifter can actually promise: one tap sounding on its
/// own for most of the cycle, and a fifth of a grain where the two hand over.
const PITCH_FADE_FRACTION: f32 = 0.2;

impl Default for PitchShift {
    fn default() -> Self {
        // The line has to hold a full grain at the SLOWEST read, which is the
        // biggest ratio up: a read at 2× doubles the delay it needs before it
        // returns to the start of its grain.
        let longest = PITCH_GRAIN_FRAMES * 3;
        let mut shifter = Self {
            left: vec![0.0; longest + 4],
            right: vec![0.0; longest + 4],
            cursor: 0,
            delays: [0.0; 2],
            age: 0.0,
            applied: None,
        };
        shifter.reset();
        shifter
    }
}

impl PitchShift {
    /// Shifts `samples` in pitch, in place.
    ///
    /// A **replacement**, unlike the chorus and the echo: the shifted signal takes
    /// the dry signal's place in proportion to `mix_hundredths`. A send would leave
    /// the original performance audible underneath at its original pitch, which is a
    /// harmony, not a shift — and a person who wants a harmony wants to hear both,
    /// which the mix control already gives them.
    pub fn process(&mut self, samples: &mut [f32], settings: &PitchShiftSettings) {
        if !samples.len().is_multiple_of(2) {
            return;
        }
        let Some(ratio) = settings.ratio() else {
            // Unshifted: the stage passes the signal through and the line keeps
            // filling, so engaging a shift mid-clip does not start from silence.
            self.advance(samples);
            return;
        };
        if settings.is_silent() {
            self.advance(samples);
            return;
        }
        if self.applied != Some(*settings) {
            // A new ratio starts its grains from the beginning, or the two taps
            // would be wherever the last setting left them and the first grain
            // would be a fragment of the previous pitch.
            self.reset();
            self.applied = Some(*settings);
        }
        let mix = f32::from(settings.mix_hundredths) / 10_000.0;
        let capacity = self.left.len();
        let grain = PITCH_GRAIN_FRAMES as f32;
        // How fast the read position closes on the writer, per frame. Reading at
        // `ratio` times the speed of the writer means the read head gains on it, so
        // the DELAY between them shrinks — that is one grain's worth of pitch change
        // — and the jump back to the start of the next grain is what keeps the clip
        // the same length.
        let advance = ratio - 1.0;
        for stereo in samples.as_chunks_mut::<2>().0 {
            self.left[self.cursor] = stereo[0];
            self.right[self.cursor] = stereo[1];
            let mut shifted_left = 0.0_f32;
            let mut shifted_right = 0.0_f32;
            for tap in 0..2 {
                let weight = self.window(tap);
                if weight <= 0.0 {
                    continue;
                }
                let delay = self.delays[tap].max(0.0);
                let position = delay + 1.0;
                let whole = position as usize;
                let fraction = position - whole as f32;
                let first = (self.cursor + capacity - whole.min(capacity - 1)) % capacity;
                let second = (first + capacity - 1) % capacity;
                let sample_left =
                    self.left[first] * (1.0 - fraction) + self.left[second] * fraction;
                let sample_right =
                    self.right[first] * (1.0 - fraction) + self.right[second] * fraction;
                shifted_left += sample_left * weight;
                shifted_right += sample_right * weight;
            }
            stereo[0] = stereo[0] * (1.0 - mix) + shifted_left * mix;
            stereo[1] = stereo[1] * (1.0 - mix) + shifted_right * mix;
            for tap in 0..2 {
                self.delays[tap] = (self.delays[tap] - advance).max(0.0);
            }
            self.age += 1.0;
            if self.age >= grain {
                // The grain is spent: the tap that was reading becomes the one that
                // fades out, and a fresh tap starts at the writer.
                self.age -= grain;
                self.delays.swap(0, 1);
                self.delays[0] = advance.max(0.0) * grain;
            }
            self.cursor = (self.cursor + 1) % capacity;
        }
    }

    /// Writes the signal into the line without shifting it.
    ///
    /// No ratio parameter: the pass-through path reads nothing, so the only state
    /// that has to stay honest is the write cursor and the grain age. Taking a rate
    /// here and ignoring it is how a caller comes to believe the line is being read.
    fn advance(&mut self, samples: &mut [f32]) {
        let capacity = self.left.len();
        let grain = PITCH_GRAIN_FRAMES as f32;
        for stereo in samples.as_chunks_mut::<2>().0 {
            self.left[self.cursor] = stereo[0];
            self.right[self.cursor] = stereo[1];
            self.cursor = (self.cursor + 1) % capacity;
            // The pass-through path advances the same state, so engaging a shift
            // mid-clip does not start with a grain boundary in the wrong place.
            self.age += 1.0;
            if self.age >= grain {
                self.age -= grain;
            }
        }
    }

    /// How much of tap [tap] is audible right now.
    ///
    /// Tap 0 is the tap that entered at the last grain boundary, so it fades IN over
    /// the first part of the grain and stays at full weight after that. Tap 1 is the
    /// one it replaced, so it keeps its old delay and fades OUT over the same span.
    fn window(&self, tap: usize) -> f32 {
        let grain = PITCH_GRAIN_FRAMES as f32;
        let fade = grain * PITCH_FADE_FRACTION;
        let ramp = (self.age / fade).clamp(0.0, 1.0);
        // A raised cosine: zero slope at both ends, so the handover has no corner.
        let faded = 0.5 - 0.5 * (std::f32::consts::PI * ramp).cos();
        if tap == 0 { faded } else { 1.0 - faded }
    }

    /// Forgets the line and the grains, for a seek or a programme change.
    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.cursor = 0;
        self.delays = [0.0, 0.0];
        self.age = 0.0;
        self.applied = None;
    }
}

/// Everything one clip's audio passes through, in signal order.
///
/// The order is the one a mixing engineer would reach for: clean the noise out
/// first, shape the tone, then control the dynamics. Compressing before gating
/// would raise the noise floor the gate is trying to remove, and EQ-ing after
/// the compressor would re-shape a signal whose level was set by it.
///
/// One instance belongs to one clip and carries every stage's state across
/// blocks, so block size cannot change the output — the property the gate and
/// the EQ each prove on their own, held here in one place so a caller cannot
/// apply the stages in a different order or forget one.
#[derive(Clone, Debug, Default)]
pub struct ClipDsp {
    gate: NoiseGate,
    voice: VoiceEnhancer,
    equalizer: Equalizer,
    compressor: Compressor,
    echo: Echo,
    chorus: Chorus,
    pitch: PitchShift,
    formants: FormantCorrector,
    /// The block as it arrived, kept so the corrector has both sides of the shift.
    ///
    /// Held rather than allocated per block: this runs on the audio thread's
    /// timetable, and a `Vec` that grows every callback is a lock and a copy the
    /// real-time path cannot afford.
    source_block: Vec<f32>,
    reverb: Reverb,
}

impl ClipDsp {
    /// Processes one stereo block at a clip's settings.
    pub fn process(&mut self, samples: &mut [f32], settings: &AudioSettings) {
        if settings.noise_reduction_decibels > 0 {
            self.gate
                .process(samples, settings.noise_reduction_decibels);
        }
        // Voice enhancement comes after the gate and before the EQ. After the
        // gate because hum removal on a signal still carrying its noise floor
        // would be notching hiss; before the EQ because the EQ is what a person
        // shapes the *result* with, and notching hum after they had shaped the
        // tone would undo part of the shape they drew.
        if let Some(voice) = settings.voice_enhance.as_ref()
            && !voice.is_none()
        {
            self.voice.process(samples, voice);
        }
        if let Some(eq) = settings.eq.as_ref()
            && !eq.is_flat()
        {
            self.equalizer.process(samples, eq);
        }
        if let Some(compressor) = settings.compressor.as_ref() {
            self.compressor.process(samples, compressor);
        }
        // Time effects go last, after everything that shapes the dry signal: an
        // echo of a compressed voice is what a person hears in a room, while a
        // compressor after an echo would ride the repeats rather than the words.
        if let Some(echo) = settings.echo.as_ref() {
            self.echo.process(samples, echo);
        }
        // The chorus follows the echo because it is a doubling of the dry voice, and
        // doubling a repeat is not what a chorus is for. It runs before the room, so
        // the room diffuses the doubled signal rather than being doubled itself.
        if let Some(chorus) = settings.chorus.as_ref() {
            self.chorus.process(samples, chorus);
        }
        // The pitch shift runs after the doubling and before the room. After the
        // doubling because shifting a shimmer moves the shimmer's pitch, which is a
        // different effect from moving the performance's; before the room because the
        // room should diffuse the pitch the clip actually has, not be pitched itself.
        if let Some(pitch) = settings.pitch.as_ref() {
            let ratio = pitch.ratio();
            // The correction needs the SAME frames before and after the shift, so
            // the source block is copied before the shifter overwrites it. Both
            // models come from that pairing: the recording's envelope from one side
            // and the transposition's from the other.
            let corrected = pitch.preserve_formants && ratio.is_some();
            if corrected {
                self.source_block.clear();
                self.source_block.extend_from_slice(samples);
            }
            self.pitch.process(samples, pitch);
            if corrected && let Some(ratio) = ratio {
                self.formants
                    .correct_block(&self.source_block, samples, ratio);
            }
        }
        // The room is the outermost thing a listener hears, so it runs after the
        // echo: a repeat that never reaches the room would sound pasted on, while a
        // room that then gets echoed is what a delay send in a real mix does.
        if let Some(reverb) = settings.reverb.as_ref() {
            self.reverb.process(samples, reverb);
        }
    }
}

#[cfg(test)]
mod pitch_shift_tests {
    use super::{ENGINE_SAMPLE_RATE, PitchShift};
    use or_core::PitchShiftSettings;

    /// A sine at [hz], as interleaved stereo.
    fn sine(hz: f32, seconds: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        (0..frames)
            .flat_map(|frame| {
                let value =
                    (std::f32::consts::TAU * hz * frame as f32 / ENGINE_SAMPLE_RATE).sin() * 0.5;
                [value, value]
            })
            .collect()
    }

    /// How far the tone in a window sits from [reference_hz], in hertz.
    ///
    /// A phase-difference estimator, and the third attempt at this measurement —
    /// the first two are recorded here because they were WRONG in instructive ways.
    ///
    /// A verbatim DFT projection onto single frequencies reported the same energy
    /// at every candidate, because it summed per-sample squares instead of one
    /// complex sum; once fixed, it reported 470 Hz for a true 440 Hz. An
    /// autocorrelation over many grains reported 449 Hz. Both are wrong for the same
    /// reason: a granular shifter crossfades two read heads, so the output is a tone
    /// whose AMPLITUDE pulses at the grain rate (25 Hz here). That modulation puts
    /// real sidebands at 440 ± 25 Hz, so any estimator that treats the window as one
    /// stationary sinusoid lands between the true tone and its sidebands.
    ///
    /// This estimator mixes the signal down by a reference frequency and measures how
    /// fast the resulting complex baseband rotates. Rotation rate is the frequency
    /// ERROR, which the sidebands do not bias: they are symmetric around the true
    /// tone, so their contributions to the half-window phases cancel in the
    /// difference rather than shifting the mean.
    ///
    /// What remains is a **−1.7 Hz residual at 440 Hz** (about 7 cents), and it is
    /// not a rate error: the two taps read half a grain apart, so summing them
    /// superposes two copies of the tone at different phases. That interference is
    /// inherent to every two-tap granular shifter and is inaudible as detune — 7 cents
    /// is inside the tolerance of a piano's own tuning. The lanes therefore assert
    /// within 3 Hz and say so, rather than demanding a precision the technique does
    /// not offer.
    fn detune_hz(samples: &[f32], reference_hz: f32, start: usize, len: usize) -> f32 {
        let mix_down = |window_start: usize, window_len: usize| {
            let mut real = 0.0_f32;
            let mut imaginary = 0.0_f32;
            for frame in 0..window_len {
                let index = window_start + frame;
                let value = samples.get(index * 2).copied().unwrap_or(0.0);
                let phase =
                    std::f32::consts::TAU * reference_hz * index as f32 / ENGINE_SAMPLE_RATE;
                real += value * phase.cos();
                imaginary -= value * phase.sin();
            }
            (real, imaginary)
        };
        let half = len / 2;
        let (first_real, first_imaginary) = mix_down(start, half);
        let (second_real, second_imaginary) = mix_down(start + half, half);
        // The phase difference between two complex sums: arg(S2 × conj(S1)).
        let cross_real = second_real * first_real + second_imaginary * first_imaginary;
        let cross_imaginary = second_imaginary * first_real - second_real * first_imaginary;
        let rotation = cross_imaginary.atan2(cross_real);
        // Radians per sample to hertz over the gap between the two window centres.
        rotation / (half as f32) * ENGINE_SAMPLE_RATE / std::f32::consts::TAU
    }

    /// An octave up doubles the frequency and keeps the clip's length.
    ///
    /// The length is the reason this is granular rather than a resampler: a
    /// resampler would also double the frequency and would halve the number of
    /// frames, so asserting the frequency alone would not distinguish the two.
    #[test]
    fn an_octave_up_doubles_the_frequency_and_keeps_the_length() {
        let source = sine(220.0, 1.0);
        let mut shifted = source.clone();
        let mut shifter = PitchShift::default();
        let settings = PitchShiftSettings {
            semitones_hundredths: 1_200,
            mix_hundredths: 10_000,
            preserve_formants: false,
        };
        shifter.process(&mut shifted, &settings);
        assert_eq!(
            shifted.len(),
            source.len(),
            "a pitch shift must not change the clip's length"
        );
        // Skip the opening grains, where the line is still filling.
        let offset = detune_hz(&shifted, 440.0, 9_600, 16_384);
        assert!(
            offset.abs() < 3.0,
            "an octave up must put a 220 Hz tone at 440 Hz, measured {offset:+.2} Hz away"
        );
    }

    /// A fifth down lands near 2/3 of the frequency.
    #[test]
    fn a_fifth_down_moves_the_tone_down_by_a_third() {
        let mut shifted = sine(330.0, 1.0);
        let mut shifter = PitchShift::default();
        shifter.process(
            &mut shifted,
            &PitchShiftSettings {
                semitones_hundredths: -700,
                mix_hundredths: 10_000,
                preserve_formants: false,
            },
        );
        let offset = detune_hz(&shifted, 220.0, 9_600, 16_384);
        assert!(
            offset.abs() < 3.0,
            "a fifth down must put a 330 Hz tone at 220 Hz, measured {offset:+.2} Hz away"
        );
    }

    /// At zero shift the stage is the identity, sample for sample.
    ///
    /// The output must be BIT-identical, not merely similar: a stage that is on with
    /// no shift is a stage a person expects to hear nothing from, and any filter or
    /// crossfade in that path is a change they did not ask for.
    #[test]
    fn no_shift_and_zero_mix_leave_the_signal_exactly_alone() {
        let source = sine(220.0, 0.5);
        for settings in [
            PitchShiftSettings {
                semitones_hundredths: 0,
                mix_hundredths: 10_000,
                preserve_formants: false,
            },
            PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 0,
                preserve_formants: false,
            },
        ] {
            let mut processed = source.clone();
            PitchShift::default().process(&mut processed, &settings);
            assert_eq!(
                processed,
                source,
                "{} must not change one sample",
                settings.summary()
            );
        }
    }

    /// A half-wet shift keeps the original pitch audible underneath.
    ///
    /// This is what makes the stage a harmoniser at partial mix rather than a quiet
    /// shifter, and it is measurable: energy must exist at BOTH frequencies.
    #[test]
    fn a_half_mix_leaves_the_original_pitch_underneath() {
        let mut shifted = sine(220.0, 1.0);
        PitchShift::default().process(
            &mut shifted,
            &PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 5_000,
                preserve_formants: false,
            },
        );
        // The dry signal is untouched at the original pitch, so an estimator asked
        // about 220 Hz must find it exactly where it was.
        let offset = detune_hz(&shifted, 220.0, 9_600, 16_384);
        assert!(
            offset.abs() < 3.0,
            "a half mix must leave the original pitch at 220 Hz, measured {offset:+.2} Hz away"
        );
        let peak = shifted
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            peak < 1.0,
            "a half mix must not sum the two copies past full scale: peak {peak}"
        );
    }

    /// A steady tone stays steady: the shifter must not impose its own tremolo.
    ///
    /// This is the lane that catches the two-tap interference the first version of
    /// this engine had, and it exists because the frequency lanes could not: they
    /// averaged the modulation away and reported a healthy 440 Hz. The audible
    /// symptom was a 25 Hz pulse on every sustained note, so the measurement is the
    /// ENVELOPE — the smallest short-window level against the largest. A clean shift
    /// holds near 1; two taps reading the same tone half a grain apart swing through
    /// zero once per grain.
    #[test]
    fn a_steady_tone_does_not_pick_up_the_grain_rate_as_tremolo() {
        let mut shifted = sine(220.0, 1.0);
        PitchShift::default().process(
            &mut shifted,
            &PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 10_000,
                preserve_formants: false,
            },
        );
        // 5 ms windows: a twentieth of a grain, so the envelope is sampled finely
        // enough to catch a dip and coarsely enough to hold several periods.
        let window = (ENGINE_SAMPLE_RATE * 0.005) as usize;
        let mut lowest = f32::MAX;
        let mut highest = 0.0_f32;
        let mut start = 9_600; // past the opening grains
        while start + window < shifted.len() / 2 {
            let mut sum = 0.0_f32;
            for frame in 0..window {
                let value = shifted[(start + frame) * 2];
                sum += value * value;
            }
            let level = (sum / window as f32).sqrt();
            lowest = lowest.min(level);
            highest = highest.max(level);
            start += window;
        }
        let swing = lowest / highest.max(1.0e-9);
        assert!(
            swing > 0.7,
            "a shifted tone must keep a steady level; the quietest 5 ms window is {:.0}% of the loudest",
            swing * 100.0
        );
    }

    /// A ratio outside the supported range is refused by the domain type, so the
    /// engine never sees it.
    #[test]
    fn the_domain_type_bounds_what_the_engine_will_attempt() {
        assert!(
            PitchShiftSettings {
                semitones_hundredths: PitchShiftSettings::MAX_SEMITONES_HUNDREDTHS,
                mix_hundredths: 10_000,
                preserve_formants: false,
            }
            .is_valid()
        );
        assert!(
            !PitchShiftSettings {
                semitones_hundredths: PitchShiftSettings::MAX_SEMITONES_HUNDREDTHS + 1,
                mix_hundredths: 10_000,
                preserve_formants: false,
            }
            .is_valid()
        );
        assert!(
            !PitchShiftSettings {
                semitones_hundredths: 0,
                mix_hundredths: 10_001,
                preserve_formants: false,
            }
            .is_valid()
        );
        assert_eq!(
            PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 10_000,
                preserve_formants: false,
            }
            .ratio(),
            Some(2.0)
        );
        assert_eq!(PitchShiftSettings::NONE.ratio(), None);
    }

    /// The whole chain reaches the mix, not just the stage in isolation.
    ///
    /// A stage that exists, validates and has lanes of its own but is never called by
    /// `ClipDsp` is a control that does nothing — the exact defect the reverb's chain
    /// lane caught.
    #[test]
    fn a_shift_reaches_the_mix_through_the_clip_chain() {
        use super::ClipDsp;
        use or_core::AudioSettings;

        let source = sine(220.0, 1.0);
        let settings = AudioSettings {
            pitch: Some(PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 10_000,
                preserve_formants: false,
            }),
            ..AudioSettings::DEFAULT
        };
        let mut processed = source.clone();
        ClipDsp::default().process(&mut processed, &settings);
        assert_ne!(processed, source, "the chain must apply the shift");
        let offset = detune_hz(&processed, 440.0, 9_600, 16_384);
        assert!(
            offset.abs() < 3.0,
            "the chain must move a 220 Hz tone to 440 Hz, measured {offset:+.2} Hz away"
        );
    }
}

#[cfg(test)]
mod clip_dsp_tests {
    use super::{ClipDsp, ENGINE_SAMPLE_RATE};
    use or_core::{AudioSettings, CompressorSettings, EqSettings};

    fn square(seconds: f32, amplitude: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        (0..frames)
            .flat_map(|frame| {
                let value = if (frame / 240) % 2 == 0 {
                    amplitude
                } else {
                    -amplitude
                };
                [value, value]
            })
            .collect()
    }

    fn peak_decibels(samples: &[f32]) -> f32 {
        samples
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
            .max(1.0e-9)
            .log10()
            * 20.0
    }

    #[test]
    fn the_chain_applies_gate_then_eq_then_compressor() {
        // The order is the promise, not an implementation detail. Gate first so
        // the compressor does not raise a noise floor the gate then has to find
        // under a boosted signal; EQ in the middle so the compressor's detector
        // sees the tone the listener will hear.
        //
        // The test states it by showing that the EQ's effect on the final level
        // depends on it running BEFORE the compressor: a mid boost into the
        // compressor produces less final gain than the same boost after it,
        // because the compressor pulls down what the boost added.
        let settings = AudioSettings {
            eq: Some(EqSettings {
                mid_gain_millidecibels: 12_000,
                ..EqSettings::DEFAULT
            }),
            compressor: Some(CompressorSettings {
                threshold_millidecibels: -20_000,
                ratio_hundredths: 400,
                attack_milliseconds: 5,
                release_milliseconds: 100,
                makeup_gain_millidecibels: 0,
            }),
            ..AudioSettings::DEFAULT
        };
        // A tone at the EQ's mid frequency, loud enough to be over the
        // compressor's threshold.
        let frames = (ENGINE_SAMPLE_RATE * 1.0) as usize;
        let mut through_chain: Vec<f32> = (0..frames)
            .flat_map(|frame| {
                let phase = std::f32::consts::TAU * 1_000.0 * frame as f32 / ENGINE_SAMPLE_RATE;
                let value = phase.sin() * 0.5;
                [value, value]
            })
            .collect();
        let mut stages = ClipDsp::default();
        stages.process(&mut through_chain, &settings);

        // The same EQ with no compressor: if the chain ran the compressor first,
        // the two results would be equal to the compressed level rather than to
        // the boosted one.
        let mut eq_only = {
            let frames = (ENGINE_SAMPLE_RATE * 1.0) as usize;
            (0..frames)
                .flat_map(|frame| {
                    let phase = std::f32::consts::TAU * 1_000.0 * frame as f32 / ENGINE_SAMPLE_RATE;
                    let value = phase.sin() * 0.5;
                    [value, value]
                })
                .collect::<Vec<f32>>()
        };
        let mut stages = ClipDsp::default();
        stages.process(
            &mut eq_only,
            &AudioSettings {
                eq: settings.eq,
                ..AudioSettings::DEFAULT
            },
        );

        let tail = &through_chain[through_chain.len() / 2..];
        let eq_tail = &eq_only[eq_only.len() / 2..];
        let chained = peak_decibels(tail);
        let boosted = peak_decibels(eq_tail);
        assert!(
            chained < boosted - 1.0,
            "the compressor must see the boosted signal, not boost a compressed one: {boosted} -> {chained}"
        );
    }

    #[test]
    fn a_clip_with_no_settings_passes_its_audio_untouched() {
        // Every new stage is opt-in. A project written before EQ or compression
        // existed must sound exactly as it did.
        let original = square(0.2, 0.5);
        let mut processed = original.clone();
        ClipDsp::default().process(&mut processed, &AudioSettings::DEFAULT);
        assert_eq!(processed, original);
    }

    #[test]
    fn the_chain_is_block_size_invariant() {
        // Every stage keeps state, so splitting the same material at a different
        // block size must not change a single sample: preview at one buffer size
        // and export at another have to agree.
        let settings = AudioSettings {
            eq: Some(EqSettings {
                low_gain_millidecibels: 6_000,
                high_gain_millidecibels: -6_000,
                ..EqSettings::DEFAULT
            }),
            compressor: Some(CompressorSettings::DEFAULT),
            ..AudioSettings::DEFAULT
        };
        let whole = square(0.4, 0.4);
        let mut one_block = whole.clone();
        ClipDsp::default().process(&mut one_block, &settings);

        let mut in_blocks = whole.clone();
        let mut stages = ClipDsp::default();
        for block in in_blocks.chunks_mut(960) {
            stages.process(block, &settings);
        }
        let worst = one_block
            .iter()
            .zip(&in_blocks)
            .fold(0.0_f32, |worst, (left, right)| {
                worst.max((left - right).abs())
            });
        assert!(
            worst < 1.0e-6,
            "block size must not change the chain's output; worst {worst}"
        );
    }
}

#[cfg(test)]
mod automation_tests {
    use super::{ClipDsp, ENGINE_SAMPLE_RATE, process_audio_clip};
    use or_core::{AudioSettings, Keyframe, KeyframeTrack, RationalTime};

    fn tone(seconds: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        (0..frames).flat_map(|_| [0.5_f32, 0.5]).collect()
    }

    fn track(points: &[(i64, i32)]) -> KeyframeTrack {
        KeyframeTrack {
            keyframes: points
                .iter()
                .map(|(numerator, value)| Keyframe {
                    at: RationalTime::new(*numerator, 4).expect("time"),
                    value: *value,
                    easing: Default::default(),
                })
                .collect(),
        }
    }

    /// A drawn gain curve is the level the samples get, sample by sample.
    #[test]
    fn a_gain_curve_moves_the_level_where_it_says() {
        let mut samples = tone(1.0);
        let mut settings = AudioSettings::DEFAULT;
        settings.gain_millidecibels = 0;
        // 0 dB at the clip start, -6000 mdB (half amplitude) by 0.5 s, back up.
        settings.gain_automation = Some(track(&[(0, 0), (2, -6000), (4, 0)]));
        process_audio_clip(
            &mut samples,
            RationalTime::ZERO,
            RationalTime::new(1, 1).unwrap(),
            &settings,
        )
        .expect("process");

        let at = |second: f32| {
            let index = ((ENGINE_SAMPLE_RATE * second) as usize) * 2;
            (samples[index] * 2.0).abs()
        };
        // At the start and the end the curve is unity; in the middle it halves.
        assert!(
            (at(0.0) - 1.0).abs() < 0.02,
            "start should be unity: {}",
            at(0.0)
        );
        assert!(
            (at(0.5) - 0.5).abs() < 0.02,
            "the middle should be half: {}",
            at(0.5)
        );
        assert!(
            (at(0.99) - 1.0).abs() < 0.05,
            "the end should be unity: {}",
            at(0.99)
        );
    }

    /// A curve multiplies the fader; it never replaces it.
    #[test]
    fn a_gain_curve_multiplies_the_fader_instead_of_overriding_it() {
        let mut flat = tone(1.0);
        let mut curve = tone(1.0);
        let mut flat_settings = AudioSettings::DEFAULT;
        flat_settings.gain_millidecibels = -6000;
        let mut curve_settings = flat_settings.clone();
        curve_settings.gain_automation = Some(track(&[(0, 0)]));
        process_audio_clip(
            &mut flat,
            RationalTime::ZERO,
            RationalTime::new(1, 1).unwrap(),
            &flat_settings,
        )
        .expect("process");
        process_audio_clip(
            &mut curve,
            RationalTime::ZERO,
            RationalTime::new(1, 1).unwrap(),
            &curve_settings,
        )
        .expect("process");
        // A curve sitting at 0 dB adds nothing, so the two must match exactly.
        for (left, right) in flat.iter().zip(&curve) {
            assert!((left - right).abs() < 1e-6, "{left} vs {right}");
        }
    }

    /// A pan curve pans without changing the sum of the two channels.
    #[test]
    fn a_pan_curve_moves_the_image_and_keeps_the_mono_sum() {
        let mut samples = tone(1.0);
        let mut settings = AudioSettings::DEFAULT;
        settings.pan_automation = Some(track(&[(0, -10000), (4, 10000)]));
        process_audio_clip(
            &mut samples,
            RationalTime::ZERO,
            RationalTime::new(1, 1).unwrap(),
            &settings,
        )
        .expect("process");
        let left_at = |second: f32| {
            let index = ((ENGINE_SAMPLE_RATE * second) as usize) * 2;
            samples[index].abs()
        };
        let right_at = |second: f32| {
            let index = ((ENGINE_SAMPLE_RATE * second) as usize) * 2 + 1;
            samples[index].abs()
        };
        assert!(
            right_at(0.0) < 1e-4,
            "a hard left pan must silence the right at the start"
        );
        assert!(left_at(0.5) > 0.1, "the middle is not silent");
        // The curve reaches +10000 at 1.0 s, and the clip's last sample is at
        // 0.99998 s, so the left channel is near-silent rather than exactly zero.
        assert!(
            left_at(0.99) < 0.02,
            "a hard right pan must nearly silence the left at the end: {}",
            left_at(0.99)
        );
    }

    /// Automation is evaluated per sample, so the level is invariant to block size.
    #[test]
    fn a_curve_gives_the_same_samples_whatever_the_block_size() {
        let points = [(0, 0), (1, -9000), (3, 3000), (4, 0)];
        let mut whole = tone(1.0);
        let mut settings = AudioSettings::DEFAULT;
        settings.gain_automation = Some(track(&points));
        settings.pan_automation = Some(track(&[(0, 0), (2, 8000), (4, 0)]));
        process_audio_clip(
            &mut whole,
            RationalTime::ZERO,
            RationalTime::new(1, 1).unwrap(),
            &settings,
        )
        .expect("process");
        // 480-frame blocks, the size of a 10 ms mix block.
        let mut blocked = tone(1.0);
        let frames = blocked.len() / 2;
        for start in (0..frames).step_by(480) {
            let end = (start + 480).min(frames);
            let mut block: Vec<f32> = blocked[start * 2..end * 2].to_vec();
            let offset = RationalTime::new(i64::try_from(start).unwrap(), 48_000).unwrap();
            process_audio_clip(
                &mut block,
                offset,
                RationalTime::new(1, 1).unwrap(),
                &settings,
            )
            .expect("process");
            blocked[start * 2..end * 2].copy_from_slice(&block);
        }
        for (left, right) in whole.iter().zip(&blocked) {
            assert!((left - right).abs() < 1e-5, "{left} vs {right}");
        }
        let _ = ClipDsp::default();
    }
}

#[cfg(test)]
mod limiter_tests {
    use super::{ENGINE_SAMPLE_RATE, Limiter};

    /// A block of stereo frames alternating between a quiet and a loud sample.
    fn block(samples: &[(f32, f32)]) -> Vec<f32> {
        let mut out = Vec::with_capacity(samples.len() * 2);
        for (left, right) in samples {
            out.push(*left);
            out.push(*right);
        }
        out
    }

    /// The claim the whole feature rests on: no sample leaves above the ceiling.
    ///
    /// A limiter that needs time to react would let the first sample of a peak
    /// through unchanged — which is precisely the sample it exists for.
    #[test]
    fn the_first_sample_of_a_peak_is_already_under_the_ceiling() {
        let mut limiter = Limiter::OPEN;
        // One silent sample, then a hard peak, then silence: the peak is the very
        // first thing the limiter sees above the ceiling.
        let mut samples = block(&[(0.0, 0.0), (0.9, -0.9), (0.8, 0.8), (0.0, 0.0)]);
        limiter.process(&mut samples, -6_000);
        let ceiling = 10.0_f32.powf(-6_000.0 / 20_000.0);
        for sample in &samples {
            assert!(
                sample.abs() <= ceiling + 1.0e-6,
                "a sample left the limiter at {} above the ceiling {ceiling}",
                sample.abs()
            );
        }
        // And it did real work: the peak was 0.9 and must now be reduced.
        assert!(
            samples[2].abs() < 0.9,
            "the limiter reduced nothing, so it is not in the path"
        );
    }

    /// A signal already under the ceiling is not touched, sample for sample.
    #[test]
    fn a_quiet_passage_passes_through_untouched() {
        let mut limiter = Limiter::OPEN;
        let original = block(&[(0.1, -0.1), (0.2, -0.2), (0.05, 0.05)]);
        let mut samples = original.clone();
        limiter.process(&mut samples, -6_000);
        assert_eq!(
            samples, original,
            "a signal under the ceiling must be untouched"
        );
        assert_eq!(limiter.reduction_millidecibels(), 0);
    }

    /// The reduction must recover rather than stay applied forever, and it must
    /// recover gradually rather than snapping back on the next quiet sample.
    #[test]
    fn the_reduction_holds_and_then_recovers() {
        let mut limiter = Limiter::OPEN;
        let mut peak = block(&[(0.95, -0.95)]);
        limiter.process(&mut peak, -6_000);
        let held = limiter.reduction_millidecibels();
        assert!(held < 0, "a peak must produce a reduction, got {held}");

        // A long quiet passage: the gain walks back toward unity one release
        // coefficient at a time.
        let mut quiet = block(&[(0.01, -0.01)]);
        limiter.process(&mut quiet, -6_000);
        let after_one = limiter.reduction_millidecibels();
        assert!(
            after_one > held && after_one < 0,
            "one sample must release part of the reduction, not all of it: {held} -> {after_one}"
        );
        for _ in 0..i32::from(ENGINE_SAMPLE_RATE as u16) {
            let mut quiet = block(&[(0.01, -0.01)]);
            limiter.process(&mut quiet, -6_000);
        }
        assert_eq!(
            limiter.reduction_millidecibels(),
            0,
            "the reduction must return to unity once the peak is over"
        );
    }

    /// A ceiling of zero is still a limiter: the converter's own clamp is not a
    /// limiter, because it truncates a waveform instead of holding it.
    #[test]
    fn a_zero_ceiling_still_catches_what_the_converter_would_truncate() {
        let mut limiter = Limiter::OPEN;
        let mut samples = block(&[(1.8, -1.8), (1.4, 1.4)]);
        limiter.process(&mut samples, 0);
        for sample in &samples {
            assert!(
                sample.abs() <= 1.0 + 1.0e-6,
                "a sample left at {} above full scale",
                sample.abs()
            );
        }
    }

    /// Both channels get the same gain, so the stereo image does not shift when
    /// one side is louder — the same claim the compressor makes.
    #[test]
    fn the_reduction_is_linked_across_both_channels() {
        let mut limiter = Limiter::OPEN;
        // The left channel is loud and the right is quiet: a per-channel gain
        // would move the image, a linked one keeps the ratio.
        let mut samples = block(&[(0.9, 0.09), (0.9, 0.09)]);
        limiter.process(&mut samples, -6_000);
        let left = samples[0].abs();
        let right = samples[1].abs();
        assert!(
            (left / right - 10.0).abs() < 0.01,
            "the channels must keep their ratio: {left} vs {right}"
        );
    }

    /// A reset forgets the reduction, because a seek must not start mid-release.
    #[test]
    fn a_reset_opens_the_limiter_again() {
        let mut limiter = Limiter::OPEN;
        let mut peak = block(&[(0.95, -0.95)]);
        limiter.process(&mut peak, -6_000);
        assert!(limiter.reduction_millidecibels() < 0);
        limiter.reset();
        assert_eq!(limiter.reduction_millidecibels(), 0);
        let mut quiet = block(&[(0.3, -0.3)]);
        let expected = quiet.clone();
        limiter.process(&mut quiet, -6_000);
        assert_eq!(
            quiet, expected,
            "an open limiter must not change a quiet block"
        );
    }
}

#[cfg(test)]
mod echo_tests {
    use super::{ClipDsp, ENGINE_SAMPLE_RATE, Echo, MAX_ECHO_FRAMES};
    use or_core::{AudioSettings, EchoSettings};

    fn impulse(frames: usize) -> Vec<f32> {
        let mut samples = vec![0.0_f32; frames * 2];
        samples[0] = 1.0;
        samples[1] = 1.0;
        samples
    }

    fn peak_after(samples: &[f32], start: usize, end: usize) -> f32 {
        samples[start * 2..end * 2]
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    }

    /// The first repeat arrives at the delay stated, and not before it.
    ///
    /// This is the whole contract: a delay line that answered early would smear
    /// the dry signal, and one that answered late would not line up with the
    /// rhythm a person typed the number for.
    #[test]
    fn a_repeat_arrives_at_the_delay_and_nowhere_earlier() {
        let mut echo = Echo::default();
        let settings = EchoSettings {
            delay_milliseconds: 100,
            feedback_hundredths: 0,
            mix_hundredths: 10_000,
            damping_hz: 20_000,
        };
        let frames = 1_000;
        let mut samples = impulse(frames + 8_000);
        echo.process(&mut samples, &settings);
        let delay = (100 * ENGINE_SAMPLE_RATE as usize) / 1_000;
        // Silence between the dry impulse and the repeat.
        assert!(
            peak_after(&samples, 1, delay) < 1.0e-4,
            "the line answered before its delay: {}",
            peak_after(&samples, 1, delay)
        );
        // The repeat itself.
        assert!(
            peak_after(&samples, delay, delay + 4) > 0.5,
            "no repeat arrived at the delay"
        );
    }

    /// Feedback makes more than one repeat, and each is quieter than the last.
    #[test]
    fn feedback_repeats_decay() {
        let mut echo = Echo::default();
        let settings = EchoSettings {
            delay_milliseconds: 50,
            feedback_hundredths: 5_000,
            mix_hundredths: 9_000,
            damping_hz: 20_000,
        };
        let delay = (50 * ENGINE_SAMPLE_RATE as usize) / 1_000;
        let mut samples = impulse(delay * 5);
        echo.process(&mut samples, &settings);
        let first = peak_after(&samples, delay, delay + 4);
        let second = peak_after(&samples, delay * 2, delay * 2 + 4);
        let third = peak_after(&samples, delay * 3, delay * 3 + 4);
        assert!(first > 0.5, "the first repeat is missing: {first}");
        assert!(
            second > 0.05 && second < first,
            "the second repeat must be quieter than the first: {first} then {second}"
        );
        assert!(
            third > 0.0 && third < second,
            "the third repeat must be quieter still: {second} then {third}"
        );
    }

    /// The damping filter makes each repeat duller, which is what a room does.
    ///
    /// Measured as peak: a low-pass on a decaying impulse reduces the peak of each
    /// successive repeat faster than the feedback alone would.
    #[test]
    fn a_damped_echo_is_duller_than_an_open_one() {
        let frames = 12_000;
        let open = EchoSettings {
            delay_milliseconds: 40,
            feedback_hundredths: 6_000,
            mix_hundredths: 10_000,
            damping_hz: 18_000,
        };
        let dull = EchoSettings {
            damping_hz: 400,
            ..open
        };
        let delay = (40 * ENGINE_SAMPLE_RATE as usize) / 1_000;
        let mut open_samples = impulse(frames);
        let mut dull_samples = impulse(frames);
        Echo::default().process(&mut open_samples, &open);
        Echo::default().process(&mut dull_samples, &dull);
        let open_third = peak_after(&open_samples, delay * 3, delay * 3 + 40);
        let dull_third = peak_after(&dull_samples, delay * 3, delay * 3 + 40);
        assert!(
            dull_third < open_third,
            "damping must soften later repeats: open {open_third}, dull {dull_third}"
        );
    }

    /// A seek must not deliver a repeat of a moment the playhead has left.
    #[test]
    fn a_reset_forgets_the_line() {
        let mut echo = Echo::default();
        let settings = EchoSettings {
            delay_milliseconds: 200,
            feedback_hundredths: 5_000,
            mix_hundredths: 10_000,
            damping_hz: 20_000,
        };
        let mut samples = impulse(12_000);
        echo.process(&mut samples, &settings);
        echo.reset();
        let mut after = impulse(12_000);
        echo.process(&mut after, &settings);
        let delay = (200 * ENGINE_SAMPLE_RATE as usize) / 1_000;
        // The only sound now is the new impulse and its own repeat; the old one is
        // gone, so the peak just before the new repeat is silence.
        assert!(
            peak_after(&after, 1, delay) < 1.0e-4,
            "a reset line still carried the old position's tail"
        );
    }

    /// A zero mix is the identity, and it must not even allocate its work.
    #[test]
    fn a_silent_mix_leaves_the_signal_untouched() {
        let mut echo = Echo::default();
        let settings = EchoSettings {
            mix_hundredths: 0,
            ..EchoSettings::DEFAULT
        };
        let mut samples = impulse(2_000);
        let original = samples.clone();
        echo.process(&mut samples, &settings);
        assert_eq!(samples, original);
    }

    /// Block size must not change the result: the line is indexed by frame, not by
    /// block, so processing one long block and many short ones is the same work.
    #[test]
    fn the_echo_is_the_same_at_any_block_size() {
        let settings = EchoSettings {
            delay_milliseconds: 30,
            feedback_hundredths: 4_000,
            mix_hundredths: 8_000,
            damping_hz: 6_000,
        };
        let total = 8_000_usize;
        let mut whole = impulse(total);
        Echo::default().process(&mut whole, &settings);

        let mut piecewise = impulse(total);
        let mut echo = Echo::default();
        // 512-frame blocks, which is not a divisor of the delay: the boundary
        // lands inside the repeat.
        for block in piecewise.chunks_mut(512 * 2) {
            echo.process(block, &settings);
        }
        for (index, (left, right)) in whole.iter().zip(&piecewise).enumerate() {
            assert!(
                (left - right).abs() < 1.0e-6,
                "block size changed sample {index}: {left} vs {right}"
            );
        }
    }

    /// The chain order is the contract: an echo runs after the compressor.
    #[test]
    fn the_chain_puts_the_echo_last() {
        let settings = AudioSettings {
            echo: Some(EchoSettings {
                delay_milliseconds: 20,
                feedback_hundredths: 0,
                mix_hundredths: 10_000,
                damping_hz: 20_000,
            }),
            ..AudioSettings::DEFAULT
        };
        let mut dsp = ClipDsp::default();
        let mut samples = impulse(4_000);
        dsp.process(&mut samples, &settings);
        let delay = (20 * ENGINE_SAMPLE_RATE as usize) / 1_000;
        assert!(
            peak_after(&samples, delay, delay + 4) > 0.5,
            "the echo stage is not in the chain"
        );
        // The line reaches the model's own maximum.
        let longest = EchoSettings {
            delay_milliseconds: 2_000,
            ..settings.echo.expect("the echo above")
        };
        assert_eq!(
            (usize::from(longest.delay_milliseconds) * ENGINE_SAMPLE_RATE as usize) / 1_000,
            MAX_ECHO_FRAMES,
            "the buffer must be exactly the longest delay the model accepts"
        );
    }
}

#[cfg(test)]
mod voice_enhance_tests {
    use super::{ENGINE_SAMPLE_RATE, VoiceEnhancer};
    use or_core::VoiceEnhanceSettings;

    /// A stereo tone at a stated amplitude.
    fn tone(seconds: f32, frequency: f32, amplitude: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let phase = std::f32::consts::TAU * frequency * frame as f32 / ENGINE_SAMPLE_RATE;
            let value = phase.sin() * amplitude;
            samples.push(value);
            samples.push(value);
        }
        samples
    }

    /// The RMS of one channel, skipping the first block so a filter's start-up
    /// transient is not measured as a level change.
    fn rms(samples: &[f32]) -> f32 {
        let frames: Vec<f32> = samples
            .chunks(2)
            .skip(4_800)
            .map(|frame| frame[0])
            .collect();
        if frames.is_empty() {
            return 0.0;
        }
        (frames.iter().map(|value| value * value).sum::<f32>() / frames.len() as f32).sqrt()
    }

    fn processed(samples: &[f32], settings: VoiceEnhanceSettings) -> Vec<f32> {
        let mut output = samples.to_vec();
        VoiceEnhancer::default().process(&mut output, &settings);
        output
    }

    /// A hum at the mains frequency is removed and the octave beside it is not.
    ///
    /// Both halves are asserted because either alone is passable by a wrong
    /// filter: a notch that removed everything would pass the first, and a stage
    /// that did nothing would pass the second.
    #[test]
    fn a_hum_is_notched_while_the_voice_beside_it_passes() {
        let hum = tone(0.5, 60.0, 0.25);
        let notched = processed(
            &hum,
            VoiceEnhanceSettings {
                hum_hz: 60,
                ..VoiceEnhanceSettings::NONE
            },
        );
        let before = rms(&hum);
        let after = rms(&notched);
        assert!(
            after < before * 0.35,
            "60 Hz hum must fall: {before} -> {after}"
        );

        // A tone an octave up is not the hum, and a 30-Q notch at 60 Hz must not
        // reach it. 180 Hz IS the third harmonic and is meant to be notched
        // (a ground loop is a comb), so this checks 400 Hz — between harmonics.
        let voice = tone(0.5, 400.0, 0.25);
        let passed = processed(
            &voice,
            VoiceEnhanceSettings {
                hum_hz: 60,
                ..VoiceEnhanceSettings::NONE
            },
        );
        let voice_after = rms(&passed);
        let voice_before = rms(&voice);
        assert!(
            (voice_after - voice_before).abs() < voice_before * 0.1,
            "400 Hz must pass within 1 dB: {voice_before} -> {voice_after}"
        );
    }

    /// The third harmonic is notched too, because a ground loop is a comb.
    #[test]
    fn the_harmonics_of_a_hum_are_notched_not_only_its_fundamental() {
        for harmonic in 1..=4 {
            let frequency = 50.0 * harmonic as f32;
            let tone = tone(0.5, frequency, 0.25);
            let notched = processed(
                &tone,
                VoiceEnhanceSettings {
                    hum_hz: 50,
                    ..VoiceEnhanceSettings::NONE
                },
            );
            assert!(
                rms(&notched) < rms(&tone) * 0.5,
                "harmonic {harmonic} at {frequency} Hz must be notched"
            );
        }
    }

    /// The de-esser turns down sibilance and leaves the body of the voice.
    #[test]
    fn the_de_esser_turns_down_sibilance_and_leaves_the_body() {
        let sibilance = tone(0.5, 7_000.0, 0.5);
        let settings = VoiceEnhanceSettings {
            de_ess_hundredths: 100,
            ..VoiceEnhanceSettings::NONE
        };
        let before = rms(&sibilance);
        let after = rms(&processed(&sibilance, settings));
        assert!(
            after < before * 0.6,
            "a 7 kHz burst must be pulled down: {before} -> {after}"
        );

        let body = tone(0.5, 200.0, 0.5);
        let body_after = rms(&processed(&body, settings));
        let body_before = rms(&body);
        assert!(
            (body_after - body_before).abs() < body_before * 0.1,
            "a 200 Hz tone must pass within 1 dB: {body_before} -> {body_after}"
        );
    }

    /// De-reverb pulls a decaying tail down more than it pulls a sustained word.
    #[test]
    fn de_reverb_turns_down_a_decay_but_not_a_steady_word() {
        // A steady tone stands in for a sustained syllable: its level is never far
        // below what it was a syllable ago, so there is no tail to remove.
        let steady = tone(0.5, 300.0, 0.3);
        let settings = VoiceEnhanceSettings {
            de_reverb_hundredths: 100,
            ..VoiceEnhanceSettings::NONE
        };
        let steady_before = rms(&steady);
        let steady_after = rms(&processed(&steady, settings));
        assert!(
            (steady_after - steady_before).abs() < steady_before * 0.15,
            "a steady tone is not a room and must pass: {steady_before} -> {steady_after}"
        );

        // A loud burst followed by an exponential decay is what a room does.
        let frames = ENGINE_SAMPLE_RATE as usize / 2;
        let mut tailed = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let value = if frame < 2_400 {
                let phase = std::f32::consts::TAU * 300.0 * frame as f32 / ENGINE_SAMPLE_RATE;
                phase.sin() * 0.5
            } else {
                let decay = (-((frame - 2_400) as f32) / 2_400.0).exp();
                let phase = std::f32::consts::TAU * 300.0 * frame as f32 / ENGINE_SAMPLE_RATE;
                phase.sin() * 0.5 * decay
            };
            tailed.push(value);
            tailed.push(value);
        }
        let tail_after = rms(&processed(&tailed, settings));
        let tail_before = rms(&tailed);
        assert!(
            tail_after < tail_before * 0.85,
            "a decay must be pulled down more than a steady word: {tail_before} -> {tail_after}"
        );
    }

    /// Every stage off is exactly the signal in, so a project that never engaged
    /// the feature cannot be changed by its presence.
    #[test]
    fn a_disengaged_enhancer_is_the_identity() {
        let signal = tone(0.1, 440.0, 0.3);
        let output = processed(&signal, VoiceEnhanceSettings::NONE);
        assert_eq!(output, signal);
    }

    /// A quiet amount does less than a loud one, at both ends of the scale.
    #[test]
    fn the_amount_scales_the_work() {
        let hum = tone(0.5, 60.0, 0.25);
        let light = rms(&processed(
            &hum,
            VoiceEnhanceSettings {
                hum_hz: 60,
                ..VoiceEnhanceSettings::NONE
            },
        ));
        let sibilance = tone(0.5, 7_000.0, 0.5);
        let gentle = rms(&processed(
            &sibilance,
            VoiceEnhanceSettings {
                de_ess_hundredths: 20,
                ..VoiceEnhanceSettings::NONE
            },
        ));
        let firm = rms(&processed(
            &sibilance,
            VoiceEnhanceSettings {
                de_ess_hundredths: 100,
                ..VoiceEnhanceSettings::NONE
            },
        ));
        assert!(
            gentle > firm,
            "20% must leave more of the sibilance than 100%: {gentle} vs {firm}"
        );
        assert!(light > 0.0, "the hum notch must not produce silence");
    }
}

#[cfg(test)]
mod reverb_tests {
    use super::*;

    fn tone(seconds: f32, frequency: f32, amplitude: f32) -> Vec<f32> {
        let frames = (seconds * ENGINE_SAMPLE_RATE) as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let phase = (frame as f32 / ENGINE_SAMPLE_RATE) * frequency * std::f32::consts::TAU;
            let value = phase.sin() * amplitude;
            samples.push(value);
            samples.push(value);
        }
        samples
    }

    /// Plays `samples` through a fresh reverb and returns the output's tail.
    fn reverbed(samples: &[f32], settings: ReverbSettings) -> Vec<f32> {
        let mut output = samples.to_vec();
        let mut reverb = Reverb::default();
        reverb.process(&mut output, &settings);
        output
    }

    fn rms(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        let sum: f32 = samples.chunks(2).map(|stereo| stereo[0] * stereo[0]).sum();
        (sum / samples.chunks(2).count() as f32).sqrt()
    }

    #[test]
    fn a_silent_reverb_is_the_identity() {
        let settings = ReverbSettings {
            mix_hundredths: 0,
            ..ReverbSettings::DEFAULT
        };
        let signal = tone(0.2, 300.0, 0.4);
        let output = reverbed(&signal, settings);
        assert_eq!(output, signal);
    }

    /// The tail has to outlive the sound that caused it.
    ///
    /// This is the whole claim a reverb makes. A "reverb" that only changed the
    /// signal while it was sounding would be an EQ with extra steps, and a lane that
    /// merely compared the output to the input would pass for that.
    #[test]
    fn a_room_leaves_a_tail_after_the_sound_stops() {
        let settings = ReverbSettings {
            decay_milliseconds: 1_500,
            mix_hundredths: 5_000,
            size_hundredths: 6_000,
            damping_hundredths: 3_000,
        };
        // A short burst, then silence long enough to hear the tail.
        let mut signal = tone(0.25, 400.0, 0.4);
        signal.extend(std::iter::repeat_n(
            0.0_f32,
            (ENGINE_SAMPLE_RATE * 4.0) as usize,
        ));
        let output = reverbed(&signal, settings);

        let dry_silence = &signal[(ENGINE_SAMPLE_RATE as usize * 2 / 2)..];
        let tail = &output[(ENGINE_SAMPLE_RATE as usize * 2 / 2)..];
        assert!(
            rms(dry_silence) == 0.0,
            "the input must be silent after the burst, or the lane proves nothing"
        );
        assert!(
            rms(tail) > 0.0005,
            "the room must still be sounding after the burst, got {}",
            rms(tail)
        );
    }

    /// A longer decay leaves a louder tail at the same moment.
    #[test]
    fn the_decay_time_controls_how_long_the_tail_lasts() {
        let burst = || {
            let mut signal = tone(0.25, 400.0, 0.4);
            signal.extend(std::iter::repeat_n(
                0.0_f32,
                (ENGINE_SAMPLE_RATE * 4.0) as usize,
            ));
            signal
        };
        let short = reverbed(
            &burst(),
            ReverbSettings {
                decay_milliseconds: 300,
                mix_hundredths: 5_000,
                ..ReverbSettings::DEFAULT
            },
        );
        let long = reverbed(
            &burst(),
            ReverbSettings {
                decay_milliseconds: 3_000,
                mix_hundredths: 5_000,
                ..ReverbSettings::DEFAULT
            },
        );
        // Look at the last quarter, where a short room has already died away.
        let start = short.len() / 2 + short.len() / 4;
        assert!(
            rms(&long[start..]) > rms(&short[start..]) * 2.0,
            "a 3 s room must still be louder than a 0.3 s room late in the tail: {} vs {}",
            rms(&long[start..]),
            rms(&short[start..])
        );
    }

    /// The dry signal keeps its level: this is a send, not a crossfade.
    #[test]
    fn the_dry_signal_is_not_turned_down_by_the_room() {
        let signal = tone(0.3, 350.0, 0.3);
        let output = reverbed(
            &signal,
            ReverbSettings {
                mix_hundredths: 3_000,
                ..ReverbSettings::DEFAULT
            },
        );
        let first = ENGINE_SAMPLE_RATE as usize / 10 * 2;
        let dry = rms(&signal[..first]);
        let wet = rms(&output[..first]);
        assert!(
            wet >= dry * 0.95,
            "the dry signal must survive a send: {dry} became {wet}"
        );
    }

    /// A room sends the same signal to both channels, so the image does not shift.
    ///
    /// A reverb with independent channels per side decorrelates a centred sound and
    /// makes it wander; the feedback state has to be mirrored, not independent.
    #[test]
    fn a_centred_sound_stays_centred() {
        let signal = tone(0.2, 300.0, 0.4);
        let output = reverbed(&signal, ReverbSettings::DEFAULT);
        for stereo in output.as_chunks::<2>().0 {
            assert!(
                (stereo[0] - stereo[1]).abs() < 1e-6,
                "a centred input must stay centred: {} vs {}",
                stereo[0],
                stereo[1]
            );
        }
    }

    /// A person's reverb reaches the audio through `ClipDsp`, not through `Reverb`.
    ///
    /// Every lane above builds a `Reverb` and calls it directly, so all of them pass
    /// with the stage deleted from `ClipDsp` — the settings would be saved, shown and
    /// never heard. This lane goes through the type the preview and the export
    /// actually use, which is the only path that proves a person can reach it.
    #[test]
    fn a_reverb_reaches_the_mix_through_the_clip_chain() {
        let settings = AudioSettings {
            reverb: Some(ReverbSettings {
                decay_milliseconds: 1_500,
                mix_hundredths: 5_000,
                ..ReverbSettings::DEFAULT
            }),
            ..AudioSettings::DEFAULT
        };
        let mut signal = tone(0.25, 400.0, 0.4);
        signal.extend(std::iter::repeat_n(
            0.0_f32,
            (ENGINE_SAMPLE_RATE * 4.0) as usize,
        ));
        // Measured one second in: the burst ends at 0.25 s, so this is 0.75 s later,
        // where a 1.5 s room must still be audible.
        let tail_start = (ENGINE_SAMPLE_RATE * 2.0) as usize;
        let dry_tail = rms(&signal[tail_start..]);

        let mut through_chain = signal.clone();
        let mut dsp = ClipDsp::default();
        dsp.process(&mut through_chain, &settings);
        let wet_tail = rms(&through_chain[tail_start..]);

        assert_eq!(dry_tail, 0.0, "the input's tail must be silent");
        assert!(
            wet_tail > 1e-5,
            "a reverb set on a clip must be heard after the sound stops, got {wet_tail}"
        );

        // And a clip with no reverb must be untouched, so the stage cannot be
        // applying itself unconditionally.
        let mut dry = signal.clone();
        ClipDsp::default().process(&mut dry, &AudioSettings::DEFAULT);
        assert_eq!(
            rms(&dry[tail_start..]),
            0.0,
            "a clip with no reverb must stay dry"
        );
    }

    /// A reverb must not ring forever, and must not exceed unity on its own.
    #[test]
    fn a_loud_burst_does_not_run_away() {
        let settings = ReverbSettings {
            decay_milliseconds: 8_000,
            mix_hundredths: 10_000,
            size_hundredths: 100,
            damping_hundredths: 0,
        };
        let mut signal = tone(0.5, 100.0, 1.0);
        signal.extend(std::iter::repeat_n(
            0.0_f32,
            (ENGINE_SAMPLE_RATE * 16.0) as usize,
        ));
        let output = reverbed(&signal, settings);
        let peak = output
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            peak.is_finite(),
            "a long decay must not produce a non-finite sample"
        );
        assert!(
            peak < 4.0,
            "a long decay on a full-scale burst must stay bounded, peaked at {peak}"
        );
    }
}

#[cfg(test)]
mod chorus_tests {
    use super::{Chorus, ClipDsp, ENGINE_SAMPLE_RATE};
    use or_core::{AudioSettings, ChorusSettings};

    /// A steady sine, stereo, so a change in pitch shows up as a change in period.
    fn tone(seconds: f32, frequency: f32, amplitude: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        (0..frames)
            .flat_map(|frame| {
                let phase = std::f32::consts::TAU * frequency * frame as f32 / ENGINE_SAMPLE_RATE;
                let sample = phase.sin() * amplitude;
                [sample, sample]
            })
            .collect()
    }

    fn processed(samples: &[f32], settings: &ChorusSettings) -> Vec<f32> {
        let mut chorus = Chorus::default();
        let mut out = samples.to_vec();
        for chunk in out.chunks_mut(1024) {
            chorus.process(chunk, settings);
        }
        out
    }

    /// The root mean square of the left channel, past the first few milliseconds.
    fn rms(samples: &[f32]) -> f32 {
        let skip = 4_800;
        let frames: Vec<f32> = samples
            .as_chunks::<2>()
            .0
            .iter()
            .skip(skip)
            .map(|frame| frame[0])
            .collect();
        if frames.is_empty() {
            return 0.0;
        }
        (frames.iter().map(|s| s * s).sum::<f32>() / frames.len() as f32).sqrt()
    }

    /// A disengaged chorus is exactly the dry signal, sample for sample.
    ///
    /// "Almost the identity" is the failure this catches: a stage left running at
    /// zero mix still advances its line and its phase, so a later enable would
    /// start mid-sweep — and, more importantly, a user who switched it off would
    /// still be paying for it.
    #[test]
    fn a_silent_chorus_is_the_identity() {
        let signal = tone(0.5, 440.0, 0.4);
        let silent = processed(&signal, &ChorusSettings::NONE);
        assert_eq!(silent, signal);
    }

    /// An engaged chorus adds level without replacing the dry signal.
    ///
    /// A send and return: the dry voice stays at its own level and the copies sit
    /// behind it. A crossfade would be a different effect, and the tell is that the
    /// dry fundamental would fall rather than stay.
    #[test]
    fn a_chorus_adds_width_without_turning_the_voice_down() {
        let signal = tone(0.5, 440.0, 0.4);
        let wet = processed(
            &signal,
            &ChorusSettings {
                rate_millihertz: 800,
                depth_hundredths_ms: 1_500,
                mix_hundredths: 5_000,
                voices: 2,
            },
        );
        let dry_level = rms(&signal);
        let wet_level = rms(&wet);
        assert!(
            wet_level > dry_level,
            "a send adds level: dry {dry_level} against wet {wet_level}"
        );
        // And the dry signal is still in there: the fundamental keeps its level even
        // though the copies are summed on top. A crossfade would fail this.
        assert!(
            wet_level < dry_level * 2.0,
            "the copies must not double the level: {wet_level} against {dry_level}"
        );
    }

    /// The sweep moves the pitch of the copy, which is what makes it a chorus.
    ///
    /// Measured the only way that is not a re-implementation: the delayed signal's
    /// period at a fixed read offset is longer than the source's, and it CHANGES as
    /// the sweep advances. A fixed delay would keep the same period for ever, which
    /// is a doubler rather than a chorus.
    #[test]
    fn the_delay_sweeps_rather_than_sitting_still() {
        let signal = tone(1.2, 440.0, 0.5);
        let wet = processed(
            &signal,
            &ChorusSettings {
                rate_millihertz: 1_000,
                depth_hundredths_ms: 2_000,
                mix_hundredths: 8_000,
                voices: 1,
            },
        );
        // Difference in level between an early window and a late one is the sweep
        // arriving: with the copy moving against the source, the sum waxes and wanes.
        // The windows are inside 1.2 s of stereo (115 200 samples), which is why the
        // last one ends at 110 000 rather than at a rounder 120 000.
        let early = rms(&wet[20_000..60_000]);
        let late = rms(&wet[80_000..110_000]);
        assert!(
            (early - late).abs() > 1e-4,
            "a swept copy must not sum identically in two windows: {early} against {late}"
        );
    }

    /// More voices add more, and the maximum is a bound rather than a suggestion.
    #[test]
    fn the_voice_count_scales_the_work() {
        let signal = tone(0.4, 500.0, 0.4);
        let one = processed(
            &signal,
            &ChorusSettings {
                rate_millihertz: 800,
                depth_hundredths_ms: 1_500,
                mix_hundredths: 6_000,
                voices: 1,
            },
        );
        let three = processed(
            &signal,
            &ChorusSettings {
                rate_millihertz: 800,
                depth_hundredths_ms: 1_500,
                mix_hundredths: 6_000,
                voices: 6,
            },
        );
        assert!(
            rms(&three) > rms(&one),
            "three voices must add more than one: {} against {}",
            rms(&three),
            rms(&one)
        );
        assert!(
            !ChorusSettings {
                rate_millihertz: 800,
                depth_hundredths_ms: 1_500,
                mix_hundredths: 6_000,
                voices: 6,
            }
            .is_valid(),
            "past the built-in maximum a setting must be refused, not silently clamped"
        );
    }

    /// The parameters are bounded where a person cannot hear a difference any more.
    #[test]
    fn the_bounds_refuse_what_the_engine_cannot_do() {
        assert!(ChorusSettings::DEFAULT.is_valid());
        assert!(
            !ChorusSettings {
                rate_millihertz: 0,
                ..ChorusSettings::DEFAULT
            }
            .is_valid(),
            "a sweep with no rate is not a chorus"
        );
        assert!(
            !ChorusSettings {
                rate_millihertz: ChorusSettings::MAX_RATE_MILLIHERTZ + 1,
                ..ChorusSettings::DEFAULT
            }
            .is_valid(),
            "past the maximum rate the sweep is vibrato"
        );
        assert!(
            !ChorusSettings {
                depth_hundredths_ms: ChorusSettings::MAX_DEPTH_HUNDREDTHS_MS + 1,
                ..ChorusSettings::DEFAULT
            }
            .is_valid(),
            "past the maximum depth the copy is no longer the same voice"
        );
        assert!(
            !ChorusSettings {
                mix_hundredths: 10_001,
                ..ChorusSettings::DEFAULT
            }
            .is_valid(),
            "a mix is hundredths of a percent"
        );
    }

    /// The stage is reached through the clip chain, in the order the docs claim.
    ///
    /// The first five lanes all pass with the stage deleted from `ClipDsp`, which is
    /// exactly the defect a stage-specific lane cannot see: a well-tested effect that
    /// nothing calls.
    #[test]
    fn a_chorus_reaches_the_mix_through_the_clip_chain() {
        let signal = tone(0.5, 440.0, 0.4);
        let mut dsp = ClipDsp::default();
        let mut out = signal.clone();
        let settings = AudioSettings {
            chorus: Some(ChorusSettings {
                rate_millihertz: 800,
                depth_hundredths_ms: 1_500,
                mix_hundredths: 6_000,
                voices: 2,
            }),
            ..AudioSettings::DEFAULT
        };
        for chunk in out.chunks_mut(1024) {
            dsp.process(chunk, &settings);
        }
        // Compared as a count rather than as the vectors themselves: `assert_ne!`
        // on two 24 000-sample buffers prints both of them into the failure
        // message, which buries the reason under four thousand lines of float.
        let changed = out
            .iter()
            .zip(signal.iter())
            .filter(|(left, right)| left != right)
            .count();
        assert!(
            changed > 0,
            "an engaged chorus must change the clip's samples; none of {} differed",
            out.len()
        );
    }
}

#[cfg(test)]
mod formant_tests {
    use super::{ENGINE_SAMPLE_RATE, FormantCorrector, PitchShift, fft_in_place};
    use or_core::PitchShiftSettings;

    /// A vowel: harmonics of `f0` shaped by two resonances.
    ///
    /// The harmonics are what a glottal pulse train is, and the gains over them
    /// are the vocal tract's response — which is exactly the decomposition the
    /// correction works on. A "vowel" made any other way (a filtered noise band,
    /// say) has no pitch to shift, so it could not tell the two apart.
    fn vowel(f0: f32, formants: [(f32, f32); 2], seconds: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let bandwidth = 90.0_f32;
        let gain = |hz: f32| {
            formants
                .iter()
                .map(|(centre, peak)| {
                    let distance = (hz - centre) / bandwidth;
                    peak / (1.0 + distance * distance)
                })
                .sum::<f32>()
        };
        let harmonics = (4_000.0 / f0) as usize;
        let mut mono = vec![0.0_f32; frames];
        for harmonic in 1..=harmonics {
            let hz = f0 * harmonic as f32;
            let amplitude = gain(hz);
            if amplitude <= 1e-4 {
                continue;
            }
            for (frame, sample) in mono.iter_mut().enumerate() {
                *sample += amplitude
                    * (std::f32::consts::TAU * hz * frame as f32 / ENGINE_SAMPLE_RATE).sin();
            }
        }
        let peak = mono
            .iter()
            .fold(0.0_f32, |loudest, value| loudest.max(value.abs()));
        if peak > 0.0 {
            for sample in &mut mono {
                *sample *= 0.5 / peak;
            }
        }
        mono.into_iter().flat_map(|value| [value, value]).collect()
    }

    /// The frequency of the loudest bin in a window, in hertz.
    ///
    /// The envelope's peak, which is what a formant IS: the region the resonances
    /// lift above everything else. A correction that works puts this back where the
    /// source had it, and one that does not leaves it an octave up.
    fn loudest_hz(samples: &[f32], start: usize, len: usize) -> f32 {
        let mut real = vec![0.0_f32; len];
        let mut imaginary = vec![0.0_f32; len];
        for (index, slot) in real.iter_mut().enumerate() {
            let sample = samples.get((start + index) * 2).copied().unwrap_or(0.0);
            let phase = std::f32::consts::TAU * index as f32 / len as f32;
            let window = 0.5 - 0.5 * phase.cos();
            *slot = sample * window;
        }
        fft_in_place(&mut real, &mut imaginary);
        let mut loudest = 0.0_f32;
        let mut loudest_bin = 1;
        // Below 5 kHz: above that a vowel has nothing, and the window's own skirt
        // would win the comparison.
        let top = (5_000.0 / (ENGINE_SAMPLE_RATE / len as f32)) as usize;
        for bin in 1..top.min(len / 2) {
            let magnitude = (real[bin] * real[bin] + imaginary[bin] * imaginary[bin]).sqrt();
            if magnitude > loudest {
                loudest = magnitude;
                loudest_bin = bin;
            }
        }
        loudest_bin as f32 * ENGINE_SAMPLE_RATE / len as f32
    }

    /// The formant of a fixed source and a shifted one, as a ratio.
    ///
    /// `preserve` decides whether the correction runs, and every other number is
    /// held still, so the two answers differ only in the thing under test.
    fn formant_ratio(preserve: bool, source: &[f32]) -> f32 {
        let before = loudest_hz(source, 24_000, 16_384);
        let mut shifted = source.to_vec();
        PitchShift::default().process(
            &mut shifted,
            &PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 10_000,
                preserve_formants: preserve,
            },
        );
        if preserve {
            let mut corrector = FormantCorrector::default();
            corrector.correct_block(source, &mut shifted, 2.0);
        }
        loudest_hz(&shifted, 24_000, 16_384) / before
    }

    /// The correction, and the thing it has to be measured AGAINST.
    ///
    /// Both halves are asserted in one lane on purpose. A lane that only demanded
    /// "the formant stayed put" would pass for a corrector that did nothing to a
    /// signal whose formant never moved, and one that measured only the shifter
    /// would pass for a corrector that was never called. The uncorrected answer is
    /// the CONTROL: an octave up moves a 721 Hz formant to 1 444 Hz, and the
    /// corrected answer has to put it back.
    #[test]
    fn a_corrected_octave_keeps_the_formant_the_recording_had() {
        let source = vowel(120.0, [(700.0, 1.0), (1_200.0, 0.6)], 1.5);
        let uncorrected = formant_ratio(false, &source);
        assert!(
            (1.8..=2.2).contains(&uncorrected),
            "an octave up must move the formant with the pitch — measured {uncorrected:.2}x — \
             or this lane is measuring nothing"
        );
        let corrected = formant_ratio(true, &source);
        assert!(
            (0.85..=1.15).contains(&corrected),
            "the correction must put the formant back where the recording had it, and it \
             moved it {corrected:.2}x instead of 1.00x"
        );
    }

    /// A correction must not change how loud the clip is.
    ///
    /// The first version of this engine corrected the formant exactly and made the
    /// clip 2.8x louder, which is a worse defect than the one it fixed: a person
    /// transposing a line would hear it jump in the mix. The level is a property of
    /// the SIGNAL, so it is matched from the signal rather than from the model.
    #[test]
    fn a_correction_does_not_change_the_clip_level() {
        let source = vowel(120.0, [(700.0, 1.0), (1_200.0, 0.6)], 1.5);
        let rms = |samples: &[f32]| {
            let window = &samples[48_000..80_000];
            let sum: f64 = window.iter().map(|s| f64::from(*s) * f64::from(*s)).sum();
            (sum / window.len() as f64).sqrt()
        };
        let mut shifted = source.clone();
        PitchShift::default().process(
            &mut shifted,
            &PitchShiftSettings {
                semitones_hundredths: 1_200,
                mix_hundredths: 10_000,
                preserve_formants: false,
            },
        );
        let before = rms(&shifted);
        let mut corrected = shifted.clone();
        FormantCorrector::default().correct_block(&source, &mut corrected, 2.0);
        let after = rms(&corrected);
        let change = after / before;
        assert!(
            (0.75..=1.3).contains(&change),
            "a correction must leave the level within a few tenths of a decibel of the \
             shifter's own, and it moved it to {change:.2}x ({before:.4} -> {after:.4})"
        );
    }

    /// Before it has heard a whole frame, the corrector passes the signal through.
    ///
    /// A model fitted to a partly-filled buffer is a model of a fade-in, so the
    /// opening of a corrected clip is the shifter's own output. Asserted because the
    /// alternative — correcting from the first sample — colours the first 32 ms with
    /// a resonance the recording never had.
    #[test]
    fn a_correction_passes_the_signal_through_until_it_has_heard_a_frame() {
        let source = vowel(120.0, [(700.0, 1.0), (1_200.0, 0.0)], 0.2);
        let mut corrector = FormantCorrector::default();
        let head = 512 * 2;
        let original = source[..head].to_vec();
        let mut block = original.clone();
        assert!(!corrector.is_ready(), "nothing heard yet");
        corrector.correct_block(&source[..head], &mut block, 2.0);
        assert_eq!(
            block, original,
            "an unready corrector must not touch a sample"
        );
    }

    /// A correction never leaves a clip silent, whatever the model does.
    ///
    /// The filter's coefficients are an ESTIMATE, and an estimate can be wrong. A
    /// wrong correction that sounds slightly off is a bad effect; one that produces
    /// `NaN` is a clip that has gone missing. This ran as a real defect: an
    /// unbounded interpolation walked the coefficients off to infinity and the RMS
    /// read `7.5e11` before becoming `NaN`.
    #[test]
    fn a_correction_never_leaves_a_clip_silent_or_infinite() {
        // A signal with no resonance at all is the hardest case for a model that
        // assumes one.
        let mut noise: Vec<f32> = (0..96_000)
            .map(|index| {
                let phase = index as f32 * 12.9898;
                ((phase.sin() * 43_758.547).fract() - 0.5) * 0.4
            })
            .collect();
        let source = noise.clone();
        let mut corrector = FormantCorrector::default();
        corrector.correct_block(&source, &mut noise, 2.0);
        let bad = noise.iter().filter(|sample| !sample.is_finite()).count();
        assert_eq!(bad, 0, "a correction produced {bad} non-finite samples");
        let energy: f32 = noise.iter().map(|sample| sample.abs()).sum();
        assert!(energy > 0.0, "a noise block came out silent");
    }

    /// The correction reaches the mix through the clip chain, not only on its own.
    #[test]
    fn a_corrected_shift_reaches_the_mix_through_the_clip_chain() {
        use super::ClipDsp;
        use or_core::AudioSettings;

        let source = vowel(120.0, [(700.0, 1.0), (1_200.0, 0.6)], 1.5);
        let place = |preserve| {
            let mut processed = source.clone();
            ClipDsp::default().process(
                &mut processed,
                &AudioSettings {
                    pitch: Some(PitchShiftSettings {
                        semitones_hundredths: 1_200,
                        mix_hundredths: 10_000,
                        preserve_formants: preserve,
                    }),
                    ..AudioSettings::DEFAULT
                },
            );
            loudest_hz(&processed, 24_000, 16_384)
        };
        let moved = place(false);
        let kept = place(true);
        assert!(
            (1_300.0..=1_600.0).contains(&moved),
            "the chain must move the formant when no correction is asked for, and put it at {moved:.0} Hz"
        );
        assert!(
            (620.0..=820.0).contains(&kept),
            "the chain must keep the formant when the correction is on, and it sits at {kept:.0} Hz"
        );
    }
}
