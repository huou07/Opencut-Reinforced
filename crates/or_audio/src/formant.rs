//! Keeping a voice's formants where the recording put them.
//!
//! A transposition moves two different things. The **pitch** is the rate the
//! vocal folds open and close; the **formants** are the resonances of the throat
//! and mouth above it, and they are what makes one person's "ah" distinguishable
//! from another's at the same note. A granular or resampling shifter moves both by
//! the same ratio, because it is one operation: read the signal faster and every
//! frequency in it rises. That is the effect most people want — a raised voice
//! sounding smaller is the point — but it is wrong for the other job, where a
//! performance is transposed and has to keep sounding like the same person.
//!
//! ## What this does
//!
//! It estimates the spectral envelope TWICE with linear prediction — once from the
//! recording and once from the shifted signal — and filters by the ratio:
//!
//! ```text
//! H(z) = A_shifted(z) / A_source(z)
//! ```
//!
//! `A_source` is the all-pole model of the recording, so its poles sit on the true
//! formants. `A_shifted` is the all-pole model of what the shifter produced, so its
//! poles sit where the shift moved them. Dividing by the first and multiplying by
//! the second cancels the MOVEMENT of the envelope while leaving the harmonics
//! where the shifter put them, which is exactly "same pitch, same person".
//!
//! The second model is **estimated, not derived**. Scaling the source model's poles
//! by the shift ratio looks like the same thing and is not: a pole at `e^{jω}` moved
//! by a factor `r` radially lands at the same frequency with a wider bandwidth, not
//! at `r·ω`. Measured on a 120 Hz vowel whose first formant sits at 721 Hz, a
//! corrector fed one derived model left the octave-shifted formant at 1 444 Hz —
//! `0.00×` of the correction it was there to make.
//!
//! ## Why linear prediction rather than an STFT
//!
//! A spectral method needs an analysis hop and therefore adds latency, and latency
//! in this stage is not free: the mix control blends dry with wet, so a wet path
//! that lags combs against the dry one, and a clip rendered through it drifts
//! against its own video. An all-pole model is causal and cheap — one FIR
//! numerator and one all-pole denominator of order [`FORMANT_ORDER`] — so the
//! correction costs no delay at all. What it costs instead is precision: it is an
//! estimate, smoothed over [`FORMANT_ANALYSIS_FRAMES`], not a per-bin measurement.
//!
//! ## What it does NOT do
//!
//! It corrects the envelope, not the fine structure. A shift large enough to move
//! a formant off a harmonic will still beat differently, and a whisper — which has
//! no pitch to move — is left alone by the shifter and therefore by this. The
//! correction is a model of the source's resonances, so a source with no
//! resonances (a sine, a pure noise band) is neither helped nor harmed.

/// The all-pole order.
///
/// Twenty is four or five formants' worth of poles, which is what a voice has
/// below 5 kHz, and it is small enough that the two filters together cost forty
/// multiplies a sample. Higher orders start fitting the pitch harmonics rather
/// than the envelope, which is the opposite of the goal.
pub const FORMANT_ORDER: usize = 20;

/// How many samples each model is estimated from.
///
/// 32 ms at the engine's rate. Long enough to contain three periods of a low
/// voice — a model estimated over less than a period fits the waveform rather
/// than the envelope — and short enough to follow a moving vowel.
pub const FORMANT_ANALYSIS_FRAMES: usize = 1_536;

/// How often the models are re-estimated, in samples.
pub const FORMANT_UPDATE_FRAMES: usize = 256;

/// The corrector: a time-varying filter that keeps the source's envelope.
///
/// One instance belongs to one clip. It is fed the SOURCE signal and the SHIFTED
/// signal, in two passes over the same block, because the two models describe
/// different things and one cannot stand in for the other.
#[derive(Clone, Debug)]
pub struct FormantCorrector {
    /// The last [`FORMANT_ANALYSIS_FRAMES`] samples of the source, newest last.
    source_analysis: Vec<f32>,
    /// The same for the shifted signal.
    shifted_analysis: Vec<f32>,
    /// How many samples have been written into each buffer.
    filled: usize,
    /// How many samples since the models were last estimated.
    since_update: usize,
    /// How many samples of coefficient interpolation are left.
    ///
    /// Counted DOWN, and that is the whole point: a step applied every sample
    /// forever walks the coefficients off to infinity, and an all-pole denominator
    /// with runaway coefficients does not sound wrong — it produces NaN and the
    /// clip goes silent. The first version of this did exactly that.
    remaining: usize,
    /// The two all-pole models, `[1.0, a1, …, a_p]`.
    source: Vec<f32>,
    shifted: Vec<f32>,
    /// Where the coefficients are heading, and how far each sample moves them.
    ///
    /// Interpolated rather than replaced because a step change in filter
    /// coefficients is a click: the filter's own state belongs to the old
    /// coefficients, and it takes a few hundred samples for the two to agree.
    current_source: Vec<f32>,
    current_shifted: Vec<f32>,
    step_source: Vec<f32>,
    step_shifted: Vec<f32>,
    /// Filter state per channel: its own input and output history.
    history: [[Vec<f32>; 2]; 2],
    /// The level the correction is aiming to keep, and the level it last produced.
    ///
    /// Smoothed one-pole over the whole clip rather than restarted per hop, so the
    /// correction cannot pump: a shifter's own output level moves with the programme,
    /// and a corrector that re-levelled to each 256-sample frame would breathe.
    wanted_level: f32,
    produced_level: f32,
    /// The ratio the current models were built for, so a moved shift re-estimates.
    ratio: f32,
    /// Scratch, held rather than allocated, because this runs per sample batch.
    autocorrelation: Vec<f32>,
    window: Vec<f32>,
    frame: Vec<f32>,
}

