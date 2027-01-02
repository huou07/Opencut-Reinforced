//! Model-based beat/downbeat detection (Beat This! small0) and the ported
//! BananaV low-flux comparison algorithm.
//!
//! Beat This! is MIT (CPJKU / Foscarin, Schlüter and Widmer, ISMIR 2024); the
//! feature pipeline follows its documented torchaudio-compatible recipe
//! (mono 22.05 kHz, Hann STFT 1024/441, 128 Slaney mel bands 30–11000 Hz,
//! ln(1 + 1000x)). BananaV's algorithm (`bv_mixer::beats`) is GPL-3.0-or-later;
//! OR is GPL-3.0-or-later. It is kept here as an honestly attributed comparison
//! implementation, not mislabelled as Beat This! or vice-versa.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::TensorRef;
use realfft::RealFftPlanner;

pub const BEAT_THIS_RATE: u32 = 22_050;
pub const BEAT_THIS_FPS: f64 = 50.0;
const FFT: usize = 1024;
const HOP: usize = 441;
const BINS: usize = FFT / 2 + 1;
const MELS: usize = 128;
const F_MIN: f64 = 30.0;
const F_MAX: f64 = 11_000.0;
const CHUNK: usize = 1500;
const BORDER: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub time: f64,
    pub confidence: f32,
    pub downbeat: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeatDetection {
    pub beats: Vec<Beat>,
    pub tempo: Option<f64>,
    pub seconds: f64,
    pub detector: String,
}

#[derive(Debug)]
pub enum BeatError {
    ModelUnavailable(String),
    InvalidInput,
    Inference(String),
}

impl std::fmt::Display for BeatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ModelUnavailable(detail) => write!(f, "beat model unavailable: {detail}"),
            Self::InvalidInput => f.write_str("the beat detection input is invalid"),
            Self::Inference(detail) => write!(f, "beat inference failed: {detail}"),
        }
    }
}

impl std::error::Error for BeatError {}

/// A loaded model session plus whether it runs on the accelerator.
///
/// Cached per model path. `accelerated` is true only when the host adapter
/// asked for DirectML and its session could be created; an inference that
/// fails on the accelerator rebuilds the session on CPU and retries once, so
/// the recording still gets beat markers instead of an error.
struct LoadedSession {
    session: Arc<Mutex<Session>>,
    accelerated: bool,
}

fn sessions() -> &'static Mutex<HashMap<PathBuf, LoadedSession>> {
    static SESSIONS: OnceLock<Mutex<HashMap<PathBuf, LoadedSession>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The execution providers for one session, in registration order.
///
/// The installed host adapter names the preference
/// (`or_platform::host().onnx_execution_provider()`): Windows answers DirectML
/// only when the system `DirectML.dll` loads and DXGI reports a non-software
/// hardware adapter; every other host (and a Windows machine without a D3D12
/// device) answers CPU. The CPU provider is always appended so a session can
/// still be created when the accelerator cannot register.
fn providers_for(
    preference: or_platform::OnnxExecutionProvider,
) -> Vec<ort::ep::ExecutionProviderDispatch> {
    match preference {
        or_platform::OnnxExecutionProvider::Cpu => cpu_providers(),
        or_platform::OnnxExecutionProvider::DirectMl => vec![
            ort::ep::DirectML::default().build(),
            ort::ep::CPU::default().build(),
        ],
    }
}

fn cpu_providers() -> Vec<ort::ep::ExecutionProviderDispatch> {
    vec![ort::ep::CPU::default().build()]
}

fn build_session(
    path: &Path,
    providers: &[ort::ep::ExecutionProviderDispatch],
) -> Result<Session, BeatError> {
    Session::builder()
        .map_err(|error| BeatError::Inference(error.to_string()))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .unwrap_or_else(|error| error.recover())
        .with_intra_threads(2)
        .map_err(|error| BeatError::Inference(error.to_string()))?
        .with_execution_providers(providers)
        .map_err(|error| BeatError::Inference(error.to_string()))?
        .commit_from_file(path)
        .map_err(|error| BeatError::Inference(error.to_string()))
}

