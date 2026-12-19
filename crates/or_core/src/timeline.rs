use crate::tone_curve::ToneCurves;
use crate::{
    MediaId, MediaItem, MediaStreamMetadata, RationalRate, RationalTime, TimeError, TimeRange,
};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    str::FromStr,
};
use uuid::{Uuid, Version};

pub const MAX_TIMELINE_TRACKS: usize = 256;
pub const MAX_TIMELINE_CLIPS: usize = 100_000;
pub const MAX_TIMELINE_CLIPS_PER_TRACK: usize = 100_000;
/// How deep compound clips may nest.
///
/// A compound clip holds a sequence, and that sequence may hold compound clips in
/// turn. The ceiling exists because each level is a full render pass and a full
/// validation walk, and because a file written by hand can describe a cycle that no
/// editor would produce. Three is deliberately shallow: nesting is for grouping a
/// scene into a shot and a shot into a sequence, not for building a fractal.
///
/// The depth is checked by walking the references at VALIDATION time, from a
/// root that no other sequence may name — so a cycle is refused by name rather
/// than by a frame budget running out mid-render.
pub const MAX_COMPOUND_DEPTH: u8 = 3;
/// How many sequences one project may hold.
///
/// A ceiling rather than a design: a picker with a thousand entries is a picker
/// nobody uses, and every held sequence is validated on every load.
pub const MAX_HELD_SEQUENCES: usize = 256;
/// The longest a sequence's name may be, in bytes.
pub const MAX_SEQUENCE_NAME_BYTES: usize = 200;
/// How many shaders one project may hold.
///
/// The same reasoning as `MAX_HELD_SEQUENCES`, with a smaller number: a shader is a
/// source file a person wrote, and a project with more than sixteen of them is a
/// project that is really a library of them.
pub const MAX_HELD_SHADERS: usize = 16;
/// The longest a shader's name may be, in bytes.
pub const MAX_SHADER_NAME_BYTES: usize = 200;
/// The largest shader source a project may hold, in bytes.
///
/// This is the same bound the renderer's checker applies, restated where the project
/// lives so a file can be refused on load rather than when it is first drawn. The two
/// numbers must agree, and a lane compares them.
pub const MAX_SHADER_SOURCE_BYTES: usize = 64 * 1024;
pub const MAX_TIMELINE_MARKERS: usize = 10_000;
pub const MAX_TIMELINE_MARKER_LABEL_BYTES: usize = 256;
pub const MAX_TIMELINE_TEXT_BYTES: usize = 65_536;
pub const MAX_TIMELINE_CAPTION_BYTES: usize = 4_096;
pub const MAX_CLIP_EFFECTS: usize = 16;

/// How many parameters a shader an effect names may carry.
///
/// Sixteen floats is a `vec4<f32>[4]` in the shader's own uniform block, which is
/// what a look needs: a matrix, three vectors, or sixteen independent dials. A
/// larger block would be a data channel, not an effect.
pub const MAX_SHADER_PARAMETERS: usize = 16;

/// The largest magnitude a shader parameter may carry, in thousandths.
///
/// Coarse on purpose: a shader parameter is a look dial, not a data channel, and a
/// bound that a `f32` cannot lose precision inside keeps "the number a person typed"
/// and "the number the device sees" the same number.
pub const MAX_SHADER_PARAMETER_MILLI: i32 = 1_000_000;

/// The longest motion-blur streak, in milli-pixels of the composition.
///
/// Sixty-four pixels is a fast subject at a slow shutter and already costs the
/// renderer a wide kernel; a longer streak is a stylised smear, which is what the
/// directional blur entry is for.
pub const MAX_MOTION_BLUR_DISTANCE_MILLI: u32 = 64_000;

/// Where a glow decides a pixel is bright enough to contribute.
///
/// Halfway from the frame's midtone to white. It is a constant rather than a
/// control because a glow whose threshold can be moved down far enough stops being
/// a glow: everything is bright, the whole frame hazes, and the control that made
/// it so is the one thing a person cannot reason about afterwards. The two knobs
/// that do the work are the radius and the amount.
pub const GLOW_THRESHOLD_BASIS_POINTS: u16 = 5_000;

/// How far a zoom blur may sample, in basis points of the distance to the centre.
///
/// 6 000 is 60 % of the way in: enough that a crash zoom reads as one, and short
/// of the 10 000 at which every pixel would be averaged with the frame's centre.
pub const MAX_ZOOM_BLUR_BASIS_POINTS: u16 = 6_000;

/// Most keyframes one channel may hold. Eleven channels per clip keep a project
/// file predictable; a longer animation belongs in a MotionScene.
pub const MAX_KEYFRAMES_PER_CHANNEL: usize = 64;
pub const MIN_TEXT_SIZE_MILLI_POINTS: u32 = 4_000;
pub const MAX_TEXT_SIZE_MILLI_POINTS: u32 = 256_000;
pub const MAX_TRANSFORM_POSITION_MILLI_CANVAS: i32 = 100_000;
pub const MAX_TRANSFORM_SCALE_MILLI: u32 = 100_000;
pub const MAX_AUDIO_GAIN_MILLIDECIBELS: i32 = 24_000;

/// The master fader's own range, named once.
///
/// A loudness correction has to know where the fader STOPS, because a mix 60 dB
/// below its target cannot be fixed at the master and saying "apply" would be a
/// promise the control cannot keep. Two copies of `-96..=24` — one in `is_valid`
/// and one in a correction — is how a control comes to offer a number the model
/// refuses.
pub const MIN_MASTER_GAIN_MILLIDECIBELS: i32 = -96_000;
pub const MAX_MASTER_GAIN_MILLIDECIBELS: i32 = MAX_AUDIO_GAIN_MILLIDECIBELS;
pub const MIN_AUDIO_GAIN_MILLIDECIBELS: i32 = -96_000;
/// The loudest noise reduction a clip can ask the mixer for. Beyond about
/// 24 dB a gate starts cutting breath and room tone between words, so the
/// ceiling is a product decision, not a DSP limit.
/// The furthest any EQ band may move the signal: a boost beyond this clips, and
/// a cut beyond it is silence.
pub const MAX_EQ_GAIN_MILLIDECIBELS: i16 = 24_000;

pub const MAX_NOISE_REDUCTION_DECIBELS: u32 = 24;

macro_rules! timeline_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            pub fn generate() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, formatter)
            }
        }

        impl FromStr for $name {
            type Err = TimelineIdParseError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                let uuid = Uuid::parse_str(value).map_err(TimelineIdParseError::InvalidUuid)?;
                if uuid.to_string() != value {
                    return Err(TimelineIdParseError::NotCanonical);
                }
                if uuid.get_version() != Some(Version::Random) {
                    return Err(TimelineIdParseError::NotVersion4);
                }
                Ok(Self(uuid))
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                value.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}

timeline_id!(TrackId);
timeline_id!(BusId);
timeline_id!(LinkId);
timeline_id!(ClipId);
timeline_id!(MarkerId);

/// Which timeline a timeline command addresses.
///
/// The distinction exists because a project has one ROOT timeline and any number of held
/// sequences, and a command's arguments name clips and tracks that exist at exactly one of
/// them. Before this type, "where" was carried by which Rust function you called — the root
/// verbs took arguments directly and the sequence verbs wrapped them in a JSON envelope — so
/// a dispatcher that wanted to run a command "somewhere" had to choose a spelling rather
/// than a value.
///
/// It is deliberately NOT part of `CommandEnvelope`: a scope is a property of a TIMELINE
/// command, and putting it on every command would say a `media.add` could happen inside a
/// sequence. The single entry point that reads one is
/// `ProjectSession::dispatch_timeline_command`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineScope {
    /// The project's own timeline, which is what an unqualified command means.
    Root,
    /// A sequence the project holds, named rather than embedded.
    Sequence(SequenceId),
}

impl TimelineScope {
    /// The sequence this scope names, if it names one.
    pub const fn sequence_id(self) -> Option<SequenceId> {
        match self {
            Self::Root => None,
            Self::Sequence(sequence_id) => Some(sequence_id),
        }
    }
}
timeline_id!(SequenceId);
timeline_id!(ShaderId);

impl Ord for MarkerId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.as_bytes().cmp(other.0.as_bytes())
    }
}

impl PartialOrd for MarkerId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug)]
pub enum TimelineIdParseError {
    InvalidUuid(uuid::Error),
    NotCanonical,
    NotVersion4,
}

impl fmt::Display for TimelineIdParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidUuid(_) => "timeline ID must be a UUID",
            Self::NotCanonical => "timeline ID must use canonical lowercase UUID text",
            Self::NotVersion4 => "timeline ID must be UUID version 4",
        })
    }
}

impl Error for TimelineIdParseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidUuid(error) => Some(error),
            Self::NotCanonical | Self::NotVersion4 => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Video,
    Audio,
    Text,
    Caption,
}

impl TrackKind {
    pub const fn is_visual(self) -> bool {
        matches!(self, Self::Video | Self::Text | Self::Caption)
    }

    /// Whether this kind of track can send sound to a named bus.
    ///
    /// A video track can: its clips carry their own soundtrack and reach the
    /// mixer. A text or caption track cannot, because it has no audio stream to
    /// contribute and a bus feeding nothing would be a channel that never runs.
    pub const fn can_feed_audio_bus(self) -> bool {
        matches!(self, Self::Video | Self::Audio)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackState {
    locked: bool,
    visible: bool,
    muted: bool,
    solo: bool,
    /// Gain applied to everything this track carries, before the master.
    ///
    /// A track fader is what a mixer is for: the same boost or cut should not
    /// have to be copied onto every clip on the track, and it must not change
    /// when a clip is moved within it. Omitted from the file at unity, so a
    /// project written before track gain existed opens unchanged.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    gain_millidecibels: i32,
    /// Where this track sits in the stereo field, −10 000..=10 000 basis points.
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pan_basis_points: i16,
    /// Effects applied to everything this track draws, before it composites.
    ///
    /// A track effect is not a clip effect written once per clip: a grade that
    /// belongs to the track applies to every clip on it, including ones inserted
    /// later, and moving a clip between tracks moves it in or out of the grade.
    /// Empty when absent, so a project written before track effects opens with
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<EffectReference>,
    /// Which of this track's effects are bypassed, one bit per entry of
    /// `effects`. Same representation as a clip's stack, so the two read alike.
    #[serde(default, skip_serializing_if = "is_empty_effect_bypass")]
    bypassed: u32,
    /// The named bus this track feeds, or absent when it goes straight to the
    /// master.
    ///
    /// On the track because a track is the mixer strip: moving a clip along it
    /// must not move the clip in or out of a group, and a clip inserted later
    /// joins the group its track already feeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bus: Option<BusId>,
    /// How much of this track stays in the master instead of going through
    /// `bus`, in basis points of the track's own signal.
    ///
    /// A bus with `send_basis_points: 10_000` is the old behaviour: the track
    /// goes through the group and nothing of it reaches the master directly.
    /// Zero would mean the opposite — the track ignores its bus — so a state
    /// naming a bus must send something, and a state sending something must name
    /// a bus. The middle values are the point: a voice can go through a room
    /// while keeping its dry signal in the mix, which is the whole reason a
    /// send exists rather than a single routing switch.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    send_basis_points: u16,
    /// Whether the send is taken BEFORE this track's fader instead of after it.
    ///
    /// A post-fader send is the one every project written before this field had:
    /// the share leaves after the fader, so pulling the track down pulls the room
    /// down with it and the dry remainder of the same signal stays in the master.
    /// A pre-fader send is a parallel tap: the share leaves from the signal the
    /// clip chain produced, so the fader no longer decides how much reaches the
    /// room, and the fader's own output still reaches the master in full.
    ///
    /// That difference is the whole reason to have both. A voice that has to stay
    /// audible in a room while the front-of-house fader rides is a pre-fader send;
    /// a group whose reverb should follow its own level is a post-fader one.
    #[serde(default, skip_serializing_if = "is_false")]
    send_is_pre_fader: bool,
}

impl TrackState {
    pub const DEFAULT: Self = Self {
        locked: false,
        visible: true,
        muted: false,
        solo: false,
        effects: Vec::new(),
        bypassed: 0,
        gain_millidecibels: 0,
        pan_basis_points: 0,
        bus: None,
        send_basis_points: 0,
        send_is_pre_fader: false,
    };

    pub const fn new(locked: bool, visible: bool, muted: bool, solo: bool) -> Self {
        Self {
            locked,
            visible,
            muted,
            solo,
            bus: None,
            send_basis_points: 0,
            send_is_pre_fader: false,
            gain_millidecibels: 0,
            pan_basis_points: 0,
            effects: Vec::new(),
            bypassed: 0,
        }
    }

    /// This track's mixer settings, kept as one value so a command writes both.
    #[must_use]
    pub const fn with_mix(mut self, gain_millidecibels: i32, pan_basis_points: i16) -> Self {
        self.gain_millidecibels = gain_millidecibels;
        self.pan_basis_points = pan_basis_points;
        self
    }

    /// Replaces this track's effect stack.
    pub fn with_effects(mut self, effects: Vec<EffectReference>, bypassed: u32) -> Self {
        self.effects = effects;
        self.bypassed = bypassed;
        self
    }

    pub fn effects(&self) -> &[EffectReference] {
        &self.effects
    }

    pub const fn bypassed(&self) -> u32 {
        self.bypassed
    }

    pub const fn gain_millidecibels(&self) -> i32 {
        self.gain_millidecibels
    }

    pub const fn pan_basis_points(&self) -> i16 {
        self.pan_basis_points
    }

    /// The named bus this track feeds, or `None` for the master.
    pub const fn bus(&self) -> Option<BusId> {
        self.bus
    }

    /// How much of this track goes through that bus, in basis points.
    ///
    /// `10_000` for a track that feeds a bus therefore means "all of it", which
    /// is what every project written before sends existed expects to hear.
    pub const fn send_basis_points(&self) -> u16 {
        if self.bus.is_some() {
            if self.send_basis_points == 0 {
                10_000
            } else {
                self.send_basis_points
            }
        } else {
            0
        }
    }

    #[must_use]
    pub const fn with_bus(mut self, bus: Option<BusId>) -> Self {
        self.bus = bus;
        self
    }

    /// Sets how much of this track goes through its bus.
    ///
    /// A send without a bus sends nothing, so a state asked for that is refused
    /// by `is_valid` rather than silently meaning the master: the two fields
    /// describe one routing decision and a half-written one is how a mix stops
    /// matching what the screen says.
    #[must_use]
    pub const fn with_send_basis_points(mut self, send: u16) -> Self {
        self.send_basis_points = send;
        self
    }

    /// Whether this track's send is taken before its fader.
    ///
    /// `false` is the post-fader send every project written before the field had.
    pub const fn send_is_pre_fader(&self) -> bool {
        self.send_is_pre_fader
    }

    /// Chooses where the send is taken from.
    ///
    /// Separate from [`Self::with_send_basis_points`] because the two are separate
    /// decisions: how much of the signal leaves, and which signal it leaves from.
    /// A caller that had to set both to change one would make the other an
    /// accidental value.
    #[must_use]
    pub const fn with_send_pre_fader(mut self, pre_fader: bool) -> Self {
        self.send_is_pre_fader = pre_fader;
        self
    }

    /// Whether this state is a state a track can hold.
    ///
    /// The fader shares the clip gain range so a track cannot reach a level no
    /// clip could, and the pan is a balance within the stereo field. A value
    /// outside either is refused rather than clamped: the caller asked for
    /// something that cannot be played, and silently playing something else is
    /// how a mix stops matching what the screen says.
    /// Whether this track's mixer and effect settings are inside their bounds.
    ///
    /// Takes `&self` because a state is no longer `Copy`: its effect stack holds a
    /// list, and a validation that consumed the value would force every caller to
    /// clone before asking a question about it.
    pub fn is_valid(&self) -> bool {
        (MIN_AUDIO_GAIN_MILLIDECIBELS..=MAX_AUDIO_GAIN_MILLIDECIBELS)
            .contains(&self.gain_millidecibels)
            && (-10_000..=10_000).contains(&self.pan_basis_points)
            && self.effects.len() <= MAX_CLIP_EFFECTS
            && self.effects.iter().all(|effect| effect.is_valid())
            // A bit that names no effect is a stale bypass from an earlier stack;
            // it would silently apply to whatever lands in that slot. The clip
            // stack refuses this and a track stack must refuse it the same way.
            && self.bypassed >> self.effects.len() == 0
            // A send is a split of a signal that goes somewhere: it needs a bus
            // to send to, and it cannot exceed the whole signal. Zero is refused
            // because it reads as "all of it" everywhere else in this file and
            // a second meaning for one number is how a mix stops matching what
            // the screen says.
            && (self.bus.is_none() || self.send_basis_points <= 10_000)
            && (self.bus.is_some() || self.send_basis_points == 0)
            // Where a send is taken from only means something if there is a send.
            // A pre-fader tap with no bus and no share would be a routing decision
            // that routes nothing, and reading it back as "post, no send" would
            // hide the half-written state the caller left behind.
            && (self.bus.is_some() || !self.send_is_pre_fader)
    }

    pub const fn locked(&self) -> bool {
        self.locked
    }

    pub const fn visible(&self) -> bool {
        self.visible
    }

    pub const fn muted(&self) -> bool {
        self.muted
    }

    pub const fn solo(&self) -> bool {
        self.solo
    }
}

impl Default for TrackState {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClipContent {
    Media {
        media_id: MediaId,
        source_range: TimeRange,
        /// How many units of source one unit of timeline consumes.
        ///
        /// A file written before this field existed has no value, and the default is the
        /// identity: the clip plays at its own rate, which is what every earlier version
        /// meant. The raw v6/v7 clip type embeds this enum, so the default *is* the
        /// migration and no conversion is needed to read an older project.
        #[serde(
            default = "default_playback_rate",
            skip_serializing_if = "is_identity_rate"
        )]
        playback_rate: RationalRate,
        /// Whether the clip plays its source backwards.
        ///
        /// A project written before this field existed has no value; the default is
        /// forward playback, which is what every earlier version meant. The flag is
        /// omitted from JSON when false, so an untouched project keeps its bytes.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reversed: bool,
        /// Whether the clip holds one frame instead of playing its source.
        ///
        /// Written only when true, so an untouched project keeps its bytes. A frozen
        /// clip still reports its real source range, which is what lets a later
        /// unfreeze restore the original footage.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        frozen: bool,
    },
    Text {
        #[serde(deserialize_with = "crate::project_document::deserialize_text_content")]
        text: String,
        formatting: TextFormatting,
    },
    Caption {
        #[serde(deserialize_with = "crate::project_document::deserialize_caption_content")]
        text: String,
        formatting: TextFormatting,
    },
    /// A whole sequence used as one clip.
    ///
    /// The sequence is NOT embedded here. It lives once, at document level, in
    /// `ProjectDocument::sequences`, and this clip names it. Two reasons, both
    /// structural:
    ///
    /// - A clip is a value that is moved, split, cloned and stored in an undo entry
    ///   many times per second of editing. An embedded sequence would be copied with
    ///   every one of those, at a cost proportional to the inner timeline rather
    ///   than to the clip.
    /// - A sequence can be used by more than one compound clip — that is what makes
    ///   nesting useful — and an embedded copy would make "the same inner timeline"
    ///   and "two identical inner timelines" indistinguishable, so an edit inside one
    ///   would silently not reach the other.
    ///
    /// The cost of naming instead of embedding is that a dangling reference is
    /// representable, which is why validation resolves every reference and refuses a
    /// cycle or a missing sequence before anything renders.
    Compound {
        /// The sequence this clip draws, by id.
        #[serde(rename = "sequence")]
        sequence_id: SequenceId,
    },
}

/// The playback rate of a clip written before rates existed.
fn default_playback_rate() -> RationalRate {
    RationalRate::ONE
}

/// Whether a rate is the identity.
///
/// An identity rate is not written, so a project saved today is byte-identical to the
/// schema-7 document an older build wrote and reads back in it. The field is only
/// serialised once a rate that actually differs exists -- and the schema bump that
/// declares it lands with the command that can set one, so no version is ever written
/// with an undeclared field.
fn is_identity_rate(rate: &RationalRate) -> bool {
    *rate == RationalRate::ONE
}

impl ClipContent {
    pub const fn media_id(&self) -> Option<MediaId> {
        match self {
            Self::Media { media_id, .. } => Some(*media_id),
            Self::Text { .. } | Self::Caption { .. } | Self::Compound { .. } => None,
        }
    }

    /// How many units of source one unit of timeline consumes. Non-media content has no
    /// rate and answers with the identity rather than an error, because a caller that
    /// maps a time does not care what kind of clip it is.
    pub const fn playback_rate(&self) -> RationalRate {
        match self {
            Self::Media { playback_rate, .. } => *playback_rate,
            Self::Text { .. } | Self::Caption { .. } | Self::Compound { .. } => RationalRate::ONE,
        }
    }

    /// Whether the clip walks its source from the end towards the start.
    ///
    /// Non-media content has no direction and answers false, for the same reason
    /// `playback_rate` answers identity: a caller mapping a time should not have
    /// to branch on content kind.
    pub const fn reversed(&self) -> bool {
        match self {
            Self::Media { reversed, .. } => *reversed,
            Self::Text { .. } | Self::Caption { .. } | Self::Compound { .. } => false,
        }
    }

    /// Whether the clip holds a single frame for its whole duration.
    ///
    /// Non-media content has no frames and answers false, matching `reversed`.
    pub const fn frozen(&self) -> bool {
        match self {
            Self::Media { frozen, .. } => *frozen,
            Self::Text { .. } | Self::Caption { .. } | Self::Compound { .. } => false,
        }
    }

    pub const fn source_range(&self) -> Option<TimeRange> {
        match self {
            Self::Media { source_range, .. } => Some(*source_range),
            Self::Text { .. } | Self::Caption { .. } | Self::Compound { .. } => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } | Self::Caption { text, .. } => Some(text),
            Self::Media { .. } | Self::Compound { .. } => None,
        }
    }

    /// The sequence a compound clip draws, if this content is one.
    pub const fn sequence_id(&self) -> Option<SequenceId> {
        match self {
            Self::Compound { sequence_id } => Some(*sequence_id),
            Self::Media { .. } | Self::Text { .. } | Self::Caption { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontIdentity {
    BundledInter,
    /// Be Vietnam Pro (SIL OFL 1.1), a display face designed for Vietnamese.
    BeVietnamPro,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextWeight {
    Regular,
    Medium,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlignment {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl TextColor {
    pub const WHITE: Self = Self {
        red: 255,
        green: 255,
        blue: 255,
        alpha: 255,
    };
}

/// Where a text block sits vertically on the canvas.
///
/// The horizontal axis stays with [`TextAlignment`] so a block keeps its reading
/// alignment; a caller moves it with the offset fields. `Center` is the default
/// so every project written before this field existed renders exactly as before.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextVerticalAnchor {
    Top,
    #[default]
    Center,
    Bottom,
}

/// A filled box behind one text block, in the caption style the editor offers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextBackground {
    pub color: TextColor,
    /// Space between the text bounds and the box, in milli-points.
    #[serde(default = "default_text_background_padding")]
    pub padding_milli_points: u32,
}

const fn default_text_background_padding() -> u32 {
    8_000
}

const fn default_text_opacity() -> u16 {
    10_000
}

const fn is_empty_effect_bypass(mask: &u32) -> bool {
    *mask == 0
}

const fn is_full_text_opacity(value: &u16) -> bool {
    *value == 10_000
}

const fn audio_bus_stages_are_default(stages: &AudioBusStages) -> bool {
    stages.noise_reduction_decibels == 0
        && stages.voice_enhance.is_none()
        && stages.eq.is_none()
        && stages.compressor.is_none()
        && stages.echo.is_none()
        && stages.chorus.is_none()
        && stages.reverb.is_none()
}

const fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

const fn is_zero_u16(value: &u16) -> bool {
    *value == 0
}

const fn is_zero_i16(value: &i16) -> bool {
    *value == 0
}

/// 1.32 line height, the value every project written before the field existed
/// rendered with. Type that leaves it out stays pixel-identical.
pub const DEFAULT_TEXT_LINE_HEIGHT_PERMILLE: u16 = 1_320;
pub const MIN_TEXT_LINE_HEIGHT_PERMILLE: u16 = 800;
pub const MAX_TEXT_LINE_HEIGHT_PERMILLE: u16 = 3_000;
pub const MIN_TEXT_LETTER_SPACING_MILLI_POINTS: i32 = -5_000;
pub const MAX_TEXT_LETTER_SPACING_MILLI_POINTS: i32 = 20_000;

const fn default_text_line_height_permille() -> u16 {
    DEFAULT_TEXT_LINE_HEIGHT_PERMILLE
}

const fn is_default_line_height(value: &u16) -> bool {
    *value == DEFAULT_TEXT_LINE_HEIGHT_PERMILLE
}

const fn is_zero_i32(value: &i32) -> bool {
    *value == 0
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextFormatting {
    pub font: FontIdentity,
    pub size_milli_points: u32,
    pub weight: TextWeight,
    pub alignment: TextAlignment,
    pub color: TextColor,
    /// Vertical placement of the block; defaults to the historical centre.
    #[serde(default)]
    pub anchor: TextVerticalAnchor,
    /// Horizontal offset from the anchored position, in basis points of width.
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub offset_x_basis_points: i16,
    /// Vertical offset from the anchored position, in basis points of height.
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub offset_y_basis_points: i16,
    /// Optional filled box behind the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<TextBackground>,
    /// Whole-block opacity, independent of the clip's visual opacity.
    #[serde(
        default = "default_text_opacity",
        skip_serializing_if = "is_full_text_opacity"
    )]
    pub opacity_basis_points: u16,
    /// Distance between baselines as a fraction of the type size, in permille.
    /// Absent means the 1.32 the renderer has always used.
    #[serde(
        default = "default_text_line_height_permille",
        skip_serializing_if = "is_default_line_height"
    )]
    pub line_height_permille: u16,
    /// Tracking, in milli-points, added to every glyph advance. Negative tightens
    /// a display line; positive opens a small-caps label. Absent means zero.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub letter_spacing_milli_points: i32,
}

impl TextFormatting {
    pub const DEFAULT: Self = Self {
        font: FontIdentity::BundledInter,
        size_milli_points: 48_000,
        weight: TextWeight::Regular,
        alignment: TextAlignment::Center,
        color: TextColor::WHITE,
        anchor: TextVerticalAnchor::Center,
        offset_x_basis_points: 0,
        offset_y_basis_points: 0,
        background: None,
        opacity_basis_points: 10_000,
        line_height_permille: DEFAULT_TEXT_LINE_HEIGHT_PERMILLE,
        letter_spacing_milli_points: 0,
    };

    /// Captions start where a viewer expects them: low on the frame, still
    /// centred, with the same typography otherwise.
    pub const CAPTION_DEFAULT: Self = Self {
        anchor: TextVerticalAnchor::Bottom,
        ..Self::DEFAULT
    };

    pub(crate) fn is_valid(self) -> bool {
        (MIN_TEXT_SIZE_MILLI_POINTS..=MAX_TEXT_SIZE_MILLI_POINTS).contains(&self.size_milli_points)
            && (-10_000..=10_000).contains(&self.offset_x_basis_points)
            && (-10_000..=10_000).contains(&self.offset_y_basis_points)
            && self.opacity_basis_points <= 10_000
            && (MIN_TEXT_LINE_HEIGHT_PERMILLE..=MAX_TEXT_LINE_HEIGHT_PERMILLE)
                .contains(&self.line_height_permille)
            && (MIN_TEXT_LETTER_SPACING_MILLI_POINTS..=MAX_TEXT_LETTER_SPACING_MILLI_POINTS)
                .contains(&self.letter_spacing_milli_points)
            && self
                .background
                .is_none_or(|background| background.padding_milli_points <= 200_000)
    }
}

impl Default for TextFormatting {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    pub x_milli_canvas: i32,
    pub y_milli_canvas: i32,
    pub scale_x_milli: u32,
    pub scale_y_milli: u32,
    pub rotation_milli_degrees: i32,
    pub anchor_x_basis_points: u16,
    pub anchor_y_basis_points: u16,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        x_milli_canvas: 0,
        y_milli_canvas: 0,
        scale_x_milli: 1_000,
        scale_y_milli: 1_000,
        rotation_milli_degrees: 0,
        anchor_x_basis_points: 5_000,
        anchor_y_basis_points: 5_000,
    };

    pub fn is_valid(self) -> bool {
        (-MAX_TRANSFORM_POSITION_MILLI_CANVAS..=MAX_TRANSFORM_POSITION_MILLI_CANVAS)
            .contains(&self.x_milli_canvas)
            && (-MAX_TRANSFORM_POSITION_MILLI_CANVAS..=MAX_TRANSFORM_POSITION_MILLI_CANVAS)
                .contains(&self.y_milli_canvas)
            && (1..=MAX_TRANSFORM_SCALE_MILLI).contains(&self.scale_x_milli)
            && (1..=MAX_TRANSFORM_SCALE_MILLI).contains(&self.scale_y_milli)
            && (-360_000..=360_000).contains(&self.rotation_milli_degrees)
            && self.anchor_x_basis_points <= 10_000
            && self.anchor_y_basis_points <= 10_000
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// How a layer combines with the picture already composited under it.
///
/// The set is closed and typed for the same reason the effect set is: a blend
/// mode is a fixed formula the compositor implements once, not a shader a
/// project can name. `Normal` is premultiplied source-over, which is what every
/// layer did before blend modes existed, so a project that never chooses one
/// composites exactly as it did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "multiply")]
    Multiply,
    #[serde(rename = "screen")]
    Screen,
    #[serde(rename = "overlay")]
    Overlay,
    #[serde(rename = "add")]
    Add,
    #[serde(rename = "darken")]
    Darken,
    #[serde(rename = "lighten")]
    Lighten,
    #[serde(rename = "difference")]
    Difference,
    #[serde(rename = "hard_light")]
    HardLight,
    #[serde(rename = "soft_light")]
    SoftLight,
}

impl BlendMode {
    /// The mode's stable wire name, which is also what the CLI and MCP accept.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Add => "add",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::Difference => "difference",
            Self::HardLight => "hard_light",
            Self::SoftLight => "soft_light",
        }
    }

    /// The numeric code the compositor's uniform carries.
    ///
    /// The shader's `switch` and this list must stay in step; the renderer's
    /// parity test computes each mode on the CPU and compares the pixels, so a
    /// mismatch is a failing test rather than a silent wrong picture.
    pub const fn shader_code(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Multiply => 1,
            Self::Screen => 2,
            Self::Overlay => 3,
            Self::Add => 4,
            Self::Darken => 5,
            Self::Lighten => 6,
            Self::Difference => 7,
            Self::HardLight => 8,
            Self::SoftLight => 9,
        }
    }

    /// The mode a compositor code names, or `None` when the code is not one.
    ///
    /// The bridge and the shader share `shader_code`, so this is the inverse the
    /// UI uses to read a saved project back.
    pub const fn from_shader_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Normal,
            1 => Self::Multiply,
            2 => Self::Screen,
            3 => Self::Overlay,
            4 => Self::Add,
            5 => Self::Darken,
            6 => Self::Lighten,
            7 => Self::Difference,
            8 => Self::HardLight,
            9 => Self::SoftLight,
            _ => return None,
        })
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "normal" => Self::Normal,
            "multiply" => Self::Multiply,
            "screen" => Self::Screen,
            "overlay" => Self::Overlay,
            "add" => Self::Add,
            "darken" => Self::Darken,
            "lighten" => Self::Lighten,
            "difference" => Self::Difference,
            "hard_light" => Self::HardLight,
            "soft_light" => Self::SoftLight,
            _ => return None,
        })
    }

    /// Every mode, in shader-code order.
    pub const ALL: [Self; 10] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Add,
        Self::Darken,
        Self::Lighten,
        Self::Difference,
        Self::HardLight,
        Self::SoftLight,
    ];
}

/// A colour that becomes transparent, with a matte soft enough to keep hair.
///
/// The key is evaluated in the chroma plane rather than in RGB: two colours that
/// differ only in brightness should share a matte, because a green screen is not
/// evenly lit. `similarity` is the matte's inner edge and `smoothness` widens it
/// into a ramp, so a pixel whose chroma sits inside `similarity` is fully keyed
/// and one beyond `similarity + smoothness` keeps full opacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChromaKey {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    /// How far a pixel's chroma may sit from the key and still be transparent.
    pub similarity_basis_points: u16,
    /// How far past `similarity` the matte ramps back to opaque.
    pub smoothness_basis_points: u16,
    /// How hard the keyed colour's spill is pulled out of what remains, 0–10 000.
    pub spill_basis_points: u16,
}

impl Default for ChromaKey {
    fn default() -> Self {
        Self {
            // The default a green screen actually is, rather than pure #00FF00:
            // a saturated digital green sits far from most lit screens.
            red: 0,
            green: 255,
            blue: 0,
            similarity_basis_points: 4_000,
            smoothness_basis_points: 1_000,
            spill_basis_points: 5_000,
        }
    }
}

impl ChromaKey {
    pub const MAX_SIMILARITY_BASIS_POINTS: u16 = 10_000;
    pub const MAX_SMOOTHNESS_BASIS_POINTS: u16 = 10_000;
    pub const MAX_SPILL_BASIS_POINTS: u16 = 10_000;

    pub fn is_valid(&self) -> bool {
        self.similarity_basis_points <= Self::MAX_SIMILARITY_BASIS_POINTS
            && self.smoothness_basis_points <= Self::MAX_SMOOTHNESS_BASIS_POINTS
            && self.spill_basis_points <= Self::MAX_SPILL_BASIS_POINTS
    }

    /// Whether this key would remove nothing at all, so the compositor can skip
    /// it.
    pub fn removes_nothing(&self) -> bool {
        self.similarity_basis_points == 0 && self.smoothness_basis_points == 0
    }
}

/// Model-assisted background removal. The model proposes a trimap; edge pixels
/// are solved with alpha matting from the picture rather than a colour key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundRemoval {
    /// Installed matting model identity ("u2netp" or "isnet-general").
    pub model_id: String,
    #[serde(default)]
    pub edge_shift_basis_points: i16,
    #[serde(default)]
    pub feather_basis_points: u16,
}

impl BackgroundRemoval {
    pub fn is_valid(&self) -> bool {
        matches!(self.model_id.as_str(), "u2netp" | "isnet-general")
            && (-5_000..=5_000).contains(&self.edge_shift_basis_points)
            && self.feather_basis_points <= 10_000
    }
}

/// The shape a mask cuts out of its layer.
///
/// A closed set, like the effects and the transitions: a mask is a value the
/// project stores and the compositor evaluates, never an arbitrary path or
/// script. The shapes here are the ones whose coverage is exact in one pass;
/// a bezier path needs a tessellated outline and is a separate step.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum MaskShape {
    #[default]
    Rectangle,
    Ellipse,
}

impl MaskShape {
    /// The compositor's code for this shape. `0` draws nothing, so a mask that
    /// is absent and a shape code of zero cannot be confused.
    pub const fn shader_code(self) -> u32 {
        match self {
            Self::Rectangle => 1,
            Self::Ellipse => 2,
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "rectangle" | "rect" => Self::Rectangle,
            "ellipse" => Self::Ellipse,
            _ => return None,
        })
    }
}

/// What part of a layer stays visible.
///
/// Geometry is in the layer's own untransformed space, as fractions of its
/// width and height in basis points, so the mask follows the picture when the
/// clip is moved, scaled or rotated: it is a property of the layer, not of the
/// canvas.
///
/// The shape and the inversion are fixed for the life of the layer; the five
/// numbers that place it — centre X and Y, width, height and rotation — can be
/// keyframed through [`ClipAnimation`], which is how a mask follows a subject
/// or opens over time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mask {
    pub shape: MaskShape,
    /// Centre of the shape across the layer, 0–10 000 basis points.
    pub centre_x_basis_points: u16,
    /// Centre of the shape down the layer, 0–10 000 basis points.
    pub centre_y_basis_points: u16,
    /// Width of the shape, 1–20 000 basis points; a shape wider than the layer
    /// is allowed so a mask can cover the whole picture with room to slide.
    pub width_basis_points: u16,
    pub height_basis_points: u16,
    /// Rotation of the shape in its own plane, −360 000–360 000 milli-degrees.
    pub rotation_milli_degrees: i32,
    /// How far the edge fades out, 0–5 000 basis points of the layer's shorter
    /// side. A feather of zero is a hard cut.
    pub feather_basis_points: u16,
    /// Set to keep what the shape covers out and hide the rest.
    pub inverted: bool,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            shape: MaskShape::Rectangle,
            centre_x_basis_points: 5_000,
            centre_y_basis_points: 5_000,
            width_basis_points: 10_000,
            height_basis_points: 10_000,
            rotation_milli_degrees: 0,
            feather_basis_points: 0,
            inverted: false,
        }
    }
}

impl Mask {
    pub const MAX_SIZE_BASIS_POINTS: u16 = 20_000;
    pub const MAX_FEATHER_BASIS_POINTS: u16 = 5_000;
    pub const MAX_ROTATION_MILLI_DEGREES: i32 = 360_000;

