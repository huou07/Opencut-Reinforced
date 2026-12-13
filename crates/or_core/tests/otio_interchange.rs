// OpenTimelineIO interchange, driven through the product's own command door.
//
// The export is checked against the shapes OTIO actually defines — a tape of
// contiguous children, a Gap where the project has one, an ExternalReference
// whose target is the media's own file URI — and the import is checked against
// what it reads back, because a round trip that only asserts "some JSON came
// out" proves nothing about whether a cut survives.

use or_core::{
    ClipId, ClipSettings, CommandEnvelope, OtioError, ProjectDocument, ProjectSession,
    TextFormatting, VisualSettings, export_otio, import_otio,
};
use serde_json::{Value, json};

const MEDIA_A: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const MEDIA_B: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

fn session(name: &str) -> ProjectSession {
    ProjectSession::open(ProjectDocument::new(name))
}

fn run(session: &mut ProjectSession, command_id: &str, arguments: Value) -> bool {
    run_at(session, command_id, 1, arguments)
}

fn run_at(
    session: &mut ProjectSession,
    command_id: &str,
    schema_version: u64,
    arguments: Value,
) -> bool {
    let envelope = CommandEnvelope {
        command_id: command_id.to_owned(),
        schema_version,
        project_id: session.project_id(),
        project_instance_id: session.project_instance_id(),
        expected_project_revision: session.project_revision(),
        arguments,
    };
    session.execute_command(envelope).unwrap().changed
}

fn rational(numerator: i64, denominator: u32) -> Value {
    json!({ "numerator": numerator, "denominator": denominator })
}

fn add_video_media(session: &mut ProjectSession, id: &str, uri: &str, seconds: i64) {
    let item = json!({
        "item": {
            "id": id,
            "source": { "kind": "local_file", "uri": uri },
            "metadata": {
                "format_names": ["mov", "mp4"],
                "duration": rational(seconds, 1),
                "file_size_bytes": 4_096,
                "streams": [{
                    "kind": "video",
                    "metadata": {
                        "index": 0,
                        "codec_name": "h264",
                        "width": 1280,
                        "height": 720,
                        "pixel_format": "yuv420p",
                        "average_frame_rate": rational(30, 1),
                        "duration": rational(seconds, 1),
                    },
                }],
            },
        },
    });
    assert!(run(session, "media.add", item), "the media item was added");
}

fn add_track(session: &mut ProjectSession, id: &str, kind: &str) -> bool {
    // A text track is schema 2: its insertion argument grew a kind after the
    // first spelling, and the door honours the version it is asked with.
    let schema_version: u64 = if kind == "text" { 2 } else { 1 };
    run_at(
        session,
        "timeline.track.add",
        schema_version,
        json!({ "track_id": id, "kind": kind }),
    )
}

fn add_audio_media(session: &mut ProjectSession, id: &str, uri: &str, seconds: i64) {
    let item = json!({
        "item": {
            "id": id,
            "source": { "kind": "local_file", "uri": uri },
            "metadata": {
                "format_names": ["wav"],
                "duration": rational(seconds, 1),
                "file_size_bytes": 4_096,
                "streams": [{
                    "kind": "audio",
                    "metadata": {
                        "index": 0,
                        "codec_name": "pcm_s16le",
                        "sample_rate": 48_000,
                        "channels": 2,
                        "channel_layout": "stereo",
                        "duration": rational(seconds, 1),
                    },
                }],
            },
        },
    });
    assert!(run(session, "media.add", item), "the audio item was added");
}

/// Each argument below is a field of one command, spelled out so a reader sees
/// the wire values an import test depends on; grouping them into a struct would
/// hide the four spans this lane is about.
#[allow(clippy::too_many_arguments)]
fn insert_media_clip(
    session: &mut ProjectSession,
    track: &str,
    media: &str,
    start: (i64, u32),
    duration: (i64, u32),
    source_start: (i64, u32),
    source_duration: (i64, u32),
    playback_rate: (u32, u32),
) {
    let settings = ClipSettings::Visual(VisualSettings::default());
    let inserted = run(
        session,
        "timeline.clip.insert_content",
        json!({
            "clip_id": ClipId::generate(),
            "track_id": track,
            "timeline_start": rational(start.0, start.1),
            "timeline_duration": rational(duration.0, duration.1),
            "content": {
                "type": "media",
                "media_id": media,
                "source_range": {
                    "start": rational(source_start.0, source_start.1),
                    "duration": rational(source_duration.0, source_duration.1),
                },
                "playback_rate": {
                    "numerator": playback_rate.0,
                    "denominator": playback_rate.1,
                },
            },
            "settings": serde_json::to_value(settings).unwrap(),
        }),
    );
    assert!(inserted, "the clip reached the timeline");
}