fn load_session(path: &Path) -> Result<LoadedSession, BeatError> {
    if let Some(existing) = sessions().lock().ok().and_then(|map| {
        map.get(path).map(|loaded| LoadedSession {
            session: Arc::clone(&loaded.session),
            accelerated: loaded.accelerated,
        })
    }) {
        return Ok(existing);
    }
    if !path.is_file() {
        return Err(BeatError::ModelUnavailable(format!(
            "{} is not installed",
            path.display()
        )));
    }
    let preference = or_platform::host().onnx_execution_provider();
    let (session, accelerated) = match build_session(path, &providers_for(preference)) {
        Ok(session) => (
            session,
            preference == or_platform::OnnxExecutionProvider::DirectMl,
        ),
        Err(error) => {
            // An accelerator session that cannot open falls back to CPU in the
            // same call: the recording still gets beat markers, just on the CPU.
            if preference == or_platform::OnnxExecutionProvider::Cpu {
                return Err(error);
            }
            (build_session(path, &cpu_providers())?, false)
        }
    };
    let loaded = LoadedSession {
        session: Arc::new(Mutex::new(session)),
        accelerated,
    };
    if let Ok(mut map) = sessions().lock() {
        map.insert(
            path.to_path_buf(),
            LoadedSession {
                session: Arc::clone(&loaded.session),
                accelerated,
            },
        );
    }
    Ok(loaded)
}

/// Drops a cached session so the next attempt rebuilds it on the CPU provider.
fn demote_to_cpu(path: &Path) -> Result<LoadedSession, BeatError> {
    let session = build_session(path, &cpu_providers())?;
    let loaded = LoadedSession {
        session: Arc::new(Mutex::new(session)),
        accelerated: false,
    };
    if let Ok(mut map) = sessions().lock() {
        map.insert(
            path.to_path_buf(),
            LoadedSession {
                session: Arc::clone(&loaded.session),
                accelerated: false,
            },
        );
    }
    Ok(loaded)
}

fn hz_to_mel(hz: f64) -> f64 {
    if hz >= 1000.0 {
        15.0 + (hz / 1000.0).ln() / (6.4_f64.ln() / 27.0)
    } else {
        3.0 * hz / 200.0
    }
}

fn mel_to_hz(mel: f64) -> f64 {
    if mel >= 15.0 {
        1000.0 * ((6.4_f64.ln() / 27.0) * (mel - 15.0)).exp()
    } else {
        200.0 * mel / 3.0
    }
}

struct Band {
    first: usize,
    weights: Vec<f64>,
}

fn bands() -> Vec<Band> {
    let lowest = hz_to_mel(F_MIN);
    let highest = hz_to_mel(F_MAX);
    let edges: Vec<f64> = (0..MELS + 2)
        .map(|index| mel_to_hz(lowest + (highest - lowest) * index as f64 / (MELS + 1) as f64))
        .collect();
    let nyquist = f64::from(BEAT_THIS_RATE) / 2.0;
    let bin_hz = |bin: usize| nyquist * bin as f64 / (BINS - 1) as f64;
    (0..MELS)
        .map(|band| {
            let (left, centre, right) = (edges[band], edges[band + 1], edges[band + 2]);
            let weight = |hz: f64| {
                let rising = (hz - left) / (centre - left);
                let falling = (right - hz) / (right - centre);
                rising.min(falling).max(0.0)
            };
            let bins: Vec<usize> = (0..BINS).filter(|&bin| weight(bin_hz(bin)) > 0.0).collect();
            match (bins.first(), bins.last()) {
                (Some(&first), Some(&last)) => Band {
                    first,
                    weights: (first..=last).map(|bin| weight(bin_hz(bin))).collect(),
                },
                _ => Band {
                    first: 0,
                    weights: Vec::new(),
                },
            }
        })
        .collect()
}