impl Default for FormantCorrector {
    fn default() -> Self {
        Self::new()
    }
}

impl FormantCorrector {
    pub fn new() -> Self {
        let identity: Vec<f32> = std::iter::once(1.0)
            .chain(std::iter::repeat_n(0.0, FORMANT_ORDER))
            .collect();
        let window = (0..FORMANT_ANALYSIS_FRAMES)
            .map(|index| {
                let phase =
                    std::f32::consts::TAU * index as f32 / (FORMANT_ANALYSIS_FRAMES - 1) as f32;
                0.5 - 0.5 * phase.cos()
            })
            .collect();
        Self {
            source_analysis: vec![0.0; FORMANT_ANALYSIS_FRAMES],
            shifted_analysis: vec![0.0; FORMANT_ANALYSIS_FRAMES],
            filled: 0,
            since_update: 0,
            remaining: 0,
            source: identity.clone(),
            shifted: identity.clone(),
            current_source: identity.clone(),
            current_shifted: identity,
            step_source: vec![0.0; FORMANT_ORDER + 1],
            step_shifted: vec![0.0; FORMANT_ORDER + 1],
            // One slot fewer than the models: the history holds the PREVIOUS
            // samples, and the current one is passed in.
            history: [
                [vec![0.0; FORMANT_ORDER], vec![0.0; FORMANT_ORDER]],
                [vec![0.0; FORMANT_ORDER], vec![0.0; FORMANT_ORDER]],
            ],
            ratio: 1.0,
            wanted_level: 0.0,
            produced_level: 0.0,
            autocorrelation: vec![0.0; FORMANT_ORDER + 1],
            window,
            frame: vec![0.0; FORMANT_ANALYSIS_FRAMES],
        }
    }

    /// Whether the corrector has heard enough to model anything.
    ///
    /// A model fitted to a partly-filled buffer is a model of a fade-in, and
    /// applying it would colour the clip's first frames. Until this is true the
    /// corrector passes the signal through untouched, so the opening of a
    /// corrected clip is the shifter's own output — the honest limit of a
    /// correction that cannot know better yet.
    pub const fn is_ready(&self) -> bool {
        self.filled >= FORMANT_ANALYSIS_FRAMES
    }

    /// Forgets both models and the filter state, for a seek or a settings change.
    pub fn reset(&mut self) {
        self.source_analysis.fill(0.0);
        self.shifted_analysis.fill(0.0);
        self.filled = 0;
        self.since_update = 0;
        self.remaining = 0;
        for coefficients in [&mut self.source, &mut self.shifted] {
            coefficients.fill(0.0);
            coefficients[0] = 1.0;
        }
        self.current_source.clone_from(&self.source);
        self.current_shifted.clone_from(&self.shifted);
        self.step_source.fill(0.0);
        self.step_shifted.fill(0.0);
        for channel in &mut self.history {
            for history in channel {
                history.fill(0.0);
            }
        }
        self.ratio = 1.0;
        self.wanted_level = 0.0;
        self.produced_level = 0.0;
    }

