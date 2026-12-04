//! A spectrum analyser: what frequencies a moment of programme contains.
//!
//! The meter answers "how loud", which is one number for a whole band. A spectrum
//! answers "loud *where*", which is the question behind every mixing decision a
//! meter cannot inform: a voice fighting a rumble, a hiss under the dialogue, a
//! bus that is bright because nothing tames it.
//!
//! The transform is a radix-2 Cooley–Tukey FFT written here rather than pulled in
//! as a dependency. That is a deliberate trade: 2048 points is a small, fully
//! testable amount of arithmetic, and a spectrum that decides what a person hears
//! is worth being able to read line by line. A dependency would also have to pass
//! the licence gate for a feature this small.
//!
//! The numbers are **decibels relative to a full-scale sine**, floored at
//! [`SILENCE_DB`] for the same reason the meters floor: a display of negative
//! infinity has no length.

use crate::meter::SILENCE_DB;

/// Points in one transform.
///
/// 2048 at the engine's 48 kHz is 23.4 Hz per bin and 43 ms of programme, which is
/// the usual pairing of "fine enough to see a hum" with "short enough to move".
pub const SPECTRUM_FFT_SIZE: usize = 2048;

/// How many log-spaced bands the analyser reports.
pub const SPECTRUM_BANDS: usize = 32;

/// The lowest frequency the first band covers, in hertz.
pub const SPECTRUM_LOW_HZ: f32 = 40.0;

/// The highest frequency the last band covers, in hertz.
///
/// Below Nyquist on purpose: at 48 kHz the top 8 kHz carries almost nothing a
/// person mixing dialogue acts on, and stretching the display to 24 kHz would
/// spend half its width on it.
pub const SPECTRUM_HIGH_HZ: f32 = 16_000.0;

/// Radix-2 in-place FFT, forward transform, no scaling.
///
/// Unscaled because the caller knows what it is measuring: scaling belongs to the
/// normalisation that turns a bin into an amplitude, and doing it here would hide
/// that step in a place a test can no longer see it.
pub fn fft_in_place(real: &mut [f32], imaginary: &mut [f32]) {
    let n = real.len();
    debug_assert_eq!(n, imaginary.len());
    debug_assert!(n.is_power_of_two(), "the transform needs a power of two");
    if n < 2 {
        return;
    }

    // Bit-reversal permutation: the iterative Cooley–Tukey below wants the inputs
    // in the order a recursive split would have produced.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            real.swap(i, j);
            imaginary.swap(i, j);
        }
    }

    let mut length = 2usize;
    while length <= n {
        let angle = -std::f32::consts::TAU / length as f32;
        let (step_sin, step_cos) = angle.sin_cos();
        let mut start = 0usize;
        while start < n {
            // The twiddle factors are advanced by rotation rather than recomputed
            // per butterfly: `sin_cos` in the inner loop is the slow way, and this
            // runs on the audio thread's timetable.
            let mut current_sin = 0.0_f32;
            let mut current_cos = 1.0_f32;
            for offset in 0..length / 2 {
                let even = start + offset;
                let odd = even + length / 2;
                let odd_real = real[odd] * current_cos - imaginary[odd] * current_sin;
                let odd_imaginary = real[odd] * current_sin + imaginary[odd] * current_cos;
                real[odd] = real[even] - odd_real;
                imaginary[odd] = imaginary[even] - odd_imaginary;
                real[even] += odd_real;
                imaginary[even] += odd_imaginary;
                let next_cos = current_cos * step_cos - current_sin * step_sin;
                current_sin = current_cos * step_sin + current_sin * step_cos;
                current_cos = next_cos;
            }
            start += length;
        }
        length <<= 1;
    }
}

/// A Hann window, which is what keeps a tone from smearing across the spectrum.
///
/// A rectangular window (no window at all) leaks: a sine between two bins shows up
/// in every band, and a display of that is a display of the window rather than of
/// the programme.
fn hann(size: usize) -> Vec<f32> {
    if size < 2 {
        return vec![1.0; size];
    }
    (0..size)
        .map(|index| {
            let phase = std::f32::consts::TAU * index as f32 / (size - 1) as f32;
            0.5 - 0.5 * phase.cos()
        })
        .collect()
}

