//! OpenTimelineIO interchange.
//!
//! A project format that only this editor reads is a format nobody can move a
//! cut out of. OTIO is the interchange every other editor and pipeline already
//! speaks — DaVinci Resolve, Premiere and Nuke all import it — and it is plain
//! JSON, so reading and writing it needs no runtime, no helper process and no
//! Python: the document OR holds is walked directly.
//!
//! What OTIO can carry is a tape: tracks, and clips placed on them with a source
//! range. It has no title tool, no compound clip and no colour generator. Export
//! therefore writes the clips it can and **reports** the ones it cannot instead
//! of dropping them silently, and every unexportable clip leaves a visible hole
//! of its own duration so the cut stays where it was made. Import is the same
//! question in reverse: it answers what it found, and the caller decides what a
//! reference pointing outside the project means.

use crate::project_document::ProjectDocument;
use crate::time::RationalTime;
use crate::timeline::{ClipContent, TrackKind};
use serde_json::{Map, Value, json};

/// The rate a timeline is written at when it names none. Thirty, because that is
/// the rate OTIO itself assumes for a timeline with no timecode.
const DEFAULT_RATE: f64 = 30.0;

/// How deeply nested tracks and stacks are followed in an imported document.
/// A pipeline can hand over a stack of stacks; a cycle cannot exist in JSON, but
/// a pathological depth can, and a refusal is better than a stack overflow.
const MAX_IMPORT_DEPTH: usize = 8;

/// Why a document could not be read or written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OtioError {
    /// The text is not a JSON object.
    NotJson,
    /// The JSON is not a timeline or a stack of tracks.
    NotATimeline,
    /// A time value is missing, is not a number, or names no rate.
    BadTime,
    /// A duration is negative, or missing where one is required.
    BadRange,
    /// The document nests tracks deeper than [`MAX_IMPORT_DEPTH`].
    TooDeep,
}

impl OtioError {
    /// The stable spelling a client sees.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NotJson => "OTIO_NOT_JSON",
            Self::NotATimeline => "OTIO_NOT_A_TIMELINE",
            Self::BadTime => "OTIO_BAD_TIME",
            Self::BadRange => "OTIO_BAD_RANGE",
            Self::TooDeep => "OTIO_TOO_DEEP",
        }
    }

    /// A sentence for a person, not a code.
    pub const fn message(self) -> &'static str {
        match self {
            Self::NotJson => "the file is not OpenTimelineIO JSON",
            Self::NotATimeline => "the JSON holds no timeline or stack of tracks",
            Self::BadTime => "a time value names no rate or is not a number",
            Self::BadRange => "a range has no duration or a negative one",
            Self::TooDeep => "the timeline nests tracks deeper than OR follows",
        }
    }
}

impl std::fmt::Display for OtioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for OtioError {}

/// A clip the document holds but OTIO cannot express.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtioSkipped {
    /// The track the clip is on, by the name the export gave that track.
    pub track: String,
    /// Where it started, so a reader can find it in the project.
    pub start: RationalTime,
    /// What kind of clip it was: `text`, `caption` or `compound`.
    pub content: &'static str,
}

/// What an export wrote.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtioExport {
    /// The document, as JSON.
    pub json: String,
    /// How many clips reached the file.
    pub clips: usize,
    /// How many holes the tape needed to keep the timing.
    pub gaps: usize,
    /// The clips OTIO cannot carry, in track order.
    pub skipped: Vec<OtioSkipped>,
}

impl OtioExport {
    /// Whether anything in the project was left out.
    pub fn is_complete(&self) -> bool {
        self.skipped.is_empty()
    }
}