/// Log-mel spectrogram frames (row-major frames × 128) at 50 frames/s.
pub fn beat_this_log_mel(samples: &[f32]) -> Vec<f32> {
    let half = FFT / 2;
    if samples.len() <= half {
        return Vec::new();
    }
    let length = samples.len();
    let at = |index: isize| -> f64 {
        let reflected = if index < 0 {
            -index
        } else if index >= length as isize {
            2 * (length as isize - 1) - index
        } else {
            index
        };
        if reflected < 0 || reflected as usize >= length {
            0.0
        } else {
            f64::from(samples[reflected as usize])
        }
    };
    let frames = 1 + length / HOP;
    let window: Vec<f64> = (0..FFT)
        .map(|n| 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / FFT as f64).cos())
        .collect();
    let bands = bands();
    let mut planner = RealFftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(FFT);
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut magnitudes = vec![0.0_f64; BINS];
    let scale = 1.0 / (FFT as f64).sqrt();
    let mut out = Vec::with_capacity(frames * MELS);
    for frame in 0..frames {
        let start = (frame * HOP) as isize - half as isize;
        for (n, value) in input.iter_mut().enumerate() {
            *value = at(start + n as isize) * window[n];
        }
        fft.process(&mut input, &mut spectrum)
            .expect("the FFT buffers have the planned size");
        for (magnitude, bin) in magnitudes.iter_mut().zip(&spectrum) {
            *magnitude = bin.norm() * scale;
        }
        for band in &bands {
            let energy: f64 = band
                .weights
                .iter()
                .zip(&magnitudes[band.first..])
                .map(|(weight, magnitude)| weight * magnitude)
                .sum();
            out.push((1000.0 * energy).ln_1p() as f32);
        }
    }
    out
}

fn window_of(spect: &[f32], frames: usize, start: isize, chunk: usize) -> (Vec<f32>, usize) {
    let left = (-start).max(0) as usize;
    let from = start.max(0) as usize;
    let to = ((start + chunk as isize).max(0) as usize).min(frames);
    let right = ((start + chunk as isize) - frames as isize).clamp(0, BORDER as isize) as usize;
    let length = left + (to.saturating_sub(from)) + right;
    let mut window = vec![0.0_f32; length * MELS];
    if to > from {
        window[left * MELS..(left + to - from) * MELS]
            .copy_from_slice(&spect[from * MELS..to * MELS]);
    }
    (window, length)
}

fn window_starts(frames: usize, chunk: usize) -> Vec<isize> {
    let step = chunk - 2 * BORDER;
    let mut starts: Vec<isize> = (0..)
        .map(|index| index as isize * step as isize - BORDER as isize)
        .take_while(|&start| start < frames as isize - BORDER as isize)
        .collect();
    if frames > step
        && let Some(last) = starts.last_mut()
    {
        *last = frames as isize - (chunk - BORDER) as isize;
    }
    if starts.is_empty() {
        starts.push(-(BORDER as isize));
    }
    starts
}

fn listen(
    loaded: &LoadedSession,
    window: Vec<f32>,
    length: usize,
) -> Result<(Vec<f32>, Vec<f32>), BeatError> {
    let mut session = loaded
        .session
        .lock()
        .map_err(|_| BeatError::Inference("beat session lock failed".to_owned()))?;
    let input_name = session
        .inputs()
        .first()
        .map(|input| input.name().to_owned())
        .unwrap_or_else(|| "spect".to_owned());
    let input = TensorRef::from_array_view((vec![1usize, length, MELS], window.as_slice()))
        .map_err(|error| BeatError::Inference(error.to_string()))?;
    let outputs = session
        .run(ort::inputs![input_name.as_str() => input])
        .map_err(|error| BeatError::Inference(error.to_string()))?;
    if outputs.len() < 2 {
        return Err(BeatError::Inference(
            "model returned fewer than two outputs".to_owned(),
        ));
    }
    let beat = outputs.get("beat").unwrap_or(&outputs[0]);
    let downbeat = outputs.get("downbeat").unwrap_or(&outputs[1]);
    let (_, beat_data) = beat
        .try_extract_tensor::<f32>()
        .map_err(|error| BeatError::Inference(error.to_string()))?;
    let (_, down_data) = downbeat
        .try_extract_tensor::<f32>()
        .map_err(|error| BeatError::Inference(error.to_string()))?;
    if beat_data.len() != length || down_data.len() != length {
        return Err(BeatError::Inference(format!(
            "model answered {} / {} frames for a window of {length}",
            beat_data.len(),
            down_data.len()
        )));
    }
    Ok((beat_data.to_vec(), down_data.to_vec()))
}