    /// Whether the mask covers the whole layer with no feather, in which case it
    /// changes nothing and the compositor can skip it.
    pub fn is_identity(&self) -> bool {
        self.shape == MaskShape::Rectangle
            && !self.inverted
            && self.feather_basis_points == 0
            && self.rotation_milli_degrees == 0
            && self.centre_x_basis_points == 5_000
            && self.centre_y_basis_points == 5_000
            && self.width_basis_points >= 10_000
            && self.height_basis_points >= 10_000
    }

    pub fn is_valid(&self) -> bool {
        self.width_basis_points >= 1
            && self.height_basis_points >= 1
            && self.width_basis_points <= Self::MAX_SIZE_BASIS_POINTS
            && self.height_basis_points <= Self::MAX_SIZE_BASIS_POINTS
            && self.feather_basis_points <= Self::MAX_FEATHER_BASIS_POINTS
            && self.rotation_milli_degrees.abs() <= Self::MAX_ROTATION_MILLI_DEGREES
    }
}

/// One corner of a corner pin, in the layer's own space.
///
/// Basis points of the layer's width and height, like [`Mask`]: `0` is the left
/// (or top) edge and `10 000` the right (or bottom). The range is not clamped to
/// it, because the whole point of a pin is to put a corner where the picture is
/// not — a sign on a wall, a screen in a shot — and that corner is usually
/// outside the frame the source was shot in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corner {
    pub x_basis_points: i32,
    pub y_basis_points: i32,
}

impl Corner {
    pub const fn new(x_basis_points: i32, y_basis_points: i32) -> Self {
        Self {
            x_basis_points,
            y_basis_points,
        }
    }
}

/// A four-corner perspective map of the layer onto itself.
///
/// The four corners say where each corner of the picture goes, and the renderer
/// solves the projective transform that carries one to the other. That is what
/// makes a rectangular source sit on a surface that is not parallel to the
/// camera: the far edge is shorter than the near one, which no affine transform
/// can do — it maps parallelograms to parallelograms, so its version of a
/// trapezoid is a skewed rectangle.
///
/// Geometry is in the layer's own space, before the transform, exactly like
/// [`Mask`]: move or scale the clip and the pinned picture moves with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CornerPin {
    pub top_left: Corner,
    pub top_right: Corner,
    pub bottom_right: Corner,
    pub bottom_left: Corner,
}

impl Default for CornerPin {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl CornerPin {
    /// The pin that maps every corner onto itself, which changes nothing.
    pub const IDENTITY: Self = Self {
        top_left: Corner::new(0, 0),
        top_right: Corner::new(10_000, 0),
        bottom_right: Corner::new(10_000, 10_000),
        bottom_left: Corner::new(0, 10_000),
    };

    /// How far outside the layer a corner may be placed, in basis points.
    ///
    /// Ten layer-widths. The bound is not about quality — the homography is
    /// well behaved far further out — it is about a project file that stays
    /// readable and a number a person can recognise as a mistake.
    pub const MAX_BASIS_POINTS: i32 = 100_000;

    pub const fn corners(self) -> [Corner; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    /// Whether the pin is a shape a homography can be solved for.
    ///
    /// Three corners on one line have no projective transform to the square:
    /// the solve divides by zero, and the picture it would draw has collapsed
    /// to a line. Refusing here means the renderer never has to guess, and a
    /// file that says it is refused when it is loaded rather than at frame 400.
    pub fn is_valid(&self) -> bool {
        let inside = |corner: Corner| {
            corner.x_basis_points.abs() <= Self::MAX_BASIS_POINTS
                && corner.y_basis_points.abs() <= Self::MAX_BASIS_POINTS
        };
        if !self.corners().into_iter().all(inside) {
            return false;
        }
        // Twice the signed area of each of the four triangles the quad is made
        // of. A zero is a collapsed corner; a sign that flips means the quad is
        // folded over itself, which the solve would answer with a picture turned
        // inside out.
        let points = self.corners();
        let cross = |a: Corner, b: Corner, c: Corner| {
            (b.x_basis_points - a.x_basis_points) as i64
                * (c.y_basis_points - a.y_basis_points) as i64
                - (b.y_basis_points - a.y_basis_points) as i64
                    * (c.x_basis_points - a.x_basis_points) as i64
        };
        let triangles = [
            cross(points[0], points[1], points[2]),
            cross(points[0], points[2], points[3]),
            cross(points[1], points[2], points[3]),
            cross(points[2], points[3], points[0]),
        ];
        let positive = triangles.iter().filter(|area| **area > 0).count();
        let negative = triangles.iter().filter(|area| **area < 0).count();
        negative == 0 && positive == 4
    }

    /// The projective transform carrying the unit square onto the pin.
    ///
    /// Returns the eight coefficients of the 3×3 matrix whose last element is
    /// fixed at one, in the order a renderer wants them: `a b c d e f g h` for
    ///
    /// ```text
    /// u' = (a·u + b·v + c) / (g·u + h·v + 1)
    /// v' = (d·u + e·v + f) / (g·u + h·v + 1)
    /// ```
    ///
    /// This is Heckbert's unit-square-to-quadrilateral map, solved here rather
    /// than in the shader for two reasons: it is eight divides per layer, not
    /// per pixel, and it can be tested against the corners it claims to carry.
    /// `None` when [`Self::is_valid`] refuses, so a caller has one place to
    /// fall back from.
    pub fn homography(&self) -> Option<[f32; 8]> {
        if !self.is_valid() {
            return None;
        }
        if self.is_identity() {
            return Some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        }
        let [p0, p1, p2, p3] = self.corners().map(|corner| {
            (
                corner.x_basis_points as f64 / 10_000.0,
                corner.y_basis_points as f64 / 10_000.0,
            )
        });
        let (dx1, dx2, dy1, dy2) = (p1.0 - p2.0, p3.0 - p2.0, p1.1 - p2.1, p3.1 - p2.1);
        let (sx, sy) = (p0.0 - p1.0 + p2.0 - p3.0, p0.1 - p1.1 + p2.1 - p3.1);
        let (g, h) = if sx == 0.0 && sy == 0.0 {
            (0.0, 0.0)
        } else {
            let denominator = dx1 * dy2 - dx2 * dy1;
            if denominator == 0.0 {
                return None;
            }
            (
                (sx * dy2 - dx2 * sy) / denominator,
                (dx1 * sy - sx * dy1) / denominator,
            )
        };
        let coefficients = [
            p1.0 - p0.0 + g * p1.0,
            p3.0 - p0.0 + h * p3.0,
            p0.0,
            p1.1 - p0.1 + g * p1.1,
            p3.1 - p0.1 + h * p3.1,
            p0.1,
            g,
            h,
        ];
        if coefficients.iter().any(|value| !value.is_finite()) {
            return None;
        }
        Some(coefficients.map(|value| value as f32))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    pub left_basis_points: u16,
    pub top_basis_points: u16,
    pub right_basis_points: u16,
    pub bottom_basis_points: u16,
}

impl Crop {
    pub const NONE: Self = Self {
        left_basis_points: 0,
        top_basis_points: 0,
        right_basis_points: 0,
        bottom_basis_points: 0,
    };

    pub fn is_valid(self) -> bool {
        self.left_basis_points <= 10_000
            && self.right_basis_points <= 10_000
            && self.top_basis_points <= 10_000
            && self.bottom_basis_points <= 10_000
            && u32::from(self.left_basis_points) + u32::from(self.right_basis_points) < 10_000
            && u32::from(self.top_basis_points) + u32::from(self.bottom_basis_points) < 10_000
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opacity {
    pub basis_points: u16,
}

impl Opacity {
    pub const OPAQUE: Self = Self {
        basis_points: 10_000,
    };

    pub fn is_valid(self) -> bool {
        self.basis_points <= 10_000
    }
}

impl Default for Opacity {
    fn default() -> Self {
        Self::OPAQUE
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EffectReference {
    Brightness {
        amount_milli: i16,
    },
    Contrast {
        amount_milli: u16,
    },
    Saturation {
        amount_milli: u16,
    },
    GaussianBlur {
        radius_milli: u32,
    },
    /// A photographic exposure change: a multiplier of 2^stops, so
    /// `+1 000` doubles the light and `-1 000` halves it.
    ///
    /// This is deliberately not the same control as brightness. Brightness adds
    /// a constant, which lifts shadows and crushes highlights; exposure scales,
    /// which is what a camera or a graded layer does to the whole picture.
    Exposure {
        stops_milli: i16,
    },
    /// White balance along the blue-to-amber axis.
    Temperature {
        amount_milli: i16,
    },
    /// White balance along the green-to-magenta axis.
    Tint {
        amount_milli: i16,
    },
    /// Saturates the colours that are already colourful, leaving muted ones
    /// nearly alone, so skin does not go orange while a shirt saturates.
    Vibrance {
        amount_milli: i16,
    },
    /// Darkens toward the frame corners by distance from centre.
    Vignette {
        amount_milli: u16,
    },
    /// Unsharp mask: the picture plus `amount` times its own high-pass.
    Sharpen {
        amount_milli: u16,
        radius_milli: u32,
    },
    /// Quantises each channel to `levels` steps, the poster look.
    Posterize {
        levels: u8,
    },
    /// Rotates hue around the colour wheel, in milli-degrees. Full turns are
    /// allowed by both signs so a caller can sweep past 360° rather than
    /// wrapping at zero.
    HueRotate {
        degrees_milli: i32,
    },
    /// Streaks the picture along one direction, the smear a fast subject leaves
    /// in a single frame.
    ///
    /// This is a blur with a shaped kernel, not an accumulation of neighbouring
    /// frames: the renderer is given one decoded frame at a time, so a shutter
    /// that integrates over time would have to ask the decoder for frames the
    /// timeline may not even contain. A directional streak is what an editor's
    /// "motion blur" control means, and it is honest about being one frame's
    /// worth of smear.
    MotionBlur {
        /// How far the streak reaches, in milli-pixels of the composition. The
        /// distance is authored against the composition so the same value looks
        /// the same at any proxy size.
        distance_milli: u32,
        /// Direction in milli-degrees, 0 pointing right and growing clockwise
        /// (screen convention, matching the rotation control). The full circle is
        /// allowed so a sweep can carry on past 360°.
        angle_milli_degrees: i32,
    },
    /// Smears the picture along a circle around the frame centre.
    ///
    /// The kernel a rotating camera or a spinning subject leaves: every pixel is
    /// the average of its own arc. It is **not** the same as a directional streak,
    /// because the direction changes with the angle from the centre, and it is not
    /// a zoom, because a radius stays a radius.
    SpinBlur {
        /// How far the arc sweeps, in milli-degrees. Bounded to a half turn
        /// because a fuller sweep would average most of the frame into itself.
        sweep_milli_degrees: i32,
    },
    /// Lifts bright areas and spreads them into the surrounding picture.
    ///
    /// Not a blur: a blur redistributes what is there, while a glow **adds** the
    /// bright part back on top of itself, once directly and once spread. That is
    /// why it needs a threshold — without one, every mid-grey is bright enough to
    /// haze the frame — and why its amount is separate from its radius.
    Glow {
        /// How far the glow spreads, in milli-pixels of the composition.
        radius_milli: u32,
        /// How much of the spread picture is added back, in basis points.
        amount_basis_points: u16,
    },
    /// Adds a deterministic film grain.
    ///
    /// Deterministic on purpose: the same frame number and the same clip give the
    /// same grain on every machine and in every run, so a preview and an export of
    /// the same moment agree. A random grain per render would make the two
    /// disagree by construction and would make a golden-frame comparison
    /// meaningless.
    Grain {
        /// How strong the grain is, in basis points of full scale.
        amount_basis_points: u16,
        /// How coarse the grain is: the seed step between neighbouring pixels.
        size_hundredths: u8,
    },
    /// Smears the picture along the radius from the frame centre outwards.
    ///
    /// The kernel a dolly or a crash zoom leaves. Zooming *in* and zooming *out*
    /// smear the same set of radii, so one amount describes both and a caller does
    /// not have to know which way the camera moved to get the look.
    ZoomBlur {
        /// How far inward each sample is drawn, in basis points of the distance to
        /// the centre. 10 000 would reach the centre itself, which averages the
        /// whole frame onto a point, so the bound is well below that.
        amount_basis_points: u16,
    },
    /// Lifts crushed shadows and rolls off clipped highlights.
    ///
    /// This is **not** exposure and not contrast, and the difference is the point
    /// of having it:
    ///
    /// - Exposure scales every channel by the same factor, so it lifts a
    ///   correctly-exposed picture and clips the rest.
    /// - Contrast pushes everything away from the midpoint, so it buries shadows
    ///   further the moment it opens highlights.
    /// - This reads each channel's own code value and maps it through a curve
    ///   that is steep near black, unity in the middle and shallow near white:
    ///   detail that was recorded in the dark comes up, and a highlight that is
    ///   nearly clipped is rolled rather than cut off.
    ///
    /// The lift is a **gamma** on the low end rather than an offset, because an
    /// offset on a dark picture turns it grey — it raises the black point and
    /// leaves every shadow flat. A gamma raises the midtones-in-the-shadows while
    /// keeping black at black, which is what makes detail appear rather than haze.
    /// The recovery compresses the top end toward 255 without crossing it, so a
    /// clipped highlight stays the same colour while a nearly-clipped one regains
    /// its gradient.
    ShadowHighlight {
        /// How far to lift the shadows, in basis points of a 1.0 exponent change:
        /// 0 does nothing, 10 000 turns the low end into a square root.
        lift_basis_points: u16,
        /// How far to roll off the highlights, in basis points of full recovery:
        /// 0 does nothing, 10 000 compresses the top end so nothing clips.
        recover_basis_points: u16,
    },
    /// Local contrast: the difference between a pixel and its surroundings, raised.
    ///
    /// This is the control every "make the footage read better" pass reaches for, and
    /// none of the existing ones can do it. Contrast is global — it pivots the whole
    /// picture around mid grey and so crushes either the shadows or the highlights.
    /// Sharpen works at one pixel's radius and produces halos. Shadows/highlight moves
    /// luminance by where a value SITS in the range, not by what surrounds it.
    ///
    /// Clarity is a local average subtracted and added back at a larger radius, so a
    /// soft gradient (a sky, a wall) is left alone while an edge or a texture gains
    /// separation. The radius is what distinguishes it from sharpening: at 30–80 px it
    /// works on structure, at 1–2 px it would be a halo.
    Clarity {
        /// How much of the local difference to add, in basis points of 1.0:
        /// 0 does nothing, 10 000 doubles the local difference.
        amount_basis_points: u16,
        /// Radius of the local average, in milli-pixels of the composition.
        radius_milli: u32,
    },
    /// Quantises the picture to blocks of `size_milli` pixels, the pixelate look.
    ///
    /// Every block takes the average of what it covers, so the picture keeps its
    /// overall brightness and colour: a nearest-neighbour sample would make a
    /// block's appearance depend on which pixel happened to sit at its corner,
    /// and a hard edge passing through a block would jump as the block grid moved
    /// with the subject. The alpha channel is averaged with the colour, because a
    /// matte pass must pixelate the matte as well or the pixels keep sharp edges
    /// on the one channel a compositor reads.
    Pixelate {
        /// Block edge, in milli-pixels of the composition. A block smaller than
        /// one pixel is a no-op rather than an error: a person dragging the
        /// slider to its left end has asked for no pixelation.
        size_milli: u32,
    },
    /// Displaces horizontal bands of the picture sideways, the corrupted-signal
    /// look.
    ///
    /// The displacement is a function of the band's ROW and never of the frame's
    /// position in time, because an effect is drawn from the values it carries:
    /// a `Glitch` in the stack must draw the same frame for the preview and for
    /// the export, and for a still export as for a played one. A glitch that
    /// moved with the clock would be a second, invisible input the project file
    /// does not record.
    Glitch {
        /// How far a displaced band may travel, in milli-pixels of the composition.
        /// Zero is a no-op.
        distance_milli: u32,
        /// How tall the displaced bands are, in thousandths of the picture
        /// height. Smaller bands read as a digital fault; at the top of the range
        /// the whole picture is one band, which is a tear rather than a fault.
        band_milli: u32,
    },
    /// Outlines edges and flattens the rest, the drawn-with-a-pencil look.
    ///
    /// The gradient is Sobel's, which is what makes an edge at any angle read
    /// equally strongly; a pair of axis differences would draw a vertical edge
    /// twice as hard as a diagonal one.
    EdgeDetect {
        /// How much of the edge to keep, in basis points of 1.0. Zero is the
        /// identity — the picture passes through untouched — because an effect
        /// whose value is the identity must draw the frame it was given rather
        /// than a frame of its own invention.
        amount_basis_points: u16,
    },
    /// Edge outlines over a grey ground, the pencil-sketch look.
    ///
    /// Distinct from [`Self::EdgeDetect`] because it INVERTS the edge strength
    /// and keeps a light fill: an edge detector answers "where are the edges", a
    /// sketch answers "what would this look like drawn", and the two pictures
    /// differ everywhere except exactly on an edge.
    Sketch {
        /// How dark the pencil lines go, in basis points of 1.0.
        amount_basis_points: u16,
    },
    /// The worn-tape look: chroma displaced from luma, and the field structure
    /// darkening alternate rows.
    ///
    /// The two faults are one effect rather than two because they are one look: a
    /// VHS picture with the chroma error but no scanlines reads as a compositing
    /// mistake, and scanlines without the chroma error read as a filter.
    ///
    /// A row wobble is NOT drawn. It would be a displacement of whole rows, which
    /// is what [`Self::Glitch`] already does, and a second one here would give two
    /// controls the same picture for different prices.
    Vhs {
        /// How far the chroma is displaced from the luma, in milli-pixels.
        chroma_shift_milli: u32,
        /// How strongly the scanlines darken alternating rows, in basis points.
        scanline_basis_points: u16,
    },
}

/// One control an effect exposes, and the range a project will accept for it.
///
/// The bounds live here and nowhere else. Before this existed the same six
/// numbers were written out three times — once in `is_valid`, once in the
/// renderer's own guard, once in the CLI's parser — and a control widened in one
/// place and forgotten in another showed up as a clip the app refused to save
/// rather than a compile error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectParameterSpec {
    /// The value's name in the effect's own wire shape.
    pub name: &'static str,
    /// The word a panel puts beside the slider.
    pub label: &'static str,
    /// The smallest value a project accepts.
    pub min: i64,
    /// The largest value a project accepts.
    pub max: i64,
    /// How the number is read, so a caller never has to guess: `milli` means
    /// thousandths, `basis_points` means ten-thousandths, and `levels` and
    /// `hundredths` are counts rather than fractions.
    pub unit: &'static str,
    /// The value that leaves the picture alone.
    ///
    /// Held beside the bounds rather than derived from them, because "neutral"
    /// is not arithmetic: a contrast of 1.0 and a posterize of 64 both mean
    /// "draw it as it came", and neither can be computed from its range. It
    /// exists so a missing control in a stored file reads as no change instead
    /// of reading as a change the author never asked for — which is what makes
    /// adding a parameter to a kind additive.
    pub neutral: i64,
}

/// The key set a stored row may carry, and how a name maps to a control.
///
/// An effect is written as `{"kind": "brightness", "parameters": {...}}`. The
/// controls are a MAP rather than a struct because that is what makes the format
/// additive: a control this build has never heard of is a key it can name in a
/// sentence, and a control a row omits is one it reads at the schema's neutral
/// value. With a struct per kind, adding a parameter was a format change the
/// frozen mirror had to follow, and two rows of one kind could never disagree
/// about which controls they carried.
///
/// The older spelling is still read. `{"kind": …, "value": {…}}` was the shape
/// every file written before schema version 14 carries, and its keys are already
/// the schema's names — the parameter table was derived from those fields — so one
/// reader covers both spellings and no document has to be migrated to be read.
impl Serialize for EffectReference {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let parameters: BTreeMap<&'static str, i64> =
            self.stored_parameters().into_iter().collect();
        let mut row = serializer.serialize_struct("EffectReference", 2)?;
        row.serialize_field("kind", self.wire_name())?;
        // Written even when empty, so a row at its neutral values still says which
        // kind it is rather than turning into a bare string a reader would have to
        // special-case.
        row.serialize_field("parameters", &parameters)?;
        row.end()
    }
}

impl<'de> Deserialize<'de> for EffectReference {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// One stored row, in either spelling.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Row {
            kind: String,
            #[serde(default)]
            parameters: Option<BTreeMap<String, i64>>,
            /// The pre-14 spelling. Read, never written.
            #[serde(default)]
            value: Option<BTreeMap<String, i64>>,
        }

        let row = Row::deserialize(deserializer)?;
        let controls = match (row.parameters, row.value) {
            (Some(parameters), None) => parameters,
            (None, Some(value)) => value,
            (None, None) => BTreeMap::new(),
            (Some(_), Some(_)) => {
                return Err(serde::de::Error::custom(format!(
                    "effect `{}` carries both `parameters` and `value`; a row is one spelling",
                    row.kind
                )));
            }
        };
        EffectReference::from_parameters(
            &row.kind,
            controls.iter().map(|(name, value)| (name.as_str(), *value)),
        )
        .map_err(|error| match error {
            // A kind this build does not carry is the shape a newer writer leaves
            // behind, so it is reported with serde's own `unknown variant` wording
            // and the project reader turns that into "written by a newer build".
            EffectParameterError::UnknownKind(kind) => {
                serde::de::Error::unknown_variant(&kind, EFFECT_KIND_NAMES)
            }
            // "unknown parameter" is the phrase the project reader looks for, so an
            // extra control is reported as "written by a newer build" rather than as
            // damage. The wording is load-bearing, which is why it is in a lane.
            other => serde::de::Error::custom(other.to_string()),
        })
    }
}

/// Every kind's wire name, for the "expected one of" half of a refusal.
pub const EFFECT_KIND_NAMES: &[&str] = &[
    "brightness",
    "contrast",
    "saturation",
    "gaussian_blur",
    "exposure",
    "temperature",
    "tint",
    "vibrance",
    "vignette",
    "sharpen",
    "posterize",
    "hue_rotate",
    "motion_blur",
    "spin_blur",
    "zoom_blur",
    "glow",
    "grain",
    "shadow_highlight",
    "clarity",
    "pixelate",
    "glitch",
    "edge_detect",
    "sketch",
    "vhs",
];

/// Why a keyed effect row could not become an effect.
///
/// Each arm carries the name it refused. A file that will not open is only
/// fixable if the sentence says which control to look at, and "invalid project
/// data" says nothing — which is why these are values rather than a unit error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EffectParameterError {
    /// No effect this build knows is called that.
    UnknownKind(String),
    /// The effect has no control by that name, so the row was written by a build
    /// that carries a control this one does not.
    UnknownParameter { kind: String, name: String },
    /// The control exists but the value is outside what the schema accepts.
    OutOfRange {
        kind: String,
        name: String,
        value: i64,
    },
}

impl fmt::Display for EffectParameterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKind(kind) => write!(formatter, "unknown effect kind `{kind}`"),
            Self::UnknownParameter { kind, name } => {
                write!(formatter, "unknown effect parameter `{name}` for `{kind}`")
            }
            Self::OutOfRange { kind, name, value } => write!(
                formatter,
                "effect parameter `{name}` of `{kind}` does not accept {value}"
            ),
        }
    }
}

impl Error for EffectParameterError {}

impl EffectParameterSpec {
    fn holds(self, value: i64) -> bool {
        (self.min..=self.max).contains(&value)
    }
}