fn seeded() -> ProjectSession {
    let mut session = session("Interchange");
    add_video_media(&mut session, MEDIA_A, "file:///missing/a-reel.mov", 10);
    add_video_media(&mut session, MEDIA_B, "file:///missing/b-reel.mov", 8);
    assert!(add_track(
        &mut session,
        "11111111-1111-4111-8111-111111111111",
        "video"
    ));
    insert_media_clip(
        &mut session,
        "11111111-1111-4111-8111-111111111111",
        MEDIA_A,
        (0, 1),
        (2, 1),
        (1, 1),
        (2, 1),
        (1, 1),
    );
    // Placed five seconds in, so the tape needs a three-second hole to keep the
    // cut where the editor put it.
    insert_media_clip(
        &mut session,
        "11111111-1111-4111-8111-111111111111",
        MEDIA_B,
        (5, 1),
        (2, 1),
        (0, 1),
        (2, 1),
        (1, 1),
    );
    session
}

fn children(export: &Value) -> &Vec<Value> {
    export["tracks"]["children"][0]["children"]
        .as_array()
        .expect("a track has children")
}

#[test]
fn an_export_lays_the_cut_on_a_contiguous_tape() {
    let session = seeded();
    let export = export_otio(session.project());
    assert_eq!(export.clips, 2);
    assert_eq!(
        export.gaps, 1,
        "the hole between the two clips and nothing else"
    );
    assert!(
        export.is_complete(),
        "nothing in this project is unexportable"
    );

    let document: Value = serde_json::from_str(&export.json).expect("the export is JSON");
    assert_eq!(document["OTIO_SCHEMA"], "Timeline.1");
    assert_eq!(document["name"], "Interchange");
    let track = &document["tracks"]["children"][0];
    assert_eq!(track["OTIO_SCHEMA"], "Track.1");
    assert_eq!(track["kind"], "Video");
    assert_eq!(track["name"], "V1");

    let children = children(&document);
    assert_eq!(children.len(), 3);
    assert_eq!(children[0]["OTIO_SCHEMA"], "Clip.2");
    assert_eq!(
        children[0]["media_reference"]["target_url"],
        "file:///missing/a-reel.mov"
    );
    assert_eq!(
        children[0]["media_reference"]["OTIO_SCHEMA"],
        "ExternalReference.1"
    );
    // The source range says where inside the reel, not where on the timeline.
    assert_eq!(children[0]["source_range"]["start_time"]["value"], 30.0);
    assert_eq!(children[0]["source_range"]["duration"]["value"], 60.0);
    assert_eq!(children[1]["OTIO_SCHEMA"], "Gap.1");
    assert_eq!(children[1]["source_range"]["duration"]["value"], 90.0);
    assert_eq!(children[2]["OTIO_SCHEMA"], "Clip.2");
    assert_eq!(
        children[2]["media_reference"]["target_url"],
        "file:///missing/b-reel.mov"
    );
}

#[test]
fn a_round_trip_keeps_every_clip_where_it_was() {
    let session = seeded();
    let export = export_otio(session.project());
    let imported = import_otio(&export.json).expect("the export reads back");
    assert_eq!(imported.name, "Interchange");
    assert_eq!(imported.tracks.len(), 1);
    let track = &imported.tracks[0];
    assert_eq!(track.clips.len(), 2, "gaps are holes, not clips");
    assert_eq!(
        track.clips[0].start,
        or_core::RationalTime::new(0, 1).unwrap()
    );
    assert_eq!(
        track.clips[0].duration,
        or_core::RationalTime::new(2, 1).unwrap()
    );
    assert_eq!(
        track.clips[0].source_start,
        or_core::RationalTime::new(1, 1).unwrap()
    );
    assert_eq!(
        track.clips[0].target.as_deref(),
        Some("file:///missing/a-reel.mov")
    );
    assert_eq!(
        track.clips[1].start,
        or_core::RationalTime::new(5, 1).unwrap()
    );
    assert_eq!(
        track.clips[1].duration,
        or_core::RationalTime::new(2, 1).unwrap()
    );
}

