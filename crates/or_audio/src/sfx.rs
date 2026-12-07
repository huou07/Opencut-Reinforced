//! The sound effects OR generates, as bytes.
//!
//! A sound effect is a **punctuation mark**: a tick under a cut, a whoosh through
//! a wipe, a thump under a logo. There are seven shapes, and none of them is a
//! recording — every one is synthesised from a shape description here, which is
//! why the product can ship an audio library without bundling a single audio file
//! and why nothing in it needs a licence from a third party.
//!
//! Two properties matter more than the sound design:
//!
//! * **Determinism.** The noise is a fixed-seed xorshift32 and every other term is
//!   arithmetic on the sample index, so the same shape produces the same bytes on
//!   macOS, Linux, Windows and Android. That is what lets the catalogue record a
//!   SHA-256 for an asset that is never stored: the hash is a fact about the
//!   renderer, not a placeholder. [`render_wav`] is checked against the catalogue's
//!   recorded hashes in this module's tests, so an edit to a shape that changes a
//!   byte fails the build rather than silently invalidating a hash a project may
//!   already have recorded.
//! * **Headroom.** Each shape has its own peak, and every sample is clamped below
//!   full scale ([`CEILING`] is −1 dBFS), so an effect can sit under a music bed
//!   without the sum clipping.

use sha2::{Digest, Sha256};

/// The sample rate every effect is written at.
///
/// The engine's own rate, so an imported effect needs no resampling to sit beside
/// the timeline's audio.
pub const SAMPLE_RATE: u32 = 48_000;

/// The loudest sample any shape may reach: −1 dBFS.
///
/// A guard rail rather than a target: a shape whose own envelope overshoots would
/// otherwise clip, and a clipped effect is audibly broken.
pub const CEILING: f64 = 0.891;

/// The shape a generated sound follows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SfxShape {
    /// A very short high blip.
    Tick,
    /// A dry transient.
    Click,
    /// A small pitch drop.
    Pop,
    /// Noise sweeping past, through a moving low-pass.
    Whoosh,
    /// A rising tone with air under it.
    Riser,
    /// A low thump with a noise crack.
    Impact,
    /// Two soft tones together.
    Chime,
}

/// One effect the product can generate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SfxSpec {
    /// The catalogue id, so a sound is named the same way everywhere.
    ///
    /// The label, the summary and the tags a person reads live in
    /// `or_core::asset_catalog` and are NOT repeated here. They were, for all seven
    /// effects, and the two copies were identical — which meant an edit to one
    /// left the library describing a sound the renderer no longer made. This
    /// struct answers only what the renderer needs: which shape, how long.
    pub id: &'static str,
    pub shape: SfxShape,
    pub duration_milliseconds: u32,
}

/// Every effect this build generates, in the order the library shows them.
///
/// Durations are short on purpose: a long effect is music, which belongs in the
/// music generator rather than here.
pub const SFX_SOUNDS: &[SfxSpec] = &[
    SfxSpec {
        id: "or-sfx-tick",
        shape: SfxShape::Tick,
        duration_milliseconds: 60,
    },
    SfxSpec {
        id: "or-sfx-click",
        shape: SfxShape::Click,
        duration_milliseconds: 40,
    },
    SfxSpec {
        id: "or-sfx-pop",
        shape: SfxShape::Pop,
        duration_milliseconds: 140,
    },
    SfxSpec {
        id: "or-sfx-whoosh",
        shape: SfxShape::Whoosh,
        duration_milliseconds: 700,
    },
    SfxSpec {
        id: "or-sfx-riser",
        shape: SfxShape::Riser,
        duration_milliseconds: 1_400,
    },
    SfxSpec {
        id: "or-sfx-impact",
        shape: SfxShape::Impact,
        duration_milliseconds: 500,
    },
    SfxSpec {
        id: "or-sfx-chime",
        shape: SfxShape::Chime,
        duration_milliseconds: 1_000,
    },
];

/// The effect with [id], or `None` when this build does not generate it.
pub fn sfx_spec(id: &str) -> Option<&'static SfxSpec> {
    SFX_SOUNDS.iter().find(|spec| spec.id == id)
}

