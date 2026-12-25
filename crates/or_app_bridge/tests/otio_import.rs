// An OpenTimelineIO file arriving through the window's own door.
//
// The CLI verb and this bridge method must mean the same thing: references are
// resolved before anything is added, a reference this host cannot find is named
// and its clip skipped, and what lands is the tracks and clips the file spells.

#![cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]

use or_app_bridge::api::project::{ProjectHostHandle, create_project};
use or_scratch::Scratch;
use serde_json::json;

struct Fixture {
    scratch: Scratch,
    handle: ProjectHostHandle,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("otio-import-{name}"));
        let path = scratch.join("import.orproj");
        let handle = create_project(path.display().to_string(), "Import".to_owned())
            .expect("a project opens");
        Self { scratch, handle }
    }

    /// A one-track timeline whose clip points at `target`.
    ///
    /// Written out by hand rather than exported, because the file under test is
    /// one another editor wrote; an export of ours would only prove we can read
    /// our own writing.
    fn write_timeline(&self, target: &str, clips: usize) -> String {
        let mut children = Vec::new();
        for index in 0..clips {
            children.push(json!({
                "OTIO_SCHEMA": "Clip.2",
                "name": format!("still-{index}"),
                "source_range": {
                    "OTIO_SCHEMA": "TimeRange.1",
                    "start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 30.0, "value": 0.0 },
                    "duration": { "OTIO_SCHEMA": "RationalTime.1", "rate": 30.0, "value": 30.0 },
                },
                "media_reference": {
                    "OTIO_SCHEMA": "ExternalReference.1",
                    "target_url": target,
                },
            }));
            if index + 1 < clips {
                children.push(json!({
                    "OTIO_SCHEMA": "Gap.1",
                    "source_range": {
                        "OTIO_SCHEMA": "TimeRange.1",
                        "start_time": { "OTIO_SCHEMA": "RationalTime.1", "rate": 30.0, "value": 0.0 },
                        "duration": { "OTIO_SCHEMA": "RationalTime.1", "rate": 30.0, "value": 15.0 },
                    },
                }));
            }
        }
        let document = json!({
            "OTIO_SCHEMA": "Timeline.1",
            "name": "Imported",
            "tracks": {
                "OTIO_SCHEMA": "Stack.1",
                "children": [{
                    "OTIO_SCHEMA": "Track.1",
                    "name": "V1",
                    "kind": "Video",
                    "children": children,
                }],
            },
        });
        let file = self.scratch.join("incoming.otio");
        std::fs::write(&file, serde_json::to_vec_pretty(&document).unwrap()).unwrap();
        file.display().to_string()
    }
}

fn fixture_uri(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../or_media/tests/fixtures")
        .join(name)
        .canonicalize()
        .expect("the fixture exists");
    format!("file://{}", path.display())
}

fn still_uri() -> String {
    fixture_uri("tiny_still.png")
}

#[test]
fn a_clip_that_cannot_play_on_its_track_is_named_and_no_empty_track_is_built() {
    // A timeline can name a sound file on a Video track. The media exists, so it
    // is imported; the clip cannot play there, so it is named instead of being
    // inserted somewhere it would contradict the track it was given — and the
    // track itself is not created just to hold a clip that never lands.
    let fixture = Fixture::new("mismatched");
    let wav = fixture_uri("tiny.wav");
    let file = fixture.write_timeline(&wav, 1);

    let imported = fixture
        .handle
        .import_otio(file)
        .expect("the import completes");

    assert_eq!(imported.tracks, 0);
    assert_eq!(imported.clips, 0);
    assert_eq!(imported.skipped, 1);
    assert_eq!(imported.mismatched, vec![wav.clone()]);

    let tracks = fixture
        .handle
        .list_timeline_tracks()
        .expect("the timeline reads");
    assert!(tracks.items.is_empty(), "no empty track was created");

    let media = fixture
        .handle
        .list_media_page(0, 50, None)
        .expect("the library reads");
    assert_eq!(
        media.total_count, 1,
        "the file the timeline names is still imported"
    );
}

#[test]
fn a_timeline_is_imported_with_the_media_it_names() {
    let fixture = Fixture::new("resolved");
    let file = fixture.write_timeline(&still_uri(), 2);

    let imported = fixture
        .handle
        .import_otio(file)
        .expect("the timeline imports");

    assert_eq!(imported.tracks, 1);
    assert_eq!(
        imported.clips, 2,
        "both clips point at one file and both land"
    );
    assert_eq!(imported.skipped, 0);
    assert!(imported.unresolved.is_empty());
    assert!(imported.mismatched.is_empty());

    let tracks = fixture
        .handle
        .list_timeline_tracks()
        .expect("the timeline reads");
    assert_eq!(tracks.items.len(), 1);
    assert_eq!(
        tracks.items[0].kind,
        or_app_bridge::api::views::TimelineTrackKindView::Video
    );
    assert_eq!(tracks.items[0].clip_count, 2);

    let media = fixture
        .handle
        .list_media_page(0, 50, None)
        .expect("the library reads");
    assert_eq!(
        media.total_count, 1,
        "one file named twice is one library item"
    );

    let clips = fixture
        .handle
        .list_timeline_clips(tracks.items[0].track_id.clone(), 0, 50)
        .expect("the clips read");
    assert_eq!(clips.items.len(), 2);
    assert_eq!(
        clips.items[0].timeline_start,
        or_app_bridge::api::views::RationalTimeView {
            numerator: 0,
            denominator: 1,
        },
        "the first clip starts where the file places it"
    );
    // One second of picture, half a second of hole, then the second clip.
    assert_eq!(
        clips.items[1].timeline_start,
        or_app_bridge::api::views::RationalTimeView {
            numerator: 3,
            denominator: 2,
        },
        "the gap stays a hole between the two clips"
    );
}

#[test]
fn a_reference_this_host_cannot_find_is_named_and_skipped() {
    let fixture = Fixture::new("unresolved");
    let file = fixture.write_timeline("file:///nowhere/absent-reel.mov", 1);

    let imported = fixture
        .handle
        .import_otio(file)
        .expect("a missing file does not fail the import");

    assert_eq!(
        imported.tracks, 0,
        "a track whose only clip cannot be placed is not created empty"
    );
    assert_eq!(imported.clips, 0);
    assert_eq!(imported.skipped, 1);
    assert_eq!(
        imported.unresolved,
        vec!["file:///nowhere/absent-reel.mov".to_owned()]
    );

    let media = fixture
        .handle
        .list_media_page(0, 50, None)
        .expect("the library reads");
    assert_eq!(media.total_count, 0, "nothing was invented as media");
}

#[test]
fn a_file_that_is_not_json_is_refused_by_the_import_door() {
    let fixture = Fixture::new("broken");
    let file = fixture.scratch.join("broken.otio");
    std::fs::write(&file, b"this is not a timeline").unwrap();

    let error = fixture
        .handle
        .import_otio(file.display().to_string())
        .expect_err("broken text is refused");
    assert_ne!(error.code, "OTIO_FILE_UNREADABLE");
}

#[test]
fn a_path_that_does_not_exist_is_refused_before_anything_is_added() {
    let fixture = Fixture::new("absent");
    let error = fixture
        .handle
        .import_otio("/nowhere/absent.otio".to_owned())
        .expect_err("an absent path is refused");
    assert_eq!(error.code, "OTIO_FILE_UNREADABLE");

    let tracks = fixture
        .handle
        .list_timeline_tracks()
        .expect("the timeline reads");
    assert!(tracks.items.is_empty(), "nothing was added");
}