#[test]
fn a_slow_clip_reports_the_span_it_reads_and_the_time_it_takes() {
    let mut session = session("Slow motion");
    add_video_media(&mut session, MEDIA_A, "file:///missing/slow.mov", 10);
    add_track(
        &mut session,
        "22222222-2222-4222-8222-222222222222",
        "video",
    );
    // Two seconds of source over one second of timeline: half speed.
    insert_media_clip(
        &mut session,
        "22222222-2222-4222-8222-222222222222",
        MEDIA_A,
        (0, 1),
        (1, 1),
        (0, 1),
        (2, 1),
        (2, 1),
    );
    let export = export_otio(session.project());
    let document: Value = serde_json::from_str(&export.json).unwrap();
    let clip = &children(&document)[0];
    // OTIO has no speed field, so the range must describe the SOURCE span.
    assert_eq!(clip["source_range"]["duration"]["value"], 60.0);
    // ...and the timeline duration is preserved where only OR looks.
    assert_eq!(
        clip["metadata"]["or"]["timeline_duration"],
        json!({ "numerator": 1, "denominator": 1 })
    );

    let imported = import_otio(&export.json).unwrap();
    let back = &imported.tracks[0].clips[0];
    assert_eq!(back.duration, or_core::RationalTime::new(1, 1).unwrap());
    assert_eq!(
        back.source_duration,
        or_core::RationalTime::new(2, 1).unwrap()
    );
}

#[test]
fn a_title_is_reported_rather_than_dropped_silently() {
    let mut session = session("Titles");
    add_video_media(&mut session, MEDIA_A, "file:///missing/a-reel.mov", 10);
    add_track(
        &mut session,
        "33333333-3333-4333-8333-333333333333",
        "video",
    );
    add_track(&mut session, "44444444-4444-4444-8444-444444444444", "text");
    insert_media_clip(
        &mut session,
        "33333333-3333-4333-8333-333333333333",
        MEDIA_A,
        (0, 1),
        (2, 1),
        (0, 1),
        (2, 1),
        (1, 1),
    );
    let inserted = run(
        &mut session,
        "timeline.clip.insert_content",
        json!({
            "clip_id": ClipId::generate(),
            "track_id": "44444444-4444-4444-8444-444444444444",
            "timeline_start": rational(1, 1),
            "timeline_duration": rational(2, 1),
            "content": {
                "type": "text",
                "text": "Opening title",
                "formatting": serde_json::to_value(TextFormatting::default()).unwrap(),
            },
            "settings": serde_json::to_value(ClipSettings::Visual(VisualSettings::default()))
                .unwrap(),
        }),
    );
    assert!(inserted, "the title reached the timeline");

    let export = export_otio(session.project());
    assert!(!export.is_complete());
    assert_eq!(export.skipped.len(), 1);
    assert_eq!(export.skipped[0].content, "text");
    assert_eq!(export.skipped[0].track, "V2");

    // The title's two seconds are still a hole on the tape, so the clips after it
    // would land where they were made.
    let document: Value = serde_json::from_str(&export.json).unwrap();
    let title_track = &document["tracks"]["children"][1];
    let children = title_track["children"].as_array().unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(children[0]["OTIO_SCHEMA"], "Gap.1");
    // One second before the title, then the title's own two seconds.
    assert_eq!(children[0]["source_range"]["duration"]["value"], 30.0);
    assert_eq!(children[1]["source_range"]["duration"]["value"], 60.0);
}