impl EffectReference {
    /// The controls this effect exposes, in wire order.
    ///
    /// One entry per value the effect carries. The order is the order
    /// `from_wire_values` reads them, so a schema and a parser cannot drift.
    pub const fn parameters(self) -> &'static [EffectParameterSpec] {
        match self {
            Self::Brightness { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: -1000,
                max: 1000,
                unit: "milli",
                neutral: 0,
            }],
            Self::Contrast { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: 0,
                max: 4000,
                unit: "milli",
                neutral: 1000,
            }],
            Self::Saturation { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: 0,
                max: 4000,
                unit: "milli",
                neutral: 1000,
            }],
            Self::Vignette { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: 0,
                max: 4000,
                unit: "milli",
                neutral: 0,
            }],
            Self::GaussianBlur { .. } => &[EffectParameterSpec {
                name: "radius_milli",
                label: "Radius",
                min: 0,
                max: 128000,
                unit: "milli",
                neutral: 0,
            }],
            Self::Exposure { .. } => &[EffectParameterSpec {
                name: "stops_milli",
                label: "Stops",
                min: -4000,
                max: 4000,
                unit: "milli",
                neutral: 0,
            }],
            Self::Temperature { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: -1000,
                max: 1000,
                unit: "milli",
                neutral: 0,
            }],
            Self::Tint { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: -1000,
                max: 1000,
                unit: "milli",
                neutral: 0,
            }],
            Self::Vibrance { .. } => &[EffectParameterSpec {
                name: "amount_milli",
                label: "Amount",
                min: -1000,
                max: 1000,
                unit: "milli",
                neutral: 0,
            }],
            Self::HueRotate { .. } => &[EffectParameterSpec {
                name: "degrees_milli",
                label: "Degrees",
                min: -360000,
                max: 360000,
                unit: "millidegrees",
                neutral: 0,
            }],
            Self::MotionBlur { .. } => &[
                EffectParameterSpec {
                    name: "distance_milli",
                    label: "Distance",
                    min: 0,
                    max: MAX_MOTION_BLUR_DISTANCE_MILLI as i64,
                    unit: "milli",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "angle_milli_degrees",
                    label: "Angle",
                    min: -360000,
                    max: 360000,
                    unit: "millidegrees",
                    neutral: 0,
                },
            ],
            Self::SpinBlur { .. } => &[EffectParameterSpec {
                name: "sweep_milli_degrees",
                label: "Sweep",
                min: -180000,
                max: 180000,
                unit: "millidegrees",
                neutral: 0,
            }],
            Self::ZoomBlur { .. } => &[EffectParameterSpec {
                name: "amount_basis_points",
                label: "Amount",
                min: 0,
                max: MAX_ZOOM_BLUR_BASIS_POINTS as i64,
                unit: "basis_points",
                neutral: 0,
            }],
            Self::Clarity { .. } => &[
                EffectParameterSpec {
                    name: "amount_basis_points",
                    label: "Clarity",
                    min: 0,
                    max: 10000,
                    unit: "basis_points",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "radius_milli",
                    label: "Radius",
                    min: 1000,
                    max: 64000,
                    unit: "milli",
                    neutral: 1000,
                },
            ],
            Self::Pixelate { .. } => &[EffectParameterSpec {
                name: "size_milli",
                label: "Block size",
                min: 1000,
                max: 200000,
                unit: "milli",
                neutral: 1000,
            }],
            Self::Glitch { .. } => &[
                EffectParameterSpec {
                    name: "distance_milli",
                    label: "Displacement",
                    min: 0,
                    max: 200000,
                    unit: "milli",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "band_milli",
                    label: "Band height",
                    min: 10,
                    max: 1000,
                    unit: "milli",
                    neutral: 10,
                },
            ],
            Self::EdgeDetect { .. } => &[EffectParameterSpec {
                name: "amount_basis_points",
                label: "Edge strength",
                min: 0,
                max: 10000,
                unit: "basis_points",
                neutral: 0,
            }],
            Self::Sketch { .. } => &[EffectParameterSpec {
                name: "amount_basis_points",
                label: "Pencil strength",
                min: 0,
                max: 10000,
                unit: "basis_points",
                neutral: 0,
            }],
            Self::Vhs { .. } => &[
                EffectParameterSpec {
                    name: "chroma_shift_milli",
                    label: "Chroma bleed",
                    min: 0,
                    max: 100000,
                    unit: "milli",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "scanline_basis_points",
                    label: "Scanlines",
                    min: 0,
                    max: 10000,
                    unit: "basis_points",
                    neutral: 0,
                },
            ],
            Self::ShadowHighlight { .. } => &[
                EffectParameterSpec {
                    name: "lift_basis_points",
                    label: "Lift shadows",
                    min: 0,
                    max: 10000,
                    unit: "basis_points",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "recover_basis_points",
                    label: "Recover highlights",
                    min: 0,
                    max: 10000,
                    unit: "basis_points",
                    neutral: 0,
                },
            ],
            Self::Glow { .. } => &[
                EffectParameterSpec {
                    name: "radius_milli",
                    label: "Radius",
                    min: 0,
                    max: 128000,
                    unit: "milli",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "amount_basis_points",
                    label: "Amount",
                    min: 0,
                    max: 10000,
                    unit: "basis_points",
                    neutral: 0,
                },
            ],
            Self::Grain { .. } => &[
                EffectParameterSpec {
                    name: "amount_basis_points",
                    label: "Amount",
                    min: 0,
                    max: 10000,
                    unit: "basis_points",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "size_hundredths",
                    label: "Size",
                    min: 1,
                    max: 16,
                    unit: "hundredths",
                    neutral: 1,
                },
            ],
            Self::Sharpen { .. } => &[
                EffectParameterSpec {
                    name: "amount_milli",
                    label: "Amount",
                    min: 0,
                    max: 4000,
                    unit: "milli",
                    neutral: 0,
                },
                EffectParameterSpec {
                    name: "radius_milli",
                    label: "Radius",
                    min: 0,
                    max: 32000,
                    unit: "milli",
                    neutral: 0,
                },
            ],
            Self::Posterize { .. } => &[EffectParameterSpec {
                name: "levels",
                label: "Levels",
                min: 2,
                max: 64,
                unit: "levels",
                neutral: 64,
            }],
        }
    }

    /// The values this effect carries, in the same order as `parameters`.
    pub const fn parameter_values(self) -> [i64; 2] {
        match self {
            Self::Brightness { amount_milli } => [amount_milli as i64, 0],
            Self::Contrast { amount_milli }
            | Self::Saturation { amount_milli }
            | Self::Vignette { amount_milli } => [amount_milli as i64, 0],
            Self::GaussianBlur { radius_milli } => [radius_milli as i64, 0],
            Self::Exposure { stops_milli } => [stops_milli as i64, 0],
            Self::Temperature { amount_milli }
            | Self::Tint { amount_milli }
            | Self::Vibrance { amount_milli } => [amount_milli as i64, 0],
            Self::HueRotate { degrees_milli } => [degrees_milli as i64, 0],
            Self::MotionBlur {
                distance_milli,
                angle_milli_degrees,
            } => [distance_milli as i64, angle_milli_degrees as i64],
            Self::SpinBlur {
                sweep_milli_degrees,
            } => [sweep_milli_degrees as i64, 0],
            Self::ZoomBlur {
                amount_basis_points,
            } => [amount_basis_points as i64, 0],
            Self::Glow {
                radius_milli,
                amount_basis_points,
            } => [radius_milli as i64, amount_basis_points as i64],
            Self::Grain {
                amount_basis_points,
                size_hundredths,
            } => [amount_basis_points as i64, size_hundredths as i64],
            Self::Sharpen {
                amount_milli,
                radius_milli,
            } => [amount_milli as i64, radius_milli as i64],
            Self::Posterize { levels } => [levels as i64, 0],
            Self::ShadowHighlight {
                lift_basis_points,
                recover_basis_points,
            } => [lift_basis_points as i64, recover_basis_points as i64],
            Self::Clarity {
                amount_basis_points,
                radius_milli,
            } => [amount_basis_points as i64, radius_milli as i64],
            Self::Pixelate { size_milli } => [size_milli as i64, 0],
            Self::Glitch {
                distance_milli,
                band_milli,
            } => [distance_milli as i64, band_milli as i64],
            Self::EdgeDetect {
                amount_basis_points,
            } => [amount_basis_points as i64, 0],
            Self::Sketch {
                amount_basis_points,
            } => [amount_basis_points as i64, 0],
            Self::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => [chroma_shift_milli as i64, scanline_basis_points as i64],
        }
    }

    /// One parameter's value, addressed by the NAME its schema publishes.
    ///
    /// The names were decoration before this. `from_wire_values` reads three
    /// positional slots — `amount_milli`, `radius_milli`, `levels` — which are a
    /// WIRE shape, not the effect's own: `Glitch` carries its band through the
    /// amount slot and its distance through the radius one, the exact opposite of
    /// the order its schema publishes, and `Grain` carries its amount through the
    /// amount slot but its grain size through the radius one. Every caller that
    /// wanted one number had to know which of those two it landed in. A name
    /// cannot be transposed, and the schema already publishes the names.
    pub fn parameter_named(&self, name: &str) -> Option<i64> {
        let specs = self.parameters();
        let values = self.parameter_values();
        let index = specs.iter().position(|spec| spec.name == name)?;
        values.get(index).copied()
    }

    /// This effect with one parameter replaced, addressed by name.
    ///
    /// `None` when the effect has no such parameter or the value is outside the
    /// range its schema declares: a bound checked here is a bound no caller can
    /// forget, and the alternative is a project that saves and then fails to
    /// render.
    pub fn with_parameter(self, name: &str, value: i64) -> Option<Self> {
        let specs = self.parameters();
        let index = specs.iter().position(|spec| spec.name == name)?;
        if !specs[index].holds(value) {
            return None;
        }
        let mut values = self.parameter_values();
        values[index] = value;
        self.with_parameter_values(&values)
    }

    /// Rebuilds this effect from its values, in `parameter_values` order.
    ///
    /// Private on purpose: the public route is `with_parameter`, which takes a
    /// name. A caller outside this module that wrote a position would be free to
    /// write the wrong one.
    ///
    /// Written per kind rather than routed through `from_wire_values`, because
    /// the two orders differ: this one follows the SCHEMA, and `from_wire_values`
    /// follows the wire slots. `Glitch` is the effect where that matters —
    /// schema `(distance, band)`, slots `(band, distance)` — and delegating would
    /// put each number in the other's field, silently, because both are numbers.
    /// A table that can be wrong needs a lane that says when it is:
    /// `every_effect_reads_back_the_values_it_publishes` walks the catalogue.
    fn with_parameter_values(self, values: &[i64; 2]) -> Option<Self> {
        let [first, second] = *values;
        let i16_first = || i16::try_from(first).ok();
        let u16_first = || u16::try_from(first).ok();
        let u32_second = || u32::try_from(second).ok();
        let u16_second = || u16::try_from(second).ok();
        let u8_first = || u8::try_from(first).ok();
        let u8_second = || u8::try_from(second).ok();
        Some(match self {
            Self::Brightness { .. } => Self::Brightness {
                amount_milli: i16_first()?,
            },
            Self::Contrast { .. } => Self::Contrast {
                amount_milli: u16_first()?,
            },
            Self::Saturation { .. } => Self::Saturation {
                amount_milli: u16_first()?,
            },
            Self::Vignette { .. } => Self::Vignette {
                amount_milli: u16_first()?,
            },
            Self::GaussianBlur { .. } => Self::GaussianBlur {
                radius_milli: u32::try_from(first).ok()?,
            },
            Self::Exposure { .. } => Self::Exposure {
                stops_milli: i16_first()?,
            },
            Self::Temperature { .. } => Self::Temperature {
                amount_milli: i16_first()?,
            },
            Self::Tint { .. } => Self::Tint {
                amount_milli: i16_first()?,
            },
            Self::Vibrance { .. } => Self::Vibrance {
                amount_milli: i16_first()?,
            },
            Self::HueRotate { .. } => Self::HueRotate {
                degrees_milli: i32::try_from(first).ok()?,
            },
            Self::MotionBlur { .. } => Self::MotionBlur {
                distance_milli: u32::try_from(first).ok()?,
                angle_milli_degrees: i32::try_from(second).ok()?,
            },
            Self::SpinBlur { .. } => Self::SpinBlur {
                sweep_milli_degrees: i32::try_from(first).ok()?,
            },
            Self::ZoomBlur { .. } => Self::ZoomBlur {
                amount_basis_points: u16_first()?,
            },
            // The radius comes FIRST in this effect's schema, because a glow with
            // no radius has nothing to spread however strong it is.
            Self::Glow { .. } => Self::Glow {
                radius_milli: u32::try_from(first).ok()?,
                amount_basis_points: u16_second()?,
            },
            Self::Grain { .. } => Self::Grain {
                amount_basis_points: u16_first()?,
                size_hundredths: u8_second()?,
            },
            Self::Sharpen { .. } => Self::Sharpen {
                amount_milli: u16_first()?,
                radius_milli: u32::try_from(second).ok()?,
            },
            Self::Posterize { .. } => Self::Posterize {
                levels: u8_first()?,
            },
            Self::ShadowHighlight { .. } => Self::ShadowHighlight {
                lift_basis_points: u16_first()?,
                recover_basis_points: u16_second()?,
            },
            Self::Clarity { .. } => Self::Clarity {
                amount_basis_points: u16_first()?,
                radius_milli: u32::try_from(second).ok()?,
            },
            Self::Pixelate { .. } => Self::Pixelate {
                size_milli: u32::try_from(first).ok()?,
            },
            Self::Glitch { .. } => Self::Glitch {
                distance_milli: u32::try_from(first).ok()?,
                band_milli: u32_second()?,
            },
            Self::EdgeDetect { .. } => Self::EdgeDetect {
                amount_basis_points: u16_first()?,
            },
            Self::Sketch { .. } => Self::Sketch {
                amount_basis_points: u16_first()?,
            },
            Self::Vhs { .. } => Self::Vhs {
                chroma_shift_milli: u32::try_from(first).ok()?,
                scanline_basis_points: u16_second()?,
            },
        })
    }

    /// Every parameter, as the pairs a caller asked for.
    pub fn parameters_named(&self) -> Vec<(&'static str, i64)> {
        let values = self.parameter_values();
        self.parameters()
            .iter()
            .enumerate()
            .map(|(index, spec)| (spec.name, values.get(index).copied().unwrap_or(0)))
            .collect()
    }

    /// Whether every value this effect carries is inside the range its own
    /// schema declares.
    ///
    /// Public because the renderer used to keep a second, hand-written copy of
    /// these bounds and reject a frame the project had already accepted. There is
    /// one rule, so there is one function.
    pub fn is_valid(self) -> bool {
        let specs = self.parameters();
        let values = self.parameter_values();
        if specs.len() > values.len() {
            return false;
        }
        specs
            .iter()
            .zip(values)
            .all(|(spec, value)| spec.holds(value))
    }

    /// Whether drawing this effect with the value it carries changes anything.
    ///
    /// The catalogue needs this: an entry that exists to be applied must not have
    /// an identity default, because applying it would read as a broken button.
    pub fn changes_the_picture(self) -> bool {
        match self {
            Self::Brightness { amount_milli } => amount_milli != 0,
            // Contrast and saturation are GAINS: their identity is 1.0, which is
            // stored as 1_000 milli, not zero. Answering `!= 0` here reported a
            // neutral grade as work, which cost a full rewrite of every frame and
            // told a person their grade was doing something it was not.
            Self::Contrast { amount_milli } | Self::Saturation { amount_milli } => {
                amount_milli != 1_000
            }
            Self::Vignette { amount_milli } => amount_milli != 0,
            Self::GaussianBlur { radius_milli } => radius_milli != 0,
            Self::Exposure { stops_milli } => stops_milli != 0,
            Self::Temperature { amount_milli }
            | Self::Tint { amount_milli }
            | Self::Vibrance { amount_milli } => amount_milli != 0,
            Self::HueRotate { degrees_milli } => degrees_milli % 360_000 != 0,
            // A zero-distance streak draws the source unchanged, whatever its
            // angle: an entry that applies nothing is a button that does nothing.
            Self::MotionBlur { distance_milli, .. } => distance_milli != 0,
            Self::SpinBlur {
                sweep_milli_degrees,
            } => sweep_milli_degrees != 0,
            Self::ZoomBlur {
                amount_basis_points,
            } => amount_basis_points != 0,
            // A glow with no radius or no amount adds nothing, and a grain with no
            // amount is invisible: an entry that applies nothing is a button that
            // does nothing.
            Self::Glow {
                radius_milli,
                amount_basis_points,
            } => radius_milli != 0 && amount_basis_points != 0,
            Self::Grain {
                amount_basis_points,
                ..
            } => amount_basis_points != 0,
            Self::Sharpen {
                amount_milli,
                radius_milli,
            } => amount_milli != 0 && radius_milli != 0,
            Self::Posterize { levels } => levels < 64,
            // Both amounts at zero is a curve that maps every value to itself.
            Self::ShadowHighlight {
                lift_basis_points,
                recover_basis_points,
            } => lift_basis_points != 0 || recover_basis_points != 0,
            Self::Clarity {
                amount_basis_points,
                ..
            } => amount_basis_points != 0,
            // A block smaller than one pixel would average each pixel with
            // itself, so it is a no-op rather than a valid effect.
            Self::Pixelate { size_milli } => size_milli > 1_000,
            // A displacement of zero, or a band taller than any displacement
            // could show, draws the frame it was given.
            Self::Glitch {
                distance_milli,
                band_milli,
            } => distance_milli != 0 && band_milli != 0,
            Self::EdgeDetect {
                amount_basis_points,
            } => amount_basis_points != 0,
            Self::Sketch {
                amount_basis_points,
            } => amount_basis_points != 0,
            Self::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => chroma_shift_milli != 0 || scanline_basis_points != 0,
        }
    }

    /// The effect a row means when a file names its kind and a set of controls.
    ///
    /// The controls arrive by NAME, and any the row does not carry stay at the
    /// schema's neutral value — which is what makes a stored effect row additive:
    /// a build that never heard of a parameter still writes an effect that keeps
    /// its picture, because "absent" and "no change" are the same thing here.
    ///
    /// Three refusals, each naming what it refused. A name this build has no
    /// variant for is a row written by a newer build. A parameter name this kind
    /// does not publish is the same thing one level down, and saying so is why the
    /// parameter set is a map rather than a struct: a later build's extra control
    /// arrives as a name rather than as an unrecognised field of a struct that this
    /// build would report as damage.
    pub fn from_parameters<'a, I>(id: &str, parameters: I) -> Result<Self, EffectParameterError>
    where
        I: IntoIterator<Item = (&'a str, i64)>,
    {
        let Some(effect) = Self::zero_of(id) else {
            return Err(EffectParameterError::UnknownKind(id.to_owned()));
        };
        let specs = effect.parameters();
        // Seeded from the schema, not from the placeholder instance: a control the
        // row omits has to be the value that leaves the picture alone, and taking
        // it from the instance would make `zero_of` a second neutral table that
        // could disagree with the first.
        let mut values = [0_i64; 2];
        for (index, spec) in specs.iter().enumerate() {
            if let Some(slot) = values.get_mut(index) {
                *slot = spec.neutral;
            }
        }
        for (name, value) in parameters {
            let Some(index) = specs.iter().position(|spec| spec.name == name) else {
                return Err(EffectParameterError::UnknownParameter {
                    kind: id.to_owned(),
                    name: name.to_owned(),
                });
            };
            if !specs[index].holds(value) {
                return Err(EffectParameterError::OutOfRange {
                    kind: id.to_owned(),
                    name: name.to_owned(),
                    value,
                });
            }
            values[index] = value;
        }
        effect
            .with_parameter_values(&values)
            .ok_or_else(|| EffectParameterError::OutOfRange {
                kind: id.to_owned(),
                name: specs[0].name.to_owned(),
                value: values[0],
            })
    }

    /// Every control this effect carries, with the neutral one left out.
    ///
    /// What a file writes. A neutral control is omitted because a reader already
    /// reads a missing control as neutral, so writing it would only be a longer
    /// way of saying nothing — and omitting it is what lets a build that adds a
    /// control write files an older build still opens.
    pub fn stored_parameters(&self) -> Vec<(&'static str, i64)> {
        self.parameters_named()
            .into_iter()
            .filter(|(name, value)| {
                self.parameters()
                    .iter()
                    .find(|spec| spec.name == *name)
                    .is_some_and(|spec| spec.neutral != *value)
            })
            .collect()
    }

    /// One instance of a kind, before any control is set.
    ///
    /// The values are placeholders and `from_parameters` never reads them: it seeds
    /// every slot from `parameters()`. They exist because a variant has to name its
    /// fields, and this is the one place that maps a wire name to a constructor, so
    /// the loader does not carry a second list of kinds.
    const fn zero_of(id: &str) -> Option<Self> {
        Some(match id.as_bytes() {
            b"brightness" => Self::Brightness { amount_milli: 0 },
            b"contrast" => Self::Contrast {
                amount_milli: 1_000,
            },
            b"saturation" => Self::Saturation {
                amount_milli: 1_000,
            },
            b"gaussian_blur" => Self::GaussianBlur { radius_milli: 0 },
            b"exposure" => Self::Exposure { stops_milli: 0 },
            b"temperature" => Self::Temperature { amount_milli: 0 },
            b"tint" => Self::Tint { amount_milli: 0 },
            b"vibrance" => Self::Vibrance { amount_milli: 0 },
            b"vignette" => Self::Vignette { amount_milli: 0 },
            b"sharpen" => Self::Sharpen {
                amount_milli: 0,
                radius_milli: 0,
            },
            b"posterize" => Self::Posterize { levels: 64 },
            b"hue_rotate" => Self::HueRotate { degrees_milli: 0 },
            b"motion_blur" => Self::MotionBlur {
                distance_milli: 0,
                angle_milli_degrees: 0,
            },
            b"spin_blur" => Self::SpinBlur {
                sweep_milli_degrees: 0,
            },
            b"zoom_blur" => Self::ZoomBlur {
                amount_basis_points: 0,
            },
            b"glow" => Self::Glow {
                radius_milli: 0,
                amount_basis_points: 0,
            },
            b"grain" => Self::Grain {
                amount_basis_points: 0,
                size_hundredths: 1,
            },
            b"shadow_highlight" => Self::ShadowHighlight {
                lift_basis_points: 0,
                recover_basis_points: 0,
            },
            b"clarity" => Self::Clarity {
                amount_basis_points: 0,
                radius_milli: 1_000,
            },
            b"pixelate" => Self::Pixelate { size_milli: 1_000 },
            b"glitch" => Self::Glitch {
                distance_milli: 0,
                band_milli: 10,
            },
            b"edge_detect" => Self::EdgeDetect {
                amount_basis_points: 0,
            },
            b"sketch" => Self::Sketch {
                amount_basis_points: 0,
            },
            b"vhs" => Self::Vhs {
                chroma_shift_milli: 0,
                scanline_basis_points: 0,
            },
            _ => return None,
        })
    }

    /// The effect's stable wire name, which is also what the CLI accepts.
    /// Builds an effect from its wire name and the values a view carries.
    ///
    /// The inverse of `wire_name` plus `preset_values`, in one place, because two
    /// callers that each wrote their own table would be free to disagree about
    /// which value slot belongs to which field — and the disagreement would show
    /// up as a wrong picture rather than a compile error.
    ///
    /// A name this build does not know, or a missing required value, is `None`:
    /// refusing to build is honest, and the caller reports it.
    pub fn from_wire_values(
        id: &str,
        amount_milli: Option<i32>,
        radius_milli: Option<u32>,
        levels: Option<u8>,
    ) -> Option<Self> {
        let amount_i16 = || amount_milli.and_then(|value| i16::try_from(value).ok());
        let amount_u16 = || amount_milli.and_then(|value| u16::try_from(value).ok());
        Some(match id {
            "brightness" => Self::Brightness {
                amount_milli: amount_i16()?,
            },
            "contrast" => Self::Contrast {
                amount_milli: amount_u16()?,
            },
            "saturation" => Self::Saturation {
                amount_milli: amount_u16()?,
            },
            "gaussian_blur" => Self::GaussianBlur {
                radius_milli: radius_milli?,
            },
            "exposure" => Self::Exposure {
                stops_milli: amount_i16()?,
            },
            "temperature" => Self::Temperature {
                amount_milli: amount_i16()?,
            },
            "tint" => Self::Tint {
                amount_milli: amount_i16()?,
            },
            "vibrance" => Self::Vibrance {
                amount_milli: amount_i16()?,
            },
            "vignette" => Self::Vignette {
                amount_milli: amount_u16()?,
            },
            "sharpen" => Self::Sharpen {
                amount_milli: amount_u16()?,
                radius_milli: radius_milli?,
            },
            "posterize" => Self::Posterize { levels: levels? },
            "hue_rotate" => Self::HueRotate {
                degrees_milli: amount_milli?,
            },
            "motion_blur" => Self::MotionBlur {
                distance_milli: u32::try_from(amount_milli?).ok()?,
                angle_milli_degrees: radius_milli.and_then(|r| i32::try_from(r).ok())?,
            },
            "spin_blur" => Self::SpinBlur {
                sweep_milli_degrees: amount_milli?,
            },
            "zoom_blur" => Self::ZoomBlur {
                amount_basis_points: u16::try_from(amount_milli?).ok()?,
            },
            "glow" => Self::Glow {
                radius_milli: radius_milli?,
                amount_basis_points: u16::try_from(amount_milli?).ok()?,
            },
            "grain" => Self::Grain {
                amount_basis_points: u16::try_from(amount_milli?).ok()?,
                size_hundredths: u8::try_from(radius_milli?).ok()?,
            },
            "pixelate" => Self::Pixelate {
                size_milli: radius_milli?,
            },
            "glitch" => Self::Glitch {
                distance_milli: radius_milli?,
                band_milli: u32::try_from(amount_milli?).ok()?,
            },
            "edge_detect" => Self::EdgeDetect {
                amount_basis_points: amount_u16()?,
            },
            "sketch" => Self::Sketch {
                amount_basis_points: amount_u16()?,
            },
            "vhs" => Self::Vhs {
                chroma_shift_milli: radius_milli?,
                scanline_basis_points: amount_u16()?,
            },
            "clarity" => Self::Clarity {
                amount_basis_points: amount_u16()?,
                radius_milli: radius_milli?,
            },
            "shadow_highlight" => Self::ShadowHighlight {
                lift_basis_points: u16::try_from(amount_milli?).ok()?,
                recover_basis_points: u16::try_from(radius_milli?).ok()?,
            },
            _ => return None,
        })
    }

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Brightness { .. } => "brightness",
            Self::Contrast { .. } => "contrast",
            Self::Saturation { .. } => "saturation",
            Self::GaussianBlur { .. } => "gaussian_blur",
            Self::Exposure { .. } => "exposure",
            Self::Temperature { .. } => "temperature",
            Self::Tint { .. } => "tint",
            Self::Vibrance { .. } => "vibrance",
            Self::Vignette { .. } => "vignette",
            Self::Sharpen { .. } => "sharpen",
            Self::Posterize { .. } => "posterize",
            Self::HueRotate { .. } => "hue_rotate",
            Self::MotionBlur { .. } => "motion_blur",
            Self::SpinBlur { .. } => "spin_blur",
            Self::ZoomBlur { .. } => "zoom_blur",
            Self::Glow { .. } => "glow",
            Self::Grain { .. } => "grain",
            Self::ShadowHighlight { .. } => "shadow_highlight",
            Self::Clarity { .. } => "clarity",
            Self::Pixelate { .. } => "pixelate",
            Self::Glitch { .. } => "glitch",
            Self::EdgeDetect { .. } => "edge_detect",
            Self::Sketch { .. } => "sketch",
            Self::Vhs { .. } => "vhs",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    CrossDissolve,
    FadeThroughBlack,
    Wipe,
    /// Fades through white rather than black: a flash, and the honest way to
    /// open on a bright scene.
    FadeThroughWhite,
    /// A wipe along the frame's diagonal. A horizontal wipe cannot reveal a
    /// corner without a horizontal band of the picture arriving first.
    WipeDiagonal,
    /// A circular reveal growing from the centre — the iris.
    IrisCircle,
    /// Two doors opening from the centre outward.
    BarnDoor,
    /// A sweep around the frame's centre, like a clock hand.
    WipeRadial,
    /// The picture pushes in from the right, carrying the frame with it. A
    /// movement transition moves the picture; it does not merely reveal it.
    PushLeft,
    /// A horizontal row-displacement glitch, deterministic in the progress so
    /// preview and export draw the same frame.
    Glitch,
    /// A fast horizontal smear with a travelling blur: the picture whips past
    /// rather than being pushed or revealed.
    ///
    /// Unlike [`Self::PushLeft`] the layer's pixels are not merely translated —
    /// they are *smeared* along the travel direction, falling off exponentially
    /// behind the leading edge, which is what distinguishes a whip pan from a
    /// push. The smear length is a fraction of the frame so the transition looks
    /// the same at any resolution.
    WhipPan,
    /// Warm light leaks in from the frame edges, additive on top of the picture.
    ///
    /// The leak advances with progress, so it arrives rather than simply being
    /// present; its colour is warm and its falloff is radial from two off-centre
    /// sources so it reads as light through a gap rather than a vignette.
    LightLeak,
    /// A film burn: the frame is eaten by a bright, scorched edge advancing from
    /// one side, leaving dark scorch behind it.
    ///
    /// This is a *destroying* reveal, unlike a wipe which hides by alpha: the
    /// burned region keeps its alpha and goes to a hot then dead colour, which is
    /// why it reads as film rather than as a mask.
    FilmBurn,
    /// A morph in the sense this compositor can honestly deliver: the outgoing
    /// picture is displaced toward the incoming one while both dissolve, so edges
    /// travel instead of cross-fading in place.
    ///
    /// It is **not** an optical-flow morph — that needs the two frames' motion
    /// fields, and the renderer is handed one composited picture at a time. The
    /// doc comment says so because calling this "morph" without the qualifier
    /// would overclaim what the picture does.
    Morph,
}

/// How a transition looks at the instant it begins, which is a duty every kind has.
///
/// Declared beside the kinds rather than in the renderer and again in a test: the
/// previous version of the contract lane carried its own two-arm list of which kinds
/// fade through a colour, and adding a kind meant remembering to extend it — the
/// exact duplication that let four bounds tables disagree. A kind now states its own
/// arrival, and the renderer and the lane both read it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitionArrival {
    /// At progress 0 nothing of the layer is visible: alpha reaches zero.
    AlphaCut,
    /// At progress 0 the frame is entirely this colour with alpha opaque.
    TargetColour(u8, u8, u8),
}

impl TransitionKind {
    /// What this kind looks like at the instant it begins.
    pub const fn arrival(self) -> TransitionArrival {
        match self {
            Self::CrossDissolve
            | Self::Wipe
            | Self::WipeDiagonal
            | Self::IrisCircle
            | Self::BarnDoor
            | Self::WipeRadial
            | Self::PushLeft
            | Self::Glitch
            | Self::WhipPan
            | Self::Morph => TransitionArrival::AlphaCut,
            Self::FadeThroughBlack => TransitionArrival::TargetColour(0, 0, 0),
            Self::FadeThroughWhite => TransitionArrival::TargetColour(255, 255, 255),
            // The leak arrives as light, so the empty state is the leak's own warm
            // colour rather than transparency — a clip that opened out of a
            // transparent hole would read as a fade, not as light.
            Self::LightLeak => TransitionArrival::TargetColour(255, 186, 122),
            // A burn is complete at the start, so the empty state is scorched film
            // base, not black: the emulsion is gone but the material is not.
            Self::FilmBurn => TransitionArrival::TargetColour(26, 18, 14),
        }
    }

    /// The kind's stable wire name, which is also what the CLI and MCP accept.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::CrossDissolve => "cross_dissolve",
            Self::FadeThroughBlack => "fade_through_black",
            Self::Wipe => "wipe",
            Self::FadeThroughWhite => "fade_through_white",
            Self::WipeDiagonal => "wipe_diagonal",
            Self::IrisCircle => "iris_circle",
            Self::BarnDoor => "barn_door",
            Self::WipeRadial => "wipe_radial",
            Self::PushLeft => "push_left",
            Self::Glitch => "glitch",
            Self::WhipPan => "whip_pan",
            Self::LightLeak => "light_leak",
            Self::FilmBurn => "film_burn",
            Self::Morph => "morph",
        }
    }

    /// Parses a wire name. `wipe-linear` and `wipe` mean the same thing, because
    /// the original kind was simply called `wipe` before there were others.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "cross_dissolve" | "cross-dissolve" | "cross" => Some(Self::CrossDissolve),
            "fade_through_black" | "fade-through-black" | "black" => Some(Self::FadeThroughBlack),
            "fade_through_white" | "fade-through-white" | "white" => Some(Self::FadeThroughWhite),
            "wipe" | "wipe_linear" | "wipe-linear" => Some(Self::Wipe),
            "wipe_diagonal" | "wipe-diagonal" | "diagonal" => Some(Self::WipeDiagonal),
            "iris_circle" | "iris-circle" | "iris" => Some(Self::IrisCircle),
            "barn_door" | "barn-door" | "barn" => Some(Self::BarnDoor),
            "wipe_radial" | "wipe-radial" | "radial" | "clock" => Some(Self::WipeRadial),
            "push_left" | "push-left" | "push" => Some(Self::PushLeft),
            "glitch" => Some(Self::Glitch),
            "whip_pan" | "whip-pan" | "whip" => Some(Self::WhipPan),
            "light_leak" | "light-leak" | "leak" => Some(Self::LightLeak),
            "film_burn" | "film-burn" | "burn" => Some(Self::FilmBurn),
            "morph" | "displace" => Some(Self::Morph),
            _ => None,
        }
    }

    /// The transition's human name, for a picker and an error message.
    pub const fn label(self) -> &'static str {
        match self {
            Self::CrossDissolve => "Cross dissolve",
            Self::FadeThroughBlack => "Fade through black",
            Self::FadeThroughWhite => "Fade through white",
            Self::Wipe => "Wipe",
            Self::WipeDiagonal => "Diagonal wipe",
            Self::IrisCircle => "Iris",
            Self::BarnDoor => "Barn door",
            Self::WipeRadial => "Radial wipe",
            Self::PushLeft => "Push left",
            Self::Glitch => "Glitch",
            Self::WhipPan => "Whip pan",
            Self::LightLeak => "Light leak",
            Self::FilmBurn => "Film burn",
            Self::Morph => "Morph",
        }
    }

    pub const ALL: [Self; 14] = [
        Self::CrossDissolve,
        Self::FadeThroughBlack,
        Self::FadeThroughWhite,
        Self::Wipe,
        Self::WipeDiagonal,
        Self::IrisCircle,
        Self::BarnDoor,
        Self::WipeRadial,
        Self::PushLeft,
        Self::Glitch,
        Self::WhipPan,
        Self::LightLeak,
        Self::FilmBurn,
        Self::Morph,
    ];
}

/// How a transition spends its time between its two ends.
///
/// A kind says WHAT the join looks like; the easing says how fast it gets there.
/// A cross dissolve that spends most of its length already half-done reads as a
/// late cut, and a whip pan that starts slowly does not read as a whip at all —
/// which is why a transition is not fully described by its kind and its length.
///
/// The curve is applied to the progress a transition is drawn at, BEFORE the
/// kind sees it, so every kind is shaped by the same one function. Easing MUST
/// leave both ENDS exact — `0` maps to `0` and `1` to `1` — because a
/// transition's arrival state (`TransitionArrival`) is a contract with the
/// renderer and a curve that moved its endpoints would change what a cut starts
/// from.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionEasing {
    /// Constant speed: the picture changes at the same rate throughout.
    #[default]
    Linear,
    /// Starts slowly and accelerates into the end — the pace of something being
    /// pulled away.
    EaseIn,
    /// Starts fast and settles — the pace of something arriving and stopping.
    EaseOut,
    /// Both ends slowed, which is the curve that reads as "deliberate" rather
    /// than as a mechanism.
    EaseInOut,
}

impl TransitionEasing {
    pub const ALL: [Self; 4] = [Self::Linear, Self::EaseIn, Self::EaseOut, Self::EaseInOut];

    /// The wire name, which is also what the CLI and a preset store.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease_in",
            Self::EaseOut => "ease_out",
            Self::EaseInOut => "ease_in_out",
        }
    }

    /// The word a picker puts on the control.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Steady",
            Self::EaseIn => "Accelerating",
            Self::EaseOut => "Settling",
            Self::EaseInOut => "Deliberate",
        }
    }

    /// Parses a wire name, accepting the hyphenated spelling a person types.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "linear" | "steady" | "none" => Some(Self::Linear),
            "ease_in" | "ease-in" | "in" | "accelerate" => Some(Self::EaseIn),
            "ease_out" | "ease-out" | "out" | "settle" => Some(Self::EaseOut),
            "ease_in_out" | "ease-in-out" | "in_out" | "both" => Some(Self::EaseInOut),
            _ => None,
        }
    }

    /// The progress a transition is drawn at, from the linear fraction elapsed.
    ///
    /// Quadratic rather than cubic: at a quarter-second a third-order curve is
    /// indistinguishable from a second-order one on screen, and the quadratic
    /// pair composes to an ease-in-out that is exactly the two halves of the
    /// same curve — which is the property a lane can check.
    ///
    /// Both ends are exact for every variant, which is the invariant the
    /// arrival contract depends on.
    pub fn shape(self, progress: f32) -> f32 {
        let progress = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => progress,
            Self::EaseIn => progress * progress,
            Self::EaseOut => {
                let remaining = 1.0 - progress;
                1.0 - remaining * remaining
            }
            Self::EaseInOut => {
                if progress <= 0.5 {
                    2.0 * progress * progress
                } else {
                    let remaining = 1.0 - progress;
                    1.0 - 2.0 * remaining * remaining
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionReference {
    pub kind: TransitionKind,
    pub duration: RationalTime,
    /// How the join spends its time. Omitted from the file when steady, so a
    /// project written before easing existed opens and draws exactly as it did.
    #[serde(default, skip_serializing_if = "is_linear_easing")]
    pub easing: TransitionEasing,
}

const fn is_linear_easing(easing: &TransitionEasing) -> bool {
    matches!(easing, TransitionEasing::Linear)
}

/// A lookup table applied to a layer.
///
/// The `name` is the table's identity in the project's own library, so a project
/// travels with its grade instead of pointing at a path on one machine.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LutReference {
    /// The table's name in the project library.
    pub name: String,
    /// How much of the table to apply, in basis points: 0 is none, 10 000 is all.
    /// Half intensity is how a heavy look is made usable on one shot without
    /// editing the table.
    pub amount_basis_points: u16,
}

impl LutReference {
    pub const FULL: u16 = 10_000;

    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty() && self.amount_basis_points <= Self::FULL
    }

    /// Whether the reference asks for no change at all.
    pub fn is_inert(&self) -> bool {
        self.amount_basis_points == 0
    }
}

/// A shader applied to a layer, named in the project's own library.
///
/// The reference names rather than embeds, for the same reason a lookup table does:
/// a project travels with what it needs, and the same shader used on six layers is
/// one thing to edit rather than six. `or_core` cannot judge the source — it may not
/// depend on a graphics stack — so a name that resolves to nothing draws the layer
/// unshaded rather than refusing the frame, which is the difference between one
/// missing look and a project that will not open.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderReference {
    /// The shader's name in the project library.
    pub name: String,
    /// How much of the shader's answer to mix in, in basis points: 0 is none,
    /// 10 000 is the shader's own picture. Half intensity is what makes an
    /// opinionated look usable on one shot without editing the source.
    pub amount_basis_points: u16,
    /// Values the shader reads from its parameter block, in order, each in
    /// **thousandths** of the number the shader will see.
    ///
    /// Integer thousandths rather than a float, for the reason every other value in
    /// this project is an integer: two projects that were edited the same way must
    /// encode the same bytes, and `0.1 + 0.2` is not `0.3` in a format that stores
    /// what the machine happened to round to. A shader needing finer than a
    /// thousandth is a shader whose dial is a different kind of dial.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<i32>,
}

impl ShaderReference {
    pub const FULL: u16 = 10_000;

    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self.amount_basis_points <= Self::FULL
            && self.parameters.len() <= MAX_SHADER_PARAMETERS
            // The renderer turns each of these into a float by dividing by a
            // thousand, so a value outside this range would reach the device as a
            // number nobody could have typed.
            && self
                .parameters
                .iter()
                .all(|value| value.unsigned_abs() <= MAX_SHADER_PARAMETER_MILLI.unsigned_abs())
    }

    /// Whether the reference asks for no change at all.
    pub fn is_inert(&self) -> bool {
        self.amount_basis_points == 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualSettings {
    pub transform: Transform,
    pub crop: Crop,
    pub opacity: Opacity,
    /// How this layer combines with the picture under it. Omitted from the file
    /// when it is `Normal`, so a project written before blend modes existed opens
    /// and composites exactly as it did.
    #[serde(default, skip_serializing_if = "blend_mode_is_default")]
    pub blend: BlendMode,
    /// What part of this layer stays visible. Omitted from the file when unused,
    /// so a project written before masks existed opens and composites exactly as
    /// it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Mask>,
    /// A colour in this layer that becomes transparent. Omitted from the file
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chroma_key: Option<ChromaKey>,
    /// Model-assisted alpha matting for this layer. Omitted when unused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_removal: Option<BackgroundRemoval>,
    /// Where the picture's four corners go, so a flat source can sit on a
    /// surface that is not parallel to the camera. Omitted from the file when
    /// the pin is the identity, so a project that never pinned anything
    /// composites exactly as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_pin: Option<CornerPin>,
    /// Tone curves shaped for this layer: one master, one per channel, applied
    /// master-first. Omitted when every curve is the identity, so a project that
    /// never opened the curve editor carries nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curves: Option<ToneCurves>,
    /// Three colour wheels: shadows, midtones and highlights. Omitted when every
    /// wheel is neutral, so a project that never opened the grading panel carries
    /// nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheels: Option<crate::ColourWheels>,
    /// A colour lookup table applied to this layer. The table itself belongs to
    /// the project, because a 65-point cube is 3.3 MB of text and copying it into
    /// every clip's settings would bloat a hundred-clip project by hundreds of
    /// megabytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lut: Option<LutReference>,
    /// A shader drawn over this layer, and how much of it to mix in. Omitted when
    /// the layer is unshaded, so a project that never used one composites exactly
    /// as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader: Option<ShaderReference>,
    /// Keyframes that override the transform and opacity above for the frames
    /// they cover. Omitted from the file when unused, so a project written
    /// before animation existed opens unchanged.
    #[serde(default, skip_serializing_if = "ClipAnimation::is_empty")]
    pub animation: ClipAnimation,
    #[serde(deserialize_with = "crate::project_document::deserialize_effect_references")]
    pub effects: Vec<EffectReference>,
    /// One bit per entry of `effects`, set when that entry is switched off.
    ///
    /// A bypass has to keep the effect's parameters — comparing a grade against
    /// the picture without it is the whole point — so the stack is never
    /// rewritten to switch one off. A bitmask rather than a field inside each
    /// effect keeps `EffectReference` `Copy`, which the renderer and the bridge
    /// both rely on, and keeps the wire format of an unbounded stack unchanged:
    /// an all-off mask is omitted, so a project written before bypass existed
    /// reads exactly as it did.
    #[serde(default, skip_serializing_if = "is_empty_effect_bypass")]
    pub bypassed: u32,
    pub transition_in: Option<TransitionReference>,
    pub transition_out: Option<TransitionReference>,
    /// Settings for the audio a visual clip carries in its own media. Text and
    /// caption clips never contribute audio, so theirs stays at the default.
    #[serde(default)]
    pub audio: AudioSettings,
    /// Whether this clip grades the picture beneath it instead of drawing one.
    ///
    /// An adjustment layer has no picture of its own: it splits the stack in two,
    /// everything below composites into one picture, that picture is graded by
    /// `effects`/`curves`/`wheels`/`lut` with `mask` and `opacity` shaping the
    /// result, and the graded picture becomes the backdrop for everything above.
    /// `transform` and `crop` are irrelevant to it — there is nothing to move — and
    /// `is_valid_for_duration` still applies, because the keyframes and transitions
    /// on it are real.
    ///
    /// Omitted from the file when false, so a project written before adjustment
    /// layers existed opens exactly as it did.
    #[serde(default, skip_serializing_if = "is_false")]
    pub adjustment: bool,
}

/// `skip_serializing_if` for a flag whose `false` is the common case.
const fn is_false(value: &bool) -> bool {
    !*value
}

/// `skip_serializing_if` for the blend mode, kept free so the field can be
/// omitted from the file without an inline closure at every use.
fn blend_mode_is_default(mode: &BlendMode) -> bool {
    *mode == BlendMode::Normal
}

impl TransitionReference {
    /// The transition as it survives on a clip only `duration` long.
    ///
    /// A transition longer than the clip it sits on cannot be drawn, so an edit
    /// that makes a clip shorter shrinks the transition with it instead of
    /// refusing the edit. A clip is always at least one frame long, so the
    /// shrunk duration stays positive and the transition stays visible rather
    /// than silently disappearing.
    fn fitted_to(self, duration: RationalTime) -> Self {
        Self {
            duration: self.duration.min(duration),
            ..self
        }
    }
}

impl TransitionReference {
    /// The progress a transition is drawn at, given how far into it the playhead
    /// is.
    ///
    /// One function for both ends, because an easing means the same thing on
    /// screen whichever edge it sits on: `elapsed / duration` is the fraction of
    /// the transition that has HAPPENED, the easing shapes that fraction, and an
    /// outgoing transition draws the complement because its picture is on its way
    /// out. Without the complement an "accelerating" outgoing join would decelerate
    /// — the same curve read backwards.
    pub fn progress_at(&self, elapsed: RationalTime, entering: bool) -> Option<u16> {
        let numerator = i128::from(elapsed.numerator()) * i128::from(self.duration.denominator());
        let denominator = i128::from(elapsed.denominator()) * i128::from(self.duration.numerator());
        if denominator <= 0 {
            return None;
        }
        let elapsed = numerator.max(0) as f64 / denominator as f64;
        let elapsed = elapsed.clamp(0.0, 1.0);
        let shaped = f64::from(self.easing.shape(elapsed as f32));
        let drawn = if entering { shaped } else { 1.0 - shaped };
        Some((drawn * 10_000.0).round().clamp(0.0, 10_000.0) as u16)
    }
}

impl VisualSettings {
    /// The visual settings a piece of this clip keeps when its content is
    /// re-cut, as `TimelineClip::recut_settings` describes.
    ///
    /// `head` is how far into the clip the piece starts and `duration` is how
    /// long it lasts. `keeps_entrance` and `keeps_exit` say whether the piece
    /// still owns the clip's own first and last frame: a piece that starts or
    /// ends at a cut invented inside the clip drops the transition and audio
    /// fade at that edge, because the edge those belonged to now sits on
    /// another piece. Effects are static grades and stay on every piece.
    pub(crate) fn recut(
        self,
        head: RationalTime,
        duration: RationalTime,
        keeps_entrance: bool,
        keeps_exit: bool,
    ) -> Self {
        Self {
            animation: self.animation.recut(head, duration),
            transition_in: self
                .transition_in
                .filter(|_| keeps_entrance)
                .map(|transition| transition.fitted_to(duration)),
            transition_out: self
                .transition_out
                .filter(|_| keeps_exit)
                .map(|transition| transition.fitted_to(duration)),
            audio: self.audio.recut(duration, keeps_entrance, keeps_exit),
            ..self
        }
    }

    pub fn is_valid_for_duration(&self, duration: RationalTime) -> bool {
        self.transform.is_valid()
            && self.crop.is_valid()
            && self.opacity.is_valid()
            && self.animation.is_valid_for_duration(duration)
            && self.effects.len() <= MAX_CLIP_EFFECTS
            && self.effects.iter().all(|effect| effect.is_valid())
            // A bit that names no effect is a stale bypass from an earlier
            // stack; it would silently apply to whatever lands in that slot.
            && self.bypassed >> self.effects.len() == 0
            && [self.transition_in, self.transition_out]
                .into_iter()
                .flatten()
                .all(|transition| {
                    transition.duration.is_positive() && transition.duration <= duration
                })
            && self.audio.is_valid_for_duration(duration)
            && self.mask.is_none_or(|mask| mask.is_valid())
            && self.chroma_key.is_none_or(|key| key.is_valid())
            && self
                .background_removal
                .as_ref()
                .is_none_or(BackgroundRemoval::is_valid)
            // A pin whose corners do not make a quad has no transform to solve,
            // so a file that stores one is refused when it is loaded rather than
            // when the compositor reaches frame 400 and cannot draw it.
            && self.corner_pin.is_none_or(|pin| pin.is_valid())
            && self.wheels.is_none_or(|wheels| wheels.validate().is_ok())
            && self.shader.as_ref().is_none_or(|shader| shader.is_valid())
    }
}

impl Default for VisualSettings {
    fn default() -> Self {
        Self {
            transform: Transform::IDENTITY,
            crop: Crop::NONE,
            opacity: Opacity::OPAQUE,
            blend: BlendMode::Normal,
            mask: None,
            chroma_key: None,
            background_removal: None,
            corner_pin: None,
            curves: None,
            wheels: None,
            lut: None,
            shader: None,
            animation: ClipAnimation::default(),
            effects: Vec::new(),
            bypassed: 0,
            transition_in: None,
            transition_out: None,
            audio: AudioSettings::DEFAULT,
            adjustment: false,
        }
    }
}

/// One control point for a clip property, measured from the clip's own start.
///
/// Trimming a clip from the head keeps its keyframes attached to the picture
/// they animate because the offset moves with the content, not with the
/// timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    pub at: RationalTime,
    pub value: i32,
    #[serde(default)]
    pub easing: KeyframeEasing,
}

/// How the value travels from this keyframe to the next one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyframeEasing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// Overshoots the target and settles back, like a spring without ringing.
    EaseOutBack,
    /// Bounces a few times before resting on the target.
    EaseOutBounce,
    /// Holds the earlier keyframe's value until the next one, then steps to it.
    ///
    /// A step is how a counter digit or a typewriter reveal moves: nothing travels
    /// between the two points, so there is nothing to smooth. The same easing
    /// also holds across a partial segment cut from a ramp, which is why it is a
    /// first-class easing rather than a flag on the keyframe.
    Constant,
}