fn peaks(logits: &[f32]) -> Vec<(f64, f32)> {
    let around = |frame: usize| {
        let low = frame.saturating_sub(3);
        let high = (frame + 3).min(logits.len() - 1);
        logits[low..=high]
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (frame, &logit) in logits.iter().enumerate() {
        if logit > 0.0 && logit == around(frame) {
            match runs.last_mut() {
                Some(run) if frame - run[run.len() - 1] <= 1 => run.push(frame),
                _ => runs.push(vec![frame]),
            }
        }
    }
    runs.into_iter()
        .map(|run| {
            let middle = run.iter().sum::<usize>() as f64 / run.len() as f64;
            let centre = run[run.len() / 2];
            let logit = logits[centre];
            let refined = if run.len() == 1 && centre > 0 && centre + 1 < logits.len() {
                let (before, after) =
                    (f64::from(logits[centre - 1]), f64::from(logits[centre + 1]));
                let curve = before - 2.0 * f64::from(logit) + after;
                if curve < 0.0 {
                    (middle + 0.5 * (before - after) / curve).clamp(middle - 0.5, middle + 0.5)
                } else {
                    middle
                }
            } else {
                middle
            };
            (refined, logit)
        })
        .collect()
}

fn sigmoid(logit: f32) -> f32 {
    1.0 / (1.0 + (-logit).exp())
}

/// Beat This! beats/downbeats on mono samples at [`BEAT_THIS_RATE`].
pub fn analyse_beat_this(model_path: &Path, samples: &[f32]) -> Result<BeatDetection, BeatError> {
    if samples.is_empty() {
        return Err(BeatError::InvalidInput);
    }
    let loaded = load_session(model_path)?;
    let seconds = samples.len() as f64 / f64::from(BEAT_THIS_RATE);
    let spect = beat_this_log_mel(samples);
    let frames = spect.len() / MELS;
    if frames < 2 * BORDER + 2 {
        return Ok(BeatDetection {
            seconds,
            detector: "beat-this-small0".to_owned(),
            ..BeatDetection::default()
        });
    }
    let starts = window_starts(frames, CHUNK);
    let mut current = loaded;
    let mut listened: Vec<Option<(Vec<f32>, Vec<f32>)>> = vec![None; starts.len()];
    for (index, &start) in starts.iter().enumerate() {
        let (window, length) = window_of(&spect, frames, start, CHUNK);
        match listen(&current, window.clone(), length) {
            Ok(listened_window) => listened[index] = Some(listened_window),
            Err(error) if current.accelerated => {
                // The accelerator failed mid-inference (a driver reset, a lost
                // device, a shape DirectML rejects): rebuild on the CPU
                // provider and retry this window, and keep CPU for the rest
                // of the recording.
                let cpu = demote_to_cpu(model_path)?;
                let retried = listen(&cpu, window, length).map_err(|_| error)?;
                listened[index] = Some(retried);
                current = cpu;
            }
            Err(error) => return Err(error),
        }
    }
    let mut beat_act = vec![f32::NAN; frames];
    let mut down_act = vec![f32::NAN; frames];
    for (&start, window) in starts.iter().zip(listened) {
        let (up, down) = window.ok_or_else(|| BeatError::Inference("window missing".to_owned()))?;
        for offset in BORDER..up.len().saturating_sub(BORDER) {
            let frame = start + offset as isize;
            if frame < 0 || frame as usize >= frames {
                continue;
            }
            let frame = frame as usize;
            if beat_act[frame].is_nan() {
                beat_act[frame] = up[offset];
                down_act[frame] = down[offset];
            }
        }
    }
    for value in beat_act.iter_mut().chain(down_act.iter_mut()) {
        if value.is_nan() {
            *value = -1000.0;
        }
    }
    let mut beats: Vec<Beat> = peaks(&beat_act)
        .into_iter()
        .map(|(frame, logit)| Beat {
            time: frame / BEAT_THIS_FPS,
            confidence: sigmoid(logit),
            downbeat: false,
        })
        .collect();
    if !beats.is_empty() {
        for (frame, _) in peaks(&down_act) {
            let time = frame / BEAT_THIS_FPS;
            if let Some((index, _)) = beats
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (a.time - time).abs().total_cmp(&(b.time - time).abs()))
            {
                beats[index].downbeat = true;
            }
        }
    }
    let mut gaps: Vec<f64> = beats
        .windows(2)
        .map(|pair| pair[1].time - pair[0].time)
        .collect();
    gaps.sort_by(f64::total_cmp);
    let tempo = gaps
        .get(gaps.len() / 2)
        .filter(|gap| **gap > 0.0)
        .map(|gap| 60.0 / gap);
    Ok(BeatDetection {
        beats,
        tempo,
        seconds,
        detector: "beat-this-small0".to_owned(),
    })
}