    /// Feeds one block in and replaces the SHIFTED samples with corrected ones.
    ///
    /// `source` and `shifted` are the same frames before and after the transposition,
    /// and both are needed at once: the model of the recording comes from one and the
    /// model of the transposition from the other, so a design that fed them in
    /// separate passes would fit one of them to an empty buffer and cancel nothing.
    /// That is not a hypothetical — it is what the first version did, and the
    /// measurement read `0.00×` correction.
    pub fn correct_block(&mut self, source: &[f32], shifted: &mut [f32], ratio: f32) {
        for (before, after) in source
            .as_chunks::<2>()
            .0
            .iter()
            .zip(shifted.as_chunks_mut::<2>().0)
        {
            self.push(before[0], before[1], after[0], after[1]);
            self.since_update += 1;
            if self.since_update >= FORMANT_UPDATE_FRAMES {
                self.advance(ratio);
            }
            let wanted = (after[0] * after[0] + after[1] * after[1]) * 0.5;
            let mut corrected = [self.correct(0, after[0]), self.correct(1, after[1])];
            let produced = (corrected[0] * corrected[0] + corrected[1] * corrected[1]) * 0.5;
            // A one-pole average with a time constant of about 100 ms at 48 kHz. Slow
            // enough not to follow the waveform and fast enough to settle inside a
            // held vowel, which is where a person would notice the level moving.
            const SMOOTHING: f32 = 0.9998;
            self.wanted_level = SMOOTHING * self.wanted_level + (1.0 - SMOOTHING) * wanted;
            self.produced_level = SMOOTHING * self.produced_level + (1.0 - SMOOTHING) * produced;
            let level = if self.produced_level > 1e-12 {
                (self.wanted_level / self.produced_level).sqrt()
            } else {
                1.0
            };
            let level = if level.is_finite() {
                level.clamp(0.25, 4.0)
            } else {
                1.0
            };
            corrected[0] *= level;
            corrected[1] *= level;
            after[0] = corrected[0];
            after[1] = corrected[1];
        }
    }

    /// Averages one frame into both analysis buffers.
    ///
    /// The channels are summed rather than analysed apart: the envelope is a
    /// property of the voice, not of the stereo image, and two models per side
    /// would double the cost for a correction nobody could hear the difference in.
    fn push(&mut self, source_left: f32, source_right: f32, after_left: f32, after_right: f32) {
        let before = (source_left + source_right) * 0.5;
        let after = (after_left + after_right) * 0.5;
        for (buffer, sample) in [
            (&mut self.source_analysis, before),
            (&mut self.shifted_analysis, after),
        ] {
            if self.filled < FORMANT_ANALYSIS_FRAMES {
                buffer[self.filled] = sample;
            } else {
                buffer.copy_within(1.., 0);
                buffer[FORMANT_ANALYSIS_FRAMES - 1] = sample;
            }
        }
        self.filled = (self.filled + 1).min(FORMANT_ANALYSIS_FRAMES);
    }

    /// Re-estimates both models, once a hop's worth of samples has arrived.
    ///
    /// Every hop, not only when the ratio moves: the envelope belongs to the
    /// PROGRAMME rather than to the settings, so a vowel change has to be followed
    /// whether or not anybody touched a slider. The hop is what keeps the cost of
    /// two Levinson recursions off the per-sample path.
    fn advance(&mut self, ratio: f32) {
        self.since_update = 0;
        self.estimate(ratio);
    }

    /// Fits both models and heads the filter toward them.
    fn estimate(&mut self, ratio: f32) {
        if !self.is_ready() {
            return;
        }
        let source = self.model(false);
        let shifted = self.model(true);
        // Both models are replaced only when both are usable: half a correction is
        // a filter with a numerator from one signal and a denominator from another.
        let (Some((source, source_error)), Some((shifted, shifted_error))) = (source, shifted)
        else {
            return;
        };
        // The model gain is NOT applied here, and that is a decision with a
        // measurement behind it: an all-pole model says the signal's spectrum is
        // `G/|A(z)|` with `G` the square root of the prediction error, so the ratio
        // of the two envelopes would need `G_source/G_shifted` as well. Applying it
        // changed nothing a lane could see, because `match_level` below already
        // fixes the output's level from the SIGNALS — and two mechanisms doing one
        // job is a second place for the level to be wrong. The signals win: a model's
        // prediction error is the energy the model could NOT explain, not the frame's
        // energy, and it is the wrong quantity to level a clip with.
        let _ = (source_error, shifted_error);
        self.source = source;
        self.shifted = shifted;
        self.ratio = ratio;
        let span = FORMANT_UPDATE_FRAMES as f32;
        for index in 0..=FORMANT_ORDER {
            self.step_source[index] = (self.source[index] - self.current_source[index]) / span;
            self.step_shifted[index] = (self.shifted[index] - self.current_shifted[index]) / span;
        }
        self.remaining = FORMANT_UPDATE_FRAMES;
    }