/// The bands one moment of programme fills.
///
/// One instance per analyser, holding a rolling window: a spectrum of a single
/// 43 ms block would flicker at the frame rate, and what a person reads is the
/// spectrum of where the playhead is.
#[derive(Clone, Debug)]
pub struct SpectrumAnalyser {
    window: Vec<f32>,
    /// The most recent samples, newest last.
    buffer: Vec<f32>,
    /// The mono sum being accumulated into `buffer`.
    filled: usize,
    real: Vec<f32>,
    imaginary: Vec<f32>,
    /// The band edges, in bins, one pair per band.
    edges: Vec<(usize, usize)>,
    bands: Vec<f32>,
}

impl Default for SpectrumAnalyser {
    fn default() -> Self {
        Self::new()
    }
}

impl SpectrumAnalyser {
    pub fn new() -> Self {
        let window = hann(SPECTRUM_FFT_SIZE);
        let bins = SPECTRUM_FFT_SIZE / 2;
        let edges = (0..SPECTRUM_BANDS)
            .map(|band| {
                let low = band_edge_hz(band);
                let high = band_edge_hz(band + 1);
                let to_bin = |hz: f32| {
                    let bin = (hz / bin_width_hz()).round() as usize;
                    bin.clamp(1, bins - 1)
                };
                let low_bin = to_bin(low);
                let high_bin = to_bin(high).max(low_bin);
                (low_bin, high_bin)
            })
            .collect();
        Self {
            window,
            buffer: vec![0.0; SPECTRUM_FFT_SIZE],
            filled: 0,
            real: vec![0.0; SPECTRUM_FFT_SIZE],
            imaginary: vec![0.0; SPECTRUM_FFT_SIZE],
            edges,
            bands: vec![SILENCE_DB; SPECTRUM_BANDS],
        }
    }

    /// Feeds interleaved stereo samples, keeping the newest window.
    ///
    /// The channels are summed rather than analysed apart. A spectrum display of a
    /// stereo programme is conventionally its mono sum, and two side-by-side
    /// spectrums would halve the width available to read one on.
    pub fn observe(&mut self, samples: &[f32]) {
        for frame in samples.as_chunks::<2>().0 {
            let mono = (frame[0] + frame[1]) * 0.5;
            if self.filled < SPECTRUM_FFT_SIZE {
                self.buffer[self.filled] = mono;
                self.filled += 1;
            } else {
                self.buffer.copy_within(1.., 0);
                self.buffer[SPECTRUM_FFT_SIZE - 1] = mono;
            }
        }
    }

    /// How much of the window has been filled. A display draws nothing until this
    /// reaches the transform size, because a half-empty window is a spectrum of a
    /// step.
    pub const fn filled(&self) -> usize {
        self.filled
    }

    /// The transform size, for a caller that has to wait for a full window.
    pub const fn window_len(&self) -> usize {
        SPECTRUM_FFT_SIZE
    }

    /// Computes the bands for the current window.
    ///
    /// Each band reports the **loudest** bin inside it rather than the band's total
    /// energy. A total makes every low band dwarf every high one — there are far
    /// more hertz down there — and what a person looks for in a spectrum is the
    /// spike, not the integral.
    pub fn analyse(&mut self) -> &[f32] {
        let coherent_gain = self.window.iter().sum::<f32>() / SPECTRUM_FFT_SIZE as f32;
        for index in 0..SPECTRUM_FFT_SIZE {
            self.real[index] = self.buffer[index] * self.window[index];
            self.imaginary[index] = 0.0;
        }
        fft_in_place(&mut self.real, &mut self.imaginary);
        // One scaled magnitude per bin, from the positive half.
        let scale = 2.0 / (SPECTRUM_FFT_SIZE as f32 * coherent_gain.max(f32::EPSILON));
        for band in 0..SPECTRUM_BANDS {
            let (low, high) = self.edges[band];
            let mut loudest = 0.0_f32;
            for bin in low..=high {
                let magnitude = (self.real[bin] * self.real[bin]
                    + self.imaginary[bin] * self.imaginary[bin])
                    .sqrt()
                    * scale;
                if magnitude > loudest {
                    loudest = magnitude;
                }
            }
            self.bands[band] = if loudest <= 0.0 {
                SILENCE_DB
            } else {
                (20.0 * loudest.log10()).max(SILENCE_DB)
            };
        }
        &self.bands
    }

    /// The band edges in hertz, for a display's axis labels.
    pub fn band_edges_hz() -> Vec<(f32, f32)> {
        (0..SPECTRUM_BANDS)
            .map(|band| (band_edge_hz(band), band_edge_hz(band + 1)))
            .collect()
    }
}

