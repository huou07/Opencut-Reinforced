use crate::{
    AudioBuffer, AudioBufferError, AudioClockMessage, AudioConsumer, AudioProducer, LinearResampler,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfigRange};
use or_core::RationalRate;
use or_runtime::{CancellationToken, RenderSnapshot};
use std::error::Error;
use std::fmt;
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// The project audio pipeline always renders at this rate and channel count.
const PROJECT_SAMPLE_RATE: u32 = 48_000;
const PROJECT_CHANNELS: usize = 2;
/// Upper bound on source frames converted in one device callback.
const MAX_CALLBACK_FRAMES: usize = 32_768;
const PREFERRED_SAMPLE_RATE: u32 = 48_000;

/// CPAL output. The stream starts paused; callers can prefill the
/// returned bounded producer before starting device callbacks.
pub struct AudioDeviceOutput {
    /// Timeline seconds per second of device frames; set by the opener, which is
    /// the only code that knows what the producer is emitting.
    speed: RationalRate,
    stream: Stream,
    clock: AudioClockMessage,
    device_frames: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
    xruns: Arc<AtomicU64>,
    callback_cancellation: CancellationToken,
}

impl AudioDeviceOutput {
    pub fn open(
        snapshot: RenderSnapshot,
        capacity_frames: NonZeroUsize,
    ) -> Result<(AudioProducer, Self), AudioDeviceOutputError> {
        Self::open_at_speed(snapshot, capacity_frames, RationalRate::ONE)
    }

    /// Opens the output for a producer that emits `speed` timeline seconds per
    /// second of device frames.
    ///
    /// The speed is what the CLOCK needs in order to convert a device position
    /// into a playhead; it does not touch the stream, the resampler or the
    /// buffer, which all run on device time and do not know what the programme
    /// is doing.
    pub fn open_at_speed(
        snapshot: RenderSnapshot,
        capacity_frames: NonZeroUsize,
        speed: RationalRate,
    ) -> Result<(AudioProducer, Self), AudioDeviceOutputError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or(AudioDeviceOutputError::NoOutputDevice)?;
        let selection = select_output_configuration(&device)?;
        let device_config = selection.config;
        let stream_config = device_config.config();
        let device_rate = device_config.sample_rate();
        let device_channels = usize::from(device_config.channels());

        let clock = AudioClockMessage::new(
            NonZeroU32::new(PROJECT_SAMPLE_RATE).expect("fixed rate is nonzero"),
            snapshot,
        );
        let audio_buffer = AudioBuffer::new(
            capacity_frames,
            NonZeroUsize::new(PROJECT_CHANNELS).expect("fixed channel count is nonzero"),
        )?;
        let (producer, consumer): (AudioProducer, AudioConsumer) = audio_buffer.split(clock);
        let device_frames = Arc::new(AtomicU64::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let xruns = Arc::new(AtomicU64::new(0));
        let callback_cancellation = CancellationToken::new();
        let state = CallbackState::new(device_rate);

        let build_failed = Arc::clone(&failed);
        let build_xruns = Arc::clone(&xruns);
        let build_frames = Arc::clone(&device_frames);
        let build_cancellation = callback_cancellation.clone();
        let stream = match selection.sample_format {
            SampleFormat::F32 => build_stream::<f32>(
                &device,
                &stream_config,
                consumer,
                state,
                device_channels,
                build_cancellation,
                build_frames,
                build_failed,
                build_xruns,
            ),
            SampleFormat::I16 => build_stream::<i16>(
                &device,
                &stream_config,
                consumer,
                state,
                device_channels,
                build_cancellation,
                build_frames,
                build_failed,
                build_xruns,
            ),
            SampleFormat::U16 => build_stream::<u16>(
                &device,
                &stream_config,
                consumer,
                state,
                device_channels,
                build_cancellation,
                build_frames,
                build_failed,
                build_xruns,
            ),
            _ => return Err(AudioDeviceOutputError::NoSupportedConfiguration),
        }?;

        Ok((
            producer,
            Self {
                speed,
                stream,
                clock,
                device_frames,
                failed,
                xruns,
                callback_cancellation,
            },
        ))
    }