impl KeyframeEasing {
    pub const ALL: [Self; 7] = [
        Self::Linear,
        Self::EaseIn,
        Self::EaseOut,
        Self::EaseInOut,
        Self::EaseOutBack,
        Self::EaseOutBounce,
        Self::Constant,
    ];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease_in",
            Self::EaseOut => "ease_out",
            Self::EaseInOut => "ease_in_out",
            Self::EaseOutBack => "ease_out_back",
            Self::EaseOutBounce => "ease_out_bounce",
            Self::Constant => "constant",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|easing| easing.wire_name() == value.trim())
    }

    /// Applies the easing to a fraction of the segment, in permille.
    fn shape(self, permille: i32) -> f64 {
        let t = f64::from(permille) / 1_000.0;
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t * t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Self::EaseOutBack => {
                const C1: f64 = 1.701_58;
                const C3: f64 = C1 + 1.0;
                1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
            }
            // A hold: every fraction but the end is still the earlier value.
            Self::Constant => {
                if permille >= 1_000 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::EaseOutBounce => {
                const N1: f64 = 7.562_5;
                const D1: f64 = 2.75;
                if t < 1.0 / D1 {
                    N1 * t * t
                } else if t < 2.0 / D1 {
                    let t = t - 1.5 / D1;
                    N1 * t * t + 0.75
                } else if t < 2.5 / D1 {
                    let t = t - 2.25 / D1;
                    N1 * t * t + 0.937_5
                } else {
                    let t = t - 2.625 / D1;
                    N1 * t * t + 0.984_375
                }
            }
        }
    }
}

/// A sorted list of keyframes for one numeric channel.
///
/// An empty track means "use the clip's static value", which is what every
/// project written before animation existed meant.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyframeTrack {
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
}

impl KeyframeTrack {
    pub fn is_empty(&self) -> bool {
        self.keyframes.is_empty()
    }

    /// The value at `elapsed` seconds from the clip start.
    ///
    /// Before the first keyframe and after the last one the track holds the
    /// nearest value, so a clip that starts moving at 1 s is still while it
    /// waits instead of snapping out of the static value.
    pub fn sample_at(&self, elapsed: RationalTime, fallback: i32) -> i32 {
        let Some((first, rest)) = self.keyframes.split_first() else {
            return fallback;
        };
        if elapsed <= first.at {
            return first.value;
        }
        let Some(last) = self.keyframes.last() else {
            return fallback;
        };
        if elapsed >= last.at {
            return last.value;
        }
        let mut previous = first;
        for next in rest {
            if elapsed < next.at {
                return interpolate(previous, next, elapsed);
            }
            previous = next;
        }
        last.value
    }

    fn is_valid_for_duration(&self, duration: RationalTime) -> bool {
        if self.keyframes.len() > MAX_KEYFRAMES_PER_CHANNEL {
            return false;
        }
        let mut previous: Option<Keyframe> = None;
        for keyframe in &self.keyframes {
            if keyframe.at.is_negative() || keyframe.at > duration {
                return false;
            }
            if let Some(previous) = previous
                && keyframe.at <= previous.at
            {
                return false;
            }
            previous = Some(*keyframe);
        }
        true
    }

    /// The keyframes this channel keeps on a piece that starts `head` seconds
    /// into the clip and lasts `duration`, rebased onto the piece's own start.
    ///
    /// A keyframe's time is an offset from the clip start, so a piece cut out of
    /// the middle of a clip carries the curve it was showing, not a copy of the
    /// whole original curve:
    ///
    /// - the piece's first frame is pinned on the value the original showed at
    ///   `head`, so a cut through an eased ramp keeps ramping instead of snapping
    ///   to a hold;
    /// - the original points that fall strictly inside the piece are rebased, and
    ///   the segments between them are whole original segments, so their easing
    ///   is unchanged and they stay exact;
    /// - the piece's last frame is pinned on the value the original showed at
    ///   `head + duration`, so the end of a cut ramp is not lost;
    /// - a piece whose whole span holds one value keeps a single keyframe rather
    ///   than a flat two-point curve, because the track's "hold the nearest
    ///   value" rule already says that. Keeping it (instead of emptying the
    ///   channel) matters: an empty channel falls back to the clip's static
    ///   field, which is not what a clip holding a curve was showing.
    ///
    /// Only the two links that touch a piece edge can be partial segments, and a
    /// partial segment is the one thing this model cannot carry exactly: an
    /// easing is anchored to its own segment's endpoints, so re-anchoring it over
    /// a shorter span bends the curve. A link whose stored curve drifts more than
    /// [`KeyframeTrack::rebasing_tolerance`] from the picture the clip showed is
    /// therefore subdivided into straight pieces until it tracks within that
    /// tolerance, which is one thousandth of the channel's own travel — the same
    /// thousandth the sampler already quantizes time to.
    fn recut(self, head: RationalTime, duration: RationalTime, bounds: KeyframeBounds) -> Self {
        if self.keyframes.is_empty() {
            return self;
        }
        if !duration.is_positive() {
            // A piece with no span cannot hold two distinct points; one pin is
            // the whole picture and keeps the channel non-empty.
            return Self {
                keyframes: vec![self.pin(head, bounds)],
            };
        }
        let Ok(end) = head.checked_add(duration) else {
            // Unrepresentable end: hold the value the piece starts on rather than
            // emptying the channel, which would silently fall back to the static
            // field the clip was never showing.
            return Self {
                keyframes: vec![self.pin(head, bounds)],
            };
        };
        let tolerance = self.rebasing_tolerance();
        let mut points: Vec<Keyframe> = Vec::with_capacity(MAX_KEYFRAMES_PER_CHANNEL);
        points.push(self.pin(head, bounds));
        for keyframe in &self.keyframes {
            if keyframe.at <= head || keyframe.at >= end {
                continue;
            }
            let Ok(at) = keyframe.at.checked_sub(head) else {
                continue;
            };
            if points.last().is_some_and(|last| at <= last.at) {
                continue;
            }
            points.push(Keyframe {
                at,
                value: bounds.clamp(keyframe.value),
                easing: keyframe.easing,
            });
        }
        points.push(Keyframe {
            at: duration,
            value: bounds.clamp(self.sample_at(end, 0)),
            easing: points.last().map(|last| last.easing).unwrap_or_default(),
        });

        if points.len() == 2
            && points[0].value == points[1].value
            && self.link_drift(head, &points[0], &points[1]) <= tolerance
        {
            // One value from edge to edge: a single point says that, and it keeps
            // the channel non-empty so the clip still reads as animated.
            return Self {
                keyframes: vec![points[0]],
            };
        }

        self.subdivide_partial_links(head, &mut points, tolerance, bounds);
        if points.len() > MAX_KEYFRAMES_PER_CHANNEL {
            // Both pins have to survive — they are the picture at the piece's own
            // edges — so thin the original points between them evenly instead of
            // truncating, which would drop the last value the piece shows.
            points = thin_to_limit(points, MAX_KEYFRAMES_PER_CHANNEL);
        }
        Self { keyframes: points }
    }

    /// The value the original showed at `head`, as a keyframe pinned at the
    /// piece's own start.
    fn pin(&self, head: RationalTime, bounds: KeyframeBounds) -> Keyframe {
        Keyframe {
            at: RationalTime::ZERO,
            value: bounds.clamp(self.sample_at(head, 0)),
            easing: self.easing_at(head),
        }
    }

    /// One thousandth of this channel's travel, never zero.
    ///
    /// A rebased piece may drift from the picture the clip showed by less than
    /// this: the sampler already expresses time inside a segment as whole
    /// permille, so a smaller value difference is below the resolution the
    /// animation itself is described at.
    fn rebasing_tolerance(&self) -> i32 {
        let (mut lowest, mut highest) = (i32::MAX, i32::MIN);
        for keyframe in &self.keyframes {
            lowest = lowest.min(keyframe.value);
            highest = highest.max(keyframe.value);
        }
        (highest - lowest).abs() / 1_000
    }

    /// The worst value difference between the curve stored in `points[link]` ..
    /// `points[link + 1]` and the picture the clip showed over the same span.
    fn link_drift(&self, head: RationalTime, from: &Keyframe, to: &Keyframe) -> i32 {
        const SAMPLES: u32 = 16;
        let mut worst = 0;
        for step in 1..SAMPLES {
            let Some(at) = scaled_time(from.at, to.at, step, SAMPLES) else {
                continue;
            };
            let Ok(absolute) = head.checked_add(at) else {
                continue;
            };
            let stored = interpolate(from, to, at);
            let shown = self.sample_at(absolute, 0);
            worst = worst.max((stored - shown).abs());
        }
        worst
    }

    /// Splits links that drift from the original picture, spending the keyframe
    /// budget on the two edges that can drift.
    ///
    /// Points between two original keyframes are whole segments and never drift,
    /// so at most the first and the last link qualify, and the budget is shared
    /// between them.
    fn subdivide_partial_links(
        &self,
        head: RationalTime,
        points: &mut Vec<Keyframe>,
        tolerance: i32,
        bounds: KeyframeBounds,
    ) {
        let drifting: Vec<usize> = (0..points.len().saturating_sub(1))
            .filter(|&link| self.link_drift(head, &points[link], &points[link + 1]) > tolerance)
            .collect();
        if drifting.is_empty() {
            return;
        }
        let budget = MAX_KEYFRAMES_PER_CHANNEL.saturating_sub(points.len()) / drifting.len();
        // Back to front: inserting after a link would shift the later indices.
        for link in drifting.into_iter().rev() {
            let inserted = self.subdivide_link(head, points, link, budget, tolerance, bounds);
            debug_assert!(inserted <= budget);
        }
    }

    /// Replaces one drifting link with `count` straight pieces that track the
    /// original picture, and returns how many points that took.
    fn subdivide_link(
        &self,
        head: RationalTime,
        points: &mut Vec<Keyframe>,
        link: usize,
        budget: usize,
        tolerance: i32,
        bounds: KeyframeBounds,
    ) -> usize {
        let from = points[link];
        let to = points[link + 1];
        if budget == 0 || to.at <= from.at {
            return 0;
        }
        // Every doubling consumes `pieces - 1` points, so the budget is also the
        // largest number of straight pieces this link may be split into.
        let limit = u32::try_from(budget.saturating_add(1)).unwrap_or(2).max(2);
        let mut pieces = 2_u32;
        let mut best: Vec<Keyframe> = Vec::new();
        while pieces <= limit {
            let mut candidate: Vec<Keyframe> = Vec::with_capacity(pieces as usize - 1);
            let mut drift = 0;
            let mut previous = from;
            for step in 1..pieces {
                let Some(at) = scaled_time(from.at, to.at, step, pieces) else {
                    return 0;
                };
                let point = Keyframe {
                    at,
                    value: bounds.clamp(
                        head.checked_add(at)
                            .map(|absolute| self.sample_at(absolute, 0))
                            .unwrap_or(previous.value),
                    ),
                    easing: KeyframeEasing::Linear,
                };
                drift = drift.max(self.link_drift(head, &previous, &point));
                candidate.push(point);
                previous = point;
            }
            drift = drift.max(self.link_drift(head, &previous, &to));
            best = candidate;
            if drift <= tolerance || best.len() >= budget {
                break;
            }
            pieces *= 2;
            if pieces > limit {
                // The next doubling cannot fit; the last candidate is the best
                // this link can do inside the channel's bound.
                break;
            }
        }
        if best.is_empty() {
            return 0;
        }
        let inserted = best.len();
        // The pieces are straight by construction, so the anchor they hang from
        // must not keep re-applying the curve they were sampled from.
        points[link].easing = KeyframeEasing::Linear;
        points.splice(link + 1..link + 1, best);
        inserted
    }

    /// The easing in force at `at`: the easing of the segment that starts at or
    /// before it, which is how `sample_at` interpolates into the next point.
    fn easing_at(&self, at: RationalTime) -> KeyframeEasing {
        self.keyframes
            .iter()
            .rev()
            .find(|keyframe| keyframe.at <= at)
            .map(|keyframe| keyframe.easing)
            .unwrap_or_default()
    }
}

/// The value range a channel's keyframes must stay inside.
///
/// The validator checks these bounds on every stored keyframe
/// ([`ClipAnimation::is_valid_for_duration`]), and an easing may overshoot or
/// bounce past its segment's endpoints, so a value sampled at a cut can sit
/// outside the range a keyframe is allowed to hold. A pinned point is clamped
/// into range: the alternative is a settings object the clip's own validator
/// refuses, which turns a legal edit into `INVALID_ARGUMENTS`.
#[derive(Clone, Copy, Debug)]
struct KeyframeBounds {
    lowest: i32,
    highest: i32,
}

impl KeyframeBounds {
    const OPACITY: Self = Self {
        lowest: 0,
        highest: 10_000,
    };
    const POSITION: Self = Self {
        lowest: -MAX_TRANSFORM_POSITION_MILLI_CANVAS,
        highest: MAX_TRANSFORM_POSITION_MILLI_CANVAS,
    };
    const SCALE: Self = Self {
        lowest: 1,
        highest: MAX_TRANSFORM_SCALE_MILLI as i32,
    };
    const ROTATION: Self = Self {
        lowest: -360_000,
        highest: 360_000,
    };
    const MASK_CENTRE: Self = Self {
        lowest: 0,
        highest: 10_000,
    };
    const MASK_SIZE: Self = Self {
        lowest: 1,
        highest: Mask::MAX_SIZE_BASIS_POINTS as i32,
    };
    const MASK_ROTATION: Self = Self {
        lowest: -Mask::MAX_ROTATION_MILLI_DEGREES,
        highest: Mask::MAX_ROTATION_MILLI_DEGREES,
    };

    fn clamp(self, value: i32) -> i32 {
        value.clamp(self.lowest, self.highest)
    }
}

/// `from + (to - from) * step / pieces`, the instant `step` of `pieces` even
/// pieces into the span, kept exact rather than rounded.
fn scaled_time(
    from: RationalTime,
    to: RationalTime,
    step: u32,
    pieces: u32,
) -> Option<RationalTime> {
    if pieces == 0 || step == 0 || step >= pieces {
        return None;
    }
    let span = to.checked_sub(from).ok()?;
    if !span.is_positive() {
        return None;
    }
    let numerator = i128::from(span.numerator()) * i128::from(step);
    let denominator = u128::from(span.denominator()) * u128::from(pieces);
    let divisor = gcd_wide(numerator.unsigned_abs(), denominator);
    let numerator = i64::try_from(numerator / i128::try_from(divisor).ok()?).ok()?;
    let denominator = u32::try_from(denominator / divisor).ok()?;
    from.checked_add(RationalTime::new(numerator, denominator).ok()?)
        .ok()
}

fn gcd_wide(mut left: u128, mut right: u128) -> u128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left.max(1)
}

/// `points` thinned down to `limit` while keeping its first and last point.
///
/// The two ends are the picture at the piece's own edges, so they are never the
/// ones dropped; the points between them are spread evenly over the original
/// interior, which keeps the shape over the whole piece instead of truncating
/// its tail.
fn thin_to_limit(points: Vec<Keyframe>, limit: usize) -> Vec<Keyframe> {
    let last = points.len().saturating_sub(1);
    if points.len() <= limit || limit < 2 {
        return points;
    }
    let interior = limit - 2;
    let mut kept = Vec::with_capacity(limit);
    kept.push(points[0]);
    for index in 0..interior {
        let source = 1 + index * (last - 1) / interior;
        if let Some(point) = points.get(source) {
            kept.push(*point);
        }
    }
    kept.push(points[last]);
    kept
}

fn sample_scale(track: &KeyframeTrack, elapsed: RationalTime, fallback: u32) -> u32 {
    let fallback = i32::try_from(fallback).unwrap_or(1_000);
    let value = track.sample_at(elapsed, fallback);
    u32::try_from(value.clamp(1, MAX_TRANSFORM_SCALE_MILLI as i32)).unwrap_or(1_000)
}

fn sample_opacity(track: &KeyframeTrack, elapsed: RationalTime, fallback: u16) -> u16 {
    let fallback = i32::from(fallback);
    let value = track.sample_at(elapsed, fallback);
    u16::try_from(value.clamp(0, 10_000)).unwrap_or(u16::MAX)
}

fn sample_mask_centre(track: &KeyframeTrack, elapsed: RationalTime, fallback: u16) -> u16 {
    let fallback = i32::from(fallback);
    let value = track.sample_at(elapsed, fallback);
    u16::try_from(value.clamp(0, 10_000)).unwrap_or(5_000)
}

fn sample_mask_size(track: &KeyframeTrack, elapsed: RationalTime, fallback: u16) -> u16 {
    let fallback = i32::from(fallback);
    let value = track.sample_at(elapsed, fallback);
    u16::try_from(value.clamp(1, i32::from(Mask::MAX_SIZE_BASIS_POINTS)))
        .unwrap_or(Mask::MAX_SIZE_BASIS_POINTS)
}

/// An easing may overshoot its segment, and a mask may not: `Mask::is_valid`
/// refuses a rotation past a full turn, so sampling past one would turn a legal
/// animation into settings the clip validator rejects.
fn sample_mask_rotation(track: &KeyframeTrack, elapsed: RationalTime, fallback: i32) -> i32 {
    let value = track.sample_at(elapsed, fallback);
    value.clamp(
        -Mask::MAX_ROTATION_MILLI_DEGREES,
        Mask::MAX_ROTATION_MILLI_DEGREES,
    )
}

fn interpolate(previous: &Keyframe, next: &Keyframe, at: RationalTime) -> i32 {
    let permille = permille_between(previous.at, next.at, at).unwrap_or(0);
    let shaped = previous.easing.shape(permille);
    let delta = f64::from(next.value - previous.value) * shaped;
    previous.value + delta.round() as i32
}

/// The position of `at` inside `start..=end`, in permille.
fn permille_between(start: RationalTime, end: RationalTime, at: RationalTime) -> Option<i32> {
    let span = end.checked_sub(start).ok()?;
    if !span.is_positive() {
        return None;
    }
    let elapsed = at.checked_sub(start).ok()?;
    let numerator = i128::from(elapsed.numerator()) * i128::from(span.denominator()) * 1_000;
    let denominator = i128::from(span.numerator()) * i128::from(elapsed.denominator());
    if denominator == 0 {
        return None;
    }
    i32::try_from(numerator / denominator)
        .ok()
        .map(|permille| permille.clamp(0, 1_000))
}

/// Keyframes for every property a clip can animate.
///
/// Effects, crops and transitions stay static: they are closed sets whose
/// parameters are not a single number, and a graph editor for them is separate
/// work. Transform channels and opacity cover slide, zoom, spin and fade.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipAnimation {
    #[serde(default)]
    pub opacity_basis_points: KeyframeTrack,
    #[serde(default)]
    pub x_milli_canvas: KeyframeTrack,
    #[serde(default)]
    pub y_milli_canvas: KeyframeTrack,
    #[serde(default)]
    pub scale_x_milli: KeyframeTrack,
    #[serde(default)]
    pub scale_y_milli: KeyframeTrack,
    #[serde(default)]
    pub rotation_milli_degrees: KeyframeTrack,
    // The mask's place on the layer. They are inert while the clip has no mask:
    // a channel cannot invent one, because a shape and an inversion are not
    // numbers and an animation that described them would be a second mask.
    #[serde(default)]
    pub mask_centre_x_basis_points: KeyframeTrack,
    #[serde(default)]
    pub mask_centre_y_basis_points: KeyframeTrack,
    #[serde(default)]
    pub mask_width_basis_points: KeyframeTrack,
    #[serde(default)]
    pub mask_height_basis_points: KeyframeTrack,
    #[serde(default)]
    pub mask_rotation_milli_degrees: KeyframeTrack,
}

impl ClipAnimation {
    pub fn is_empty(&self) -> bool {
        [
            &self.opacity_basis_points,
            &self.x_milli_canvas,
            &self.y_milli_canvas,
            &self.scale_x_milli,
            &self.scale_y_milli,
            &self.rotation_milli_degrees,
            &self.mask_centre_x_basis_points,
            &self.mask_centre_y_basis_points,
            &self.mask_width_basis_points,
            &self.mask_height_basis_points,
            &self.mask_rotation_milli_degrees,
        ]
        .into_iter()
        .all(KeyframeTrack::is_empty)
    }

    pub fn is_valid_for_duration(&self, duration: RationalTime) -> bool {
        [
            &self.opacity_basis_points,
            &self.x_milli_canvas,
            &self.y_milli_canvas,
            &self.scale_x_milli,
            &self.scale_y_milli,
            &self.rotation_milli_degrees,
            &self.mask_centre_x_basis_points,
            &self.mask_centre_y_basis_points,
            &self.mask_width_basis_points,
            &self.mask_height_basis_points,
            &self.mask_rotation_milli_degrees,
        ]
        .into_iter()
        .all(|track| track.is_valid_for_duration(duration))
            && self
                .opacity_basis_points
                .keyframes
                .iter()
                .all(|keyframe| (0..=10_000).contains(&keyframe.value))
            && self
                .x_milli_canvas
                .keyframes
                .iter()
                .chain(self.y_milli_canvas.keyframes.iter())
                .all(|keyframe| {
                    (-MAX_TRANSFORM_POSITION_MILLI_CANVAS..=MAX_TRANSFORM_POSITION_MILLI_CANVAS)
                        .contains(&keyframe.value)
                })
            && self
                .scale_x_milli
                .keyframes
                .iter()
                .chain(self.scale_y_milli.keyframes.iter())
                .all(|keyframe| (1..=MAX_TRANSFORM_SCALE_MILLI as i32).contains(&keyframe.value))
            && self
                .rotation_milli_degrees
                .keyframes
                .iter()
                .all(|keyframe| (-360_000..=360_000).contains(&keyframe.value))
            && self
                .mask_centre_x_basis_points
                .keyframes
                .iter()
                .chain(self.mask_centre_y_basis_points.keyframes.iter())
                .all(|keyframe| (0..=10_000).contains(&keyframe.value))
            && self
                .mask_width_basis_points
                .keyframes
                .iter()
                .chain(self.mask_height_basis_points.keyframes.iter())
                .all(|keyframe| {
                    (1..=i32::from(Mask::MAX_SIZE_BASIS_POINTS)).contains(&keyframe.value)
                })
            && self
                .mask_rotation_milli_degrees
                .keyframes
                .iter()
                .all(|keyframe| {
                    (-Mask::MAX_ROTATION_MILLI_DEGREES..=Mask::MAX_ROTATION_MILLI_DEGREES)
                        .contains(&keyframe.value)
                })
    }

    /// The transform and opacity a frame at `elapsed` seconds should use.
    ///
    /// Channels without keyframes keep the clip's static value, so adding one
    /// keyframe to a clip does not disturb the other settings.
    pub fn sample(
        &self,
        transform: Transform,
        opacity: Opacity,
        elapsed: RationalTime,
    ) -> (Transform, Opacity) {
        let transform = Transform {
            x_milli_canvas: self
                .x_milli_canvas
                .sample_at(elapsed, transform.x_milli_canvas),
            y_milli_canvas: self
                .y_milli_canvas
                .sample_at(elapsed, transform.y_milli_canvas),
            scale_x_milli: sample_scale(&self.scale_x_milli, elapsed, transform.scale_x_milli),
            scale_y_milli: sample_scale(&self.scale_y_milli, elapsed, transform.scale_y_milli),
            rotation_milli_degrees: self
                .rotation_milli_degrees
                .sample_at(elapsed, transform.rotation_milli_degrees),
            ..transform
        };
        let opacity = Opacity {
            basis_points: sample_opacity(&self.opacity_basis_points, elapsed, opacity.basis_points),
        };
        (transform, opacity)
    }

    /// Whether any mask channel is animated.
    pub fn animates_mask(&self) -> bool {
        !self.mask_centre_x_basis_points.is_empty()
            || !self.mask_centre_y_basis_points.is_empty()
            || !self.mask_width_basis_points.is_empty()
            || !self.mask_height_basis_points.is_empty()
            || !self.mask_rotation_milli_degrees.is_empty()
    }

    /// The mask a frame at `elapsed` should cut with.
    ///
    /// The channels move the shape the clip already has; they cannot give a
    /// masked clip its first mask, and a clip without one stays unmasked however
    /// many keyframes it carries. That is why the fallback is the whole mask
    /// rather than a default shape.
    pub fn sample_mask(&self, mask: Option<Mask>, elapsed: RationalTime) -> Option<Mask> {
        let mask = mask?;
        if !self.animates_mask() {
            return Some(mask);
        }
        Some(Mask {
            centre_x_basis_points: sample_mask_centre(
                &self.mask_centre_x_basis_points,
                elapsed,
                mask.centre_x_basis_points,
            ),
            centre_y_basis_points: sample_mask_centre(
                &self.mask_centre_y_basis_points,
                elapsed,
                mask.centre_y_basis_points,
            ),
            width_basis_points: sample_mask_size(
                &self.mask_width_basis_points,
                elapsed,
                mask.width_basis_points,
            ),
            height_basis_points: sample_mask_size(
                &self.mask_height_basis_points,
                elapsed,
                mask.height_basis_points,
            ),
            rotation_milli_degrees: sample_mask_rotation(
                &self.mask_rotation_milli_degrees,
                elapsed,
                mask.rotation_milli_degrees,
            ),
            ..mask
        })
    }

    /// This animation as it reads on a piece that starts `head` seconds into the
    /// clip and lasts `duration`.
    ///
    /// A keyframe is an offset from the clip start, which is what makes a head
    /// trim keep its animation attached to the picture. That same rule makes a
    /// verbatim copy wrong on any piece that does not begin at the clip's own
    /// frame zero: the copy would replay the whole curve from the cut. Every
    /// channel is therefore rebased onto the piece and clipped to its span.
    pub(crate) fn recut(self, head: RationalTime, duration: RationalTime) -> Self {
        Self {
            opacity_basis_points: self.opacity_basis_points.recut(
                head,
                duration,
                KeyframeBounds::OPACITY,
            ),
            x_milli_canvas: self
                .x_milli_canvas
                .recut(head, duration, KeyframeBounds::POSITION),
            y_milli_canvas: self
                .y_milli_canvas
                .recut(head, duration, KeyframeBounds::POSITION),
            scale_x_milli: self
                .scale_x_milli
                .recut(head, duration, KeyframeBounds::SCALE),
            scale_y_milli: self
                .scale_y_milli
                .recut(head, duration, KeyframeBounds::SCALE),
            rotation_milli_degrees: self.rotation_milli_degrees.recut(
                head,
                duration,
                KeyframeBounds::ROTATION,
            ),
            mask_centre_x_basis_points: self.mask_centre_x_basis_points.recut(
                head,
                duration,
                KeyframeBounds::MASK_CENTRE,
            ),
            mask_centre_y_basis_points: self.mask_centre_y_basis_points.recut(
                head,
                duration,
                KeyframeBounds::MASK_CENTRE,
            ),
            mask_width_basis_points: self.mask_width_basis_points.recut(
                head,
                duration,
                KeyframeBounds::MASK_SIZE,
            ),
            mask_height_basis_points: self.mask_height_basis_points.recut(
                head,
                duration,
                KeyframeBounds::MASK_SIZE,
            ),
            mask_rotation_milli_degrees: self.mask_rotation_milli_degrees.recut(
                head,
                duration,
                KeyframeBounds::MASK_ROTATION,
            ),
        }
    }
}

/// Voice-enhancement stages applied in one place, or `None` for none.
///
/// These are the three problems a dialogue recording has that a gate and an EQ
/// cannot fix on their own, and each is here rather than as another EQ band
/// because each is a *decision about the signal*, not a curve:
///
/// - **Hum** is one or more steady tones at a mains frequency and its harmonics.
///   A notch is the wrong tool to hand a person — the correct frequency depends on
///   which country the recording was made in, and a wrong notch either does
///   nothing or sits audibly in the middle of the voice.
/// - **Sibilance** is a short burst of high-frequency energy that an EQ would have
///   to cut for the whole programme to catch in one place.
/// - **Reverb** is the room arriving after the words, so the fix has to depend on
///   the *shape* of the decay rather than on a frequency.
///
/// All three are amount-based rather than frequency-based where a person should
/// not have to pick a number, and the hum's frequency is the exception because
/// only the recordist knows it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceEnhanceSettings {
    /// The mains frequency the recording picked up: 50, 60, or 0 for no hum
    /// removal.
    ///
    /// 50 Hz in most of the world, 60 Hz in North America and part of Asia. The
    /// notches are placed at this frequency and its next three harmonics, because
    /// a ground loop rarely produces a single tone.
    pub hum_hz: u16,
    /// How much sibilance to tame, 0-100.
    pub de_ess_hundredths: u8,
    /// How much room to remove, 0-100.
    pub de_reverb_hundredths: u8,
}

impl VoiceEnhanceSettings {
    /// No stage engaged, which is what a project written before this existed means.
    pub const NONE: Self = Self {
        hum_hz: 0,
        de_ess_hundredths: 0,
        de_reverb_hundredths: 0,
    };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    fn is_valid(&self) -> bool {
        matches!(self.hum_hz, 0 | 50 | 60)
            && self.de_ess_hundredths <= 100
            && self.de_reverb_hundredths <= 100
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSettings {
    pub gain_millidecibels: i32,
    pub pan_basis_points: i16,
    pub fade_in: RationalTime,
    pub fade_out: RationalTime,
    /// How much the mixer should attenuate steady background noise, in
    /// decibels. Zero is off, which is what every project written before this
    /// field existed means.
    #[serde(default)]
    pub noise_reduction_decibels: u32,
    /// A three-band EQ, or `None` for a flat signal.
    ///
    /// Omitted when absent, so a project written before EQ existed opens with no
    /// bands and reserialises identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq: Option<EqSettings>,
    /// A compressor, or `None` for an uncompressed signal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compressor: Option<CompressorSettings>,
    /// A delay line with feedback, or `None` for a dry signal.
    ///
    /// The only stage whose state spans seconds rather than a block, so it is
    /// also the only one whose seek and block-boundary behaviour is worth its own
    /// invariant (R8n).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo: Option<EchoSettings>,
    /// Clip gain over time, in millidecibels, or `None` for the fixed fader.
    ///
    /// Automation is a *change over the fader*, not a replacement for it: the
    /// track fader and the clip's own gain still apply, so a person can lower a
    /// whole track without flattening the shape they drew on one clip. Omitted
    /// when absent so a project written before automation opens with the fader it
    /// had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_automation: Option<KeyframeTrack>,
    /// Clip pan over time, in basis points, or `None` for the fixed pan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pan_automation: Option<KeyframeTrack>,
    /// Hum removal, de-essing and de-reverb, or `None` for none of them.
    ///
    /// One field rather than three because they are one decision — "make this
    /// recording sound like a recording" — and a project that engaged one of them
    /// has a reason to review the other two. Omitted when absent, so a project
    /// written before this existed reserialises identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_enhance: Option<VoiceEnhanceSettings>,
    /// The room this clip sounds like it was recorded in, when it is not dry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<ReverbSettings>,
    /// The doubled voices added to this clip, or `None` when it is dry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chorus: Option<ChorusSettings>,
    /// Where this clip's own pitch sits, or `None` when it is where it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<PitchShiftSettings>,
}

/// A pitch shift: the same performance, higher or lower.
///
/// Distinct from [`ChorusSettings`] on purpose. A chorus adds a slowly detuned
/// COPY and leaves the dry signal where it was, so the result is one voice plus a
/// shimmer. A pitch shift moves the signal itself: the dry signal is replaced, not
/// accompanied, and it is the whole signal — dialogue raised a semitone, a music bed
/// dropped a fifth, a sound effect dropped an octave to sound enormous.
///
/// The cents field is signed and in hundredths of a semitone, so `-1200` is an
/// octave down and `700` is a fifth up. Hundredths rather than semitones because
/// tuning a musical bed needs finer resolution than a semitone: a bed that is 20
/// cents flat next to a tuned instrument is audible as beating, and a semitone field
/// could not express the correction.
///
/// **Formants move with the pitch by DEFAULT.** This is a shifting engine first: a
/// raised voice sounds smaller as well as higher, which is what the effect is for
/// but is not neutral, so it is documented here because a person reaching for "make
/// the voice higher" is entitled to know. A shift can ASK for the correction
/// (`preserve_formants`), which re-places the spectral envelope at the frequency the
/// recording had: the pitch moves, the person keeps sounding like themselves. The
/// default stays off because the character change is the effect most people want,
/// and a correction nobody asked for is a second opinion about their material.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PitchShiftSettings {
    /// How far to move the pitch, in hundredths of a semitone.
    pub semitones_hundredths: i16,
    /// How much of the shifted signal replaces the dry one, in hundredths of a
    /// percent. At `10_000` the dry signal is gone; below that the two are mixed,
    /// which turns the stage into a harmoniser.
    pub mix_hundredths: u16,
    /// Whether the formants stay where the recording put them.
    ///
    /// Off by default, and that is a decision rather than an omission: the
    /// character change — a voice that sounds smaller as it rises — is what most
    /// people reach for this effect to get, and it is what a chipmunk or a
    /// deepened trailer voice IS. Turning the correction on is for the other job,
    /// where a performance is transposed and has to keep sounding like the same
    /// person: two octaves of correction would otherwise turn a baritone into a
    /// different speaker.
    ///
    /// The field is omitted from the file when false, so a project saved by a
    /// build that predates it still parses, and a clip whose shift never asked
    /// for the correction writes the document it always wrote.
    #[serde(default, skip_serializing_if = "is_false")]
    pub preserve_formants: bool,
}

impl PitchShiftSettings {
    /// The setting that does nothing, which is what a disengaged stage is.
    pub const NONE: Self = Self {
        semitones_hundredths: 0,
        mix_hundredths: 0,
        preserve_formants: false,
    };

    /// The default an enabled stage starts from: fully wet, at no shift.
    ///
    /// Unshifted on purpose. A stage that started at an audible interval would
    /// change a clip the moment somebody opened the section, and the first thing a
    /// person does with a pitch control is choose an interval, not discover one.
    pub const DEFAULT: Self = Self {
        semitones_hundredths: 0,
        mix_hundredths: 10_000,
        preserve_formants: false,
    };

    /// The furthest this engine will shift, in hundredths of a semitone.
    ///
    /// Two octaves each way. Past that a granular shifter is being asked for
    /// something it cannot do without its grains becoming audible as separate
    /// events, and a person wanting three octaves down is usually reaching for a
    /// different effect.
    pub const MAX_SEMITONES_HUNDREDTHS: i16 = 2_400;

    /// True when this stage would be the identity, which is when it is omitted.
    pub const fn is_silent(&self) -> bool {
        self.mix_hundredths == 0 || self.semitones_hundredths == 0
    }

    /// The playback ratio this shift reads at, or `None` when unshifted.
    ///
    /// A ratio of 2 is an octave up (read twice as fast), 0.5 an octave down. The
    /// engine works in ratios rather than semitones because the read head needs a
    /// number, and doing the exponentiation once in the domain type keeps it out of
    /// the per-sample loop.
    pub fn ratio(&self) -> Option<f32> {
        if self.semitones_hundredths == 0 {
            return None;
        }
        let semitones = f32::from(self.semitones_hundredths) / 100.0;
        Some((semitones / 12.0).exp2())
    }

    pub fn is_valid(&self) -> bool {
        self.semitones_hundredths >= -Self::MAX_SEMITONES_HUNDREDTHS
            && self.semitones_hundredths <= Self::MAX_SEMITONES_HUNDREDTHS
            && self.mix_hundredths <= 10_000
    }

    /// How a person reads this setting, for a summary line.
    pub fn summary(&self) -> String {
        if self.is_silent() {
            return "no shift".to_owned();
        }
        let semitones = f32::from(self.semitones_hundredths) / 100.0;
        // The correction is named only when it is on: a line that always listed the
        // setting would make the ordinary case read as if something unusual was
        // chosen.
        let voice = if self.preserve_formants {
            ", voice kept"
        } else {
            ""
        };
        format!(
            "{semitones:+.2} st at {}%{voice}",
            f32::from(self.mix_hundredths) / 100.0
        )
    }
}

/// A three-band EQ: low shelf, peaking mid, high shelf.
///
/// Three bands rather than a full parametric interface because three is what
/// fixes the common problems — rumble under a voice, a boxy mid, a dull top —
/// and every extra band is two more biquads per sample in the real-time
/// callback. Frequencies are in hertz and gains in decibels, the units a person
/// reads on an EQ, not the engine's internal word.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqSettings {
    pub low_frequency_hz: u16,
    pub low_gain_millidecibels: i16,
    pub mid_frequency_hz: u16,
    pub mid_gain_millidecibels: i16,
    /// The mid band's Q, in hundredths: `100` is a Q of 1.
    pub mid_q_hundredths: u16,
    pub high_frequency_hz: u16,
    pub high_gain_millidecibels: i16,
}

impl EqSettings {
    pub const DEFAULT: Self = Self {
        low_frequency_hz: 120,
        low_gain_millidecibels: 0,
        mid_frequency_hz: 1_000,
        mid_gain_millidecibels: 0,
        mid_q_hundredths: 100,
        high_frequency_hz: 8_000,
        high_gain_millidecibels: 0,
    };

    /// Whether this EQ changes nothing, so the engine can skip it entirely.
    pub const fn is_flat(&self) -> bool {
        self.low_gain_millidecibels == 0
            && self.mid_gain_millidecibels == 0
            && self.high_gain_millidecibels == 0
    }