// ── BananaV comparison algorithm (port of bv_mixer::beats) ───────────────

const BV_HOPS_PER_SECOND: f64 = 100.0;
const BV_LOW_RATE: f64 = 4000.0;
const BV_WINDOW: usize = 256;
const BV_TOP_HZ: f64 = 500.0;
const BV_CUT_HZ: f64 = 800.0;

#[derive(Clone, Copy, Debug)]
struct LowPass {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl LowPass {
    fn new(cut: f64, rate: f64) -> Self {
        let w = std::f64::consts::TAU * (cut / rate).min(0.45);
        let alpha = w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b: [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }
    fn run(&mut self, v: f64) -> f64 {
        let y = self.b[0] * v + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [v, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// Port of BananaV's low-end flux analysis (GPL-3.0-or-later, attribution kept).
pub fn analyse_bananav(samples: &[f32], rate: u32, sensitivity: f64) -> BeatDetection {
    let rate_f = f64::from(rate.max(1));
    let step = (rate_f / BV_LOW_RATE).max(1.0);
    let low_rate = rate_f / step;
    let mut filter = LowPass::new(BV_CUT_HZ, rate_f);
    let mut low = Vec::new();
    let (mut taken, mut next, mut sum, mut count) = (0.0, step, 0.0, 0u32);
    for &sample in samples {
        sum += filter.run(f64::from(sample));
        count += 1;
        taken += 1.0;
        if taken >= next {
            low.push((sum / f64::from(count)) as f32);
            sum = 0.0;
            count = 0;
            next += step;
        }
    }
    // Flux: 100 values/s from 256-sample Hann windows up to 500 Hz.
    let hop = low_rate / BV_HOPS_PER_SECOND;
    let frames = (low.len() as f64 / hop).floor() as usize;
    let window: Vec<f64> = (0..BV_WINDOW)
        .map(|k| {
            let t = (k as f64 + 0.5) / BV_WINDOW as f64;
            0.5 - 0.5 * (std::f64::consts::TAU * t).cos()
        })
        .collect();
    let bins =
        ((BV_TOP_HZ / (low_rate / BV_WINDOW as f64)).round() as usize).clamp(1, BV_WINDOW / 2);
    let mut planner = RealFftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(BV_WINDOW);
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut prev = vec![0.0f64; bins + 1];
    let mut flux = Vec::with_capacity(frames);
    for i in 0..frames {
        let start = (i as f64 * hop).round() as i64 - (BV_WINDOW / 2) as i64;
        for (k, value) in input.iter_mut().enumerate() {
            let at = start + k as i64;
            let v = usize::try_from(at)
                .ok()
                .and_then(|j| low.get(j))
                .copied()
                .unwrap_or(0.0);
            *value = f64::from(v) * window[k];
        }
        fft.process(&mut input, &mut spectrum)
            .expect("the FFT buffers have the planned size");
        let mut f = 0.0;
        for b in 1..=bins {
            let m = (spectrum[b].norm() * 10.0).ln_1p();
            if i > 0 {
                f += (m - prev[b]).max(0.0);
            }
            prev[b] = m;
        }
        flux.push(f as f32);
    }
    // Peaks with strength relative to ±0.75 s of flux.
    let n = flux.len();
    let mut sums = vec![0.0f64; n + 1];
    let mut squares = vec![0.0f64; n + 1];
    for (i, &v) in flux.iter().enumerate() {
        sums[i + 1] = sums[i] + f64::from(v);
        squares[i + 1] = squares[i] + f64::from(v) * f64::from(v);
    }
    let mut candidates: Vec<Beat> = Vec::new();
    for i in 0..n {
        let v = flux[i];
        let (a, b) = (i.saturating_sub(5), (i + 6).min(n));
        let highest = (a..b).all(|j| flux[j] < v || (flux[j] == v && j >= i));
        if !highest || v <= 0.0 {
            continue;
        }
        let (a, b) = (i.saturating_sub(75), (i + 76).min(n));
        let k = (b - a) as f64;
        let mean = (sums[b] - sums[a]) / k;
        let spread = ((squares[b] - squares[a]) / k - mean * mean)
            .max(0.0)
            .sqrt();
        let strength = ((f64::from(v) - mean) / spread.max(1e-9)) as f32;
        if strength <= 0.0 {
            continue;
        }
        let beat = Beat {
            time: i as f64 / BV_HOPS_PER_SECOND,
            confidence: strength,
            downbeat: false,
        };
        match candidates.last_mut() {
            Some(last) if (beat.time - last.time) * BV_HOPS_PER_SECOND < 10.0 => {
                if beat.confidence > last.confidence {
                    *last = beat;
                }
            }
            _ => candidates.push(beat),
        }
    }
    let threshold = (0.5 + 0.045 * sensitivity.clamp(0.0, 100.0)) as f32;
    let beats: Vec<Beat> = candidates
        .into_iter()
        .filter(|beat| beat.confidence >= threshold)
        .map(|beat| Beat {
            confidence: (beat.confidence / 10.0).clamp(0.0, 1.0),
            ..beat
        })
        .collect();
    let tempo = bananav_tempo(&flux);
    BeatDetection {
        beats,
        tempo,
        seconds: samples.len() as f64 / rate_f,
        detector: "bananav-low-flux".to_owned(),
    }
}

fn bananav_tempo(flux: &[f32]) -> Option<f64> {
    let n = flux.len();
    if (n as f64) < 8.0 * BV_HOPS_PER_SECOND {
        return None;
    }
    let half = (BV_HOPS_PER_SECOND / 2.0) as usize;
    let mut sums = vec![0.0f64; n + 1];
    for (i, &v) in flux.iter().enumerate() {
        sums[i + 1] = sums[i] + f64::from(v);
    }
    let x: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
            (f64::from(flux[i]) - (sums[b] - sums[a]) / (b - a) as f64).max(0.0)
        })
        .collect();
    let r = |lag: usize| -> f64 {
        if lag >= n {
            return 0.0;
        }
        let s: f64 = x[..n - lag].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum();
        s / (n - lag) as f64
    };
    let r0 = r(0);
    if r0 <= 0.0 {
        return None;
    }
    let bpm = |lag: f64| 60.0 * BV_HOPS_PER_SECOND / lag;
    let weight = |lag: f64| {
        let o = (bpm(lag) / 120.0).log2() / 0.9;
        (-0.5 * o * o).exp()
    };
    let lo = (60.0 * BV_HOPS_PER_SECOND / 200.0).floor() as usize;
    let hi = (60.0 * BV_HOPS_PER_SECOND / 60.0).ceil() as usize;
    let (best, _) = (lo..=hi)
        .map(|lag| {
            let score = weight(lag as f64) * (r(lag) + 0.5 * r(2 * lag)) / r0;
            (lag, score)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    if r(best) / r0 < 0.05 {
        return None;
    }
    let peak = |lag: usize| -> f64 {
        let (a, b, c) = (r(lag - 1), r(lag), r(lag + 1));
        let d = a - 2.0 * b + c;
        if d.abs() < 1e-12 {
            lag as f64
        } else {
            lag as f64 + (0.5 * (a - c) / d).clamp(-0.5, 0.5)
        }
    };
    let rough = peak(best);
    let times = ((n / 4) as f64 / rough).floor().clamp(1.0, 8.0) as usize;
    let lag = if times > 1 {
        let around = (rough * times as f64).round() as usize;
        let top = (around.saturating_sub(3).max(1)..=around + 3)
            .max_by(|&a, &b| r(a).total_cmp(&r(b)))
            .unwrap_or(around);
        peak(top) / times as f64
    } else {
        rough
    };
    Some(bpm(lag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mel_bands_match_torchaudio_weight_total() {
        let bands = bands();
        assert_eq!(bands.len(), MELS);
        let total: f64 = bands.iter().flat_map(|band| &band.weights).sum();
        assert!((total - 502.2056).abs() < 1e-3, "{total}");
    }

    #[test]
    fn bananav_algorithm_finds_tempo_on_click_track() {
        let rate = 44_100u32;
        let mut samples = vec![0.0f32; rate as usize * 12];
        for beat in 0..20 {
            let at = (beat as f64 * 0.5 * f64::from(rate)) as usize;
            for i in 0..2000 {
                if at + i < samples.len() {
                    let t = i as f64 / f64::from(rate);
                    samples[at + i] +=
                        ((std::f64::consts::TAU * 80.0 * t).sin() * (-t * 25.0).exp()) as f32;
                }
            }
        }
        let result = analyse_bananav(&samples, rate, 50.0);
        let tempo = result.tempo.expect("tempo");
        assert!((tempo - 120.0).abs() < 1.0, "{tempo}");
        assert!(result.beats.len() >= 15);
    }

    #[test]
    fn the_cpu_preference_registers_only_the_cpu_provider() {
        let providers = providers_for(or_platform::OnnxExecutionProvider::Cpu);
        assert_eq!(providers.len(), 1);
        assert!(providers[0].downcast_ref::<ort::ep::CPU>().is_some());
    }

    #[test]
    fn the_directml_preference_lists_directml_then_cpu_so_cpu_can_still_register() {
        // The CPU provider is always appended: a machine without a D3D12
        // device must still create a session, never fail.
        let providers = providers_for(or_platform::OnnxExecutionProvider::DirectMl);
        assert_eq!(providers.len(), 2);
        assert!(providers[0].downcast_ref::<ort::ep::DirectML>().is_some());
        assert!(providers[1].downcast_ref::<ort::ep::CPU>().is_some());
    }

    #[test]
    fn a_directml_session_falls_back_to_cpu_when_the_provider_cannot_register() {
        // Exercise the CPU fallback against a real beat model when one is
        // installed on this host (Linux/macOS `ort` has no DirectML API; a
        // Windows machine without a device answers CPU from the probe and the
        // session still opens with the CPU provider appended).
        let model = std::env::var_os("OR_BEAT_MODEL_FOR_TESTS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                or_platform::host()
                    .app_data_root()
                    .map(|root| root.join("Models").join("16-beat-this-small0-3-1.0.model"))
                    .unwrap_or_default()
            });
        if !model.is_file() {
            return;
        }
        let providers = providers_for(or_platform::OnnxExecutionProvider::DirectMl);
        let session = build_session(&model, &providers)
            .expect("a session with DirectML first and CPU appended must still open");
        assert!(!session.inputs().is_empty());
    }
}