    pub fn start(&self) -> Result<(), AudioDeviceOutputError> {
        self.stream
            .play()
            .map_err(|error| AudioDeviceOutputError::Stream(error.to_string()))
    }

    /// The clock, with the speed this output was opened for.
    ///
    /// The speed lives on the message rather than on a field here because
    /// `AudioClockMessage` is a `Copy` value a reader takes away and converts
    /// later, and a speed that stayed behind in this struct would let a caller
    /// hold a clock that no longer agrees with the one that was opened.
    pub fn clock(&self) -> AudioClockMessage {
        self.clock
            .with_device_frames(self.device_frames.load(Ordering::Relaxed))
            .at_speed(self.speed)
    }

    /// True only when the output cannot be trusted any more.
    ///
    /// A buffer underrun or overrun is NOT such a condition: ALSA recovers from
    /// one by re-preparing and re-starting the stream, and cpal reports it through
    /// the same error callback as a fatal device loss. Latching on both made a
    /// healthy device look broken — measured on Debian, where the `default` dmix
    /// PCM raises a startup xrun within 0.13-0.6 s of every run while the callback
    /// keeps its deadline and the pointer keeps advancing. The user then saw
    /// "The audio output device stopped." while audio played. Recoverable xruns
    /// are counted by [`Self::xruns`] and surfaced as a statistic; only a stream
    /// that is genuinely gone latches here.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// How many buffer underruns/overruns the device reported and recovered from.
    ///
    /// Nonzero means the audio may have glitched, not that it stopped. A caller
    /// that wants to tell the user something should say so with this count rather
    /// than claiming the device failed.
    pub fn xruns(&self) -> u64 {
        self.xruns.load(Ordering::Relaxed)
    }
}

impl Drop for AudioDeviceOutput {
    fn drop(&mut self) {
        self.callback_cancellation.cancel();
        let _ = self.stream.pause();
    }
}

struct OutputSelection {
    config: cpal::SupportedStreamConfig,
    sample_format: SampleFormat,
}

/// Picks the device configuration that needs the least adaptation.
///
/// The historical code demanded stereo F32 at exactly 48 kHz, which excludes
/// Bluetooth headsets that expose 44.1 kHz, mono, or 16-bit output. Any
/// configuration whose sample format can be converted is accepted; the mixer
/// stays at 48 kHz stereo and the callback resamples and maps channels.
fn select_output_configuration(
    device: &cpal::Device,
) -> Result<OutputSelection, AudioDeviceOutputError> {
    let ranges: Vec<SupportedStreamConfigRange> = device
        .supported_output_configs()
        .map_err(|error| AudioDeviceOutputError::Device(error.to_string()))?
        .collect();

    let mut best: Option<(u32, OutputSelection)> = None;
    for range in ranges {
        let Some(format_rank) = sample_format_rank(range.sample_format()) else {
            continue;
        };
        let channels = range.channels();
        if channels == 0 || channels > 8 {
            continue;
        }
        let rate = preferred_rate(&range);
        let Some(config) = range.try_with_sample_rate(rate) else {
            continue;
        };
        let score = u32::from(format_rank) * 1_000
            + u32::from(channel_rank(channels)) * 100
            + u32::from(rate_rank(rate));
        if best.as_ref().is_none_or(|(current, _)| score < *current) {
            best = Some((
                score,
                OutputSelection {
                    config,
                    sample_format: range.sample_format(),
                },
            ));
        }
    }

    best.map(|(_, selection)| selection)
        .ok_or(AudioDeviceOutputError::NoSupportedConfiguration)
}

fn sample_format_rank(format: SampleFormat) -> Option<u8> {
    match format {
        SampleFormat::F32 => Some(0),
        SampleFormat::I16 => Some(1),
        SampleFormat::U16 => Some(2),
        _ => None,
    }
}