    fn is_valid(&self) -> bool {
        (20..=20_000).contains(&self.low_frequency_hz)
            && (20..=20_000).contains(&self.mid_frequency_hz)
            && (20..=20_000).contains(&self.high_frequency_hz)
            && self.low_frequency_hz < self.mid_frequency_hz
            && self.mid_frequency_hz < self.high_frequency_hz
            && (10..=1_000).contains(&self.mid_q_hundredths)
            && self
                .low_gain_millidecibels
                .abs()
                .max(self.mid_gain_millidecibels.abs())
                .max(self.high_gain_millidecibels.abs())
                <= MAX_EQ_GAIN_MILLIDECIBELS
    }
}

/// A peak compressor.
///
/// Thresholds and makeup are in decibels, the ratio in hundredths (`400` is
/// 4:1), and the timings in milliseconds, which is how every compressor is
/// labelled. The detector is a peak follower rather than an RMS one because a
/// peak compressor that misses a transient is not doing its job.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompressorSettings {
    pub threshold_millidecibels: i32,
    pub ratio_hundredths: u16,
    pub attack_milliseconds: u16,
    pub release_milliseconds: u16,
    pub makeup_gain_millidecibels: i16,
}

impl CompressorSettings {
    pub const DEFAULT: Self = Self {
        threshold_millidecibels: -18_000,
        ratio_hundredths: 400,
        attack_milliseconds: 10,
        release_milliseconds: 200,
        makeup_gain_millidecibels: 0,
    };

    fn is_valid(&self) -> bool {
        (-60_000..=0).contains(&self.threshold_millidecibels)
            && (100..=2_000).contains(&self.ratio_hundredths)
            && (0..=1_000).contains(&self.attack_milliseconds)
            && (10..=5_000).contains(&self.release_milliseconds)
            && (0..=24_000).contains(&self.makeup_gain_millidecibels)
    }
}

/// The doubled voices added to a clip.
///
/// A chorus is a short delay swept slowly, mixed back with the dry signal: the
/// sweep is what a person hears as width, because a fixed delay is only a doubled
/// voice. It is not a pitch shifter — a chorus moves the copy's pitch continuously
/// and by a fraction of a tone, which is why the two are separate rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChorusSettings {
    /// How fast the delay sweeps, in millihertz (thousandths of a hertz).
    ///
    /// Millihertz rather than hertz because a chorus rate is slow: a classic
    /// setting is 0.5–2 Hz, so a hertz field would have one significant digit and
    /// every setting below 1 Hz would be unrepresentable.
    pub rate_millihertz: u16,
    /// How far the delay sweeps around its centre, in hundredths of a millisecond.
    ///
    /// The sweep is what makes a chorus a chorus: a fixed delay is a doubled voice,
    /// and a sweep is the detune that a person hears as width.
    pub depth_hundredths_ms: u16,
    /// How much of the doubled signal is mixed in, in hundredths of a percent.
    pub mix_hundredths: u16,
    /// How many voices are added, 1–3.
    ///
    /// Three is the usual maximum before a chorus becomes a smear: each voice needs
    /// its own delay line and its own sweep phase, and past three the effect stops
    /// being a chorus and starts being an ensemble.
    pub voices: u8,
}

impl ChorusSettings {
    /// The setting that does nothing, which is what a disengaged stage is.
    pub const NONE: Self = Self {
        rate_millihertz: 800,
        depth_hundredths_ms: 1_500,
        mix_hundredths: 0,
        voices: 0,
    };

    pub const DEFAULT: Self = Self {
        rate_millihertz: 800,
        depth_hundredths_ms: 1_500,
        mix_hundredths: 3_000,
        voices: 2,
    };

    /// The fastest sweep this engine will run, in millihertz.
    ///
    /// Eight hertz is above every musical chorus rate: past that the sweep is
    /// audible as vibrato rather than as width, which is a different effect.
    pub const MAX_RATE_MILLIHERTZ: u16 = 8_000;

    /// The widest sweep this engine will run, in hundredths of a millisecond.
    ///
    /// Forty milliseconds of sweep is past the point where the delayed copy is still
    /// recognisably the same voice.
    pub const MAX_DEPTH_HUNDREDTHS_MS: u16 = 4_000;

    /// The most voices this engine will add.
    pub const MAX_VOICES: u8 = 3;

    /// True when this chorus would be the identity, which is when it is omitted.
    pub const fn is_silent(&self) -> bool {
        self.mix_hundredths == 0 || self.voices == 0
    }

    pub fn is_valid(&self) -> bool {
        self.rate_millihertz > 0
            && self.rate_millihertz <= Self::MAX_RATE_MILLIHERTZ
            && self.depth_hundredths_ms <= Self::MAX_DEPTH_HUNDREDTHS_MS
            && self.mix_hundredths <= 10_000
            && self.voices <= Self::MAX_VOICES
    }
}

/// A room, as four numbers a person can reason about.
///
/// Deliberately not a preset list: a preset called "Cathedral" tells a person
/// nothing about what it will do to their dialogue, while "decay 1.8 s, size 60 %"
/// does. The tail is generated from a fixed pseudo-random seed so the same
/// settings give the same tail on every host, which is what makes an export
/// repeatable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReverbSettings {
    /// How long the tail takes to fall by 60 dB, in milliseconds.
    pub decay_milliseconds: u16,
    /// How much of the tail is mixed in, in hundredths of a percent.
    pub mix_hundredths: u16,
    /// How large the room is, in hundredths of a percent of the largest this
    /// engine models. Size changes the pre-delay and the early-reflection spacing,
    /// which is what actually distinguishes a booth from a hall.
    pub size_hundredths: u16,
    /// How much the tail is damped, in hundredths of a percent. A larger number
    /// means a darker tail, because real rooms absorb high frequencies first.
    pub damping_hundredths: u16,
}

impl ReverbSettings {
    pub const DEFAULT: Self = Self {
        decay_milliseconds: 1_200,
        mix_hundredths: 2_000,
        size_hundredths: 5_000,
        damping_hundredths: 4_000,
    };

    /// The longest tail this engine will generate, in milliseconds.
    pub const MAX_DECAY_MILLISECONDS: u16 = 10_000;

    /// True when this reverb would be the identity, which is when it is omitted.
    pub const fn is_silent(&self) -> bool {
        self.mix_hundredths == 0
    }

    pub fn is_valid(&self) -> bool {
        // A decay under 100 ms is a slap, not a room, and one over ten seconds is
        // a buffer nobody asked for. Refused rather than clamped, so a project
        // cannot contain a setting the engine silently changed.
        //
        // The three amounts are hundredths of a percent, so 10 000 is 100 %. The
        // first version of this check wrote `<= 100` — a percent, not hundredths —
        // which made the DEFAULT itself invalid: `or timeline set-clip-audio
        // --reverb-mix 3500` answered "operation arguments are invalid" and stored
        // nothing. Only running the verb found it, because the lanes all built
        // settings directly and never went through validation.
        (100..=Self::MAX_DECAY_MILLISECONDS).contains(&self.decay_milliseconds)
            && self.mix_hundredths <= 10_000
            && self.size_hundredths <= 10_000
            && self.damping_hundredths <= 10_000
    }
}

/// A delay line with feedback and a low-pass in the loop.
///
/// The one audio stage whose state is measured in **seconds** rather than in one
/// block: a 300 ms echo outlives every block the engine hands it, so the line
/// belongs to the clip and must survive from one call to the next. That is also
/// what makes it the stage where a seek and a block boundary are most likely to
/// be wrong, which is why it ships with its own invariants rather than as another
/// filter.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EchoSettings {
    /// How long after the source the first repeat arrives.
    pub delay_milliseconds: u16,
    /// How much of each repeat returns to the line, in hundredths of a percent.
    pub feedback_hundredths: u16,
    /// How much of the delayed signal is mixed in, in hundredths of a percent.
    pub mix_hundredths: u16,
    /// The corner of the low-pass in the feedback loop, in hertz.
    ///
    /// Real rooms absorb high frequencies faster than low ones, so a repeat that
    /// keeps its full bandwidth sounds like a copy rather than like a room. The
    /// filter is inside the loop, so each repeat is duller than the one before.
    pub damping_hz: u16,
}

impl EchoSettings {
    pub const DEFAULT: Self = Self {
        delay_milliseconds: 250,
        feedback_hundredths: 3_500,
        mix_hundredths: 3_000,
        damping_hz: 4_000,
    };

    /// True when this echo would be the identity, which is when it is omitted.
    pub const fn is_silent(&self) -> bool {
        self.mix_hundredths == 0
    }

    fn is_valid(&self) -> bool {
        // A delay shorter than a millisecond is a comb filter, and a feedback of
        // 100 % is a loop that never decays. Both are refused rather than
        // clamped: a runaway echo is not a setting, it is a full-scale drone.
        (1..=2_000).contains(&self.delay_milliseconds)
            && self.feedback_hundredths <= 9_500
            && self.mix_hundredths <= 10_000
            && (200..=20_000).contains(&self.damping_hz)
    }
}

impl AudioSettings {
    pub const DEFAULT: Self = Self {
        gain_millidecibels: 0,
        pan_basis_points: 0,
        fade_in: RationalTime::ZERO,
        fade_out: RationalTime::ZERO,
        noise_reduction_decibels: 0,
        eq: None,
        compressor: None,
        echo: None,
        gain_automation: None,
        pan_automation: None,
        voice_enhance: None,
        reverb: None,
        chorus: None,
        pitch: None,
    };

    fn is_valid_for_duration(&self, duration: RationalTime) -> bool {
        (MIN_AUDIO_GAIN_MILLIDECIBELS..=MAX_AUDIO_GAIN_MILLIDECIBELS)
            .contains(&self.gain_millidecibels)
            && (-10_000..=10_000).contains(&self.pan_basis_points)
            && !self.fade_in.is_negative()
            && !self.fade_out.is_negative()
            && self.fade_in <= duration
            && self.fade_out <= duration
            && self.noise_reduction_decibels <= MAX_NOISE_REDUCTION_DECIBELS
            && self.eq.is_none_or(|eq| eq.is_valid())
            && self
                .compressor
                .is_none_or(|compressor| compressor.is_valid())
            && self.echo.is_none_or(|echo| echo.is_valid())
            && self
                .voice_enhance
                .is_none_or(|voice| voice.is_valid() || voice.is_none())
            && self.reverb.is_none_or(|reverb| reverb.is_valid())
            && self.chorus.is_none_or(|chorus| chorus.is_valid())
            && self.pitch.is_none_or(|pitch| pitch.is_valid())
    }

    /// These audio settings as a piece `duration` long keeps them.
    ///
    /// Gain, pan and noise reduction belong to the sound, so every piece keeps
    /// them. A fade belongs to an edge: a piece that owns the clip's own start
    /// keeps the fade in, a piece that owns the clip's own end keeps the fade
    /// out, and a cut made in the middle drops both because the edge those
    /// fades described now lives on another piece. A fade longer than the piece
    /// is shortened to it rather than dropped: the sound still comes up from
    /// silence over the frames the piece has.
    pub(crate) fn recut(
        self,
        duration: RationalTime,
        keeps_entrance: bool,
        keeps_exit: bool,
    ) -> Self {
        Self {
            fade_in: if keeps_entrance {
                self.fade_in.min(duration)
            } else {
                RationalTime::ZERO
            },
            fade_out: if keeps_exit {
                self.fade_out.min(duration)
            } else {
                RationalTime::ZERO
            },
            ..self
        }
    }
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// One value per clip, so the size difference between these variants is paid
// once per clip rather than per frame. Boxing the visual settings would add an
// allocation to every clip read on the render path to save bytes nobody
// measures; clippy's threshold is about collections of the type, not this use.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ClipSettings {
    Visual(VisualSettings),
    Audio(AudioSettings),
}

impl ClipSettings {
    pub(crate) fn default_for(kind: TrackKind) -> Self {
        if kind == TrackKind::Audio {
            Self::Audio(AudioSettings::DEFAULT)
        } else {
            Self::Visual(VisualSettings::default())
        }
    }

    pub(crate) fn is_valid_for(&self, kind: TrackKind, duration: RationalTime) -> bool {
        match (kind, self) {
            (TrackKind::Audio, Self::Audio(settings)) => settings.is_valid_for_duration(duration),
            (TrackKind::Video | TrackKind::Text | TrackKind::Caption, Self::Visual(settings)) => {
                settings.is_valid_for_duration(duration)
            }
            _ => false,
        }
    }

    /// These settings as a piece of this clip keeps them.
    ///
    /// `head` is how far into the clip the piece starts, `duration` is how long it
    /// lasts, and `keeps_entrance`/`keeps_exit` say whether the piece still owns
    /// the clip's own first and last frame — an edit that cuts inside a clip
    /// moves those edges to the pieces on either side.
    pub(crate) fn recut(
        self,
        head: RationalTime,
        duration: RationalTime,
        keeps_entrance: bool,
        keeps_exit: bool,
    ) -> Self {
        match self {
            Self::Visual(settings) => {
                Self::Visual(settings.recut(head, duration, keeps_entrance, keeps_exit))
            }
            Self::Audio(settings) => {
                Self::Audio(settings.recut(duration, keeps_entrance, keeps_exit))
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimelineClip {
    id: ClipId,
    timeline_start: RationalTime,
    timeline_duration: RationalTime,
    content: ClipContent,
    settings: ClipSettings,
    /// The clips this one moves and trims with.
    ///
    /// A LINK is a label, not a container: there is no group table, and the
    /// group is whichever clips carry the same id. That is deliberate — a table
    /// would have to be kept in step with every clip that is split, deleted or
    /// pasted, and the one thing a link must never do is outlive the clips it
    /// names. Omitting the key means unlinked, so a project written before
    /// links existed opens with nothing linked.
    link: Option<LinkId>,
}

impl TimelineClip {
    pub const fn id(&self) -> ClipId {
        self.id
    }

    pub const fn timeline_duration(&self) -> RationalTime {
        self.timeline_duration
    }

    pub const fn content(&self) -> &ClipContent {
        &self.content
    }

    pub const fn settings(&self) -> &ClipSettings {
        &self.settings
    }

    /// The group this clip moves with, when it belongs to one.
    pub const fn link(&self) -> Option<LinkId> {
        self.link
    }

    pub(crate) fn with_link_for_command(mut self, link: Option<LinkId>) -> Self {
        self.link = link;
        self
    }

    pub const fn media_id(&self) -> Option<MediaId> {
        self.content.media_id()
    }

    pub const fn timeline_start(&self) -> RationalTime {
        self.timeline_start
    }

    pub const fn source_range(&self) -> Option<TimeRange> {
        self.content.source_range()
    }

    #[cfg(test)]
    pub(crate) fn from_parts_for_codec(
        id: ClipId,
        media_id: MediaId,
        timeline_start: RationalTime,
        source_range: TimeRange,
    ) -> Self {
        Self::from_media_for_codec(id, TrackKind::Video, media_id, timeline_start, source_range)
    }

    pub(crate) fn from_media_for_codec(
        id: ClipId,
        track_kind: TrackKind,
        media_id: MediaId,
        timeline_start: RationalTime,
        source_range: TimeRange,
    ) -> Self {
        Self::from_content_for_codec(
            id,
            timeline_start,
            source_range.duration(),
            ClipContent::Media {
                media_id,
                source_range,
                playback_rate: RationalRate::ONE,
                reversed: false,
                frozen: false,
            },
            ClipSettings::default_for(track_kind),
        )
    }

    pub(crate) fn from_content_for_codec(
        id: ClipId,
        timeline_start: RationalTime,
        timeline_duration: RationalTime,
        content: ClipContent,
        settings: ClipSettings,
    ) -> Self {
        Self {
            id,
            timeline_start,
            timeline_duration,
            content,
            settings,
            link: None,
        }
    }

    pub(crate) fn from_content_for_command(
        id: ClipId,
        timeline_start: RationalTime,
        timeline_duration: RationalTime,
        content: ClipContent,
        settings: ClipSettings,
    ) -> Self {
        Self {
            id,
            timeline_start,
            timeline_duration,
            content,
            settings,
            link: None,
        }
    }

    pub(crate) fn with_timeline_start_for_command(self, timeline_start: RationalTime) -> Self {
        Self {
            timeline_start,
            ..self
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimelineMarker {
    id: MarkerId,
    timeline_time: RationalTime,
    label: String,
}

impl TimelineMarker {
    pub const fn id(&self) -> MarkerId {
        self.id
    }

    pub const fn timeline_time(&self) -> RationalTime {
        self.timeline_time
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub(crate) fn from_parts_for_codec(
        id: MarkerId,
        timeline_time: RationalTime,
        label: String,
    ) -> Self {
        Self {
            id,
            timeline_time,
            label,
        }
    }

    pub(crate) fn from_parts_for_command(
        id: MarkerId,
        timeline_time: RationalTime,
        label: String,
    ) -> Self {
        Self {
            id,
            timeline_time,
            label,
        }
    }

    pub(crate) fn with_timeline_time_for_command(self, timeline_time: RationalTime) -> Self {
        Self {
            timeline_time,
            ..self
        }
    }

    pub(crate) fn with_label_for_command(self, label: String) -> Self {
        Self { label, ..self }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimelineTrack {
    id: TrackId,
    kind: TrackKind,
    state: TrackState,
    clips: Vec<TimelineClip>,
}

impl TimelineTrack {
    pub const fn id(&self) -> TrackId {
        self.id
    }

    pub const fn kind(&self) -> TrackKind {
        self.kind
    }

    /// This track's state.
    ///
    /// Borrowed rather than returned by value: the state carries an effect stack,
    /// and a `const fn` that moved it out would force a clone at every call site
    /// that only reads a flag.
    pub const fn state(&self) -> &TrackState {
        &self.state
    }

    pub fn clips(&self) -> &[TimelineClip] {
        &self.clips
    }

    pub(crate) fn from_parts_for_codec(
        id: TrackId,
        kind: TrackKind,
        clips: Vec<TimelineClip>,
    ) -> Self {
        Self {
            id,
            kind,
            state: TrackState::DEFAULT,
            clips,
        }
    }

    pub(crate) fn from_parts_with_state_for_codec(
        id: TrackId,
        kind: TrackKind,
        state: TrackState,
        clips: Vec<TimelineClip>,
    ) -> Self {
        Self {
            id,
            kind,
            state,
            clips,
        }
    }

    pub(crate) fn empty_for_command(id: TrackId, kind: TrackKind) -> Self {
        Self {
            id,
            kind,
            state: TrackState::DEFAULT,
            clips: Vec::new(),
        }
    }

    pub(crate) fn with_state_for_command(mut self, state: TrackState) -> Self {
        self.state = state;
        self
    }

    pub(crate) fn set_state_for_command(&mut self, state: TrackState) {
        self.state = state;
    }
}

/// The project-level composition canvas, in pixels.
///
/// The canvas is the shape of the finished video: preview letterboxes content
/// into it, export renders at its aspect, and clip transforms are relative to
/// it. It is optional; an absent canvas keeps the historical behaviour where
/// the shape is derived from the first video clip.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct SequenceCanvas {
    width: u32,
    height: u32,
}

impl SequenceCanvas {
    pub const MIN_SIDE: u32 = 16;
    pub const MAX_SIDE: u32 = 7_680;
    /// Widest permitted long-side to short-side ratio, tall or wide.
    pub const MAX_SIDE_RATIO: u32 = 4;

    /// Creates a canvas, rejecting odd, out-of-range and extreme-ratio sizes.
    ///
    /// Encoders need even dimensions, and a canvas thinner than 1:4 is not a
    /// video shape any supported profile can carry.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return None;
        }
        if !(Self::MIN_SIDE..=Self::MAX_SIDE).contains(&width)
            || !(Self::MIN_SIDE..=Self::MAX_SIDE).contains(&height)
        {
            return None;
        }
        let narrow = u64::from(width.min(height));
        let wide = u64::from(width.max(height));
        if wide > narrow * u64::from(Self::MAX_SIDE_RATIO) {
            return None;
        }
        Some(Self { width, height })
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    /// Width divided by height, e.g. `16 / 9`.
    pub fn aspect(self) -> f64 {
        f64::from(self.width) / f64::from(self.height)
    }
}

/// How long the shutter stays open for each output frame.
///
/// A camera does not sample an instant: it integrates the light that arrives
/// while its shutter is open. That is why a fast pan smears and a fast subject
/// streaks, and it is what a computer-generated frame is missing when it looks
/// "too clean" beside photographed footage. This is where the sequence says how
/// wide its shutter is, as a fraction of the frame interval.
///
/// It is a SEQUENCE setting rather than a per-clip effect: a shutter belongs to
/// the camera that recorded the programme, so every frame in an export is
/// integrated over the same interval. A per-clip shutter would be a property of
/// footage that was already exposed.
///
/// The interval is centred on the frame's own presentation time — half the
/// shutter before it and half after — because that is what a real shutter does
/// around the instant the frame is stamped with. A frame therefore reads times
/// from the timeline that belong to its neighbours, which is the point.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ShutterInterval {
    /// Parts per ten thousand of one frame interval. 5 000 is a 180-degree
    /// shutter, the film and broadcast default.
    fraction_basis_points: u16,
}

impl ShutterInterval {
    /// A closed shutter: every frame is a single instant, which is the shipped
    /// look and what an export does when nothing says otherwise.
    pub const CLOSED: Self = Self {
        fraction_basis_points: 0,
    };

    /// The quarter-frame shutter that reads as "a camera was here".
    pub const HALF: Self = Self {
        fraction_basis_points: 5_000,
    };

    /// The widest allowed shutter: three frame intervals.
    ///
    /// Bounded because the cost of a frame grows with this number — each sample is
    /// a whole render — and an unbounded value would let one setting turn a
    /// ten-minute export into an hour without saying so.
    ///
    /// NOT "linear", which is what this comment used to say and is now false: a
    /// compound clip's sequence is rendered through `render_integrated` at ITS own
    /// shutter, so a nested sequence is sampled once per OUTER sample. Two open
    /// shutters therefore cost the PRODUCT of their sample counts — 36 × 36 = 1 296
    /// whole renders per frame at the extremes, against 36 for a flat timeline. The
    /// bound still holds this finite, and both levels are separately bounded, but a
    /// person who opens both shutters on a nested project is multiplying work they
    /// cannot see from either control.
    pub const MAX_BASIS_POINTS: u16 = 30_000;

    /// Creates a shutter width, refusing anything past the bound.
    pub fn new(fraction_basis_points: u16) -> Option<Self> {
        (fraction_basis_points <= Self::MAX_BASIS_POINTS).then_some(Self {
            fraction_basis_points,
        })
    }

    pub const fn fraction_basis_points(self) -> u16 {
        self.fraction_basis_points
    }

    /// Whether frames are single instants, which is when nothing is integrated.
    pub const fn is_closed(self) -> bool {
        self.fraction_basis_points == 0
    }

    /// Whether this is the closed shutter, which is when it is not written.
    ///
    /// Takes a reference because `skip_serializing_if` hands it one and a
    /// method taking `self` would need a copy on every serialised timeline.
    pub const fn is_default(&self) -> bool {
        self.fraction_basis_points == 0
    }

    /// How many samples per frame this shutter needs to be integrated honestly.
    ///
    /// One for a closed shutter, because a single instant IS the frame. Past
    /// that the count is the shutter's own width in twelfths of a frame,
    /// rounded up and clamped: a 180-degree shutter gets 6 samples, a full frame
    /// 12, and the three-frame maximum 36. The floor of two is deliberate — a
    /// shutter narrower than a twelfth of a frame is not a shutter, it is a
    /// rounding error, and sampling it once would silently do nothing.
    pub const fn sample_count(self) -> u32 {
        if self.fraction_basis_points == 0 {
            return 1;
        }
        // Twelfths of a frame, rounded up: 5 000 basis points is half a frame,
        // which is six twelfths, and the ceiling is what makes a width that is
        // not a whole number of twelfths sample enough rather than too few.
        let twelfths = (self.fraction_basis_points as u32 * 12).div_ceil(10_000);
        if twelfths < 2 { 2 } else { twelfths }
    }

    /// One line a person reads, e.g. `180° shutter (6 samples per frame)`.
    pub fn summary(self) -> String {
        if self.is_closed() {
            return "shutter closed (one instant per frame)".to_owned();
        }
        // Degrees of a 360-degree circle: a full frame interval is 360 degrees,
        // which is where "180-degree shutter" comes from.
        let degrees = (self.fraction_basis_points as u32 * 360).div_ceil(10_000);
        format!(
            "{degrees}° shutter ({} samples per frame)",
            self.sample_count()
        )
    }
}

impl Default for ShutterInterval {
    fn default() -> Self {
        Self::CLOSED
    }
}

impl<'de> Deserialize<'de> for ShutterInterval {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            fraction_basis_points: u16,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.fraction_basis_points).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "a shutter must be 0..={} basis points of a frame",
                Self::MAX_BASIS_POINTS
            ))
        })
    }
}

impl<'de> Deserialize<'de> for SequenceCanvas {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            width: u32,
            height: u32,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.width, wire.height).ok_or_else(|| {
            serde::de::Error::custom(
                "sequence canvas must be an even 16..=7680 size within a 4:1 ratio",
            )
        })
    }
}

/// A named channel several tracks can feed.
///
/// A track fader acts on ONE track. Two people talking into the same room cannot
/// share one: each clip's own `ReverbSettings` runs the room twice over a mix that
/// one room heard once, so the two voices sit in different spaces and the summing
/// doubles the tail the person asked for once. A bus is the answer a mixer gives —
/// a group of channels with its own effects, one instance of them, and one fader
/// over the group.
///
/// It is deliberately NOT the master and NOT a track. The master is what every
/// channel reaches; a track is what one strip of the timeline reaches. A bus sits
/// between them, and a project may have several.
/// The processing a bus runs on what its tracks feed it.
///
/// A SUBSET of a clip's sound on purpose. A bus has no duration and no timeline
/// position, so a fade and a gain sweep are not questions it can answer — those
/// belong to the clip that has them. What is left is the processing that acts on
/// whatever arrives: the same stages, in the same order, as a clip's chain, so one
/// room sounds like the same room whether it is set on a clip or on a group.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioBusStages {
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub noise_reduction_decibels: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_enhance: Option<VoiceEnhanceSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq: Option<EqSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compressor: Option<CompressorSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo: Option<EchoSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chorus: Option<ChorusSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb: Option<ReverbSettings>,
}

impl AudioBusStages {
    /// Whether any stage would change the sound.
    ///
    /// The question a rendering path asks before running a bus at all: a bus whose
    /// stages are all absent hands its input through unchanged.
    pub fn is_silent(&self) -> bool {
        self.noise_reduction_decibels == 0
            && self.voice_enhance.is_none_or(|voice| voice.is_none())
            && self.eq.is_none_or(|eq| eq.is_flat())
            && self.compressor.is_none()
            && self.echo.is_none()
            && self.chorus.is_none_or(|chorus| chorus.is_silent())
            && self.reverb.is_none_or(|reverb| reverb.is_silent())
    }

    /// The stages as the settings type the mixer already takes.
    ///
    /// Built here rather than stored as `AudioSettings` so the file cannot carry a
    /// fade or an automation curve onto a bus, which has no timeline position to
    /// read either against.
    pub fn to_settings(&self) -> AudioSettings {
        AudioSettings {
            noise_reduction_decibels: self.noise_reduction_decibels,
            voice_enhance: self.voice_enhance,
            eq: self.eq,
            compressor: self.compressor,
            echo: self.echo,
            chorus: self.chorus,
            reverb: self.reverb,
            ..AudioSettings::DEFAULT
        }
    }

    /// The same stages read back off a settings value, with the fields a bus
    /// cannot carry dropped.
    pub fn from_settings(settings: &AudioSettings) -> Self {
        Self {
            noise_reduction_decibels: settings.noise_reduction_decibels,
            voice_enhance: settings.voice_enhance,
            eq: settings.eq,
            compressor: settings.compressor,
            echo: settings.echo,
            chorus: settings.chorus,
            reverb: settings.reverb,
        }
    }
}

/// A named channel several tracks can feed.
///
/// A track fader acts on ONE track. Two people talking into the same room cannot
/// share one: each clip's own `ReverbSettings` runs the room twice over a mix that
/// one room heard once, so the two voices sit in different spaces and the summing
/// doubles the tail the person asked for once. A bus is the answer a mixer gives —
/// a group of channels with its own stages, run ONCE on their sum, and one fader
/// over the group.
///
/// It is deliberately NOT the master and NOT a track. The master is what every
/// channel reaches; a track is what one strip of the timeline reaches. A bus sits
/// between them, and a project may have several.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioBus {
    id: BusId,
    name: String,
    /// The bus's own processing, run once on the summed feeds.
    #[serde(default, skip_serializing_if = "audio_bus_stages_are_default")]
    stages: AudioBusStages,
    /// Gain applied to everything the bus feeds, in millidecibels.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    gain_millidecibels: i32,
    /// Where the bus sits in the stereo field, −10 000..=10 000 basis points.
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pan_basis_points: i16,
    /// Whether this bus's output reaches the mix.
    ///
    /// On the BUS rather than on every track that feeds it, because the group is
    /// the thing a person wants to silence: pulling three tracks down one at a
    /// time and putting them back is exactly the work a group exists to save.
    /// A muted bus keeps its feeds and its settings, so unmuting restores what
    /// was there rather than what a mute would have to re-synthesise.
    #[serde(default, skip_serializing_if = "is_false")]
    muted: bool,
    /// Whether this bus is the one being auditioned.
    ///
    /// Track solo already exists and answers the same question one level up. A
    /// bus solo is its own flag because a person mixing into groups asks it about
    /// a group: "just the drums and their room" is not expressible by soloing
    /// tracks unless they happen to be the only tracks feeding anything.
    #[serde(default, skip_serializing_if = "is_false")]
    solo: bool,
}

impl AudioBus {
    /// Longest name a bus may carry, in bytes.
    pub const MAX_NAME_BYTES: usize = 64;
    /// Most buses one project may hold.
    pub const MAX_BUSES: usize = 16;

    pub const fn id(&self) -> BusId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn stages(&self) -> &AudioBusStages {
        &self.stages
    }

    pub const fn gain_millidecibels(&self) -> i32 {
        self.gain_millidecibels
    }

    pub const fn pan_basis_points(&self) -> i16 {
        self.pan_basis_points
    }

    pub const fn muted(&self) -> bool {
        self.muted
    }

    pub const fn solo(&self) -> bool {
        self.solo
    }

    /// The same bus with its mute and solo set as given.
    ///
    /// Mute and solo travel together because they are the two halves of one
    /// question — who is auditioned — and a surface that could set one without
    /// reading the other would have to read first, which is how two surfaces come
    /// to disagree about what the mix is.
    pub fn with_mute_and_solo(mut self, muted: bool, solo: bool) -> Self {
        self.muted = muted;
        self.solo = solo;
        self
    }

    /// Builds a bus from the values a caller states.
    pub fn new(
        id: BusId,
        name: String,
        stages: AudioBusStages,
        gain_millidecibels: i32,
        pan_basis_points: i16,
    ) -> Self {
        Self {
            id,
            name,
            stages,
            gain_millidecibels,
            pan_basis_points,
            muted: false,
            solo: false,
        }
    }

    /// Whether this bus changes the sound it receives.
    ///
    /// A bus with no stages and a fader at unity is a grouping nothing can hear,
    /// which is a valid state — a person may group first and shape after — but it
    /// is also the state a mixer may skip entirely.
    pub fn is_audible(&self) -> bool {
        !self.muted
            && (!self.stages.is_silent()
                || self.gain_millidecibels != 0
                || self.pan_basis_points != 0)
    }

    /// What this bus would do to the sound, in one line.
    ///
    /// Written here rather than in a UI because a picker, a CLI listing and an
    /// evidence page should not each invent their own words for the same stages,
    /// and they would drift. Empty when the bus changes nothing, which is a real
    /// state — a group made before it was shaped.
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let stages = &self.stages;
        if let Some(reverb) = stages.reverb.as_ref()
            && !reverb.is_silent()
        {
            parts.push(format!(
                "room {:.1}s at {}%",
                f32::from(reverb.decay_milliseconds) / 1_000.0,
                reverb.mix_hundredths / 100
            ));
        }
        if let Some(chorus) = stages.chorus.as_ref()
            && !chorus.is_silent()
        {
            parts.push(format!(
                "double x{} at {:.2}Hz",
                chorus.voices,
                f32::from(chorus.rate_millihertz) / 1_000.0
            ));
        }
        if let Some(echo) = stages.echo.as_ref() {
            parts.push(format!("delay {}ms", echo.delay_milliseconds));
        }
        if let Some(compressor) = stages.compressor.as_ref() {
            parts.push(format!(
                "compress {:.1}:1",
                f32::from(compressor.ratio_hundredths) / 100.0
            ));
        }
        if let Some(eq) = stages.eq.as_ref()
            && !eq.is_flat()
        {
            parts.push("EQ".to_owned());
        }
        if stages.noise_reduction_decibels > 0 {
            parts.push(format!("clean {}", stages.noise_reduction_decibels));
        }
        if self.gain_millidecibels != 0 {
            parts.push(format!(
                "fader {:+.1} dB",
                f32::from(self.gain_millidecibels as i16) / 1_000.0
            ));
        }
        if self.muted {
            parts.push("muted".to_owned());
        }
        if self.solo {
            parts.push("solo".to_owned());
        }
        parts.join(" · ")
    }

    pub fn is_valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.len() <= Self::MAX_NAME_BYTES
            && !self.name.contains('\u{0}')
            && (MIN_AUDIO_GAIN_MILLIDECIBELS..=MAX_AUDIO_GAIN_MILLIDECIBELS)
                .contains(&self.gain_millidecibels)
            && (-10_000..=10_000).contains(&self.pan_basis_points)
            && self
                .stages
                .to_settings()
                .is_valid_for_duration(RationalTime::new(1, 1).unwrap_or(RationalTime::ZERO))
    }
}

/// The whole programme's output stage.
///
/// A master bus exists because the meter already reports the sum: two tracks at
/// −6 dBFS each read fine on their own and reach full scale together, and before
/// this a person could see that number and had no control that acted on it. The
/// master is the one place where everything meets, so it is the only place a
/// single control can catch what no track alone shows.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MasterBus {
    /// Gain applied to the summed mix, before the limiter.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    gain_millidecibels: i32,
    /// The ceiling a limiter holds the mix under, in millidecibels below full
    /// scale. `None` means no limiter: the mix is clamped at the output as it
    /// always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ceiling_millidecibels: Option<i32>,
}

impl MasterBus {
    /// A master at unity with no limiter, which is what a project without one has.
    pub const UNITY: Self = Self {
        gain_millidecibels: 0,
        ceiling_millidecibels: None,
    };

    /// Builds a master from the two values a caller states.
    ///
    /// Public because the two are written together: a surface that could set the
    /// gain but not the ceiling, or the reverse, would have to read the other
    /// value first — and a read between an edit and its write is how two surfaces
    /// come to disagree about what the mix is.
    pub const fn from_parts(gain_millidecibels: i32, ceiling_millidecibels: Option<i32>) -> Self {
        Self {
            gain_millidecibels,
            ceiling_millidecibels,
        }
    }

    pub const fn gain_millidecibels(&self) -> i32 {
        self.gain_millidecibels
    }

    pub const fn ceiling_millidecibels(&self) -> Option<i32> {
        self.ceiling_millidecibels
    }

    pub const fn is_unity(&self) -> bool {
        self.gain_millidecibels == 0 && self.ceiling_millidecibels.is_none()
    }