/// Renders [spec] as a complete 16-bit mono PCM WAV file.
///
/// A real container, not raw samples: any importer reads it, and the media
/// pipeline probes it like any other source file, so an effect reaches a timeline
/// through the ordinary import path rather than a special case.
pub fn render_wav(spec: &SfxSpec) -> Vec<u8> {
    let samples = render_samples(spec, SAMPLE_RATE);
    let data_length = samples.len() as u32 * 2;
    let mut out = vec![0u8; 44 + data_length as usize];
    out[0..4].copy_from_slice(b"RIFF");
    out[4..8].copy_from_slice(&(36 + data_length).to_le_bytes());
    out[8..12].copy_from_slice(b"WAVE");
    out[12..16].copy_from_slice(b"fmt ");
    out[16..20].copy_from_slice(&16u32.to_le_bytes()); // PCM header size
    out[20..22].copy_from_slice(&1u16.to_le_bytes()); // format: PCM
    out[22..24].copy_from_slice(&1u16.to_le_bytes()); // channels: mono
    out[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    out[28..32].copy_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out[32..34].copy_from_slice(&2u16.to_le_bytes()); // block align
    out[34..36].copy_from_slice(&16u16.to_le_bytes()); // bits per sample
    out[36..40].copy_from_slice(b"data");
    out[40..44].copy_from_slice(&data_length.to_le_bytes());
    for (index, sample) in samples.iter().enumerate() {
        let clamped = sample.clamp(-1.0, 1.0);
        let pcm = (clamped * 32_767.0).round() as i16;
        out[44 + index * 2..46 + index * 2].copy_from_slice(&pcm.to_le_bytes());
    }
    out
}

/// Renders an effect by id, or `None` for an id this build does not generate.
pub fn render_wav_by_id(id: &str) -> Option<Vec<u8>> {
    sfx_spec(id).map(render_wav)
}

/// The SHA-256 of an effect's bytes, lowercase hex.
///
/// The same form the catalogue records, so a caller can verify a render without
/// knowing how a hash is spelled.
pub fn bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest: [u8; 32] = hasher.finalize().into();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

fn render_samples(spec: &SfxSpec, sample_rate: u32) -> Vec<f64> {
    let total = (spec.duration_milliseconds as f64 * sample_rate as f64 / 1_000.0).round() as usize;
    let mut samples = vec![0.0f64; total];
    // A fixed seed keeps the noise identical between runs and platforms.
    let mut noise = Noise::new(0x5eed_1234);
    let mut low_pass = 0.0f64;
    let peak = peak_for(spec.shape);
    let rate = sample_rate as f64;
    for (index, slot) in samples.iter_mut().enumerate() {
        let t = index as f64 / rate;
        let progress = if total <= 1 {
            1.0
        } else {
            index as f64 / (total - 1) as f64
        };
        let value = match spec.shape {
            SfxShape::Tick => {
                (std::f64::consts::TAU * 3_200.0 * t).sin()
                    * decay(progress, 26.0)
                    * fade_in(t, 0.002)
            }
            SfxShape::Click => {
                (noise.next() * 0.7 + (std::f64::consts::TAU * 1_800.0 * t).sin() * 0.3)
                    * decay(progress, 14.0)
                    * fade_in(t, 0.001)
            }
            SfxShape::Pop => {
                (std::f64::consts::TAU * (420.0 - 260.0 * progress) * t).sin()
                    * decay(progress, 8.0)
                    * fade_in(t, 0.004)
            }
            SfxShape::Whoosh => {
                let cutoff = 300.0 + 5_200.0 * (std::f64::consts::PI * progress).sin();
                let alpha = (cutoff / (cutoff + rate / std::f64::consts::TAU)).clamp(0.0, 1.0);
                low_pass += alpha * (noise.next() - low_pass);
                let envelope = (std::f64::consts::PI * progress).sin();
                low_pass * envelope * envelope * 1.15
            }
            SfxShape::Riser => {
                let frequency = 180.0 + 1_500.0 * progress.powf(1.6);
                let tone = (std::f64::consts::TAU * frequency * t).sin() * 0.55;
                let air = noise.next() * 0.25 * progress;
                (tone + air) * progress.powf(0.7) * 0.9
            }
            SfxShape::Impact => {
                ((std::f64::consts::TAU * (72.0 - 30.0 * progress) * t).sin() * 0.8
                    + noise.next() * 0.35 * decay(progress, 22.0))
                    * decay(progress, 5.0)
                    * fade_in(t, 0.003)
            }
            SfxShape::Chime => {
                ((std::f64::consts::TAU * 880.0 * t).sin() * 0.6
                    + (std::f64::consts::TAU * 1_320.0 * t).sin() * 0.35)
                    * decay(progress, 4.0)
                    * fade_in(t, 0.006)
            }
        };
        *slot = (value * peak).clamp(-CEILING, CEILING);
    }

    // A short fade at the tail removes the click a cut sample would leave.
    let fade = ((0.004 * rate).round() as usize).min(total);
    for index in 0..fade {
        let position = total - 1 - index;
        samples[position] *= index as f64 / fade as f64;
    }
    samples
}

/// Headroom per shape, so one effect is not four times louder than another.
const fn peak_for(shape: SfxShape) -> f64 {
    match shape {
        SfxShape::Tick => 0.5,
        SfxShape::Click => 0.55,
        SfxShape::Pop => 0.6,
        SfxShape::Whoosh => 0.7,
        SfxShape::Riser => 0.75,
        SfxShape::Impact => 0.85,
        SfxShape::Chime => 0.6,
    }
}

fn decay(progress: f64, curve: f64) -> f64 {
    let remaining = (1.0 - progress).clamp(0.0, 1.0);
    remaining.powf(curve / 2.0)
}

/// Linear attack over [seconds] from the start of the sound.
fn fade_in(t: f64, seconds: f64) -> f64 {
    if seconds <= 0.0 {
        1.0
    } else {
        (t / seconds).min(1.0)
    }
}

/// xorshift32: small, deterministic and good enough for a noise burst.
struct Noise {
    state: u32,
}

impl Noise {
    const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> f64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        self.state &= 0xFFFF_FFFF;
        (self.state as f64 / 0x7FFF_FFFFu32 as f64) - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same seven facts written a second time, on purpose.
    ///
    /// `the_catalogue_records_the_bytes_this_renderer_produces` compares the
    /// renderer with `or_core`, which is the live claim; this table is the same
    /// numbers copied by hand. If a shape is edited, the live lane follows the
    /// catalogue only when the catalogue is edited too — so the copy is what
    /// catches an edit that "fixed" the catalogue to match a changed renderer.
    const RECORDED: &[(&str, u64, &str)] = &[
        (
            "or-sfx-tick",
            5_804,
            "9d57e1a1cbd23656a6177b609c1c3431ab5974633c896de5463b0a091ef7cb8a",
        ),
        (
            "or-sfx-click",
            3_884,
            "8bc3f739f8dfb437a6da88266acac2a8b35611ca2197be8a4051ac4bdf76de56",
        ),
        (
            "or-sfx-pop",
            13_484,
            "fe3f2dbb2eda1f9614e32ae45d73da0cb7517b414bfe28e65fd4362b992e1766",
        ),
        (
            "or-sfx-whoosh",
            67_244,
            "17a30b953d18d354ed463f74dcb347ee898897ce04d9ab0e6f3d556866103c59",
        ),
        (
            "or-sfx-riser",
            134_444,
            "16bbde519b201fd554850faf1ebfe5b4103f49d637dd3e9da02ecd632138f20e",
        ),
        (
            "or-sfx-impact",
            48_044,
            "4eb8e57777220e64f36aa362a036a662deeaf3f6aba741ff2a6792c0fe77b536",
        ),
        (
            "or-sfx-chime",
            96_044,
            "418fce7babc10afc58c6a7173ba5f018424dc6f34dce69e2e8f0f1677fed0c18",
        ),
    ];

    /// The catalogue's claim, checked by the renderer that has to make it true.
    ///
    /// The hashes live in `or_core::asset_catalog` and this module produces the
    /// bytes, so the assertion has to cross that boundary: a shape edited here that
    /// moves a byte fails against the hash the catalogue publishes, which is the
    /// only way a recorded digest stays a fact rather than a claim.
    #[test]
    fn the_catalogue_records_the_bytes_this_renderer_produces() {
        for spec in SFX_SOUNDS {
            let entry = or_core::asset_entry(spec.id)
                .unwrap_or_else(|| panic!("{} is generated but not in the catalogue", spec.id));
            assert!(
                entry.source.generated,
                "{} is synthesised, so the catalogue must say so",
                spec.id
            );
            let rendered = render_wav(spec);
            assert_eq!(
                entry.source.bytes,
                rendered.len() as u64,
                "{} renders {} bytes, the catalogue says {}",
                spec.id,
                rendered.len(),
                entry.source.bytes
            );
            assert_eq!(
                entry.source.sha256,
                bytes_sha256(&rendered),
                "{} renders different bytes than the catalogue records",
                spec.id
            );
        }
    }

    #[test]
    fn every_recorded_hash_is_reproduced_byte_for_byte() {
        assert_eq!(SFX_SOUNDS.len(), RECORDED.len(), "one recorded hash each");
        for (id, bytes, sha256) in RECORDED {
            let spec = sfx_spec(id).unwrap_or_else(|| panic!("{id} is not generated"));
            let rendered = render_wav(spec);
            assert_eq!(
                rendered.len() as u64,
                *bytes,
                "{id} renders {} bytes, the catalogue says {bytes}",
                rendered.len()
            );
            assert_eq!(
                bytes_sha256(&rendered),
                *sha256,
                "{id} renders different bytes than the catalogue records"
            );
        }
    }

    #[test]
    fn a_render_is_deterministic_so_the_hash_means_something() {
        let spec = sfx_spec("or-sfx-whoosh").expect("whoosh is generated");
        assert_eq!(
            render_wav(spec),
            render_wav(spec),
            "two renders of one shape must be the same bytes"
        );
    }

    #[test]
    fn every_effect_is_a_wav_any_importer_can_read() {
        for spec in SFX_SOUNDS {
            let bytes = render_wav(spec);
            assert_eq!(&bytes[0..4], b"RIFF", "{} is not a RIFF container", spec.id);
            assert_eq!(&bytes[8..12], b"WAVE", "{} is not a WAVE file", spec.id);
            assert_eq!(&bytes[12..16], b"fmt ", "{} has no fmt chunk", spec.id);
            assert_eq!(&bytes[36..40], b"data", "{} has no data chunk", spec.id);
            let declared =
                u32::from_le_bytes(bytes[40..44].try_into().expect("four bytes")) as usize;
            assert_eq!(
                declared,
                bytes.len() - 44,
                "{} declares a data length it does not carry",
                spec.id
            );
            assert_eq!(
                u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes")) as usize,
                bytes.len() - 8,
                "{} declares a RIFF length that does not match its size",
                spec.id
            );
        }
    }

    #[test]
    fn an_effect_is_audible_and_never_clips() {
        for spec in SFX_SOUNDS {
            let bytes = render_wav(spec);
            let mut peak: u16 = 0;
            let mut loud = 0usize;
            let (pairs, _trailing) = bytes[44..].as_chunks::<2>();
            for pair in pairs {
                let sample = i16::from_le_bytes(*pair);
                peak = peak.max(sample.unsigned_abs());
                if sample.unsigned_abs() > 1_000 {
                    loud += 1;
                }
            }
            assert!(
                peak > 3_000,
                "{} is inaudible: its peak sample is {peak}",
                spec.id
            );
            assert!(
                peak < 32_000,
                "{} clips: its peak sample is {peak}, and a clipped effect is broken",
                spec.id
            );
            assert!(
                loud * 20 > (bytes.len() - 44) / 2,
                "{} is mostly silence: only {loud} samples are above -30 dBFS",
                spec.id
            );
        }
    }

    #[test]
    fn an_id_this_build_does_not_generate_renders_nothing() {
        assert!(render_wav_by_id("or-sfx-no-such-sound").is_none());
        assert!(sfx_spec("or-sfx-no-such-sound").is_none());
        assert!(render_wav_by_id("or-sfx-tick").is_some());
    }

    /// The renderer and the catalogue name the same sounds, and only those.
    ///
    /// The label, the summary and the tags used to be duplicated in both places.
    /// Removing them from here leaves one risk in their place: a sound added to
    /// this list that the catalogue does not describe would ship with no name, and
    /// a sound the catalogue describes that this list cannot render would be a row
    /// a person can add and never hear. Both directions are asserted.
    #[test]
    fn the_catalogue_and_this_renderer_name_the_same_sounds() {
        let catalogue: Vec<&str> = or_core::ASSETS
            .iter()
            .filter(|entry| entry.kind == or_core::AssetKind::SoundEffect)
            .map(|entry| entry.id)
            .collect();
        let rendered: Vec<&str> = SFX_SOUNDS.iter().map(|spec| spec.id).collect();
        assert_eq!(
            rendered, catalogue,
            "the rendered sounds and the catalogue's sound effects must be one list, in one order"
        );
    }

    /// Every generated id is spelled the way the catalogue spells it.
    #[test]
    fn every_generated_sound_is_named_after_its_catalogue_entry() {
        for spec in SFX_SOUNDS {
            assert!(
                spec.id.starts_with("or-sfx-"),
                "{} is not a bundled effect id",
                spec.id
            );
            // The words a person reads live in the catalogue; what this module
            // has to answer is that the catalogue carries them for the id it renders.
            let entry = or_core::asset_entry(spec.id)
                .unwrap_or_else(|| panic!("{} is rendered but not in the catalogue", spec.id));
            assert!(!entry.label.is_empty(), "{} has no label", spec.id);
            assert!(!entry.summary.is_empty(), "{} has no summary", spec.id);
            assert!(!entry.tags.is_empty(), "{} has no tags", spec.id);
        }
    }
}