fn channel_rank(channels: u16) -> u8 {
    match channels {
        2 => 0,
        1 => 1,
        _ => 2,
    }
}

fn rate_rank(rate: u32) -> u8 {
    match rate.abs_diff(PREFERRED_SAMPLE_RATE) {
        0 => 0,
        drift if drift <= 4_800 => 1,
        _ => 2,
    }
}

/// Chooses 48 kHz when the range carries it, otherwise the range's maximum.
fn preferred_rate(range: &SupportedStreamConfigRange) -> u32 {
    let min = range.min_sample_rate();
    let max = range.max_sample_rate();
    if (min..=max).contains(&PREFERRED_SAMPLE_RATE) {
        PREFERRED_SAMPLE_RATE
    } else {
        max
    }
}

struct CallbackState {
    resampler: LinearResampler,
    scratch: Vec<f32>,
    stereo: Vec<f32>,
}

impl CallbackState {
    fn new(device_rate: u32) -> Self {
        let mut resampler = LinearResampler::new(PROJECT_SAMPLE_RATE, device_rate)
            .expect("both sample rates are nonzero");
        // The callback runs on the realtime thread. Everything it touches is
        // sized once here, from the largest block it can be handed, so a normal
        // callback allocates nothing: a resampler queue that grows and a stereo
        // scratch that resizes both mean the allocator can take a lock the
        // mixer holds, and a lock wait on that thread is a dropped buffer.
        // The resampler needs room for the input that produces a full output
        // block, which is one more frame per output frame at the worst rate
        // ratio, plus the retained overlap.
        resampler.reserve_frames(MAX_CALLBACK_FRAMES + MAX_CALLBACK_FRAMES / 2 + 2);
        Self {
            resampler,
            scratch: vec![0.0; MAX_CALLBACK_FRAMES * PROJECT_CHANNELS],
            stereo: vec![0.0; MAX_CALLBACK_FRAMES * PROJECT_CHANNELS],
        }
    }
}

/// Whether a stream error describes a glitch the backend already recovered from.
///
/// cpal reports a recovered buffer underrun/overrun through the same error
/// callback as a fatal device loss, and the ALSA backend re-prepares and restarts
/// the stream itself before returning. Treating the two the same is what made a
/// healthy dmix device report "The audio output device stopped." on Debian while
/// it kept playing. Split out as a pure function so the classification is
/// testable without an audio device.
fn is_recoverable_stream_error(kind: cpal::ErrorKind) -> bool {
    matches!(kind, cpal::ErrorKind::Xrun)
}

// The callback owns six pieces of stream wiring plus the device and config; a
// wrapper struct would only move the same values behind one more name.
#[allow(clippy::too_many_arguments)]
fn build_stream<S>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut consumer: AudioConsumer,
    mut state: CallbackState,
    device_channels: usize,
    cancellation: CancellationToken,
    device_frames: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
    xruns: Arc<AtomicU64>,
) -> Result<Stream, AudioDeviceOutputError>
where
    S: SizedSample + FromSample<f32> + Send + 'static,
{
    let callback_failed = Arc::clone(&failed);
    let error_failed = Arc::clone(&failed);
    let error_xruns = Arc::clone(&xruns);
    device
        .build_output_stream::<S, _, _>(
            *config,
            move |output: &mut [S], _| match render_block::<S>(
                &mut consumer,
                &mut state,
                device_channels,
                output,
                &cancellation,
            ) {
                Ok(frames) => device_frames.store(frames, Ordering::Relaxed),
                Err(_) => callback_failed.store(true, Ordering::Relaxed),
            },
            move |error| {
                if is_recoverable_stream_error(error.kind()) {
                    // The callback may have glitched, but cpal has already
                    // re-prepared the stream and the device is still ours.
                    error_xruns.fetch_add(1, Ordering::Relaxed);
                } else {
                    // The device went away, the host stopped, the configuration is
                    // invalid, or a backend-specific fault surfaced. Only this
                    // latches, because only this means the sound cannot come back.
                    error_failed.store(true, Ordering::Relaxed);
                }
            },
            Some(Duration::from_secs(5)),
        )
        .map_err(|error| AudioDeviceOutputError::Stream(error.to_string()))
}