    /// Whether this master is inside the ranges the model accepts.
    ///
    /// Public so a command line can refuse an out-of-range value with its own
    /// sentence instead of sending a request it already knows is invalid and
    /// reporting "operation arguments are invalid".
    pub fn is_valid(&self) -> bool {
        // The same range the clip and track faders take: a master that could go
        // further than the channels feeding it would be a fader nobody can reason
        // about. The ceiling sits at or below full scale and no lower than −40 dB,
        // because a ceiling under that is silence with a limiter's name on it.
        (MIN_MASTER_GAIN_MILLIDECIBELS..=MAX_MASTER_GAIN_MILLIDECIBELS)
            .contains(&self.gain_millidecibels)
            && self
                .ceiling_millidecibels
                .is_none_or(|ceiling| (-40_000..=0).contains(&ceiling))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectTimeline {
    tracks: Vec<TimelineTrack>,
    markers: Vec<TimelineMarker>,
    sequence_frame_rate: Option<RationalRate>,
    sequence_canvas: Option<SequenceCanvas>,
    shutter: ShutterInterval,
    master: MasterBus,
    /// Named channels several tracks feed. Empty in every project written before
    /// they existed, which is what makes adding them a compatible change.
    buses: Vec<AudioBus>,
}

impl ProjectTimeline {
    /// The programme's output stage.
    pub const fn master(&self) -> &MasterBus {
        &self.master
    }

    pub(crate) fn set_master_for_command(&mut self, master: MasterBus) {
        self.master = master;
    }

    /// The named channels several tracks feed, in the order they were created.
    pub fn buses(&self) -> &[AudioBus] {
        &self.buses
    }

    pub(crate) fn set_buses_for_command(&mut self, buses: Vec<AudioBus>) {
        self.buses = buses;
    }

    /// The bus a track feeds, or `None` when it goes straight to the master.
    ///
    /// On the TRACK rather than on each clip because a track is the mixer strip:
    /// moving a clip along its track must not move it in or out of a group, and a
    /// clip inserted later joins the group its track already feeds.
    pub fn bus_of(&self, track: TrackId) -> Option<BusId> {
        self.tracks
            .iter()
            .find(|candidate| candidate.id() == track)
            .and_then(|candidate| candidate.state().bus())
    }

    pub fn bus(&self, id: BusId) -> Option<&AudioBus> {
        self.buses.iter().find(|bus| bus.id() == id)
    }

    pub fn tracks(&self) -> &[TimelineTrack] {
        &self.tracks
    }

    pub fn markers(&self) -> &[TimelineMarker] {
        &self.markers
    }

    pub const fn sequence_frame_rate(&self) -> Option<RationalRate> {
        self.sequence_frame_rate
    }

    pub const fn sequence_canvas(&self) -> Option<SequenceCanvas> {
        self.sequence_canvas
    }

    /// Refuses a compound clip whose sequence cannot be drawn.
    ///
    /// A clip names a sequence by id rather than embedding it, so a reference that
    /// resolves to nothing is representable and must be refused here rather than
    /// discovered while rendering. The walk is bounded by
    /// [`MAX_COMPOUND_DEPTH`], and it carries the ids it is currently inside so a
    /// cycle is refused with the words for what it is.
    pub(crate) fn validate_compound_references(
        &self,
        sequences: &std::collections::HashMap<SequenceId, &ProjectTimeline>,
        depth: u8,
        visiting: &mut Vec<SequenceId>,
    ) -> Result<(), TimelineValidationError> {
        if depth > MAX_COMPOUND_DEPTH {
            return Err(TimelineValidationError);
        }
        for track in &self.tracks {
            for clip in &track.clips {
                let Some(sequence_id) = clip.content.sequence_id() else {
                    continue;
                };
                let Some(inner) = sequences.get(&sequence_id) else {
                    return Err(TimelineValidationError);
                };
                if visiting.contains(&sequence_id) {
                    return Err(TimelineValidationError);
                }
                visiting.push(sequence_id);
                inner.validate_compound_references(sequences, depth + 1, visiting)?;
                visiting.pop();
            }
        }
        Ok(())
    }

    /// How long each output frame's shutter stays open.
    ///
    /// A sequence setting, not a clip effect: a shutter belongs to the camera the
    /// programme was shot on, so every frame of an export integrates over the same
    /// interval. [`ShutterInterval::CLOSED`] — one instant per frame — is the
    /// default and what every project written before this existed means.
    pub const fn shutter(&self) -> ShutterInterval {
        self.shutter
    }

    pub(crate) fn set_shutter_for_command(&mut self, shutter: ShutterInterval) {
        self.shutter = shutter;
    }

    /// Returns the greatest exact clip end across all editable tracks.
    pub fn content_end(&self) -> Result<Option<RationalTime>, TimeError> {
        let mut end = None;
        for clip in self.tracks.iter().flat_map(|track| &track.clips) {
            let clip_end = clip.timeline_start.checked_add(clip.timeline_duration)?;
            end = Some(end.map_or(clip_end, |current: RationalTime| current.max(clip_end)));
        }
        Ok(end)
    }

    /// Applies visibility and solo by medium without changing stored track flags.
    pub fn track_enabled_for_evaluation(&self, track_id: TrackId) -> Option<bool> {
        let track = self.tracks.iter().find(|track| track.id == track_id)?;
        let has_solo = self.tracks.iter().any(|candidate| {
            candidate.kind.is_visual() == track.kind.is_visual() && candidate.state.solo
        });
        Some(if track.kind.is_visual() {
            track.state.visible && (!has_solo || track.state.solo)
        } else {
            !track.state.muted && (!has_solo || track.state.solo)
        })
    }

    /// Returns the exact global sequence-lattice time if it precedes the content end.
    pub fn frame_time(
        &self,
        frame_index: u64,
    ) -> Result<Option<RationalTime>, SequenceTimingError> {
        let rate = self
            .sequence_frame_rate
            .ok_or(SequenceTimingError::FrameRateUnavailable)?;
        let Some(content_end) = self.content_end()? else {
            return Ok(None);
        };
        let time = rate.frame_time(frame_index)?;
        Ok((time < content_end).then_some(time))
    }

    /// Selects `floor(playhead × rate) + 1`, or no frame at/beyond content end.
    pub fn next_frame_time(
        &self,
        playhead: RationalTime,
    ) -> Result<Option<RationalTime>, SequenceTimingError> {
        let rate = self
            .sequence_frame_rate
            .ok_or(SequenceTimingError::FrameRateUnavailable)?;
        if playhead.is_negative() {
            return Err(TimeError::NegativeTime.into());
        }
        let Some(content_end) = self.content_end()? else {
            return Ok(None);
        };
        if playhead >= content_end {
            return Ok(None);
        }
        let next_index = rate
            .frame_index_floor(playhead)?
            .checked_add(1)
            .ok_or(TimeError::ArithmeticOverflow)?;
        let time = rate.frame_time(next_index)?;
        Ok((time < content_end).then_some(time))
    }

    /// Selects `ceil(playhead × rate) - 1`, clamped to the valid sequence frames.
    pub fn previous_frame_time(
        &self,
        playhead: RationalTime,
    ) -> Result<Option<RationalTime>, SequenceTimingError> {
        let rate = self
            .sequence_frame_rate
            .ok_or(SequenceTimingError::FrameRateUnavailable)?;
        if playhead.is_negative() {
            return Err(TimeError::NegativeTime.into());
        }
        let Some(content_end) = self.content_end()? else {
            return Ok(None);
        };
        let Some(last_index) = rate.frame_index_ceil(content_end)?.checked_sub(1) else {
            return Ok(None);
        };
        let index = rate
            .frame_index_ceil(playhead)?
            .saturating_sub(1)
            .min(last_index);
        Ok(Some(rate.frame_time(index)?))
    }

    pub(crate) fn from_tracks_for_codec(tracks: Vec<TimelineTrack>) -> Self {
        Self {
            tracks,
            markers: Vec::new(),
            sequence_frame_rate: None,
            sequence_canvas: None,
            shutter: ShutterInterval::CLOSED,
            master: MasterBus::UNITY,
            buses: Vec::new(),
        }
    }

    pub(crate) fn from_parts_for_codec(
        tracks: Vec<TimelineTrack>,
        markers: Vec<TimelineMarker>,
    ) -> Self {
        Self {
            tracks,
            markers,
            sequence_frame_rate: None,
            sequence_canvas: None,
            shutter: ShutterInterval::CLOSED,
            master: MasterBus::UNITY,
            buses: Vec::new(),
        }
    }

    pub(crate) fn from_parts_with_sequence_rate_for_codec(
        tracks: Vec<TimelineTrack>,
        markers: Vec<TimelineMarker>,
        sequence_frame_rate: Option<RationalRate>,
    ) -> Self {
        Self {
            tracks,
            markers,
            sequence_frame_rate,
            sequence_canvas: None,
            shutter: ShutterInterval::CLOSED,
            master: MasterBus::UNITY,
            buses: Vec::new(),
        }
    }

    pub(crate) fn set_sequence_frame_rate_for_command(
        &mut self,
        sequence_frame_rate: Option<RationalRate>,
    ) {
        self.sequence_frame_rate = sequence_frame_rate;
    }

    pub(crate) fn set_sequence_canvas_for_command(
        &mut self,
        sequence_canvas: Option<SequenceCanvas>,
    ) {
        self.sequence_canvas = sequence_canvas;
    }

    pub(crate) fn validate(&self, media: &[MediaItem]) -> Result<(), TimelineValidationError> {
        self.validate_with_limits(
            media,
            MAX_TIMELINE_TRACKS,
            MAX_TIMELINE_CLIPS,
            MAX_TIMELINE_CLIPS_PER_TRACK,
            MAX_TIMELINE_MARKERS,
        )
    }

    pub(crate) fn validate_replacing_media(
        &self,
        media: &[MediaItem],
        replacement: &MediaItem,
    ) -> Result<(), TimelineValidationError> {
        self.validate_with_limits_and_replacement(
            media,
            MAX_TIMELINE_TRACKS,
            MAX_TIMELINE_CLIPS,
            MAX_TIMELINE_CLIPS_PER_TRACK,
            MAX_TIMELINE_MARKERS,
            Some(replacement),
        )
    }

    fn validate_with_limits(
        &self,
        media: &[MediaItem],
        max_tracks: usize,
        max_clips: usize,
        max_clips_per_track: usize,
        max_markers: usize,
    ) -> Result<(), TimelineValidationError> {
        self.validate_with_limits_and_replacement(
            media,
            max_tracks,
            max_clips,
            max_clips_per_track,
            max_markers,
            None,
        )
    }

    fn validate_with_limits_and_replacement(
        &self,
        media: &[MediaItem],
        max_tracks: usize,
        max_clips: usize,
        max_clips_per_track: usize,
        max_markers: usize,
        replacement: Option<&MediaItem>,
    ) -> Result<(), TimelineValidationError> {
        if self.tracks.len() > max_tracks {
            return Err(TimelineValidationError);
        }

        if self.markers.len() > max_markers {
            return Err(TimelineValidationError);
        }

        let mut media_by_id = HashMap::with_capacity(media.len());
        for item in media {
            let item = replacement
                .filter(|replacement| replacement.id() == item.id())
                .unwrap_or(item);
            media_by_id.insert(item.id(), item);
        }

        // Buses first, because a track names one and a track naming a bus that is
        // not there is the failure a person would hit by editing the file.
        if self.buses.len() > AudioBus::MAX_BUSES {
            return Err(TimelineValidationError);
        }
        let mut bus_ids = HashSet::with_capacity(self.buses.len());
        for bus in &self.buses {
            if !bus_ids.insert(bus.id()) || !bus.is_valid() {
                return Err(TimelineValidationError);
            }
        }

        let mut track_ids = HashSet::with_capacity(self.tracks.len());
        let mut clip_ids = HashSet::new();
        // Every link a clip names must be carried by at least one OTHER clip.
        // A link on its own is a group of one, which moves and trims nothing and
        // is the state a hand-edited file or a half-finished delete leaves
        // behind; it is refused here so no later command has to reason about it.
        let mut link_counts: HashMap<LinkId, usize> = HashMap::new();
        let mut total_clips = 0usize;
        for track in &self.tracks {
            if !track_ids.insert(track.id) || track.clips.len() > max_clips_per_track {
                return Err(TimelineValidationError);
            }
            // A track may only feed a bus this project holds, and only a track
            // that can put sound in the mix may feed one. A video track CAN: its
            // own soundtrack reaches the mixer, so a group that gathers two
            // cameras' sound has to be able to hold them. A text or caption track
            // has no audio stream at all.
            if let Some(bus) = track.state.bus()
                && (!bus_ids.contains(&bus) || !track.kind.can_feed_audio_bus())
            {
                return Err(TimelineValidationError);
            }
            total_clips = total_clips
                .checked_add(track.clips.len())
                .filter(|count| *count <= max_clips)
                .ok_or(TimelineValidationError)?;

            let mut previous_start = None;
            let mut previous_end = None;
            for clip in &track.clips {
                if let Some(link) = clip.link {
                    *link_counts.entry(link).or_insert(0) += 1;
                }
                if !clip_ids.insert(clip.id) || clip.timeline_start.is_negative() {
                    return Err(TimelineValidationError);
                }
                if !clip.timeline_duration.is_positive()
                    || !clip
                        .settings
                        .is_valid_for(track.kind, clip.timeline_duration)
                {
                    return Err(TimelineValidationError);
                }
                let timeline_end = clip
                    .timeline_start
                    .checked_add(clip.timeline_duration)
                    .map_err(|_| TimelineValidationError)?;

                validate_clip_content(clip, track.kind, &media_by_id)?;

                if previous_start.is_some_and(|start| clip.timeline_start <= start)
                    || previous_end.is_some_and(|end| clip.timeline_start < end)
                {
                    return Err(TimelineValidationError);
                }

                previous_start = Some(clip.timeline_start);
                previous_end = Some(timeline_end);
            }
        }

        if link_counts.values().any(|count| *count < 2) {
            return Err(TimelineValidationError);
        }

        let mut marker_ids = HashSet::with_capacity(self.markers.len());
        let mut previous_marker: Option<(RationalTime, MarkerId)> = None;
        for marker in &self.markers {
            if !marker_ids.insert(marker.id)
                || marker.timeline_time.is_negative()
                || marker.label.trim().is_empty()
                || marker.label.len() > MAX_TIMELINE_MARKER_LABEL_BYTES
            {
                return Err(TimelineValidationError);
            }
            if previous_marker.is_some_and(|previous| (marker.timeline_time, marker.id) <= previous)
            {
                return Err(TimelineValidationError);
            }
            previous_marker = Some((marker.timeline_time, marker.id));
        }
        Ok(())
    }

    pub(crate) fn references_media(&self, media_id: MediaId) -> bool {
        self.tracks
            .iter()
            .flat_map(|track| &track.clips)
            .any(|clip| clip.content.media_id() == Some(media_id))
    }

    pub(crate) fn try_reserve_tracks(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.tracks.try_reserve(additional)
    }

    pub(crate) fn try_reserve_track_clips(
        &mut self,
        track_index: usize,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.tracks[track_index].clips.try_reserve(additional)
    }

    pub(crate) fn try_reserve_markers(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.markers.try_reserve(additional)
    }

    pub(crate) fn insert_track_for_command(&mut self, index: usize, track: TimelineTrack) {
        self.tracks.insert(index, track);
    }

    pub(crate) fn set_track_state_for_command(&mut self, index: usize, state: TrackState) {
        self.tracks[index].set_state_for_command(state);
    }

    pub(crate) fn remove_track_for_command(&mut self, index: usize) -> TimelineTrack {
        self.tracks.remove(index)
    }

    /// Moves the track at `from_index` so it sits at `to_index`.
    ///
    /// The list is a vector of tracks, so a move is a removal and an insertion at
    /// the destination; the caller has already bounds-checked both indices.
    pub(crate) fn move_track_for_command(&mut self, from_index: usize, to_index: usize) {
        let track = self.tracks.remove(from_index);
        self.tracks.insert(to_index, track);
    }

    pub(crate) fn insert_clip_for_command(
        &mut self,
        track_index: usize,
        index: usize,
        clip: TimelineClip,
    ) {
        self.tracks[track_index].clips.insert(index, clip);
    }

    pub(crate) fn remove_clip_for_command(
        &mut self,
        track_index: usize,
        index: usize,
    ) -> TimelineClip {
        self.tracks[track_index].clips.remove(index)
    }

    pub(crate) fn replace_clip_for_command(
        &mut self,
        track_index: usize,
        index: usize,
        clip: TimelineClip,
    ) {
        self.tracks[track_index].clips[index] = clip;
    }

    pub(crate) fn replace_track_clips_for_command(
        &mut self,
        track_index: usize,
        clips: Vec<TimelineClip>,
    ) {
        self.tracks[track_index].clips = clips;
    }

    pub(crate) fn insert_marker_for_command(&mut self, index: usize, marker: TimelineMarker) {
        self.markers.insert(index, marker);
    }

    pub(crate) fn remove_marker_for_command(&mut self, index: usize) -> TimelineMarker {
        self.markers.remove(index)
    }

    pub(crate) fn replace_marker_for_command(&mut self, index: usize, marker: TimelineMarker) {
        self.markers[index] = marker;
    }
}

fn validate_clip_content(
    clip: &TimelineClip,
    track_kind: TrackKind,
    media_by_id: &HashMap<MediaId, &MediaItem>,
) -> Result<(), TimelineValidationError> {
    match (&clip.content, track_kind) {
        (
            ClipContent::Media {
                media_id,
                source_range,
                playback_rate,
                reversed: _,
                frozen: _,
            },
            TrackKind::Video | TrackKind::Audio,
        ) => {
            let source_start = source_range.start();
            let source_duration = source_range.duration();
            // The clip consumes `timeline_duration * rate` of source. A rate outside
            // 1/16..16 is refused rather than accepted and then ignored: it is either a
            // typo or an attempt to make the mapping meaningless.
            let expected_source = playback_rate.apply(clip.timeline_duration).ok();
            if source_start.is_negative()
                || !source_duration.is_positive()
                || playback_rate.numerator() > 16 * playback_rate.denominator()
                || playback_rate.denominator() > 16 * playback_rate.numerator()
                || expected_source != Some(source_duration)
            {
                return Err(TimelineValidationError);
            }
            let source_end = source_start
                .checked_add(source_duration)
                .map_err(|_| TimelineValidationError)?;
            let item = media_by_id.get(media_id).ok_or(TimelineValidationError)?;
            let (has_compatible_stream, stream_duration) = matching_stream(track_kind, item);
            if !has_compatible_stream
                || stream_duration
                    .or(item.metadata().duration())
                    .is_some_and(|end| source_end > end)
            {
                return Err(TimelineValidationError);
            }
        }
        (ClipContent::Text { text, formatting }, TrackKind::Text)
        | (ClipContent::Caption { text, formatting }, TrackKind::Caption) => {
            let max_text_bytes = if track_kind == TrackKind::Caption {
                MAX_TIMELINE_CAPTION_BYTES
            } else {
                MAX_TIMELINE_TEXT_BYTES
            };
            if text.trim().is_empty() || text.len() > max_text_bytes || !formatting.is_valid() {
                return Err(TimelineValidationError);
            }
        }
        // A compound clip draws a sequence, so it carries no source of its own and
        // may sit on any VISUAL track: a video track is where its picture goes. It
        // may not sit on an audio track, because nothing about a sequence says what
        // its sound is until the mix inside it is resolved, and accepting the clip
        // there would report sound the mixer does not produce.
        (ClipContent::Compound { .. }, TrackKind::Video) => {}
        _ => return Err(TimelineValidationError),
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SequenceTimingError {
    FrameRateUnavailable,
    Time(TimeError),
}

impl From<TimeError> for SequenceTimingError {
    fn from(error: TimeError) -> Self {
        Self::Time(error)
    }
}

impl fmt::Display for SequenceTimingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameRateUnavailable => {
                formatter.write_str("sequence frame rate is not configured")
            }
            Self::Time(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl Error for SequenceTimingError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::FrameRateUnavailable => None,
            Self::Time(error) => Some(error),
        }
    }
}

pub(crate) fn matching_stream(kind: TrackKind, item: &MediaItem) -> (bool, Option<RationalTime>) {
    let stream = item.metadata().streams().iter().find(|stream| {
        matches!(
            (kind, stream),
            (TrackKind::Video, MediaStreamMetadata::Video(_))
                | (TrackKind::Audio, MediaStreamMetadata::Audio(_))
        )
    });
    let duration = stream.and_then(|stream| match stream {
        MediaStreamMetadata::Video(stream) => stream.duration(),
        MediaStreamMetadata::Audio(stream) => stream.duration(),
        MediaStreamMetadata::Other(_) => None,
    });
    (stream.is_some(), duration)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TimelineValidationError;

impl fmt::Display for TimelineValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("timeline data is invalid or exceeds a configured bound")
    }
}

impl Error for TimelineValidationError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two shapes a clip write has to speak.
    ///
    /// The browser page builds these bodies itself, and it got both wrong once: it wrote
    /// `ClipContent` as an externally tagged variant (`{"media": {...}}`) and `ClipSettings`
    /// as `{"visual": {...}}`, then passed its own lanes because they asserted the same wrong
    /// shape. Nothing caught it until the serde attributes were read. These two lanes pin the
    /// contract where it lives, so a page that guesses is caught by a failing build rather
    /// than by a user whose grade silently fails to apply.
    #[test]
    fn a_clip_write_speaks_the_tagged_shapes_this_type_serialises() {
        let content = ClipContent::Text {
            text: "Hello".to_owned(),
            formatting: TextFormatting::default(),
        };
        let written = serde_json::to_value(&content).unwrap();
        assert_eq!(written["type"], "text");
        assert!(
            written.get("text").is_some(),
            "the internally tagged form keeps the fields beside the tag: {written}"
        );
        let read: ClipContent = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(read, content);

        let wrapped = serde_json::json!({ "text": written.clone() });
        assert!(
            serde_json::from_value::<ClipContent>(wrapped).is_err(),
            "the externally tagged form is not this type's: {written}"
        );

        let settings = ClipSettings::Visual(VisualSettings::default());
        let written = serde_json::to_value(&settings).unwrap();
        assert_eq!(written["kind"], "visual");
        assert!(
            written.get("value").is_some(),
            "the adjacently tagged form writes kind and value: {written}"
        );
        let read: ClipSettings = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(read, settings);

        let externally = serde_json::json!({ "visual": written["value"].clone() });
        assert!(
            serde_json::from_value::<ClipSettings>(externally).is_err(),
            "the externally tagged form is not this type's: {written}"
        );
    }

    #[test]
    fn a_shutter_says_how_many_samples_a_frame_needs() {
        // The count is what an export actually pays, so it has to be the shutter's
        // own width rather than a number somebody picked.
        assert_eq!(ShutterInterval::CLOSED.sample_count(), 1);
        assert_eq!(ShutterInterval::HALF.sample_count(), 6);
        assert_eq!(
            ShutterInterval::new(10_000)
                .expect("a full frame")
                .sample_count(),
            12
        );
        assert_eq!(
            ShutterInterval::new(ShutterInterval::MAX_BASIS_POINTS)
                .expect("the widest shutter")
                .sample_count(),
            36
        );
        // A shutter narrower than a twelfth of a frame is still sampled twice: a
        // single sample would silently do nothing, which is the defect this floor
        // exists to prevent.
        assert_eq!(
            ShutterInterval::new(100).expect("a sliver").sample_count(),
            2
        );
    }

    #[test]
    fn a_shutter_reads_as_the_angle_a_camera_person_names() {
        assert_eq!(
            ShutterInterval::CLOSED.summary(),
            "shutter closed (one instant per frame)"
        );
        assert_eq!(
            ShutterInterval::HALF.summary(),
            "180° shutter (6 samples per frame)"
        );
        assert_eq!(
            ShutterInterval::new(2_500)
                .expect("a quarter frame")
                .summary(),
            "90° shutter (3 samples per frame)"
        );
    }

    #[test]
    fn a_shutter_past_the_bound_is_refused_rather_than_clamped() {
        assert!(ShutterInterval::new(ShutterInterval::MAX_BASIS_POINTS).is_some());
        assert!(ShutterInterval::new(ShutterInterval::MAX_BASIS_POINTS + 1).is_none());
        // Clamping would make the picture disagree with the setting that produced
        // it, so an out-of-range value has to be an error somewhere upstream.
        let refused: Result<ShutterInterval, _> = serde_json::from_str(&format!(
            "{{\"fraction_basis_points\": {}}}",
            u32::from(ShutterInterval::MAX_BASIS_POINTS) + 1
        ));
        assert!(refused.is_err());
    }

    #[test]
    fn the_closed_shutter_is_the_default_and_is_not_written() {
        assert!(ShutterInterval::CLOSED.is_closed());
        assert!(ShutterInterval::default().is_default());
        assert_eq!(ShutterInterval::default(), ShutterInterval::CLOSED);
        let encoded = serde_json::to_string(&ShutterInterval::CLOSED).expect("encodes");
        assert_eq!(encoded, "{\"fraction_basis_points\":0}");
    }

    /// Every effect's schema has one entry per value it carries, and every
    /// value it can be built with is inside its own declared range.
    ///
    /// This is the lane that makes the schema the source of truth rather than a
    /// fourth table that can rot: `parameters()` and `parameter_values()` are two
    /// lists that must line up, and a future effect that forgets one of them
    /// fails here instead of accepting a value it cannot draw.
    #[test]
    fn every_effect_schema_covers_every_value_it_carries() {
        use crate::effect_catalog;
        use std::collections::HashSet;

        let mut seen = HashSet::new();
        // Every effect the catalogue can apply, plus a signalling value per
        // effect so a variant with no catalogue entry is still covered.
        let mut effects: Vec<EffectReference> = effect_catalog::catalog()
            .into_iter()
            .filter_map(|entry| entry.effect)
            .collect();
        effects.extend([
            EffectReference::Brightness { amount_milli: 0 },
            EffectReference::Contrast { amount_milli: 0 },
            EffectReference::Saturation { amount_milli: 0 },
            EffectReference::Vignette { amount_milli: 0 },
            EffectReference::GaussianBlur { radius_milli: 0 },
            EffectReference::Exposure { stops_milli: 0 },
            EffectReference::Temperature { amount_milli: 0 },
            EffectReference::Tint { amount_milli: 0 },
            EffectReference::Vibrance { amount_milli: 0 },
            EffectReference::HueRotate { degrees_milli: 0 },
            EffectReference::MotionBlur {
                distance_milli: 0,
                angle_milli_degrees: 0,
            },
            EffectReference::SpinBlur {
                sweep_milli_degrees: 0,
            },
            EffectReference::ZoomBlur {
                amount_basis_points: 0,
            },
            EffectReference::Glow {
                radius_milli: 0,
                amount_basis_points: 0,
            },
            EffectReference::Grain {
                amount_basis_points: 0,
                size_hundredths: 1,
            },
            EffectReference::Sharpen {
                amount_milli: 0,
                radius_milli: 0,
            },
            EffectReference::Posterize { levels: 2 },
            EffectReference::Clarity {
                amount_basis_points: 0,
                radius_milli: 1_000,
            },
            EffectReference::ShadowHighlight {
                lift_basis_points: 0,
                recover_basis_points: 0,
            },
            EffectReference::Pixelate { size_milli: 1_000 },
            EffectReference::Glitch {
                distance_milli: 0,
                band_milli: 1_000,
            },
            EffectReference::EdgeDetect {
                amount_basis_points: 0,
            },
            EffectReference::Sketch {
                amount_basis_points: 0,
            },
            EffectReference::Vhs {
                chroma_shift_milli: 0,
                scanline_basis_points: 0,
            },
        ]);

        for effect in effects {
            // The catalogue and the explicit list overlap on purpose: the
            // catalogue supplies authored defaults, the list makes sure a variant
            // with no catalogue entry is still checked. Checking the shape twice
            // is harmless; asserting uniqueness across the combined list was the
            // mistake this lane made first.
            seen.insert(effect.wire_name());
            let specs = effect.parameters();
            assert!(
                !specs.is_empty(),
                "{} declares no parameters, so nothing bounds it",
                effect.wire_name()
            );
            assert!(
                specs.iter().all(|spec| spec.min <= spec.max),
                "{} has an inverted range",
                effect.wire_name()
            );
            assert!(
                effect.is_valid(),
                "{} carries a value outside its own schema: {:?}",
                effect.wire_name(),
                effect.parameter_values()
            );

            // The schema names the controls the wire shape actually writes, so a
            // rename in one place cannot silently stop matching the other. A control
            // is either written with the value it carries or left out because that
            // value is the neutral one — and a control left out is still read back at
            // the neutral value, which is the property this checks rather than the
            // spelling alone.
            let wire = serde_json::to_value(effect).expect("effect serialises");
            let parameters = wire
                .get("parameters")
                .and_then(serde_json::Value::as_object)
                .unwrap_or_else(|| panic!("{} writes no parameters map", effect.wire_name()));
            for (index, spec) in specs.iter().enumerate() {
                let carried = effect.parameter_values()[index];
                let written = parameters
                    .get(spec.name)
                    .and_then(serde_json::Value::as_i64);
                match written {
                    Some(value) => assert_eq!(
                        value,
                        carried,
                        "{}'s schema names {} but its wire shape holds {value}",
                        effect.wire_name(),
                        spec.name
                    ),
                    None => assert_eq!(
                        carried,
                        spec.neutral,
                        "{} left {} out but carries {}, which is not neutral",
                        effect.wire_name(),
                        spec.name,
                        carried
                    ),
                }
            }
            assert_eq!(
                parameters.len(),
                specs
                    .iter()
                    .enumerate()
                    .filter(|(index, spec)| { effect.parameter_values()[*index] != spec.neutral })
                    .count(),
                "{} writes a control it is neutral on, or omits one it is not",
                effect.wire_name()
            );
            // And the round trip: what was written is what is read back, fields and
            // all, so an omitted neutral control really does land on its neutral
            // value rather than on the placeholder the constructor happens to carry.
            let reread: EffectReference =
                serde_json::from_value(wire).expect("a written effect reads back");
            assert_eq!(
                reread,
                effect,
                "{} did not survive its own wire shape",
                effect.wire_name()
            );
        }
        // The count is the guard against a variant added to the enum and forgotten in the
        // sample list. It must move with the enum, and 24 is Vhs.
        assert_eq!(seen.len(), 24, "every effect variant is covered once");

        // And the published name list is the SAME set. Without this, a kind could
        // gain a wire name and no entry in `EFFECT_KIND_NAMES`, which is the list a
        // refusal quotes back — so the sentence a person reads would not mention the
        // kind they are looking at.
        let mut published: Vec<&str> = EFFECT_KIND_NAMES.to_vec();
        published.sort_unstable();
        let mut walked: Vec<&str> = seen.into_iter().collect();
        walked.sort_unstable();
        assert_eq!(
            walked, published,
            "the published kind names drifted from the variants the enum carries"
        );
    }

    /// A stored effect row is a kind and a MAP, so two rows of one kind can carry
    /// different controls, and a control one of them never heard of is additive.
    ///
    /// This is the property the row on the capability matrix denies today: with a
    /// struct per kind, the set of keys a row carries is the set the enum declares,
    /// so "add a parameter" is a format change and two rows can never disagree.
    #[test]
    fn two_rows_of_one_kind_can_carry_different_controls() {
        let bare = EffectReference::from_parameters("clarity", [("amount_basis_points", 4_000)])
            .expect("a clarity with only its amount");
        let fuller = EffectReference::from_parameters(
            "clarity",
            [("amount_basis_points", 4_000), ("radius_milli", 12_000)],
        )
        .expect("a clarity with both");
        // The same picture when the extra control sits at its neutral value, and a
        // different one when it does not — which is what makes the map additive.
        assert_eq!(
            bare,
            EffectReference::from_parameters("clarity", [("amount_basis_points", 4_000)]).unwrap()
        );
        assert_ne!(bare, fuller);

        let bare_json = serde_json::to_value(bare).expect("serialises");
        let fuller_json = serde_json::to_value(fuller).expect("serialises");
        assert_eq!(bare_json["kind"], fuller_json["kind"]);
        assert_eq!(
            bare_json["parameters"],
            serde_json::json!({"amount_basis_points": 4_000}),
            "a neutral control must be omitted, or the file says nothing twice"
        );
        assert_eq!(
            fuller_json["parameters"],
            serde_json::json!({"amount_basis_points": 4_000, "radius_milli": 12_000})
        );
    }

    /// A row written before the map existed is still read, control for control.
    ///
    /// Version 13 and older wrote `{"kind": …, "value": {…}}`. Its keys ARE the
    /// schema's control names, so the reader takes both spellings and no document
    /// is migrated. A file that stops opening because a spelling changed is a data
    /// loss, not a version bump.
    #[test]
    fn the_older_value_object_is_still_read() {
        let older = serde_json::json!({
            "kind": "glitch",
            "value": { "distance_milli": 12_000, "band_milli": 30 }
        });
        let read: EffectReference = serde_json::from_value(older).expect("the old spelling reads");
        // The schema lists `distance` first and `band` second while the wire slots
        // are the other way round, so a transposed read shows up as swapped numbers
        // rather than as a refusal.
        assert_eq!(
            read,
            EffectReference::Glitch {
                distance_milli: 12_000,
                band_milli: 30
            }
        );

        // And a row that spells its controls both ways is refused rather than
        // resolved by a rule a reader would have to know.
        let both = serde_json::json!({
            "kind": "brightness",
            "value": { "amount_milli": 100 },
            "parameters": { "amount_milli": 100 }
        });
        let error = serde_json::from_value::<EffectReference>(both).expect_err("one spelling");
        assert!(error.to_string().contains("both"), "{error}");
    }

    /// A control this build has never heard of is NAMED, not silently dropped.
    ///
    /// The difference matters to a person: "this file was written by a newer OR"
    /// is actionable, and quietly rendering without the control is not.
    #[test]
    fn a_control_this_build_lacks_is_refused_by_name() {
        let newer = serde_json::json!({
            "kind": "brightness",
            "parameters": { "amount_milli": 100, "lift_basis_points": 250 }
        });
        let error = serde_json::from_value::<EffectReference>(newer).expect_err("unknown control");
        assert!(error.to_string().contains("lift_basis_points"), "{error}");

        let unknown_kind = serde_json::json!({ "kind": "sundial", "parameters": {} });
        let error =
            serde_json::from_value::<EffectReference>(unknown_kind).expect_err("unknown kind");
        // `unknown_variant` is what the project reader turns into "written by a
        // newer build", so the kind has to fail in exactly that shape.
        assert!(error.to_string().contains("unknown variant"), "{error}");
        assert!(error.to_string().contains("sundial"), "{error}");
    }