/// Writes the project's programme timeline as OpenTimelineIO.
///
/// The result is always a `Timeline.1` whose single `tracks` child is a
/// `Stack.1` of `Track.1`s, with `Gap.1` children filling every hole so the
/// timing survives a round trip through an editor that lays clips contiguously.
pub fn export_otio(document: &ProjectDocument) -> OtioExport {
    let rate = export_rate(document);
    let mut tracks: Vec<Value> = Vec::new();
    let mut clips = 0;
    let mut gaps = 0;
    let mut skipped = Vec::new();
    let mut video_ordinal = 0;
    let mut audio_ordinal = 0;

    for track in document.timeline().tracks() {
        let (kind, name) = match track.kind() {
            TrackKind::Audio => {
                audio_ordinal += 1;
                ("Audio", format!("A{audio_ordinal}"))
            }
            // A text or caption track is a visual track to every other editor;
            // the clips on it are what OTIO cannot carry, not the track itself.
            _ => {
                video_ordinal += 1;
                ("Video", format!("V{video_ordinal}"))
            }
        };
        let mut children: Vec<Value> = Vec::new();
        // Every timeline mutation proves the track is ordered and non-overlapping
        // (`validate_track_states` refuses `TimelineOverlap`), so a clip can only
        // start at or after the cursor. The check is kept anyway: a document that
        // reached a project by another road must not produce a tape whose children
        // run backwards.
        let mut cursor = RationalTime::ZERO;
        for clip in track.clips() {
            let start = clip.timeline_start();
            if start > cursor {
                if let Ok(hole) = start.checked_sub(cursor) {
                    children.push(gap_node(hole, rate));
                    gaps += 1;
                }
            }
            let duration = clip.timeline_duration();
            match clip.content() {
                ClipContent::Media {
                    media_id,
                    source_range,
                    playback_rate,
                    reversed,
                    frozen,
                } => {
                    let media = document
                        .media_items()
                        .iter()
                        .find(|item| item.id() == *media_id);
                    let target = media.map(|item| item.source().uri().to_owned());
                    let available = media
                        .and_then(|item| item.metadata().duration())
                        .filter(|duration| duration.is_positive());
                    // OTIO has no speed and no direction on a clip: its
                    // `source_range.duration` is the span of the SOURCE the clip
                    // reads, so a slow-motion clip must claim the longer span it
                    // really consumes. The timeline duration then survives in
                    // metadata, which is how a reader that is not OR still gets
                    // correct footage and OR itself gets an exact round trip.
                    let span = if playback_rate.numerator() == playback_rate.denominator() {
                        duration
                    } else {
                        playback_rate.apply(duration).unwrap_or(duration)
                    };
                    let mut or_metadata = Map::new();
                    if span != duration {
                        or_metadata.insert(
                            "timeline_duration".to_owned(),
                            json!({
                                "numerator": duration.numerator(),
                                "denominator": duration.denominator(),
                            }),
                        );
                        or_metadata.insert(
                            "playback_rate".to_owned(),
                            json!(format!(
                                "{}/{}",
                                playback_rate.numerator(),
                                playback_rate.denominator()
                            )),
                        );
                    }
                    if *reversed {
                        or_metadata.insert("reversed".to_owned(), Value::Bool(true));
                    }
                    if *frozen {
                        or_metadata.insert("frozen".to_owned(), Value::Bool(true));
                    }
                    children.push(clip_node(
                        target.as_deref(),
                        *source_range,
                        span,
                        available,
                        rate,
                        or_metadata,
                    ));
                    clips += 1;
                }
                ClipContent::Text { .. } => {
                    skipped.push(OtioSkipped {
                        track: name.clone(),
                        start,
                        content: "text",
                    });
                    children.push(gap_node(duration, rate));
                    gaps += 1;
                }
                ClipContent::Caption { .. } => {
                    skipped.push(OtioSkipped {
                        track: name.clone(),
                        start,
                        content: "caption",
                    });
                    children.push(gap_node(duration, rate));
                    gaps += 1;
                }
                ClipContent::Compound { .. } => {
                    skipped.push(OtioSkipped {
                        track: name.clone(),
                        start,
                        content: "compound",
                    });
                    children.push(gap_node(duration, rate));
                    gaps += 1;
                }
            }
            if let Ok(next) = start.checked_add(duration) {
                cursor = next;
            }
        }
        tracks.push(json!({
            "OTIO_SCHEMA": "Track.1",
            "name": name,
            "kind": kind,
            "metadata": {},
            "source_range": Value::Null,
            "children": children,
            "markers": [],
            "effects": [],
        }));
    }

    let timeline = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": document.name(),
        "metadata": {},
        "global_start_time": time_node(RationalTime::ZERO, rate),
        "tracks": {
            "OTIO_SCHEMA": "Stack.1",
            "name": "tracks",
            "metadata": {},
            "source_range": Value::Null,
            "children": tracks,
            "markers": [],
            "effects": [],
        },
    });
    // A `Value` built from literals cannot fail to serialise; the fallback keeps
    // the function total rather than panicking on a case that cannot occur.
    let json = serde_json::to_string_pretty(&timeline).unwrap_or_else(|_| "{}".to_owned());
    OtioExport {
        json,
        clips,
        gaps,
        skipped,
    }
}

/// The rate the document is written at.
fn export_rate(document: &ProjectDocument) -> f64 {
    document
        .timeline()
        .sequence_frame_rate()
        .map(|rate| f64::from(rate.numerator()) / f64::from(rate.denominator()))
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .unwrap_or(DEFAULT_RATE)
}

/// One `RationalTime.1` value at `rate`.
fn time_node(time: RationalTime, rate: f64) -> Value {
    let seconds = time.numerator() as f64 / f64::from(time.denominator());
    json!({
        "OTIO_SCHEMA": "RationalTime.1",
        "rate": rate,
        "value": seconds * rate,
    })
}