/// The width of one bin at the engine's rate.
fn bin_width_hz() -> f32 {
    crate::ENGINE_SAMPLE_RATE / SPECTRUM_FFT_SIZE as f32
}

/// The lower edge of band `band`, log-spaced between the two limits.
fn band_edge_hz(band: usize) -> f32 {
    let ratio = band as f32 / SPECTRUM_BANDS as f32;
    SPECTRUM_LOW_HZ * (SPECTRUM_HIGH_HZ / SPECTRUM_LOW_HZ).powf(ratio)
}

#[cfg(test)]
mod spectrum_tests {
    use super::*;

    /// A sine at `frequency` hertz, `amplitude` peak, `frames` stereo frames.
    fn tone(frames: usize, frequency: f32, amplitude: f32) -> Vec<f32> {
        (0..frames)
            .flat_map(|index| {
                let phase =
                    std::f32::consts::TAU * frequency * index as f32 / crate::ENGINE_SAMPLE_RATE;
                let sample = phase.sin() * amplitude;
                [sample, sample]
            })
            .collect()
    }

    /// The band whose edges contain `frequency`, and its level.
    fn level_at(analyser: &mut SpectrumAnalyser, frequency: f32) -> f32 {
        let bands = analyser.analyse().to_vec();
        let edges = SpectrumAnalyser::band_edges_hz();
        let index = edges
            .iter()
            .position(|(low, high)| frequency >= *low && frequency < *high)
            .expect("the probe frequency must be inside the analysed range");
        bands[index]
    }

    fn analyser_hearing(samples: &[f32]) -> SpectrumAnalyser {
        let mut analyser = SpectrumAnalyser::new();
        for chunk in samples.chunks(1024) {
            analyser.observe(chunk);
        }
        analyser
    }

    /// The transform itself, before any windowing, on a known pair.
    ///
    /// A two-point transform of `(1, 0)` is `(1, 1)` in the real/imaginary sense:
    /// the DC term keeps the sum and the Nyquist term keeps the difference. If the
    /// butterfly is written the wrong way round this reports `(1, -1)` for one of
    /// them, which is why the assertion names the bin rather than the array.
    #[test]
    fn the_transform_of_a_known_pair_is_known() {
        let mut real = [1.0_f32, 0.0];
        let mut imaginary = [0.0_f32, 0.0];
        fft_in_place(&mut real, &mut imaginary);
        assert!((real[0] - 1.0).abs() < 1e-6, "DC is the sum");
        assert!((real[1] - 1.0).abs() < 1e-6, "Nyquist is the difference");
        assert!(imaginary.iter().all(|value| value.abs() < 1e-6));
    }

    /// A pure tone lands in the band that contains it and nowhere near the top.
    ///
    /// This is the whole contract in one lane: if the transform, the window or the
    /// band mapping were wrong, the tone shows up in the wrong place — and a
    /// spectrum display that puts a 1 kHz tone in the bass is worse than no
    /// display.
    #[test]
    fn a_tone_lands_in_the_band_that_contains_it() {
        let samples = tone(SPECTRUM_FFT_SIZE, 1_000.0, 0.5);
        let mut analyser = analyser_hearing(&samples);
        let at_tone = level_at(&mut analyser, 1_000.0);
        let at_top = level_at(&mut analyser, 14_000.0);
        assert!(
            at_tone > -12.0,
            "a half-scale tone must read near its own level, got {at_tone} dB"
        );
        assert!(
            at_tone > at_top + 30.0,
            "a 1 kHz tone must not appear at 14 kHz: {at_tone} vs {at_top}"
        );
    }

    /// Two tones land in two bands, so the display is not one bar in disguise.
    #[test]
    fn two_tones_are_two_peaks() {
        let low = tone(SPECTRUM_FFT_SIZE, 200.0, 0.5);
        let high = tone(SPECTRUM_FFT_SIZE, 5_000.0, 0.5);
        let mixed: Vec<f32> = low.iter().zip(high.iter()).map(|(a, b)| a + b).collect();
        let mut analyser = analyser_hearing(&mixed);
        let at_low = level_at(&mut analyser, 200.0);
        let at_high = level_at(&mut analyser, 5_000.0);
        let between = level_at(&mut analyser, 1_000.0);
        assert!(at_low > -12.0, "the low tone must be present: {at_low}");
        assert!(at_high > -12.0, "the high tone must be present: {at_high}");
        assert!(
            between < at_low - 20.0 && between < at_high - 20.0,
            "the gap between two tones must be silent, got {between}"
        );
    }