fn render_block<S>(
    consumer: &mut AudioConsumer,
    state: &mut CallbackState,
    device_channels: usize,
    output: &mut [S],
    cancellation: &CancellationToken,
) -> Result<u64, crate::AudioRenderError>
where
    S: SizedSample + FromSample<f32>,
{
    let device_frames = output.len() / device_channels;
    if device_frames == 0 {
        return Ok(0);
    }

    let required = state.resampler.required_input_frames(device_frames);
    let retained = state.resampler.retained_input_frames();
    let new_frames = required.saturating_sub(retained).min(MAX_CALLBACK_FRAMES);
    let new_samples = new_frames * PROJECT_CHANNELS;
    state.scratch[..new_samples].fill(0.0);
    let report = consumer.render_into(&mut state.scratch[..new_samples], cancellation)?;
    state.resampler.push(&state.scratch, new_frames);

    // `device_frames` is bounded by the device's own period, and the buffer was
    // reserved for the largest block this driver can ask for, so this resize
    // only clears already-allocated slots.
    let needed = device_frames * PROJECT_CHANNELS;
    if state.stereo.len() < needed {
        state.stereo.resize(needed, 0.0);
    }
    state.stereo[..needed].fill(0.0);
    state
        .resampler
        .pull(&mut state.stereo[..needed], device_frames);
    write_channels(&state.stereo, device_frames, device_channels, output);
    Ok(report.clock.device_frames())
}

/// Writes stereo into the device layout: mono downmix, stereo copy, and
/// silence for any extra surround channels.
fn write_channels<S>(stereo: &[f32], frames: usize, channels: usize, output: &mut [S])
where
    S: SizedSample + FromSample<f32>,
{
    for frame in 0..frames {
        let left = stereo[frame * PROJECT_CHANNELS];
        let right = stereo[frame * PROJECT_CHANNELS + 1];
        let base = frame * channels;
        if channels == 1 {
            output[base] = S::from_sample((left + right) * 0.5);
            continue;
        }
        output[base] = S::from_sample(left);
        output[base + 1] = S::from_sample(right);
        for channel in 2..channels {
            output[base + channel] = S::from_sample(0.0);
        }
    }
}

#[derive(Debug)]
pub enum AudioDeviceOutputError {
    NoOutputDevice,
    NoSupportedConfiguration,
    Device(String),
    Stream(String),
    Buffer(AudioBufferError),
}

impl fmt::Display for AudioDeviceOutputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoOutputDevice => formatter.write_str("no default audio output device"),
            Self::NoSupportedConfiguration => formatter.write_str(
                "the default output device exposes no usable audio output configuration",
            ),
            Self::Device(message) => write!(
                formatter,
                "could not inspect audio output device: {message}"
            ),
            Self::Stream(message) => write!(
                formatter,
                "could not create or start audio output: {message}"
            ),
            Self::Buffer(error) => error.fmt(formatter),
        }
    }
}

impl Error for AudioDeviceOutputError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Buffer(error) => Some(error),
            _ => None,
        }
    }
}

impl From<AudioBufferError> for AudioDeviceOutputError {
    fn from(error: AudioBufferError) -> Self {
        Self::Buffer(error)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CallbackState, MAX_CALLBACK_FRAMES, is_recoverable_stream_error, render_block,
        write_channels,
    };
    use crate::{AudioBuffer, AudioClockMessage};
    use cpal::{ErrorKind, Sample};
    use or_core::{ProjectDocument, RationalTime};
    use or_runtime::CancellationToken;
    use or_runtime::RenderSnapshot;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::num::{NonZeroU32, NonZeroUsize};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn stereo_is_copied_and_mono_is_a_downmix() {
        let stereo = [0.8f32, 0.4];
        let mut mono = [0i16; 1];
        write_channels(&stereo, 1, 1, &mut mono);
        assert_eq!(mono, [i16::from_sample(0.6)]);
    }