    /// Every kind this build carries has a constructor in `zero_of`, and every name
    /// in the published list names one.
    ///
    /// Two lists that must agree is exactly where a kind goes missing, and a kind
    /// that cannot be constructed from its wire name is one no file can carry.
    #[test]
    fn every_published_kind_name_can_be_constructed() {
        let mut names: Vec<&str> = EFFECT_KIND_NAMES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            EFFECT_KIND_NAMES.len(),
            "the published list carries a duplicate"
        );
        // Iterated by VALUE (`EFFECT_KIND_NAMES` is `&[&str]`), so `name` is already a
        // `&str` and the deref this used to spell was the reference the iterator
        // produced, handed straight back to it.
        for name in EFFECT_KIND_NAMES.iter().copied() {
            let effect = EffectReference::from_parameters(name, [])
                .unwrap_or_else(|error| panic!("{name} cannot be built: {error}"));
            assert_eq!(effect.wire_name(), name, "a name maps to a different kind");
            // Zero controls means every control at its neutral value, so the effect
            // must leave the picture alone — that is what neutral MEANS here.
            assert!(
                !effect.changes_the_picture(),
                "{name} at its neutral controls still changes the picture"
            );
            assert!(effect.is_valid(), "{name} is not valid at its own neutrals");
        }
        assert_eq!(
            EFFECT_KIND_NAMES.len(),
            24,
            "every effect kind is listed once"
        );
    }

    /// A value just outside a spec's range is refused, and the value just inside
    /// it is accepted. Both ends, because an off-by-one in a bound is invisible
    /// from the middle of the range.
    #[test]
    fn an_effect_accepts_its_schema_ends_and_refuses_past_them() {
        assert!(
            EffectReference::Brightness {
                amount_milli: 1_000
            }
            .is_valid()
        );
        assert!(
            !EffectReference::Brightness {
                amount_milli: 1_001
            }
            .is_valid()
        );
        assert!(
            EffectReference::Grain {
                amount_basis_points: 10_000,
                size_hundredths: 16,
            }
            .is_valid()
        );
        assert!(
            !EffectReference::Grain {
                amount_basis_points: 10_000,
                size_hundredths: 17,
            }
            .is_valid()
        );
        assert!(
            !EffectReference::Grain {
                amount_basis_points: 10_000,
                size_hundredths: 0,
            }
            .is_valid()
        );
        assert!(EffectReference::Posterize { levels: 2 }.is_valid());
        assert!(!EffectReference::Posterize { levels: 1 }.is_valid());
    }
    use super::{AudioSettings, EffectReference, MAX_NOISE_REDUCTION_DECIBELS};

    /// The name/value form is how the bridge and the CLI transport an effect, so
    /// it must round-trip for every variant.
    ///
    /// A new effect that forgets this table reaches the app as nothing at all —
    /// a silent no-op rather than a compile error — which is why the lane walks
    /// the whole set instead of a sample.
    #[test]
    fn every_effect_round_trips_through_its_wire_values() {
        let samples = [
            EffectReference::Brightness { amount_milli: 250 },
            EffectReference::Contrast {
                amount_milli: 1_500,
            },
            EffectReference::Saturation {
                amount_milli: 2_000,
            },
            EffectReference::GaussianBlur {
                radius_milli: 8_000,
            },
            EffectReference::Exposure {
                stops_milli: -1_500,
            },
            EffectReference::Temperature { amount_milli: 300 },
            EffectReference::Tint { amount_milli: -200 },
            EffectReference::Vibrance { amount_milli: 400 },
            EffectReference::Vignette { amount_milli: 500 },
            EffectReference::Sharpen {
                amount_milli: 600,
                radius_milli: 4_000,
            },
            EffectReference::Posterize { levels: 8 },
            EffectReference::HueRotate {
                degrees_milli: 90_000,
            },
            EffectReference::MotionBlur {
                distance_milli: 12_000,
                angle_milli_degrees: 45_000,
            },
            EffectReference::ShadowHighlight {
                lift_basis_points: 4_000,
                recover_basis_points: 3_000,
            },
            EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 24_000,
            },
            EffectReference::Pixelate { size_milli: 12_000 },
            EffectReference::Glitch {
                distance_milli: 9_000,
                band_milli: 250,
            },
            EffectReference::EdgeDetect {
                amount_basis_points: 6_000,
            },
            EffectReference::Sketch {
                amount_basis_points: 7_500,
            },
            EffectReference::Vhs {
                chroma_shift_milli: 3_000,
                scanline_basis_points: 2_500,
            },
        ];
        for effect in samples {
            let (amount, radius, levels) = match effect {
                EffectReference::GaussianBlur { radius_milli } => (None, Some(radius_milli), None),
                EffectReference::Sharpen {
                    amount_milli,
                    radius_milli,
                } => (Some(i32::from(amount_milli)), Some(radius_milli), None),
                EffectReference::Posterize { levels } => (None, None, Some(levels)),
                EffectReference::HueRotate { degrees_milli } => (Some(degrees_milli), None, None),
                EffectReference::MotionBlur {
                    distance_milli,
                    angle_milli_degrees,
                } => (
                    Some(i32::try_from(distance_milli).unwrap_or(i32::MAX)),
                    Some(u32::try_from(angle_milli_degrees).unwrap_or(0)),
                    None,
                ),
                EffectReference::Brightness { amount_milli }
                | EffectReference::Exposure {
                    stops_milli: amount_milli,
                }
                | EffectReference::Temperature { amount_milli }
                | EffectReference::Tint { amount_milli }
                | EffectReference::Vibrance { amount_milli } => {
                    (Some(i32::from(amount_milli)), None, None)
                }
                EffectReference::SpinBlur {
                    sweep_milli_degrees,
                } => (Some(sweep_milli_degrees), None, None),
                EffectReference::ZoomBlur {
                    amount_basis_points,
                } => (Some(i32::from(amount_basis_points)), None, None),
                EffectReference::Glow {
                    radius_milli,
                    amount_basis_points,
                } => (
                    Some(i32::from(amount_basis_points)),
                    Some(radius_milli),
                    None,
                ),
                EffectReference::Grain {
                    amount_basis_points,
                    size_hundredths,
                } => (
                    Some(i32::from(amount_basis_points)),
                    Some(u32::from(size_hundredths)),
                    None,
                ),
                EffectReference::ShadowHighlight {
                    lift_basis_points,
                    recover_basis_points,
                } => (
                    Some(i32::from(lift_basis_points)),
                    Some(u32::from(recover_basis_points)),
                    None,
                ),
                EffectReference::Clarity {
                    amount_basis_points,
                    radius_milli,
                } => (
                    Some(i32::from(amount_basis_points)),
                    Some(radius_milli),
                    None,
                ),
                EffectReference::Pixelate { size_milli } => (None, Some(size_milli), None),
                EffectReference::Glitch {
                    distance_milli,
                    band_milli,
                } => (
                    Some(i32::try_from(band_milli).unwrap_or(i32::MAX)),
                    Some(distance_milli),
                    None,
                ),
                EffectReference::EdgeDetect {
                    amount_basis_points,
                }
                | EffectReference::Sketch {
                    amount_basis_points,
                } => (Some(i32::from(amount_basis_points)), None, None),
                EffectReference::Vhs {
                    chroma_shift_milli,
                    scanline_basis_points,
                } => (
                    Some(i32::from(scanline_basis_points)),
                    Some(chroma_shift_milli),
                    None,
                ),
                EffectReference::Contrast { amount_milli }
                | EffectReference::Saturation { amount_milli }
                | EffectReference::Vignette { amount_milli } => {
                    (Some(i32::from(amount_milli)), None, None)
                }
            };
            let rebuilt =
                EffectReference::from_wire_values(effect.wire_name(), amount, radius, levels);
            assert_eq!(rebuilt, Some(effect), "{}", effect.wire_name());
        }
        assert_eq!(
            EffectReference::from_wire_values("nope", Some(1), None, None),
            None,
            "an unknown name must build nothing rather than something arbitrary"
        );
    }

    #[test]
    fn track_mix_is_optional_and_round_trips() {
        let old: super::TrackState =
            serde_json::from_str(r#"{"locked":false,"visible":true,"muted":false,"solo":false}"#)
                .expect("an old track state");
        assert_eq!(old.gain_millidecibels(), 0);
        assert_eq!(old.pan_basis_points(), 0);

        let mixed = super::TrackState::DEFAULT.with_mix(-6_020, 10_000);
        let carried = serde_json::to_string(&mixed).expect("serialize");
        assert!(carried.contains("gain_millidecibels"));
        let read_back: super::TrackState = serde_json::from_str(&carried).expect("reparse");
        assert_eq!(read_back, mixed);

        // At unity the fields are omitted, so a project that changed nothing
        // writes the same bytes it always did.
        let unity = serde_json::to_string(&super::TrackState::DEFAULT).expect("serialize");
        assert!(!unity.contains("gain_millidecibels"), "{unity}");
        assert!(!unity.contains("pan_basis_points"), "{unity}");
    }

    /// A send remembers WHERE it was taken from, not only how much of it leaves.
    ///
    /// Both sides are checked, because a field that always read back `false`
    /// would pass a lane that only looked at a post-fader send — and a post-fader
    /// send is what every project written before the field had, which is exactly
    /// the value a broken accessor would return.
    #[test]
    fn a_send_remembers_where_it_was_taken_from() {
        let bus = super::BusId::generate();
        let post = super::TrackState::DEFAULT
            .with_bus(Some(bus))
            .with_send_basis_points(4_000);
        assert!(!post.send_is_pre_fader(), "a send is post-fader by default");
        let pre = post.with_send_pre_fader(true);
        assert!(pre.send_is_pre_fader());
        assert_eq!(pre.send_basis_points(), 4_000, "the share must not move");

        let carried = serde_json::to_string(&pre).expect("serialize");
        assert!(carried.contains(r#""send_is_pre_fader":true"#), "{carried}");
        let read_back: super::TrackState = serde_json::from_str(&carried).expect("reparse");
        assert_eq!(read_back, pre);
        assert!(read_back.send_is_pre_fader());

        // A project written before the field existed reads as the post-fader send
        // it was saved as, and writes no key for it.
        let old: super::TrackState =
            serde_json::from_str(r#"{"locked":false,"visible":true,"muted":false,"solo":false}"#)
                .expect("an old track state");
        assert!(!old.send_is_pre_fader());
        let unity = serde_json::to_string(&super::TrackState::DEFAULT).expect("serialize");
        assert!(!unity.contains("send_is_pre_fader"), "{unity}");
    }

    /// A pre-fader tap with nothing to tap is refused rather than read as "none".
    ///
    /// The rule is the one the send itself follows: the two fields describe one
    /// routing decision, and a half-written one would read back as a track that
    /// has nobody to send to and nothing leaving.
    #[test]
    fn a_pre_fader_send_without_a_bus_is_refused() {
        let orphan = super::TrackState::DEFAULT.with_send_pre_fader(true);
        assert!(
            !orphan.is_valid(),
            "a pre-fader tap with no bus routes nothing"
        );
        let wired = orphan.with_bus(Some(super::BusId::generate()));
        assert!(wired.is_valid(), "a tap with somewhere to go is a state");
    }

    #[test]
    fn noise_reduction_is_optional_in_old_settings_and_bounded_when_present() {
        // Projects written before the field existed must still open: the absent
        // value means "no reduction", never a silent default of some other level.
        let legacy = r#"{"gain_millidecibels":0,"pan_basis_points":0,"fade_in":{"numerator":0,"denominator":1},"fade_out":{"numerator":0,"denominator":1}}"#;
        let settings: AudioSettings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.noise_reduction_decibels, 0);

        let duration = RationalTime::new(4, 1).unwrap();
        let reduced = AudioSettings {
            noise_reduction_decibels: MAX_NOISE_REDUCTION_DECIBELS,
            ..AudioSettings::DEFAULT
        };
        assert!(reduced.is_valid_for_duration(duration));
        let beyond = AudioSettings {
            noise_reduction_decibels: MAX_NOISE_REDUCTION_DECIBELS + 1,
            ..AudioSettings::DEFAULT
        };
        assert!(!beyond.is_valid_for_duration(duration));
    }

    #[test]
    fn a_reversed_media_clip_round_trips_and_stays_forward_by_default() {
        // The flag is skipped when false, so an untouched project keeps the bytes it
        // had before the field existed; a reversed clip has to survive a round trip or
        // the direction silently resets on reopen.
        let forward = ClipContent::Media {
            media_id: MediaId::generate(),
            source_range: TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap())
                .unwrap(),
            playback_rate: RationalRate::ONE,
            reversed: false,
            frozen: false,
        };
        let encoded = serde_json::to_string(&forward).unwrap();
        assert!(
            !encoded.contains("reversed"),
            "a forward clip must not grow a field: {encoded}"
        );

        let reversed = ClipContent::Media {
            media_id: MediaId::generate(),
            source_range: TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap())
                .unwrap(),
            playback_rate: RationalRate::ONE,
            reversed: true,
            frozen: false,
        };
        let encoded = serde_json::to_string(&reversed).unwrap();
        assert_eq!(
            serde_json::from_str::<ClipContent>(&encoded).unwrap(),
            reversed
        );
        assert!(reversed.reversed());
        assert!(!forward.reversed());

        // A frozen clip serializes its own flag and reports it; releasing the
        // freeze must be expressible by writing the same content back.
        let frozen = ClipContent::Media {
            media_id: MediaId::generate(),
            source_range: TimeRange::new(RationalTime::ZERO, RationalTime::new(2, 1).unwrap())
                .unwrap(),
            playback_rate: RationalRate::ONE,
            reversed: false,
            frozen: true,
        };
        let encoded = serde_json::to_string(&frozen).unwrap();
        assert!(encoded.contains("frozen"));
        assert_eq!(
            serde_json::from_str::<ClipContent>(&encoded).unwrap(),
            frozen
        );
        assert!(frozen.frozen());
        assert!(!forward.frozen());
    }

    use super::{
        ClipAnimation, ClipContent, ClipId, ClipSettings, Corner, CornerPin, Keyframe,
        KeyframeEasing, KeyframeTrack, MAX_KEYFRAMES_PER_CHANNEL, MAX_TIMELINE_CLIPS,
        MAX_TIMELINE_CLIPS_PER_TRACK, MAX_TIMELINE_MARKER_LABEL_BYTES, MAX_TIMELINE_MARKERS,
        MAX_TIMELINE_TRACKS, MarkerId, Mask, MaskShape, Opacity, ProjectTimeline,
        SequenceTimingError, TextBackground, TextColor, TextFormatting, TextVerticalAnchor,
        TimelineClip, TimelineMarker, TimelineTrack, TrackId, TrackKind, TrackState, Transform,
        VisualSettings,
    };
    use crate::{
        AudioStreamMetadata, MediaId, MediaItem, MediaMetadata, MediaSourceRef,
        MediaStreamMetadata, OtherStreamMetadata, RationalRate, RationalTime, TimeError, TimeRange,
        VideoStreamMetadata,
    };
    use std::{num::NonZeroU32, str::FromStr};

    const TRACK_ID: &str = "22222222-2222-4222-8222-222222222222";
    const CLIP_ID: &str = "33333333-3333-4333-8333-333333333333";
    const MEDIA_ID: &str = "44444444-4444-4444-8444-444444444444";
    const MARKER_A: &str = "11111111-1111-4111-8111-111111111111";
    const MARKER_B: &str = "33333333-3333-4333-8333-333333333333";

    fn time(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    fn marker(id: &str, timeline_time: RationalTime, label: &str) -> TimelineMarker {
        TimelineMarker::from_parts_for_codec(
            MarkerId::from_str(id).unwrap(),
            timeline_time,
            label.to_owned(),
        )
    }

    fn media(duration: Option<RationalTime>, streams: Vec<MediaStreamMetadata>) -> MediaItem {
        MediaItem::new(
            MediaId::from_str(MEDIA_ID).unwrap(),
            MediaSourceRef::local_file("file:///missing/offline.mov").unwrap(),
            MediaMetadata::from_probe(vec!["mov".to_owned()], duration, 0, streams),
        )
        .unwrap()
    }

    fn video_stream(duration: Option<RationalTime>) -> MediaStreamMetadata {
        MediaStreamMetadata::Video(VideoStreamMetadata::from_probe(
            0,
            None,
            NonZeroU32::new(1920).unwrap(),
            NonZeroU32::new(1080).unwrap(),
            None,
            Some(RationalRate::new(24, 1).unwrap()),
            duration,
        ))
    }

    fn audio_stream(duration: Option<RationalTime>) -> MediaStreamMetadata {
        MediaStreamMetadata::Audio(AudioStreamMetadata::from_probe(
            1,
            None,
            NonZeroU32::new(48_000),
            NonZeroU32::new(2),
            None,
            duration,
        ))
    }

    fn clip(
        id: &str,
        start: RationalTime,
        source_start: RationalTime,
        duration: RationalTime,
    ) -> TimelineClip {
        TimelineClip::from_parts_for_codec(
            ClipId::from_str(id).unwrap(),
            MediaId::from_str(MEDIA_ID).unwrap(),
            start,
            TimeRange::new(source_start, duration).unwrap(),
        )
    }

    fn track(id: &str, kind: TrackKind, clips: Vec<TimelineClip>) -> TimelineTrack {
        TimelineTrack::from_parts_for_codec(TrackId::from_str(id).unwrap(), kind, clips)
    }

    #[test]
    fn text_style_fields_default_for_old_projects_and_round_trip_when_set() {
        let old = serde_json::json!({
            "font": "bundled_inter",
            "size_milli_points": 48000,
            "weight": "regular",
            "alignment": "center",
            "color": {"red": 255, "green": 255, "blue": 255, "alpha": 255}
        });
        let parsed: TextFormatting = serde_json::from_value(old).unwrap();
        assert_eq!(parsed.anchor, TextVerticalAnchor::Center);
        assert_eq!(parsed.offset_x_basis_points, 0);
        assert_eq!(parsed.offset_y_basis_points, 0);
        assert_eq!(parsed.opacity_basis_points, 10_000);
        assert!(parsed.background.is_none());
        assert!(parsed.is_valid());

        let styled = TextFormatting {
            anchor: TextVerticalAnchor::Bottom,
            offset_x_basis_points: -2_500,
            offset_y_basis_points: 1_250,
            opacity_basis_points: 5_000,
            background: Some(TextBackground {
                color: TextColor {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 170,
                },
                padding_milli_points: 12_000,
            }),
            ..TextFormatting::DEFAULT
        };
        assert!(styled.is_valid());
        let encoded = serde_json::to_value(styled).unwrap();
        let decoded: TextFormatting = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, styled);
        assert_eq!(
            TextFormatting::CAPTION_DEFAULT.anchor,
            TextVerticalAnchor::Bottom
        );
        assert!(
            !TextFormatting {
                offset_x_basis_points: 10_001,
                ..TextFormatting::DEFAULT
            }
            .is_valid()
        );
        assert!(
            !TextFormatting {
                opacity_basis_points: 10_001,
                ..TextFormatting::DEFAULT
            }
            .is_valid()
        );
    }

    #[test]
    fn advanced_typography_serializes_only_when_it_differs_from_the_default() {
        // A formatting written before these fields existed decodes into the
        // historical metrics, so old projects keep rendering byte for byte.
        let historical: TextFormatting = serde_json::from_value(serde_json::json!({
            "font": "bundled_inter",
            "size_milli_points": 48000,
            "weight": "regular",
            "alignment": "center",
            "color": {"red": 255, "green": 255, "blue": 255, "alpha": 255}
        }))
        .unwrap();
        assert_eq!(historical.line_height_permille, 1_320);
        assert_eq!(historical.letter_spacing_milli_points, 0);
        assert!(historical.is_valid());

        let encoded = serde_json::to_value(TextFormatting::DEFAULT).unwrap();
        assert!(encoded.get("line_height_permille").is_none());
        assert!(encoded.get("letter_spacing_milli_points").is_none());

        let styled = TextFormatting {
            line_height_permille: 1_500,
            letter_spacing_milli_points: 1_200,
            ..TextFormatting::DEFAULT
        };
        let decoded: TextFormatting =
            serde_json::from_value(serde_json::to_value(styled).unwrap()).unwrap();
        assert_eq!(decoded, styled);
        assert!(styled.is_valid());

        for broken in [
            TextFormatting {
                line_height_permille: 4_000,
                ..TextFormatting::DEFAULT
            },
            TextFormatting {
                line_height_permille: 400,
                ..TextFormatting::DEFAULT
            },
            TextFormatting {
                letter_spacing_milli_points: 30_000,
                ..TextFormatting::DEFAULT
            },
            TextFormatting {
                letter_spacing_milli_points: -9_000,
                ..TextFormatting::DEFAULT
            },
        ] {
            assert!(!broken.is_valid(), "{broken:?}");
        }
    }

    #[test]
    fn timeline_ids_generate_and_round_trip_as_canonical_uuid_v4_text() {
        let generated_track = TrackId::generate();
        let generated_clip = ClipId::generate();
        assert_eq!(
            uuid::Uuid::parse_str(&generated_track.to_string())
                .unwrap()
                .get_version(),
            Some(uuid::Version::Random)
        );
        assert_eq!(
            uuid::Uuid::parse_str(&generated_clip.to_string())
                .unwrap()
                .get_version(),
            Some(uuid::Version::Random)
        );
        for (generated, parsed, serialized) in [
            (
                generated_track.to_string(),
                TrackId::from_str(TRACK_ID).unwrap().to_string(),
                serde_json::to_string(&TrackId::from_str(TRACK_ID).unwrap()).unwrap(),
            ),
            (
                generated_clip.to_string(),
                ClipId::from_str(CLIP_ID).unwrap().to_string(),
                serde_json::to_string(&ClipId::from_str(CLIP_ID).unwrap()).unwrap(),
            ),
        ] {
            assert_eq!(generated.len(), 36);
            assert_eq!(parsed.len(), 36);
            assert_eq!(serde_json::from_str::<String>(&serialized).unwrap(), parsed);
        }
        assert_eq!(
            serde_json::from_str::<TrackId>(
                &serde_json::to_string(&TrackId::from_str(TRACK_ID).unwrap()).unwrap()
            )
            .unwrap(),
            TrackId::from_str(TRACK_ID).unwrap()
        );
        assert_eq!(
            serde_json::from_str::<ClipId>(
                &serde_json::to_string(&ClipId::from_str(CLIP_ID).unwrap()).unwrap()
            )
            .unwrap(),
            ClipId::from_str(CLIP_ID).unwrap()
        );
    }

    #[test]
    fn timeline_ids_reject_malformed_noncanonical_and_non_v4_values() {
        assert!(TrackId::from_str("not-a-uuid").is_err());
        assert!(ClipId::from_str("not-a-uuid").is_err());
        assert!(TrackId::from_str("22222222-2222-1222-8222-222222222222").is_err());
        assert!(ClipId::from_str("33333333-3333-1333-8333-333333333333").is_err());
        assert!(TrackId::from_str("22222222-2222-4222-8222-22222222222A").is_err());
        assert!(
            serde_json::from_str::<ClipId>("\"33333333-3333-1333-8333-333333333333\"").is_err()
        );
    }

    #[test]
    fn default_timeline_is_empty_and_locked_bounds_are_stable() {
        assert!(ProjectTimeline::default().tracks().is_empty());
        assert_eq!(MAX_TIMELINE_TRACKS, 256);
        assert_eq!(MAX_TIMELINE_CLIPS, 100_000);
        assert_eq!(MAX_TIMELINE_CLIPS_PER_TRACK, 100_000);
    }

    #[test]
    fn typed_text_and_caption_clips_validate_without_media_and_tracks_evaluate_flags_by_medium() {
        let text_track_id = TrackId::from_str(TRACK_ID).unwrap();
        let caption_track_id = TrackId::from_str("88888888-8888-4888-8888-888888888888").unwrap();
        let audio_track_id = TrackId::from_str("99999999-9999-4999-8999-999999999999").unwrap();
        let text_clip = TimelineClip::from_content_for_codec(
            ClipId::from_str(CLIP_ID).unwrap(),
            time(1, 3),
            time(7, 3),
            ClipContent::Text {
                text: "Title 🎬".to_owned(),
                formatting: TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        let caption_clip = TimelineClip::from_content_for_codec(
            ClipId::from_str("55555555-5555-4555-8555-555555555555").unwrap(),
            time(3, 2),
            time(1, 2),
            ClipContent::Caption {
                text: "One cue".to_owned(),
                formatting: TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        assert_eq!(text_clip.media_id(), None);
        assert_eq!(text_clip.source_range(), None);
        assert_eq!(text_clip.timeline_duration(), time(7, 3));

        let text_state = TrackState::new(false, true, false, true);
        let caption_state = TrackState::new(false, true, false, false);
        let audio_state = TrackState::new(true, true, false, true);
        let timeline = ProjectTimeline::from_tracks_for_codec(vec![
            TimelineTrack::from_parts_with_state_for_codec(
                text_track_id,
                TrackKind::Text,
                text_state.clone(),
                vec![text_clip],
            ),
            TimelineTrack::from_parts_with_state_for_codec(
                caption_track_id,
                TrackKind::Caption,
                caption_state.clone(),
                vec![caption_clip],
            ),
            TimelineTrack::from_parts_with_state_for_codec(
                audio_track_id,
                TrackKind::Audio,
                audio_state.clone(),
                vec![],
            ),
        ]);
        assert!(timeline.validate(&[]).is_ok());
        assert_eq!(
            timeline.track_enabled_for_evaluation(text_track_id),
            Some(true)
        );
        assert_eq!(
            timeline.track_enabled_for_evaluation(caption_track_id),
            Some(false)
        );
        assert_eq!(
            timeline.track_enabled_for_evaluation(audio_track_id),
            Some(true)
        );
        assert_eq!(timeline.tracks()[0].state(), &text_state);
        assert_eq!(timeline.tracks()[1].state(), &caption_state);
        assert_eq!(timeline.tracks()[2].state(), &audio_state);

        let mismatched = TimelineClip::from_content_for_codec(
            ClipId::from_str("66666666-6666-4666-8666-666666666666").unwrap(),
            RationalTime::ZERO,
            time(1, 1),
            ClipContent::Text {
                text: "Not a caption".to_owned(),
                formatting: TextFormatting::default(),
            },
            ClipSettings::Visual(VisualSettings::default()),
        );
        assert!(
            ProjectTimeline::from_tracks_for_codec(vec![track(
                "77777777-7777-4777-8777-777777777777",
                TrackKind::Caption,
                vec![mismatched],
            )])
            .validate(&[])
            .is_err()
        );
    }

    #[test]
    fn validation_accepts_compatible_offline_media_and_same_media_reuse() {
        let item = media(Some(time(12, 1)), vec![video_stream(None)]);
        let timeline = ProjectTimeline::from_tracks_for_codec(vec![track(
            TRACK_ID,
            TrackKind::Video,
            vec![
                clip(CLIP_ID, time(0, 1), time(0, 1), time(3, 1)),
                clip(
                    "55555555-5555-4555-8555-555555555555",
                    time(3, 1),
                    time(3, 1),
                    time(3, 1),
                ),
            ],
        )]);
        assert!(timeline.validate(&[item]).is_ok());
    }

    #[test]
    fn unknown_source_duration_does_not_invent_an_upper_bound() {
        let item = media(None, vec![video_stream(None)]);
        let timeline = ProjectTimeline::from_tracks_for_codec(vec![track(
            TRACK_ID,
            TrackKind::Video,
            vec![clip(CLIP_ID, time(0, 1), time(1_000_000, 1), time(3, 1))],
        )]);
        assert!(timeline.validate(&[item]).is_ok());
    }

    #[test]
    fn validation_uses_first_matching_stream_then_container_duration_fallback() {
        let item = media(
            Some(time(10, 1)),
            vec![
                MediaStreamMetadata::Other(OtherStreamMetadata::from_probe(0, None, None)),
                video_stream(None),
                video_stream(Some(time(1, 1))),
            ],
        );
        let timeline = ProjectTimeline::from_tracks_for_codec(vec![track(
            TRACK_ID,
            TrackKind::Video,
            vec![clip(CLIP_ID, time(0, 1), time(8, 1), time(2, 1))],
        )]);
        assert!(timeline.validate(&[item]).is_ok());
    }

    #[test]
    fn validation_rejects_media_reference_time_order_and_compatibility_errors() {
        let video = media(None, vec![video_stream(None)]);
        let audio_only = MediaItem::new(
            MediaId::from_str("66666666-6666-4666-8666-666666666666").unwrap(),
            MediaSourceRef::local_file("file:///missing/audio.wav").unwrap(),
            MediaMetadata::from_probe(vec!["wav".to_owned()], None, 0, vec![audio_stream(None)]),
        )
        .unwrap();

        let cases = [
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Video,
                vec![TimelineClip::from_parts_for_codec(
                    ClipId::from_str(CLIP_ID).unwrap(),
                    MediaId::from_str("77777777-7777-4777-8777-777777777777").unwrap(),
                    time(0, 1),
                    TimeRange::new(time(0, 1), time(1, 1)).unwrap(),
                )],
            )]),
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Audio,
                vec![clip(CLIP_ID, time(0, 1), time(0, 1), time(1, 1))],
            )]),
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Video,
                vec![clip(CLIP_ID, time(-1, 1), time(0, 1), time(1, 1))],
            )]),
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Video,
                vec![clip(CLIP_ID, time(0, 1), time(-1, 1), time(1, 1))],
            )]),
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Video,
                vec![clip(CLIP_ID, time(0, 1), time(0, 1), time(0, 1))],
            )]),
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Video,
                vec![
                    clip(CLIP_ID, time(0, 1), time(0, 1), time(4, 1)),
                    clip(
                        "55555555-5555-4555-8555-555555555555",
                        time(3, 1),
                        time(0, 1),
                        time(1, 1),
                    ),
                ],
            )]),
            ProjectTimeline::from_tracks_for_codec(vec![
                track(
                    TRACK_ID,
                    TrackKind::Video,
                    vec![clip(CLIP_ID, time(3, 1), time(0, 1), time(1, 1))],
                ),
                track(
                    "88888888-8888-4888-8888-888888888888",
                    TrackKind::Audio,
                    vec![TimelineClip::from_media_for_codec(
                        ClipId::from_str("99999999-9999-4999-8999-999999999999").unwrap(),
                        TrackKind::Audio,
                        MediaId::from_str("66666666-6666-4666-8666-666666666666").unwrap(),
                        time(0, 1),
                        TimeRange::new(time(0, 1), time(1, 1)).unwrap(),
                    )],
                ),
            ]),
            ProjectTimeline::from_tracks_for_codec(vec![track(
                TRACK_ID,
                TrackKind::Video,
                vec![TimelineClip::from_parts_for_codec(
                    ClipId::from_str("99999999-9999-4999-8999-999999999999").unwrap(),
                    audio_only.id(),
                    time(0, 1),
                    TimeRange::new(time(0, 1), time(1, 1)).unwrap(),
                )],
            )]),
        ];
        assert!(
            cases[0]
                .validate(&[video.clone(), audio_only.clone()])
                .is_err()
        );
        assert!(
            cases[1]
                .validate(&[video.clone(), audio_only.clone()])
                .is_err()
        );
        assert!(cases[2].validate(std::slice::from_ref(&video)).is_err());
        assert!(cases[3].validate(std::slice::from_ref(&video)).is_err());
        assert!(cases[4].validate(std::slice::from_ref(&video)).is_err());
        assert!(cases[5].validate(std::slice::from_ref(&video)).is_err());
        assert!(
            cases[6]
                .validate(&[video.clone(), audio_only.clone()])
                .is_ok()
        );
        assert!(
            cases[7]
                .validate(std::slice::from_ref(&audio_only))
                .is_err()
        );
    }

    #[test]
    fn validation_rejects_duplicate_track_and_clip_ids_globally() {
        let first_media = media(None, vec![video_stream(None)]);
        let duplicate_tracks = ProjectTimeline::from_tracks_for_codec(vec![
            track(TRACK_ID, TrackKind::Video, vec![]),
            track(TRACK_ID, TrackKind::Audio, vec![]),
        ]);
        assert!(
            duplicate_tracks
                .validate(std::slice::from_ref(&first_media))
                .is_err()
        );

        let duplicate_clips = ProjectTimeline::from_tracks_for_codec(vec![
            track(
                TRACK_ID,
                TrackKind::Video,
                vec![clip(CLIP_ID, time(0, 1), time(0, 1), time(1, 1))],
            ),
            track(
                "88888888-8888-4888-8888-888888888888",
                TrackKind::Video,
                vec![clip(CLIP_ID, time(0, 1), time(1, 1), time(1, 1))],
            ),
        ]);
        assert!(duplicate_clips.validate(&[first_media]).is_err());

        let second_media = media(None, vec![video_stream(None)]);
        let duplicate_clips_on_one_track = ProjectTimeline::from_tracks_for_codec(vec![track(
            TRACK_ID,
            TrackKind::Video,
            vec![
                clip(CLIP_ID, time(0, 1), time(0, 1), time(1, 1)),
                clip(CLIP_ID, time(1, 1), time(1, 1), time(1, 1)),
            ],
        )]);
        assert!(
            duplicate_clips_on_one_track
                .validate(&[second_media])
                .is_err()
        );
    }

    #[test]
    fn validation_checks_clip_and_project_bounds_before_accepting() {
        let media = media(None, vec![video_stream(None)]);
        let three_tracks = ProjectTimeline::from_tracks_for_codec(vec![
            track(TRACK_ID, TrackKind::Video, vec![]),
            track(
                "55555555-5555-4555-8555-555555555555",
                TrackKind::Video,
                vec![],
            ),
            track(
                "66666666-6666-4666-8666-666666666666",
                TrackKind::Video,
                vec![],
            ),
        ]);
        assert!(
            three_tracks
                .validate_with_limits(std::slice::from_ref(&media), 3, 4, 4, MAX_TIMELINE_MARKERS)
                .is_ok()
        );
        assert!(
            three_tracks
                .validate_with_limits(std::slice::from_ref(&media), 2, 4, 4, MAX_TIMELINE_MARKERS)
                .is_err()
        );

        let clips = ProjectTimeline::from_tracks_for_codec(vec![track(
            TRACK_ID,
            TrackKind::Video,
            vec![
                clip(CLIP_ID, time(0, 1), time(0, 1), time(1, 1)),
                clip(
                    "55555555-5555-4555-8555-555555555555",
                    time(1, 1),
                    time(1, 1),
                    time(1, 1),
                ),
                clip(
                    "66666666-6666-4666-8666-666666666666",
                    time(2, 1),
                    time(2, 1),
                    time(1, 1),
                ),
            ],
        )]);
        assert!(
            clips
                .validate_with_limits(std::slice::from_ref(&media), 3, 3, 3, MAX_TIMELINE_MARKERS)
                .is_ok()
        );
        assert!(
            clips
                .validate_with_limits(std::slice::from_ref(&media), 3, 2, 3, MAX_TIMELINE_MARKERS)
                .is_err()
        );
        assert!(
            clips
                .validate_with_limits(std::slice::from_ref(&media), 3, 3, 2, MAX_TIMELINE_MARKERS)
                .is_err()
        );
    }

    #[test]
    fn marker_ids_and_marker_validation_preserve_global_canonical_invariants() {
        let generated = MarkerId::generate();
        assert_eq!(
            generated.to_string().parse::<MarkerId>().unwrap(),
            generated
        );
        let marker_id = MarkerId::from_str(MARKER_A).unwrap();
        assert_eq!(marker_id.to_string(), MARKER_A);
        assert!(MarkerId::from_str("11111111-1111-4111-8111-111111111112").is_ok());
        assert!(MarkerId::from_str("11111111-1111-4111-8111-11111111111A").is_err());
        assert!(MarkerId::from_str("11111111-1111-3111-8111-111111111111").is_err());

        let valid = ProjectTimeline::from_parts_for_codec(
            vec![],
            vec![
                marker(MARKER_A, time(2, 1), "same"),
                marker(MARKER_B, time(2, 1), "same"),
            ],
        );
        assert!(valid.validate(&[]).is_ok());
        assert!(
            ProjectTimeline::from_parts_for_codec(
                vec![],
                vec![marker(MARKER_A, time(3, 1), "  exact surrounding text  ")],
            )
            .validate(&[])
            .is_ok()
        );
        assert!(
            ProjectTimeline::from_parts_for_codec(
                vec![],
                vec![marker(MARKER_A, time(3, 1), &"é".repeat(128))],
            )
            .validate(&[])
            .is_ok()
        );
        assert!(
            ProjectTimeline::from_parts_for_codec(
                vec![],
                vec![
                    marker(MARKER_B, time(2, 1), "same"),
                    marker(MARKER_A, time(2, 1), "same")
                ],
            )
            .validate(&[])
            .is_err()
        );
        assert!(
            ProjectTimeline::from_parts_for_codec(
                vec![],
                vec![
                    marker(MARKER_A, time(2, 1), "same"),
                    marker(MARKER_A, time(3, 1), "again")
                ],
            )
            .validate(&[])
            .is_err()
        );
        for invalid in [
            marker(MARKER_A, time(-1, 1), "negative"),
            marker(MARKER_A, time(1, 1), "   "),
            marker(
                MARKER_A,
                time(1, 1),
                &"x".repeat(MAX_TIMELINE_MARKER_LABEL_BYTES + 1),
            ),
            marker(MARKER_A, time(1, 1), &"é".repeat(129)),
        ] {
            assert!(
                ProjectTimeline::from_parts_for_codec(vec![], vec![invalid])
                    .validate(&[])
                    .is_err()
            );
        }
    }

    #[test]
    fn marker_count_validation_rejects_the_next_marker_without_truncation() {
        let markers = (0..=MAX_TIMELINE_MARKERS)
            .map(|index| {
                marker(
                    &MarkerId::generate().to_string(),
                    time(index as i64, 1),
                    "bounded",
                )
            })
            .collect();
        let timeline = ProjectTimeline::from_parts_for_codec(vec![], markers);
        assert_eq!(timeline.markers().len(), MAX_TIMELINE_MARKERS + 1);
        assert!(timeline.validate(&[]).is_err());
    }

    #[test]
    fn sequence_lattice_steps_exactly_with_audio_content_end_and_ignores_markers() {
        let video_clip = TimelineClip::from_parts_for_codec(
            ClipId::from_str(CLIP_ID).unwrap(),
            MediaId::from_str(MEDIA_ID).unwrap(),
            time(0, 1),
            TimeRange::new(time(0, 1), time(1, 1)).unwrap(),
        );
        let audio_clip = TimelineClip::from_parts_for_codec(
            ClipId::generate(),
            MediaId::from_str(MEDIA_ID).unwrap(),
            time(1, 1),
            TimeRange::new(time(0, 1), time(1, 1)).unwrap(),
        );
        let mut timeline = ProjectTimeline::from_parts_for_codec(
            vec![
                TimelineTrack::from_parts_for_codec(
                    TrackId::from_str(TRACK_ID).unwrap(),
                    TrackKind::Video,
                    vec![video_clip],
                ),
                TimelineTrack::from_parts_for_codec(
                    TrackId::generate(),
                    TrackKind::Audio,
                    vec![audio_clip],
                ),
            ],
            vec![marker(MARKER_A, time(10, 1), "outside content")],
        );

        assert_eq!(timeline.content_end(), Ok(Some(time(2, 1))));
        assert_eq!(
            timeline.frame_time(0),
            Err(SequenceTimingError::FrameRateUnavailable)
        );
        assert_eq!(
            timeline.next_frame_time(time(0, 1)),
            Err(SequenceTimingError::FrameRateUnavailable)
        );

        timeline.set_sequence_frame_rate_for_command(Some(RationalRate::new(2, 1).unwrap()));
        assert_eq!(timeline.frame_time(0), Ok(Some(time(0, 1))));
        assert_eq!(timeline.frame_time(3), Ok(Some(time(3, 2))));
        assert_eq!(timeline.frame_time(4), Ok(None));
        assert_eq!(timeline.next_frame_time(time(0, 1)), Ok(Some(time(1, 2))));
        assert_eq!(timeline.next_frame_time(time(1, 1)), Ok(Some(time(3, 2))));
        assert_eq!(timeline.next_frame_time(time(2, 1)), Ok(None));
        assert_eq!(
            timeline.previous_frame_time(time(0, 1)),
            Ok(Some(time(0, 1)))
        );
        assert_eq!(
            timeline.previous_frame_time(time(1, 1)),
            Ok(Some(time(1, 2)))
        );
        assert_eq!(
            timeline.previous_frame_time(time(2, 1)),
            Ok(Some(time(3, 2)))
        );
        assert_eq!(
            timeline.previous_frame_time(time(10, 1)),
            Ok(Some(time(3, 2)))
        );
        assert_eq!(
            timeline.next_frame_time(time(-1, 1)),
            Err(SequenceTimingError::Time(TimeError::NegativeTime))
        );
    }

    #[test]
    fn empty_sequence_has_no_frames_even_when_its_rate_is_configured() {
        let mut timeline = ProjectTimeline::default();
        timeline.set_sequence_frame_rate_for_command(Some(RationalRate::new(24, 1).unwrap()));
        assert_eq!(timeline.content_end(), Ok(None));
        assert_eq!(timeline.frame_time(0), Ok(None));
        assert_eq!(timeline.next_frame_time(time(0, 1)), Ok(None));
        assert_eq!(timeline.previous_frame_time(time(0, 1)), Ok(None));
    }
    fn keyframe(at: RationalTime, value: i32) -> Keyframe {
        Keyframe {
            at,
            value,
            easing: KeyframeEasing::Linear,
        }
    }

    fn two_keyframes(easing: KeyframeEasing) -> KeyframeTrack {
        KeyframeTrack {
            keyframes: vec![
                Keyframe {
                    at: time(0, 1),
                    value: 0,
                    easing,
                },
                keyframe(time(1, 1), 1_000),
            ],
        }
    }

    #[test]
    fn keyframes_hold_the_nearest_value_outside_their_range() {
        let track = two_keyframes(KeyframeEasing::Linear);
        assert_eq!(track.sample_at(time(-1, 1), 42), 0);
        assert_eq!(track.sample_at(time(3, 1), 42), 1_000);
        assert_eq!(KeyframeTrack::default().sample_at(time(1, 1), 42), 42);
    }

    #[test]
    fn linear_keyframes_interpolate_between_control_points() {
        let track = two_keyframes(KeyframeEasing::Linear);
        assert_eq!(track.sample_at(time(1, 2), 0), 500);
        assert_eq!(track.sample_at(time(1, 4), 0), 250);
    }

    #[test]
    fn easing_curves_shape_the_middle_of_a_segment() {
        assert_eq!(
            two_keyframes(KeyframeEasing::EaseIn).sample_at(time(1, 2), 0),
            125
        );
        assert_eq!(
            two_keyframes(KeyframeEasing::EaseOut).sample_at(time(1, 2), 0),
            875
        );
        assert_eq!(
            two_keyframes(KeyframeEasing::EaseInOut).sample_at(time(1, 2), 0),
            500
        );
    }

    #[test]
    fn every_easing_round_trips_its_wire_name() {
        for easing in KeyframeEasing::ALL {
            assert_eq!(KeyframeEasing::parse(easing.wire_name()), Some(easing));
        }
    }

    #[test]
    fn constant_holds_the_earlier_value_then_steps() {
        let held = two_keyframes(KeyframeEasing::Constant);
        // Every fraction before the next keyframe is still the earlier value.
        assert_eq!(held.sample_at(time(1, 4), 0), 0);
        assert_eq!(held.sample_at(time(1, 2), 0), 0);
        assert_eq!(held.sample_at(time(999, 1_000), 0), 0);
        // At the keyframe itself the value is the one it steps to.
        assert_eq!(held.sample_at(time(1, 1), 0), 1_000);
        // Before the first point and after the last, the track still holds.
        assert_eq!(held.sample_at(time(0, 1), 0), 0);
    }

    #[test]
    fn back_overshoots_the_target_and_bounce_stays_inside_it() {
        let back = two_keyframes(KeyframeEasing::EaseOutBack);
        let overshoot = back.sample_at(time(3, 4), 0);
        assert!(
            overshoot > 1_000,
            "back should pass the target, got {overshoot}"
        );
        assert_eq!(back.sample_at(time(1, 1), 0), 1_000);

        let bounce = two_keyframes(KeyframeEasing::EaseOutBounce);
        for step in 0..=10 {
            let value = bounce.sample_at(time(step, 10), 0);
            assert!(
                (0..=1_000).contains(&value),
                "bounce stays inside the range, got {value}"
            );
        }
        assert!(bounce.sample_at(time(1, 2), 0) > 500);
        assert_eq!(bounce.sample_at(time(1, 1), 0), 1_000);
    }

    #[test]
    fn an_animated_channel_overrides_only_its_own_property() {
        let animation = ClipAnimation {
            opacity_basis_points: two_keyframes(KeyframeEasing::Linear),
            x_milli_canvas: KeyframeTrack {
                keyframes: vec![keyframe(time(0, 1), -500)],
            },
            ..ClipAnimation::default()
        };
        let (transform, opacity) =
            animation.sample(Transform::IDENTITY, Opacity::OPAQUE, time(1, 2));
        assert_eq!(transform.x_milli_canvas, -500);
        assert_eq!(transform.scale_x_milli, Transform::IDENTITY.scale_x_milli);
        assert_eq!(opacity.basis_points, 500);
    }

    #[test]
    fn a_mask_channel_moves_the_shape_the_clip_already_has() {
        let mask = Mask {
            shape: MaskShape::Ellipse,
            centre_x_basis_points: 5_000,
            centre_y_basis_points: 5_000,
            width_basis_points: 4_000,
            height_basis_points: 4_000,
            rotation_milli_degrees: 0,
            feather_basis_points: 250,
            inverted: true,
        };
        let animation = ClipAnimation {
            mask_width_basis_points: two_keyframes(KeyframeEasing::Linear),
            ..ClipAnimation::default()
        };
        let sampled = animation
            .sample_mask(Some(mask), time(1, 2))
            .expect("a masked clip stays masked");
        assert_eq!(sampled.width_basis_points, 500);
        assert_eq!(sampled.height_basis_points, 4_000);
        assert_eq!(sampled.shape, MaskShape::Ellipse);
        assert_eq!(sampled.feather_basis_points, 250);
        assert!(sampled.inverted);
    }

    #[test]
    fn mask_channels_cannot_give_an_unmasked_clip_a_mask() {
        let animation = ClipAnimation {
            mask_centre_x_basis_points: two_keyframes(KeyframeEasing::Linear),
            ..ClipAnimation::default()
        };
        assert!(animation.sample_mask(None, time(1, 2)).is_none());
        assert!(animation.animates_mask());
    }

    #[test]
    fn an_inert_mask_animation_leaves_the_mask_untouched() {
        let mask = Mask {
            shape: MaskShape::Rectangle,
            centre_x_basis_points: 3_000,
            centre_y_basis_points: 6_000,
            width_basis_points: 2_000,
            height_basis_points: 2_000,
            rotation_milli_degrees: 45_000,
            feather_basis_points: 0,
            inverted: false,
        };
        let animation = ClipAnimation {
            x_milli_canvas: two_keyframes(KeyframeEasing::Linear),
            ..ClipAnimation::default()
        };
        assert!(!animation.animates_mask());
        assert_eq!(animation.sample_mask(Some(mask), time(1, 2)), Some(mask));
    }

    #[test]
    fn mask_validation_refuses_a_centre_outside_the_layer_and_a_size_of_zero() {
        let duration = time(2, 1);
        let outside = ClipAnimation {
            mask_centre_x_basis_points: KeyframeTrack {
                keyframes: vec![keyframe(time(0, 1), 12_000)],
            },
            ..ClipAnimation::default()
        };
        assert!(!outside.is_valid_for_duration(duration));

        let flat = ClipAnimation {
            mask_height_basis_points: KeyframeTrack {
                keyframes: vec![keyframe(time(0, 1), 0)],
            },
            ..ClipAnimation::default()
        };
        assert!(!flat.is_valid_for_duration(duration));

        let legal = ClipAnimation {
            mask_centre_y_basis_points: KeyframeTrack {
                keyframes: vec![keyframe(time(0, 1), 10_000)],
            },
            mask_width_basis_points: KeyframeTrack {
                keyframes: vec![keyframe(time(0, 1), 20_000)],
            },
            ..ClipAnimation::default()
        };
        assert!(legal.is_valid_for_duration(duration));
        assert!(!legal.is_empty());
    }

    #[test]
    fn a_sampled_mask_rotation_never_leaves_the_range_the_validator_accepts() {
        let mask = Mask {
            shape: MaskShape::Rectangle,
            centre_x_basis_points: 5_000,
            centre_y_basis_points: 5_000,
            width_basis_points: 10_000,
            height_basis_points: 10_000,
            rotation_milli_degrees: 0,
            feather_basis_points: 0,
            inverted: false,
        };
        let animation = ClipAnimation {
            mask_rotation_milli_degrees: KeyframeTrack {
                keyframes: vec![keyframe(time(0, 1), 359_000), keyframe(time(1, 1), 360_000)],
            },
            ..ClipAnimation::default()
        };
        for step in 0..=10 {
            let sampled = animation
                .sample_mask(Some(mask), time(step, 10))
                .expect("masked");
            assert!(
                (-Mask::MAX_ROTATION_MILLI_DEGREES..=Mask::MAX_ROTATION_MILLI_DEGREES)
                    .contains(&sampled.rotation_milli_degrees),
                "rotation left the accepted range at step {step}"
            );
        }
    }

    #[test]
    fn the_identity_pin_changes_nothing_and_a_trapezoid_does() {
        assert_eq!(CornerPin::default(), CornerPin::IDENTITY);
        assert!(CornerPin::IDENTITY.is_identity());
        assert_eq!(
            CornerPin::IDENTITY.homography(),
            Some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0])
        );
        // The far edge pulled in on both sides: a picture that sits on a wall
        // seen from an angle. The near edge stays where it was.
        let trapezoid = CornerPin {
            top_left: Corner::new(2_500, 0),
            top_right: Corner::new(7_500, 0),
            bottom_right: Corner::new(10_000, 10_000),
            bottom_left: Corner::new(0, 10_000),
        };
        assert!(!trapezoid.is_identity());
        assert!(trapezoid.is_valid());
        let map = trapezoid.homography().expect("solvable");
        assert_ne!(map, CornerPin::IDENTITY.homography().unwrap());
        // It is not an affine map of the square: an affine transform sends the
        // square's centre to the average of the four corners, and this one must
        // not, because that is exactly what a perspective does.
        let centre = project(map, 0.5, 0.5);
        assert!((centre.0 - 0.5).abs() > 1e-6 || (centre.1 - 0.5).abs() > 1e-6);
    }

    #[test]
    fn a_homography_carries_each_corner_onto_its_own_point() {
        let pins = [
            CornerPin::IDENTITY,
            CornerPin {
                top_left: Corner::new(2_500, 0),
                top_right: Corner::new(7_500, 0),
                bottom_right: Corner::new(10_000, 10_000),
                bottom_left: Corner::new(0, 10_000),
            },
            // Every corner moved, including two outside the layer: the case a
            // pin exists for, and the one an affine implementation gets wrong.
            CornerPin {
                top_left: Corner::new(-1_200, -3_400),
                top_right: Corner::new(12_600, 800),
                bottom_right: Corner::new(9_400, 15_000),
                bottom_left: Corner::new(700, 11_100),
            },
        ];
        for pin in pins {
            let map = pin.homography().expect("solvable");
            let corners = pin.corners();
            for (index, (u, v)) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
                .into_iter()
                .enumerate()
            {
                let (x, y) = project(map, u, v);
                let expected = (
                    corners[index].x_basis_points as f32 / 10_000.0,
                    corners[index].y_basis_points as f32 / 10_000.0,
                );
                assert!(
                    (x - expected.0).abs() < 1e-4 && (y - expected.1).abs() < 1e-4,
                    "corner {index} landed at ({x}, {y}) instead of {expected:?}"
                );
            }
        }
    }

    #[test]
    fn a_pin_with_a_collapsed_corner_is_refused_rather_than_drawn() {
        // Three corners on the top edge: the quad has no area, and the solve
        // would divide by zero.
        let collapsed = CornerPin {
            top_left: Corner::new(0, 0),
            top_right: Corner::new(5_000, 0),
            bottom_right: Corner::new(10_000, 0),
            bottom_left: Corner::new(0, 10_000),
        };
        assert!(!collapsed.is_valid());
        assert_eq!(collapsed.homography(), None);
        // A folded quad: the bottom edge crossed over the top, which the solve
        // answers with a picture turned inside out.
        let folded = CornerPin {
            top_left: Corner::new(0, 0),
            top_right: Corner::new(10_000, 0),
            bottom_right: Corner::new(0, 10_000),
            bottom_left: Corner::new(10_000, 10_000),
        };
        assert!(!folded.is_valid());
        assert_eq!(folded.homography(), None);
        // And a corner a hundred layer-widths out is a typo, not a pin.
        let absurd = CornerPin {
            top_left: Corner::new(CornerPin::MAX_BASIS_POINTS + 1, 0),
            ..CornerPin::IDENTITY
        };
        assert!(!absurd.is_valid());
    }

    #[test]
    fn a_stored_pin_is_validated_with_the_clip_that_carries_it() {
        let duration = time(2, 1);
        let base = VisualSettings::default();
        assert!(base.corner_pin.is_none());
        let pinned = VisualSettings {
            corner_pin: Some(CornerPin {
                top_left: Corner::new(2_500, 0),
                ..CornerPin::IDENTITY
            }),
            ..VisualSettings::default()
        };
        assert!(pinned.is_valid_for_duration(duration));
        let broken = VisualSettings {
            corner_pin: Some(CornerPin {
                bottom_right: Corner::new(0, 0),
                ..CornerPin::IDENTITY
            }),
            ..VisualSettings::default()
        };
        assert!(!broken.is_valid_for_duration(duration));
    }

    /// Applies the eight coefficients the way a renderer does.
    fn project(map: [f32; 8], u: f32, v: f32) -> (f32, f32) {
        let denominator = map[6] * u + map[7] * v + 1.0;
        (
            (map[0] * u + map[1] * v + map[2]) / denominator,
            (map[3] * u + map[4] * v + map[5]) / denominator,
        )
    }

    #[test]
    fn animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks() {
        let duration = time(2, 1);
        let valid = KeyframeTrack {
            keyframes: vec![keyframe(time(0, 1), 0), keyframe(time(2, 1), 1_000)],
        };
        assert!(valid.is_valid_for_duration(duration));

        let unsorted = KeyframeTrack {
            keyframes: vec![keyframe(time(1, 1), 0), keyframe(time(1, 2), 1)],
        };
        assert!(!unsorted.is_valid_for_duration(duration));

        let past_the_end = KeyframeTrack {
            keyframes: vec![keyframe(time(3, 1), 0)],
        };
        assert!(!past_the_end.is_valid_for_duration(duration));

        let mut too_many = ClipAnimation::default();
        too_many.opacity_basis_points.keyframes = (0..=MAX_KEYFRAMES_PER_CHANNEL)
            .map(|index| keyframe(time(index as i64, 100), 0))
            .collect();
        assert!(!too_many.is_valid_for_duration(duration));
    }

    #[test]
    fn a_project_without_animation_serializes_without_the_field() {
        let settings = VisualSettings::default();
        let value = serde_json::to_value(&settings).expect("settings serialize");
        assert!(value.get("animation").is_none());
        let parsed: VisualSettings = serde_json::from_value(value).expect("settings parse");
        assert!(parsed.animation.is_empty());
    }
}