fn range_node(start: RationalTime, duration: RationalTime, rate: f64) -> Value {
    json!({
        "OTIO_SCHEMA": "TimeRange.1",
        "start_time": time_node(start, rate),
        "duration": time_node(duration, rate),
    })
}

fn gap_node(duration: RationalTime, rate: f64) -> Value {
    json!({
        "OTIO_SCHEMA": "Gap.1",
        "name": "",
        "metadata": {},
        "source_range": range_node(RationalTime::ZERO, duration, rate),
        "effects": [],
        "markers": [],
    })
}

fn clip_node(
    target: Option<&str>,
    source_range: crate::TimeRange,
    duration: RationalTime,
    available: Option<RationalTime>,
    rate: f64,
    or_metadata: Map<String, Value>,
) -> Value {
    let reference = match target {
        Some(target) => json!({
            "OTIO_SCHEMA": "ExternalReference.1",
            "name": target,
            "metadata": {},
            "target_url": target,
            "available_range": available.map(|duration| range_node(RationalTime::ZERO, duration, rate)),
            "available_image_bounds": Value::Null,
        }),
        // A media clip whose item is no longer in the project still occupies the
        // tape; OTIO's own answer for "the bytes are not here" is a missing
        // reference rather than a dropped clip.
        None => json!({
            "OTIO_SCHEMA": "MissingReference.1",
            "name": "",
            "metadata": {},
            "available_range": Value::Null,
            "available_image_bounds": Value::Null,
        }),
    };
    let metadata = if or_metadata.is_empty() {
        json!({})
    } else {
        json!({ "or": Value::Object(or_metadata) })
    };
    json!({
        "OTIO_SCHEMA": "Clip.2",
        "name": target
            .and_then(|target| target.rsplit('/').next())
            .unwrap_or("clip"),
        "metadata": metadata,
        "source_range": range_node(source_range.start(), duration, rate),
        "effects": [],
        "markers": [],
        "media_references": {},
        "active_media_reference_key": "DEFAULT_MEDIA",
        "media_reference": reference,
    })
}

/// A timeline read back from an OTIO document.
#[derive(Clone, Debug, PartialEq)]
pub struct OtioTimeline {
    /// The name the document gives the timeline.
    pub name: String,
    /// The rate its times are expressed at, as it states it.
    pub rate: f64,
    pub tracks: Vec<OtioTrackIn>,
}

/// One track of an imported timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct OtioTrackIn {
    pub kind: TrackKind,
    /// The track's own name, which the file may have set.
    pub name: String,
    /// The clips on it, in timeline order, with absolute positions.
    pub clips: Vec<OtioClipIn>,
}

/// One clip of an imported track.
#[derive(Clone, Debug, PartialEq)]
pub struct OtioClipIn {
    pub name: String,
    /// Where the clip starts on the imported timeline.
    pub start: RationalTime,
    /// How long it occupies the timeline.
    ///
    /// For a document OR wrote, this is the duration recorded in metadata when a
    /// clip does not play its source one-for-one; for any other document it is
    /// the source span, because OTIO has no other answer to give.
    pub duration: RationalTime,
    /// How much of the source it reads. Differs from [`Self::duration`] exactly
    /// when the clip does not play at its own rate.
    pub source_duration: RationalTime,
    /// Where it starts inside its source.
    pub source_start: RationalTime,
    /// The `file:` URI its reference names, when the reference is external.
    pub target: Option<String>,
    /// The reference's schema name, so a caller can say why it has no bytes.
    pub reference: String,
}

/// Reads an OTIO document.
///
/// Accepts either a `Timeline.1` (whose `tracks` stack is walked) or a bare
/// `Stack.1`. Nested stacks and tracks are flattened in document order, because
/// a tape is what OR's timeline is: one row of clips per track with absolute
/// positions.
pub fn import_otio(text: &str) -> Result<OtioTimeline, OtioError> {
    let root: Value = serde_json::from_str(text).map_err(|_| OtioError::NotJson)?;
    let schema = root
        .get("OTIO_SCHEMA")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let name = root
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("imported")
        .to_owned();

    let (stack, rate) = if schema.starts_with("Timeline.") {
        let stack = root.get("tracks").cloned().ok_or(OtioError::NotATimeline)?;
        let rate = root
            .get("global_start_time")
            .and_then(|time| time.get("rate"))
            .and_then(Value::as_f64)
            .filter(|rate| *rate > 0.0)
            .unwrap_or(DEFAULT_RATE);
        (stack, rate)
    } else if schema.starts_with("Stack.") {
        (root.clone(), DEFAULT_RATE)
    } else {
        return Err(OtioError::NotATimeline);
    };

    let mut tracks = Vec::new();
    collect_tracks(&stack, 0, &mut tracks)?;
    Ok(OtioTimeline { name, rate, tracks })
}