    #[test]
    fn surround_layouts_fill_the_first_two_channels_and_silence_the_rest() {
        let stereo = [0.5f32, -0.5];
        let mut surround = [1f32; 4];
        write_channels(&stereo, 1, 4, &mut surround);
        assert_eq!(surround, [0.5, -0.5, 0.0, 0.0]);
    }

    /// An xrun is a glitch the backend repairs; everything else is a loss.
    ///
    /// The opposite classification is what shipped, and it produced a visible
    /// false alarm: on Debian's `default` dmix PCM a startup xrun arrives within
    /// 0.13-0.6 s of every run, the callback never misses a deadline, the pointer
    /// keeps advancing, and yet the editor told the user the device had stopped.
    #[test]
    fn only_an_xrun_counts_as_recoverable() {
        assert!(is_recoverable_stream_error(ErrorKind::Xrun));
        for kind in [
            ErrorKind::DeviceNotAvailable,
            ErrorKind::DeviceBusy,
            ErrorKind::HostUnavailable,
            ErrorKind::StreamInvalidated,
            ErrorKind::UnsupportedConfig,
            ErrorKind::UnsupportedOperation,
            ErrorKind::PermissionDenied,
            ErrorKind::ResourceExhausted,
            ErrorKind::BackendError,
        ] {
            assert!(
                !is_recoverable_stream_error(kind),
                "{kind:?} must latch the failure, not be counted as a recovered glitch"
            );
        }
    }

    /// Counts this thread's allocations so the callback can be shown to make none.
    ///
    /// The count is thread-local because the test binary runs its cases in
    /// parallel: a process-wide counter would count another test's `Vec`.
    struct CountingAllocator;

    thread_local! {
        static ALLOCATIONS: AtomicUsize = const { AtomicUsize::new(0) };
    }

    fn allocations() -> usize {
        ALLOCATIONS.with(|count| count.load(Ordering::Relaxed))
    }

    fn note_allocation() {
        let _ = ALLOCATIONS.try_with(|count| {
            count.fetch_add(1, Ordering::Relaxed);
        });
    }