#[test]
fn a_document_from_another_editor_is_read() {
    // The shapes a pipeline actually hands over: a Timeline whose tracks are a
    // Stack of Tracks, clips with an ExternalReference, a Gap, and a clip whose
    // media reference is missing entirely.
    let document = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": "From elsewhere",
        "global_start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 86400.0 },
        "tracks": {
            "OTIO_SCHEMA": "Stack.1",
            "name": "tracks",
            "children": [{
                "OTIO_SCHEMA": "Track.1",
                "name": "B-roll",
                "kind": "Video",
                "children": [
                    { "OTIO_SCHEMA": "Gap.1", "source_range": {
                        "OTIO_SCHEMA": "TimeRange.1",
                        "start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 0.0 },
                        "duration": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 48.0 }
                    }},
                    { "OTIO_SCHEMA": "Clip.2", "name": "shot", "source_range": {
                        "OTIO_SCHEMA": "TimeRange.1",
                        "start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 24.0 },
                        "duration": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 72.0 }
                    }, "media_reference": {
                        "OTIO_SCHEMA": "ExternalReference.1",
                        "target_url": "file:///shots/shot.mov"
                    }},
                    { "OTIO_SCHEMA": "Clip.2", "name": "lost", "source_range": {
                        "OTIO_SCHEMA": "TimeRange.1",
                        "start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 0.0 },
                        "duration": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 24.0 }
                    }, "media_reference": { "OTIO_SCHEMA": "MissingReference.1" }}
                ]
            }, {
                "OTIO_SCHEMA": "Track.1",
                "name": "Mix",
                "kind": "Audio",
                "children": []
            }]
        }
    })
    .to_string();

    let imported = import_otio(&document).expect("the document reads");
    assert_eq!(imported.name, "From elsewhere");
    assert_eq!(imported.rate, 24.0);
    assert_eq!(imported.tracks.len(), 2);
    assert_eq!(imported.tracks[0].name, "B-roll");
    assert_eq!(imported.tracks[0].clips.len(), 2);
    let first = &imported.tracks[0].clips[0];
    assert_eq!(first.start, or_core::RationalTime::new(2, 1).unwrap());
    assert_eq!(first.duration, or_core::RationalTime::new(3, 1).unwrap());
    assert_eq!(
        first.source_start,
        or_core::RationalTime::new(1, 1).unwrap()
    );
    assert_eq!(first.target.as_deref(), Some("file:///shots/shot.mov"));
    let second = &imported.tracks[0].clips[1];
    assert_eq!(second.start, or_core::RationalTime::new(5, 1).unwrap());
    assert_eq!(second.target, None);
    assert_eq!(second.reference, "MissingReference.1");
    assert_eq!(imported.tracks[1].kind, or_core::TrackKind::Audio);
}

#[test]
fn a_document_it_cannot_read_is_refused_with_a_reason() {
    assert_eq!(import_otio("not json").unwrap_err(), OtioError::NotJson);
    assert_eq!(import_otio("{}").unwrap_err(), OtioError::NotATimeline);
    let no_rate = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": "broken",
        "tracks": { "OTIO_SCHEMA": "Stack.1", "children": [{
            "OTIO_SCHEMA": "Track.1", "kind": "Video", "name": "V1",
            "children": [{
                "OTIO_SCHEMA": "Clip.2",
                "source_range": {
                    "OTIO_SCHEMA": "TimeRange.1",
                    "start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 24.0, "value": 0.0 },
                    "duration": { "OTIO_SCHEMA": "RationalTime.1", "rate": 0.0, "value": 0.0 }
                },
                "media_reference": { "OTIO_SCHEMA": "MissingReference.1" }
            }]
        }]}
    })
    .to_string();
    assert_eq!(import_otio(&no_rate).unwrap_err(), OtioError::BadTime);
    assert_eq!(OtioError::NotJson.code(), "OTIO_NOT_JSON");
    assert!(!OtioError::BadRange.message().is_empty());
}

#[test]
fn the_media_on_a_track_keeps_its_own_order_and_kind() {
    let mut session = session("Two rows");
    add_video_media(&mut session, MEDIA_A, "file:///missing/a-reel.mov", 10);
    add_audio_media(
        &mut session,
        "77777777-7777-4777-8777-777777777777",
        "file:///missing/score.wav",
        10,
    );
    let video = "55555555-5555-4555-8555-555555555555";
    let audio = "66666666-6666-4666-8666-666666666666";
    add_track(&mut session, video, "video");
    add_track(&mut session, audio, "audio");
    insert_media_clip(
        &mut session,
        video,
        MEDIA_A,
        (0, 1),
        (2, 1),
        (0, 1),
        (2, 1),
        (1, 1),
    );
    let settings = ClipSettings::Audio(or_core::AudioSettings::default());
    let inserted = run(
        &mut session,
        "timeline.clip.insert_content",
        json!({
            "clip_id": ClipId::generate(),
            "track_id": audio,
            "timeline_start": rational(0, 1),
            "timeline_duration": rational(2, 1),
            "content": {
                "type": "media",
                "media_id": "77777777-7777-4777-8777-777777777777",
                "source_range": { "start": rational(0, 1), "duration": rational(2, 1) },
            },
            "settings": serde_json::to_value(settings).unwrap(),
        }),
    );
    assert!(inserted, "the audio clip reached its track");

    let export = export_otio(session.project());
    let document: Value = serde_json::from_str(&export.json).unwrap();
    let tracks = document["tracks"]["children"].as_array().unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0]["kind"], "Video");
    assert_eq!(tracks[1]["kind"], "Audio");
    assert_eq!(tracks[1]["name"], "A1");
    let imported = import_otio(&export.json).unwrap();
    assert_eq!(imported.tracks[0].kind, or_core::TrackKind::Video);
    assert_eq!(imported.tracks[1].kind, or_core::TrackKind::Audio);
}