fn collect_tracks(
    node: &Value,
    depth: usize,
    tracks: &mut Vec<OtioTrackIn>,
) -> Result<(), OtioError> {
    if depth > MAX_IMPORT_DEPTH {
        return Err(OtioError::TooDeep);
    }
    let schema = node
        .get("OTIO_SCHEMA")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(children) = node.get("children").and_then(Value::as_array) else {
        return Ok(());
    };
    if schema.starts_with("Track.") {
        let kind = match node.get("kind").and_then(Value::as_str) {
            Some("Audio") => TrackKind::Audio,
            _ => TrackKind::Video,
        };
        let name = node
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(if kind == TrackKind::Audio { "A" } else { "V" })
            .to_owned();
        tracks.push(OtioTrackIn {
            kind,
            name,
            clips: collect_clips(children, depth)?,
        });
        return Ok(());
    }
    // A stack of stacks, or a stack of tracks: both flatten into rows.
    for child in children {
        collect_tracks(child, depth + 1, tracks)?;
    }
    Ok(())
}

fn collect_clips(children: &[Value], depth: usize) -> Result<Vec<OtioClipIn>, OtioError> {
    let mut clips = Vec::new();
    let mut cursor = RationalTime::ZERO;
    for child in children {
        let schema = child
            .get("OTIO_SCHEMA")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if schema.starts_with("Gap.") {
            if let Some(range) = child.get("source_range") {
                cursor = cursor
                    .checked_add(read_time(range.get("duration"))?)
                    .map_err(|_| OtioError::BadRange)?;
            }
            continue;
        }
        if schema.starts_with("Track.") || schema.starts_with("Stack.") {
            if depth >= MAX_IMPORT_DEPTH {
                return Err(OtioError::TooDeep);
            }
            for nested in collect_clips(
                child
                    .get("children")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                depth + 1,
            )? {
                clips.push(OtioClipIn {
                    start: cursor
                        .checked_add(nested.start)
                        .map_err(|_| OtioError::BadRange)?,
                    ..nested
                });
            }
            continue;
        }
        if !schema.starts_with("Clip.") {
            continue;
        }
        let range = child.get("source_range").ok_or(OtioError::BadRange)?;
        let source_duration = read_time(range.get("duration"))?;
        if source_duration.is_negative() {
            return Err(OtioError::BadRange);
        }
        // A clip this product wrote states its timeline duration when the two
        // differ, because OTIO's own range describes the source it reads.
        let duration = read_or_timeline_duration(child.get("metadata")).unwrap_or(source_duration);
        let source_start = match range.get("start_time") {
            Some(time) => read_time(Some(time))?,
            None => RationalTime::ZERO,
        };
        let reference = child.get("media_reference").cloned().unwrap_or(Value::Null);
        let reference_schema = reference
            .get("OTIO_SCHEMA")
            .and_then(Value::as_str)
            .unwrap_or("MissingReference.1")
            .to_owned();
        let target = reference
            .get("target_url")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let name = child
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        clips.push(OtioClipIn {
            name,
            start: cursor,
            duration,
            source_duration,
            source_start,
            target,
            reference: reference_schema,
        });
        cursor = cursor
            .checked_add(duration)
            .map_err(|_| OtioError::BadRange)?;
    }
    Ok(clips)
}

/// The timeline duration this product records when a clip does not play its
/// source one-for-one, if the document carries it.
fn read_or_timeline_duration(metadata: Option<&Value>) -> Option<RationalTime> {
    let recorded = metadata?.get("or")?.get("timeline_duration")?;
    let numerator = recorded.get("numerator")?.as_i64()?;
    let denominator = recorded.get("denominator")?.as_u64()?;
    let denominator = u32::try_from(denominator).ok()?;
    RationalTime::new(numerator, denominator).ok()
}

/// Reads one `RationalTime.1` object, or the number of seconds it names.
fn read_time(value: Option<&Value>) -> Result<RationalTime, OtioError> {
    let value = value.ok_or(OtioError::BadTime)?;
    let units = value.get("value").and_then(Value::as_f64);
    let Some(units) = units else {
        return Err(OtioError::BadTime);
    };
    let rate = value
        .get("rate")
        .and_then(Value::as_f64)
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .ok_or(OtioError::BadTime)?;
    let seconds = units / rate;
    if !seconds.is_finite() {
        return Err(OtioError::BadTime);
    }
    // Microsecond resolution: finer than any frame rate OR accepts, and exact
    // enough that a round trip through a foreign editor does not move a cut.
    let micros = (seconds * 1_000_000.0).round();
    if micros.abs() > i64::MAX as f64 {
        return Err(OtioError::BadTime);
    }
    RationalTime::new(micros as i64, 1_000_000).map_err(|_| OtioError::BadTime)
}