    // SAFETY: every method forwards to `System` unchanged; the only addition is
    // a thread-local counter increment, which cannot observe the returned
    // pointer and is skipped if the thread's local storage is being destroyed.
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note_allocation();
            // SAFETY: `layout` is the caller's, unchanged, and this forwards
            // straight to the system allocator's own contract.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            // SAFETY: `pointer`/`layout` are the caller's, unchanged, and this
            // forwards straight to the system allocator's own contract.
            unsafe { System.dealloc(pointer, layout) }
        }

        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            note_allocation();
            // SAFETY: `pointer`/`layout`/`size` are the caller's, unchanged, and
            // this forwards straight to the system allocator's own contract.
            unsafe { System.realloc(pointer, layout, size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    fn callback_state(device_rate: u32) -> CallbackState {
        let buffer = AudioBuffer::new(
            NonZeroUsize::new(4_096).unwrap(),
            NonZeroUsize::new(2).unwrap(),
        )
        .unwrap();
        let (producer, consumer) = buffer.split(AudioClockMessage::new(
            NonZeroU32::new(device_rate).unwrap(),
            RenderSnapshot::at_time(&ProjectDocument::new("callback"), RationalTime::ZERO).unwrap(),
        ));
        drop(producer);
        drop(consumer);
        CallbackState::new(device_rate)
    }

    /// The callback runs on the realtime thread, where taking the allocator's
    /// lock can miss a device deadline. Everything it grows is sized when the
    /// stream is built, so a full-size block must not allocate.
    ///
    /// Measured before the reservation: the first callback of each block size
    /// allocated (the resampler queue grew, the stereo scratch resized), and an
    /// empty queue that refilled later grew again.
    #[test]
    fn a_full_size_callback_block_allocates_nothing() {
        for device_rate in [48_000u32, 44_100] {
            let mut state = callback_state(device_rate);
            // The first block is the one that used to grow the queue.
            for block in [256usize, 1_024, 4_096, MAX_CALLBACK_FRAMES] {
                // The measurement buffers are the test's own allocations, so
                // they are made before the counter is read; only the callee's
                // allocations are being measured.
                let mut stereo = vec![0.0f32; block * 2];
                let scratch = vec![0.0f32; block * 2];
                let before = allocations();
                state.resampler.pull(&mut stereo, block);
                let after_pull = allocations();
                assert_eq!(
                    after_pull, before,
                    "pull of {block} frames at {device_rate} Hz allocated"
                );
                state.resampler.push(&scratch, block);
                let after_push = allocations();
                assert_eq!(
                    after_push, before,
                    "push of {block} frames at {device_rate} Hz allocated"
                );
            }
        }
    }

    /// The clock counts PROGRAMME frames, whatever rate the card runs at.
    ///
    /// A 44.1 kHz device is served through `LinearResampler`, which sits
    /// downstream of the count, so the number `render_block` reports is the
    /// programme frames it pulled from the buffer — not the card's frames. The
    /// name `device_frames` says otherwise, and the unit was worth pinning: a
    /// conversion that divided by the CARD's rate would put the playhead 8 %
    /// fast on every 44.1 kHz machine while sounding perfect.
    #[test]
    fn a_resampled_device_still_counts_programme_frames() {
        const PROJECT_RATE: u32 = 48_000;
        for device_rate in [PROJECT_RATE, 44_100] {
            let buffer = AudioBuffer::new(
                NonZeroUsize::new(48_000).unwrap(),
                NonZeroUsize::new(2).unwrap(),
            )
            .unwrap();
            let project = ProjectDocument::new("clock units");
            let (mut producer, mut consumer) = buffer.split(AudioClockMessage::new(
                NonZeroU32::new(PROJECT_RATE).unwrap(),
                RenderSnapshot::at_time(&project, RationalTime::ZERO).unwrap(),
            ));
            // Half a second of programme, then read it out through the real
            // callback path at the card's own block size.
            let silence = vec![0.5_f32; PROJECT_RATE as usize / 2 * 2];
            producer
                .try_push(&silence, &CancellationToken::new())
                .expect("the ring has room for half a second");
            let mut state = CallbackState::new(device_rate);
            let mut output = vec![0.0_f32; 256 * 2];
            let mut total = 0_u64;
            for _ in 0..20 {
                total = render_block(
                    &mut consumer,
                    &mut state,
                    2,
                    &mut output,
                    &CancellationToken::new(),
                )
                .expect("a stereo callback");
            }
            assert_eq!(
                total, consumer.clock.device_frames,
                "the reported total must be the clock's own count at {device_rate} Hz"
            );
            let seconds = total as f64 / f64::from(PROJECT_RATE);
            assert!(
                (seconds - (20 * 256) as f64 / f64::from(device_rate)).abs() < 0.01,
                "at {device_rate} Hz the count of {total} programme frames must be about the \
                 card's elapsed time, not {seconds:.3} s of card frames"
            );
        }
    }

    #[test]
    fn the_resampler_queue_is_reserved_for_a_full_block() {
        let state = callback_state(44_100);
        // One input frame per output frame at worst, plus the overlap frame.
        assert!(
            state.resampler.input_capacity_frames() >= MAX_CALLBACK_FRAMES,
            "capacity {} cannot hold a {MAX_CALLBACK_FRAMES}-frame block",
            state.resampler.input_capacity_frames()
        );
        assert_eq!(state.scratch.len(), MAX_CALLBACK_FRAMES * 2);
        assert_eq!(state.stereo.len(), MAX_CALLBACK_FRAMES * 2);
    }
}
