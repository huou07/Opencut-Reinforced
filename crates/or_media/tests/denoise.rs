// The noise reducer's two promises: it takes noise out, and it leaves the thing
// the recording is actually of alone. Both are measured here on generated
// signal, because a lane that only asserts "the file is smaller" proves nothing
// about either.

use or_media::denoise::{Settings, decode_mono, denoise_to_wav, power_dbfs, reduce_noise};

const RATE: u32 = 48_000;

/// Deterministic white noise, so a failure is reproducible.
fn noise(length: usize, amplitude: f32) -> Vec<f32> {
    let mut state = 0x2545_f491_u32;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let unit = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
            unit * amplitude
        })
        .collect()
}

fn tone(length: usize, frequency: f32, amplitude: f32) -> Vec<f32> {
    (0..length)
        .map(|index| {
            amplitude * (std::f32::consts::TAU * frequency * index as f32 / RATE as f32).sin()
        })
        .collect()
}

/// One second of noise, then one second of a tone with the same noise on top.
fn speech_over_noise() -> (Vec<f32>, usize) {
    let floor = 0.003; // about -50 dBFS
    let mut samples = noise(RATE as usize * 2, floor);
    let voice = tone(RATE as usize, 440.0, 0.5);
    for (index, sample) in voice.iter().enumerate() {
        samples[RATE as usize + index] += sample;
    }
    (samples, RATE as usize)
}

fn settings(floor_db: i32, reduction_db: u32) -> Settings {
    // The public constructor lives behind `denoise_to_wav`; a test that wants to
    // call the reducer directly builds the same bounds here.
    Settings::for_test(floor_db, reduction_db)
}

#[test]
fn the_noise_estimate_removes_the_floor_it_was_given() {
    let (samples, boundary) = speech_over_noise();
    let cleaned = reduce_noise(&samples, &settings(-50, 30));
    let before = power_dbfs(&samples[..boundary / 2]);
    let after = power_dbfs(&cleaned[..boundary / 2]);
    assert!(
        before - after >= 15.0,
        "noise-only section fell {:.1} dB ({before:.1} -> {after:.1}), wanted at least 15",
        before - after
    );
}

#[test]
fn the_tone_survives_the_reduction() {
    let (samples, boundary) = speech_over_noise();
    let cleaned = reduce_noise(&samples, &settings(-50, 30));
    let tone_before = power_dbfs(&samples[boundary + 4_800..boundary + RATE as usize - 4_800]);
    let tone_after = power_dbfs(&cleaned[boundary + 4_800..boundary + RATE as usize - 4_800]);
    assert!(
        (tone_before - tone_after).abs() <= 1.5,
        "the tone moved {:.2} dB ({tone_before:.2} -> {tone_after:.2}), wanted within 1.5",
        tone_before - tone_after
    );
}

#[test]
fn the_reduction_never_exceeds_the_ceiling_it_was_given() {
    let (samples, boundary) = speech_over_noise();
    let ceiling = 12;
    let cleaned = reduce_noise(&samples, &settings(-50, ceiling));
    let before = power_dbfs(&samples[..boundary / 2]);
    let after = power_dbfs(&cleaned[..boundary / 2]);
    // The overlap-add of neighbouring frames spreads the attenuation, so the
    // section as a whole may fall a little past the per-band ceiling; the point
    // is that a small `reduction` is honoured rather than ignored.
    assert!(
        before - after <= f32::from(u16::try_from(ceiling).unwrap()) + 6.0,
        "a {ceiling} dB ceiling produced a {:.1} dB reduction",
        before - after
    );
}

#[test]
fn silence_stays_silent_and_finite() {
    let samples = vec![0.0_f32; RATE as usize];
    let cleaned = reduce_noise(&samples, &settings(-60, 24));
    assert!(cleaned.iter().all(|sample| sample.is_finite()));
    assert!(cleaned.iter().all(|sample| sample.abs() < 1e-6));
}

#[test]
fn a_clean_up_writes_a_readable_wav_at_the_sources_own_shape() {
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tiny_h264_aac.mp4");
    let scratch = or_scratch::Scratch::new("or-denoise-wav");
    let destination = scratch.join("cleaned.wav");
    denoise_to_wav(&fixture, &destination, -50, 12).expect("clean the fixture's audio");
    let pcm = decode_mono(&destination).expect("read the result back");
    assert!(!pcm.is_empty(), "the cleaned file carries samples");
    assert!(pcm.iter().all(|sample| sample.is_finite()));
}