    /// A strong tone must not smear across bands it does not occupy.
    ///
    /// This is what the window is FOR. An unwindowed (rectangular) transform leaks
    /// a tone's energy into its neighbours, falling off so slowly that a loud bass
    /// note shows up as a haze across the whole display; a Hann window drops the
    /// nearest sidelobe far below that. Measured on this tree: the gap is **108 dB**
    /// with the Hann window and **43 dB** without it, so the threshold sits between
    /// them and the lane fails the moment the window is dropped.
    ///
    /// A first draft of this lane used a 40 dB threshold and stayed GREEN with the
    /// window deleted, because 43 dB is what an unwindowed transform measures at
    /// that distance — the probe was inside the leak it was supposed to be outside.
    #[test]
    fn a_loud_tone_does_not_haze_the_neighbouring_bands() {
        let samples = tone(SPECTRUM_FFT_SIZE, 300.0, 0.9);
        let mut analyser = analyser_hearing(&samples);
        let at_tone = level_at(&mut analyser, 300.0);
        let two_octaves_up = level_at(&mut analyser, 1_200.0);
        assert!(at_tone > -12.0, "the tone must be present, got {at_tone}");
        assert!(
            at_tone - two_octaves_up > 60.0,
            "a windowed transform must leave the neighbouring band far below the \
             tone: {at_tone} dB at 300 Hz against {two_octaves_up} dB at 1.2 kHz"
        );
    }

    /// A louder tone reads louder, by the amount it is louder.
    #[test]
    fn the_level_tracks_the_amplitude() {
        let loud = tone(SPECTRUM_FFT_SIZE, 800.0, 0.8);
        let quiet = tone(SPECTRUM_FFT_SIZE, 800.0, 0.08);
        let mut loud_analyser = analyser_hearing(&loud);
        let mut quiet_analyser = analyser_hearing(&quiet);
        let loud_level = level_at(&mut loud_analyser, 800.0);
        let quiet_level = level_at(&mut quiet_analyser, 800.0);
        let difference = loud_level - quiet_level;
        assert!(
            (difference - 20.0).abs() < 3.0,
            "a tenfold amplitude is 20 dB, got {difference}"
        );
    }

    /// Silence reads as the floor, not as a very small number and not as zero.
    #[test]
    fn silence_reads_as_the_floor() {
        let silence = vec![0.0_f32; SPECTRUM_FFT_SIZE * 2];
        let mut analyser = analyser_hearing(&silence);
        let bands = analyser.analyse();
        assert!(
            bands.iter().all(|level| *level == SILENCE_DB),
            "silence must read as the meter's own floor, got {bands:?}"
        );
    }

    /// A partial window is not analysed as if it were a full one.
    ///
    /// The buffer starts zeroed, so analysing half a window would report the tone
    /// at a level it does not have plus a step in the time domain — the same class
    /// of mistake the true-peak filter made before it was primed.
    #[test]
    fn a_partial_window_says_how_much_it_has() {
        let mut analyser = SpectrumAnalyser::new();
        assert_eq!(analyser.filled(), 0);
        analyser.observe(&tone(100, 1_000.0, 0.5));
        assert_eq!(analyser.filled(), 100);
        assert_eq!(analyser.window_len(), SPECTRUM_FFT_SIZE);
    }

    /// The bands cover a contiguous, increasing range with no gaps and no overlap.
    ///
    /// A display whose bands skip a range shows a hole that looks like a dead
    /// frequency, and one whose bands overlap double-counts.
    #[test]
    fn the_bands_tile_the_analysed_range() {
        let edges = SpectrumAnalyser::band_edges_hz();
        assert_eq!(edges.len(), SPECTRUM_BANDS);
        assert!((edges[0].0 - SPECTRUM_LOW_HZ).abs() < 0.01);
        assert!((edges[edges.len() - 1].1 - SPECTRUM_HIGH_HZ).abs() < 0.01);
        for pair in edges.windows(2) {
            assert!(
                (pair[0].1 - pair[1].0).abs() < 0.01,
                "bands must meet: {} then {}",
                pair[0].1,
                pair[1].0
            );
        }
        for (low, high) in edges {
            assert!(high > low, "a band must span something: {low}..{high}");
        }
    }
}