/// Every effect reads back the values it publishes, by name.
///
/// The names were decoration while the only accessors were positional: a
/// caller that wanted one number had to know which of `amount_milli` and
/// `radius_milli` the field landed in, and `Glitch` puts them the opposite way
/// round from the order its own schema lists. Keyed access removes the
/// question, and this lane is what keeps the keyed table honest: it walks
/// every effect the catalogue can apply AND a hand-written variant of each, so
/// a kind with no catalogue entry is still covered.
#[test]
fn every_effect_reads_back_the_values_it_publishes() {
    use crate::effect_catalog;

    let mut effects: Vec<EffectReference> = effect_catalog::catalog()
        .into_iter()
        .filter_map(|entry| entry.effect)
        .collect();
    effects.extend([
        EffectReference::Brightness { amount_milli: 0 },
        EffectReference::Contrast {
            amount_milli: 1_000,
        },
        EffectReference::Saturation {
            amount_milli: 1_000,
        },
        EffectReference::Vignette { amount_milli: 500 },
        EffectReference::GaussianBlur {
            radius_milli: 2_000,
        },
        EffectReference::Exposure {
            stops_milli: -1_000,
        },
        EffectReference::Temperature { amount_milli: 200 },
        EffectReference::Tint { amount_milli: -200 },
        EffectReference::Vibrance { amount_milli: 300 },
        EffectReference::HueRotate {
            degrees_milli: 90_000,
        },
        EffectReference::MotionBlur {
            distance_milli: 5_000,
            angle_milli_degrees: 45_000,
        },
        EffectReference::SpinBlur {
            sweep_milli_degrees: 30_000,
        },
        EffectReference::ZoomBlur {
            amount_basis_points: 1_500,
        },
        EffectReference::Glow {
            radius_milli: 8_000,
            amount_basis_points: 2_500,
        },
        EffectReference::Grain {
            amount_basis_points: 1_200,
            size_hundredths: 8,
        },
        EffectReference::Sharpen {
            amount_milli: 2_500,
            radius_milli: 1_500,
        },
        EffectReference::Posterize { levels: 8 },
        EffectReference::ShadowHighlight {
            lift_basis_points: 2_000,
            recover_basis_points: 3_000,
        },
        EffectReference::Clarity {
            amount_basis_points: 4_000,
            radius_milli: 12_000,
        },
        EffectReference::Pixelate { size_milli: 24_000 },
        EffectReference::Glitch {
            distance_milli: 12_000,
            band_milli: 250,
        },
        EffectReference::EdgeDetect {
            amount_basis_points: 6_000,
        },
        EffectReference::Sketch {
            amount_basis_points: 7_000,
        },
        EffectReference::Vhs {
            chroma_shift_milli: 3_000,
            scanline_basis_points: 4_500,
        },
    ]);

    for effect in effects {
        let published = effect.parameters_named();
        assert_eq!(
            published.len(),
            effect.parameters().len(),
            "{} publishes a value for every control its schema names",
            effect.wire_name()
        );
        for (name, value) in published {
            assert_eq!(
                effect.parameter_named(name),
                Some(value),
                "{} reads its own {} back by name",
                effect.wire_name(),
                name
            );
            // Rebuilding with the value it already carries is the identity,
            // which is the property that catches a table whose fields were
            // transposed: a swap changes the value even when both numbers are
            // legal.
            let rebuilt = effect
                .with_parameter(name, value)
                .unwrap_or_else(|| panic!("{} cannot rebuild {}", effect.wire_name(), name));
            assert_eq!(
                rebuilt,
                effect,
                "{} rebuilt from its published {} must equal itself",
                effect.wire_name(),
                name
            );
        }
        assert_eq!(
            effect.parameter_named("no_such_parameter"),
            None,
            "a name the effect does not publish is not invented"
        );
        assert_eq!(
            effect.with_parameter("no_such_parameter", 1),
            None,
            "and it cannot be set either"
        );
    }
}

/// A value outside the published range is refused at the write.
#[test]
fn a_parameter_outside_its_published_range_is_refused() {
    let glow = EffectReference::Glow {
        radius_milli: 8_000,
        amount_basis_points: 2_500,
    };
    let spec = glow
        .parameters()
        .iter()
        .find(|spec| spec.name == "amount_basis_points")
        .expect("the glow publishes an amount");
    assert_eq!(
        glow.with_parameter("amount_basis_points", spec.max + 1),
        None,
        "a value past the bound its own schema declares must not be buildable"
    );
    assert_eq!(
        glow.with_parameter("amount_basis_points", spec.min),
        Some(EffectReference::Glow {
            radius_milli: 8_000,
            amount_basis_points: spec.min as u16,
        }),
        "and the bound itself is inside it"
    );
}

/// The two numbers a two-value effect carries do not swap when addressed by
/// name.
///
/// `Glitch` is the effect that proves the case: its schema lists
/// `distance_milli` first and `band_milli` second, while the wire slots the
/// rest of the codebase reads put the band in `amount_milli` and the distance
/// in `radius_milli`. Both are legal numbers, so a transposition renders a
/// wrong picture rather than failing, which is the shape of defect that needs
/// a lane of its own rather than a comment.
#[test]
fn a_glitch_keeps_its_distance_and_its_band_apart() {
    let glitch = EffectReference::Glitch {
        distance_milli: 12_000,
        band_milli: 250,
    };
    assert_eq!(glitch.parameter_named("distance_milli"), Some(12_000));
    assert_eq!(glitch.parameter_named("band_milli"), Some(250));

    let wider_band = glitch
        .with_parameter("band_milli", 400)
        .expect("a legal band");
    assert_eq!(
        wider_band,
        EffectReference::Glitch {
            distance_milli: 12_000,
            band_milli: 400,
        },
        "setting the band must leave the distance alone"
    );
    let further = glitch
        .with_parameter("distance_milli", 20_000)
        .expect("a legal distance");
    assert_eq!(
        further,
        EffectReference::Glitch {
            distance_milli: 20_000,
            band_milli: 250,
        },
        "and setting the distance must leave the band alone"
    );
}

#[cfg(test)]
mod audio_bus_tests {
    use super::{AudioBus, AudioBusStages, BusId, EqSettings, ProjectTimeline, ReverbSettings};

    fn room() -> AudioBus {
        AudioBus::new(
            BusId::generate(),
            "Voice room".to_owned(),
            AudioBusStages {
                reverb: Some(ReverbSettings {
                    decay_milliseconds: 900,
                    mix_hundredths: 3_000,
                    size_hundredths: 5_000,
                    damping_hundredths: 4_000,
                }),
                eq: Some(EqSettings {
                    low_gain_millidecibels: -300,
                    ..EqSettings::DEFAULT
                }),
                ..AudioBusStages::default()
            },
            0,
            0,
        )
    }

    /// A bus survives a trip through the format, all the way to the stages.
    ///
    /// The reason this lane is about the FILE rather than the value: buses are a
    /// compatible addition — `#[serde(default, skip_serializing_if = "Vec::is_empty")]`
    /// on the durable field — and a compatible addition rots in a way a version bump
    /// cannot. A field the writer forgets is silently absent, every in-memory lane
    /// still passes, and the FIRST save drops the grouping. So the lane serialises a
    /// timeline, reads it back, and compares the stages, not the count.
    #[test]
    fn a_bus_reaches_the_next_read_with_its_stages_intact() {
        let bus = room();
        let expected_id = bus.id();
        let mut timeline = ProjectTimeline::default();
        timeline.set_buses_for_command(vec![bus]);
        let encoded = serde_json::to_string(&timeline.buses()).expect("buses serialise");
        let decoded: Vec<AudioBus> = serde_json::from_str(&encoded).expect("buses read back");
        assert_eq!(decoded.len(), 1, "one bus went in, so one must come out");
        let read = &decoded[0];
        assert_eq!(read.id(), expected_id, "the identity must survive");
        assert_eq!(read.name(), "Voice room", "the name must survive");
        let reverb = read
            .stages()
            .reverb
            .as_ref()
            .expect("the room must survive");
        assert_eq!(
            reverb.decay_milliseconds, 900,
            "the decay is the number a person set; a default here is a silently \
             different room"
        );
        assert_eq!(reverb.mix_hundredths, 3_000);
        let eq = read.stages().eq.as_ref().expect("the EQ must survive");
        assert_eq!(
            eq.low_gain_millidecibels, -300,
            "a band that came back at unity is a band the writer dropped"
        );
    }

    /// An empty bus set is not written at all, which is what makes the addition
    /// compatible with every project that predates it.
    #[test]
    fn a_project_with_no_buses_writes_no_buses_key() {
        let timeline = ProjectTimeline::default();
        let encoded = serde_json::to_value(timeline.buses()).expect("buses serialise");
        assert_eq!(
            encoded,
            serde_json::json!([]),
            "the value is an empty list, so the durable field can omit it"
        );
        assert!(
            AudioBusStages::default().is_silent(),
            "a bus with no stages must report itself silent, or every group pays for \
             a chain that does nothing"
        );
    }

    /// A bus that would change nothing says so, and one with a single stage says so.
    ///
    /// A mixer skips a silent bus entirely, so this predicate is load-bearing: if a
    /// bus with a room reported silent the room would never run, and if an empty bus
    /// reported audible every group would pay a pointless pass.
    #[test]
    fn a_bus_reports_whether_it_would_change_anything() {
        let empty = AudioBus::new(
            BusId::generate(),
            "Group".to_owned(),
            AudioBusStages::default(),
            0,
            0,
        );
        assert!(!empty.is_audible(), "an empty group must be skippable");
        let with_room = room();
        assert!(with_room.is_audible(), "a bus holding a room must run");
        let fader_only = AudioBus::new(
            BusId::generate(),
            "Group".to_owned(),
            AudioBusStages::default(),
            -600,
            0,
        );
        assert!(
            fader_only.is_audible(),
            "a bus with only a fader still changes the sound"
        );
    }

    /// A muted bus is silent whatever its stages say.
    ///
    /// Mute is asked of the GROUP because that is the work a group saves: pulling
    /// three tracks down and back is the thing a person groups them to avoid. The
    /// bus keeps its stages and its feeds while muted, so unmuting restores what
    /// was there — which is why this is a flag and not an empty bus.
    #[test]
    fn a_muted_bus_is_silent_even_when_it_holds_a_room() {
        let audible = room();
        assert!(
            audible.is_audible(),
            "the fixture bus must be audible first"
        );
        let muted = audible.clone().with_mute_and_solo(true, false);
        assert!(muted.muted(), "the mute must be the flag it was given");
        assert!(
            !muted.is_audible(),
            "a muted bus must not run, whatever its stages say"
        );
        assert!(
            muted.stages().reverb.is_some(),
            "the mute must keep the room, or unmuting would not restore it"
        );
        let unmuted = muted.clone().with_mute_and_solo(false, false);
        assert!(unmuted.is_audible(), "unmuting must restore the bus");
        assert_eq!(
            unmuted, audible,
            "muting and unmuting must leave the bus exactly as it was"
        );
    }

    /// A bus's mute and solo survive the file, and a project that has neither
    /// writes neither key.
    ///
    /// The two flags are `#[serde(default)]` and skipped at their default, so an
    /// older build opens a newer file and a project that never muted a group
    /// carries no extra bytes — the same rule every other optional field here
    /// follows.
    #[test]
    fn a_bus_mute_and_solo_are_written_only_when_they_are_set() {
        let quiet = room();
        let silent = quiet.clone().with_mute_and_solo(true, true);
        assert!(!quiet.summary().contains("muted"), "{}", quiet.summary());
        assert!(silent.summary().contains("muted"), "{}", silent.summary());
        assert!(silent.summary().contains("solo"), "{}", silent.summary());

        let written = serde_json::to_string(&silent).expect("a bus serializes");
        assert!(written.contains("\"muted\":true"), "{written}");
        assert!(written.contains("\"solo\":true"), "{written}");
        let back: AudioBus = serde_json::from_str(&written).expect("a bus reads back");
        assert_eq!(back, silent, "the flags must survive the file");

        // An older file has neither key, and must read as a bus nobody muted.
        let older = serde_json::to_string(&quiet).expect("a bus serializes");
        assert!(!older.contains("muted"), "{older}");
        assert!(!older.contains("solo"), "{older}");
    }

    /// A bus's name is bounded and a nameless bus is refused.
    ///
    /// The name is what a person picks the group by, so an empty one is a channel
    /// nobody can find and an unbounded one is a file that can be made arbitrarily
    /// large one save at a time.
    #[test]
    fn a_bus_insists_on_a_findable_name() {
        let unnamed = AudioBus::new(
            BusId::generate(),
            String::new(),
            AudioBusStages::default(),
            0,
            0,
        );
        assert!(!unnamed.is_valid(), "a bus needs a name to be found by");
        let too_long = AudioBus::new(
            BusId::generate(),
            "x".repeat(AudioBus::MAX_NAME_BYTES + 1),
            AudioBusStages::default(),
            0,
            0,
        );
        assert!(!too_long.is_valid(), "a name has a bound");
        let named = AudioBus::new(
            BusId::generate(),
            "Fine".to_owned(),
            AudioBusStages::default(),
            0,
            0,
        );
        assert!(named.is_valid());
    }

    /// A bus is NOT a clip: the fields it cannot use are not on it.
    ///
    /// Written as a compile-time-shaped assertion because the failure mode is a
    /// later round adding `fade_in` to `AudioBusStages` for convenience and then
    /// wondering why a fade on a bus does nothing — a bus has no position on the
    /// timeline to fade from.
    #[test]
    fn a_bus_stage_set_covers_only_what_a_bus_can_do() {
        let stages = AudioBusStages::default();
        let settings = stages.to_settings();
        assert_eq!(
            settings.gain_millidecibels, 0,
            "a bus's fader is on the bus, not copied into the stages"
        );
        assert!(
            settings.gain_automation.is_none(),
            "a bus has no timeline position, so it cannot carry a gain curve"
        );
        assert!(settings.pan_automation.is_none(), "nor a pan curve");
        assert_eq!(
            settings.fade_in,
            super::RationalTime::ZERO,
            "a bus has no start to fade in from"
        );
        // The stages that DO apply round trip through the settings type, so the mixer
        // takes one shape whether a chain came from a clip or from a bus.
        let with_room = room();
        let round = AudioBusStages::from_settings(&with_room.stages().to_settings());
        assert_eq!(
            round.to_settings().reverb,
            with_room.stages().to_settings().reverb
        );
    }
}

#[cfg(test)]
mod transition_easing_tests {
    use super::*;

    fn reference(easing: TransitionEasing, seconds: (i64, u32)) -> TransitionReference {
        TransitionReference {
            kind: TransitionKind::CrossDissolve,
            duration: RationalTime::new(seconds.0, seconds.1).expect("a positive duration"),
            easing,
        }
    }

    fn at(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).expect("a non-negative time")
    }

    /// Every curve starts at nothing and ends at everything.
    ///
    /// This is the invariant the arrival contract rests on: `TransitionArrival`
    /// says what a transition STARTS as, so a curve that moved either endpoint
    /// would change what a cut begins from and a fade through black would begin
    /// somewhere other than black.
    #[test]
    fn every_curve_leaves_both_ends_where_they_were() {
        for easing in TransitionEasing::ALL {
            assert_eq!(
                easing.shape(0.0),
                0.0,
                "{} must start at 0",
                easing.wire_name()
            );
            assert_eq!(
                easing.shape(1.0),
                1.0,
                "{} must end at 1",
                easing.wire_name()
            );
            // And clamping keeps it true outside the interval, which is what a
            // frame landing a hair past the end of a transition asks for.
            assert_eq!(
                easing.shape(-0.5),
                0.0,
                "{} below the start",
                easing.wire_name()
            );
            assert_eq!(
                easing.shape(1.5),
                1.0,
                "{} past the end",
                easing.wire_name()
            );
        }
    }

    /// A curve is monotonic and moves through the whole interval.
    ///
    /// A curve that went backwards would make a transition un-wipe and re-wipe,
    /// and a curve that flattened would leave part of the transition with nothing
    /// happening in it.
    #[test]
    fn every_curve_only_moves_forward_and_covers_the_range() {
        for easing in TransitionEasing::ALL {
            let mut previous = 0.0;
            for step in 0..=100 {
                let shaped = easing.shape(step as f32 / 100.0);
                assert!(
                    shaped >= previous - 1e-6,
                    "{} went backwards at {step}%: {shaped} after {previous}",
                    easing.wire_name()
                );
                previous = shaped;
            }
            assert_eq!(previous, 1.0, "{} must arrive at 1", easing.wire_name());
        }
    }

    /// The half-way shapes are what the names claim, so a panel's words are true.
    #[test]
    fn each_curve_shapes_the_middle_the_way_its_name_says() {
        let half = |easing: TransitionEasing| easing.shape(0.5);
        assert!((half(TransitionEasing::Linear) - 0.5).abs() < 1e-6);
        assert!(
            half(TransitionEasing::EaseIn) < 0.3,
            "accelerating is behind at half: {}",
            half(TransitionEasing::EaseIn)
        );
        assert!(
            half(TransitionEasing::EaseOut) > 0.7,
            "settling is ahead at half: {}",
            half(TransitionEasing::EaseOut)
        );
        assert!(
            (half(TransitionEasing::EaseInOut) - 0.5).abs() < 1e-6,
            "deliberate is symmetric"
        );
        // Symmetry at the middle is NOT enough to tell a deliberate curve from a
        // straight one — the linear curve is 0.5 there too, and a mutant that made
        // `EaseInOut` linear survived every lane until this one existed. What a
        // deliberate curve actually does is lag at BOTH ends: behind at a quarter,
        // ahead at three quarters.
        let quarter = 0.25;
        let three_quarters = 0.75;
        assert!(
            TransitionEasing::EaseInOut.shape(quarter) < quarter,
            "a deliberate join must still be behind a quarter through: {} against {quarter}",
            TransitionEasing::EaseInOut.shape(quarter)
        );
        assert!(
            TransitionEasing::EaseInOut.shape(three_quarters) > three_quarters,
            "a deliberate join must be ahead three quarters through: {} against {three_quarters}",
            TransitionEasing::EaseInOut.shape(three_quarters)
        );
    }

    /// The two ends of a transition read the SAME curve, from their own side.
    ///
    /// An outgoing transition draws the complement of the shaped fraction: at
    /// half way through its length the picture is half gone whatever the curve.
    /// Without the complement an accelerating outgoing join would decelerate,
    /// which is the same curve read backwards.
    #[test]
    fn an_outgoing_transition_draws_the_complement_of_the_same_curve() {
        for easing in TransitionEasing::ALL {
            let incoming = reference(easing, (1, 1));
            let quarter = incoming.progress_at(at(1, 4), true).expect("in range");
            let outgoing = incoming.progress_at(at(1, 4), false).expect("in range");
            assert_eq!(
                u32::from(quarter) + u32::from(outgoing),
                10_000,
                "{} must answer the same picture from both sides",
                easing.wire_name()
            );
        }
        // And the shape is actually applied: an accelerating entrance is behind a
        // straight one at the same instant.
        let straight = reference(TransitionEasing::Linear, (1, 1))
            .progress_at(at(1, 4), true)
            .unwrap();
        let accelerating = reference(TransitionEasing::EaseIn, (1, 1))
            .progress_at(at(1, 4), true)
            .unwrap();
        assert!(
            accelerating < straight,
            "an accelerating join must be behind at a quarter: {accelerating} against {straight}"
        );
    }

    /// Outside the transition nothing is drawn, and a nonsensical duration says so.
    #[test]
    fn a_progress_is_bounded_by_its_own_duration() {
        let transition = reference(TransitionEasing::EaseInOut, (1, 2));
        assert_eq!(transition.progress_at(at(0, 1), true), Some(0));
        assert_eq!(transition.progress_at(at(1, 2), true), Some(10_000));
        // Past the end the fraction clamps rather than reporting an error: a frame
        // that lands a hair outside a transition is a rounding question, not a
        // broken project.
        assert_eq!(transition.progress_at(at(1, 1), true), Some(10_000));
        let broken = TransitionReference {
            kind: TransitionKind::Wipe,
            duration: RationalTime::ZERO,
            easing: TransitionEasing::Linear,
        };
        assert_eq!(broken.progress_at(at(1, 2), true), None);
    }

    /// A steady transition is what an older file means, and it is not written.
    #[test]
    fn a_steady_easing_is_the_absent_one() {
        let steady = reference(TransitionEasing::Linear, (1, 2));
        let encoded = serde_json::to_value(steady).expect("serialisable");
        assert!(
            encoded.get("easing").is_none(),
            "a steady join writes no easing key, so an older build opens the file: {encoded}"
        );
        let shaped = reference(TransitionEasing::EaseOut, (1, 2));
        let encoded = serde_json::to_value(shaped).expect("serialisable");
        assert_eq!(encoded["easing"], serde_json::json!("ease_out"));
        let back: TransitionReference = serde_json::from_value(encoded).expect("readable");
        assert_eq!(back, shaped);
        // And a file that never mentioned easing reads as steady.
        let older: TransitionReference = serde_json::from_value(serde_json::json!({
            "kind": "cross_dissolve",
            "duration": { "numerator": 1, "denominator": 2 }
        }))
        .expect("an older file still reads");
        assert_eq!(older.easing, TransitionEasing::Linear);
    }

    /// Every name a person might type is accepted, and a wrong one is not.
    #[test]
    fn the_wire_names_round_trip_and_a_wrong_one_is_refused() {
        for easing in TransitionEasing::ALL {
            assert_eq!(TransitionEasing::parse(easing.wire_name()), Some(easing));
        }
        assert_eq!(
            TransitionEasing::parse("ease-in-out"),
            Some(TransitionEasing::EaseInOut)
        );
        assert_eq!(TransitionEasing::parse("elastic"), None);
    }

    #[test]
    fn background_removal_accepts_only_installed_models_and_bounded_edges() {
        let valid = BackgroundRemoval {
            model_id: "u2netp".to_owned(),
            edge_shift_basis_points: -5_000,
            feather_basis_points: 10_000,
        };
        assert!(valid.is_valid());
        assert!(
            BackgroundRemoval {
                model_id: "isnet-general".to_owned(),
                edge_shift_basis_points: 5_000,
                feather_basis_points: 0,
            }
            .is_valid()
        );
        assert!(
            !BackgroundRemoval {
                model_id: "chroma".to_owned(),
                edge_shift_basis_points: 0,
                feather_basis_points: 0,
            }
            .is_valid()
        );
        assert!(
            !BackgroundRemoval {
                model_id: "u2netp".to_owned(),
                edge_shift_basis_points: 5_001,
                feather_basis_points: 0,
            }
            .is_valid()
        );
        assert!(
            !BackgroundRemoval {
                model_id: "u2netp".to_owned(),
                edge_shift_basis_points: 0,
                feather_basis_points: 10_001,
            }
            .is_valid()
        );
    }
}