    /// One all-pole model, or `None` when the frame has nothing to fit.
    fn model(&mut self, shifted: bool) -> Option<(Vec<f32>, f32)> {
        let analysis = if shifted {
            &self.shifted_analysis
        } else {
            &self.source_analysis
        };
        for ((slot, sample), window) in self.frame.iter_mut().zip(analysis).zip(&self.window) {
            *slot = sample * window;
        }
        for lag in 0..=FORMANT_ORDER {
            let mut sum = 0.0_f64;
            for index in lag..FORMANT_ANALYSIS_FRAMES {
                sum += f64::from(self.frame[index]) * f64::from(self.frame[index - lag]);
            }
            self.autocorrelation[lag] = sum as f32;
        }
        if self.autocorrelation[0] <= f32::EPSILON {
            // Silence has no envelope, and a model of nothing is the identity —
            // which corrects nothing rather than inventing a resonance.
            return None;
        }
        // A little white noise keeps the recursion away from a singular
        // autocorrelation, which a perfectly periodic frame can produce.
        self.autocorrelation[0] *= 1.0001;
        let (coefficients, error) = self.solve();
        Some((coefficients, error))
    }

    /// Levinson–Durbin: the all-pole coefficients for the autocorrelation.
    ///
    /// Stops at the first reflection coefficient that is not inside the unit
    /// circle, because that is where the model stops describing a stable filter:
    /// an under-fitted envelope is a mild correction, while an unstable one is a
    /// howl.
    fn solve(&mut self) -> (Vec<f32>, f32) {
        let mut coefficients = vec![0.0_f32; FORMANT_ORDER + 1];
        coefficients[0] = 1.0;
        let mut error = self.autocorrelation[0];
        let mut previous = [0.0_f32; FORMANT_ORDER + 1];
        for order in 1..=FORMANT_ORDER {
            // `+`, not `-`. The prediction is `x[n] ≈ -Σ a_k x[n-k]`, so the
            // numerator of the reflection term is the autocorrelation PLUS the
            // model's own prediction over the same lags. Written with a minus the
            // coefficients come out at ±1.995 instead of near zero, the recursion
            // never settles, and the filter's output grows without bound — measured
            // as an RMS of 7.5 × 10¹¹ where the source's was 0.15.
            let mut accumulator = self.autocorrelation[order];
            for (index, coefficient) in coefficients.iter().enumerate().take(order).skip(1) {
                accumulator += coefficient * self.autocorrelation[order - index];
            }
            let reflection = accumulator / error;
            if !reflection.is_finite() {
                break;
            }
            // CLAMPED, not abandoned. A reflection coefficient at or past one is not
            // a stable filter, but stopping there leaves a one-pole model of a vowel
            // — measured: `-0.9932` and nothing after it, which corrects nothing
            // because it describes no resonance. The PARCOR stability criterion says
            // any set of coefficients inside the unit circle is stable, so pulling
            // the value back to the edge keeps the model usable and the filter
            // safe. The clamp is what makes a highly periodic signal — which every
            // vowel is — fit at all.
            let reflection = reflection.clamp(-0.999, 0.999);
            previous[..=order].copy_from_slice(&coefficients[..=order]);
            for index in 1..order {
                coefficients[index] = previous[index] - reflection * previous[order - index];
            }
            coefficients[order] = -reflection;
            error *= 1.0 - reflection * reflection;
            if error <= f32::EPSILON {
                break;
            }
        }
        (coefficients, error)
    }

    /// Steps the interpolation one sample and corrects one sample.
    pub fn correct(&mut self, channel: usize, sample: f32) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            for index in 0..=FORMANT_ORDER {
                self.current_source[index] += self.step_source[index];
                self.current_shifted[index] += self.step_shifted[index];
            }
        }
        if !self.is_ready() {
            return sample;
        }
        let [inputs, outputs] = &mut self.history[channel];
        // Direct form I: `A_shifted(z) / A_source(z)`. `inputs[k]` holds
        // `x[n-1-k]` and `outputs[k]` holds `y[n-1-k]`.
        let mut output = self.current_shifted[0] * sample;
        for index in 1..=FORMANT_ORDER {
            output += self.current_shifted[index] * inputs[index - 1];
            output -= self.current_source[index] * outputs[index - 1];
        }
        if !output.is_finite() {
            // The last line of defence, and it is not theoretical: a model whose
            // coefficients went wrong once produced NaN here and left the clip
            // silent. A correction that fails must degrade to NO correction rather
            // than to silence, so the filter clears its state and passes the dry
            // sample through until the next estimate replaces the model.
            for history in [inputs, outputs] {
                history.fill(0.0);
            }
            return sample;
        }
        inputs.copy_within(..FORMANT_ORDER - 1, 1);
        inputs[0] = sample;
        outputs.copy_within(..FORMANT_ORDER - 1, 1);
        outputs[0] = output;
        output
    }
}
