//! What a large project costs to open, and what a clip page costs on top of it.
//!
//! A timeline panel opens a project and then reads pages of clips from it. Both numbers were
//! assumed, and the first measurement of them was taken with a DEBUG binary and read as a
//! defect: 126 ms to open a 4.3 MB project with 2000 clips, against 15 ms in release. The debug
//! build is nine times slower because the codec is a serde derive over a deeply nested document,
//! and reporting that as a product problem would have sent somebody optimising something that
//! was already fine.
//!
//! The project is built through the PUBLIC commands, which is what a caller does and what costs
//! minutes at this size -- that is why the lane is `#[ignore]`. The two numbers it reports are
//! the ones a panel feels.

use std::time::Instant;

use or_core::{
    ClipContent, ClipId, ClipSettings, CommandEnvelope, ProjectDocument, ProjectSession,
    RationalTime, TextFormatting, TrackId, TrackKind, VisualSettings,
};

const CLIPS: usize = 2_000;

/// A track holding `CLIPS` text clips, each a quarter second long and back to back.
///
/// Text rather than media: a media clip needs a media item with probed metadata, whose
/// constructors are crate-private, and this lane is about the DOCUMENT's size rather than about
/// what a clip draws.
fn big_session() -> ProjectSession {
    let mut session = ProjectSession::open(ProjectDocument::new("Open cost"));
    let track = TrackId::generate();
    session
        .execute_command(CommandEnvelope::add_timeline_track(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            track,
            TrackKind::Text,
        ))
        .expect("a track");
    for index in 0..CLIPS {
        session
            .execute_command(CommandEnvelope::insert_timeline_clip_content(
                session.project_id(),
                session.project_instance_id(),
                session.project_revision(),
                ClipId::generate(),
                track,
                RationalTime::new(index as i64, 4).expect("a start"),
                RationalTime::new(1, 4).expect("a duration"),
                ClipContent::Text {
                    text: format!("clip {index}"),
                    formatting: TextFormatting::DEFAULT,
                },
                ClipSettings::Visual(VisualSettings::default()),
            ))
            .expect("a clip");
    }
    session
}

fn median(mut samples: Vec<f64>) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|left, right| left.partial_cmp(right).expect("no NaN"));
    samples[samples.len() / 2]
}

#[test]
#[ignore = "measurement; run with --ignored --nocapture against a RELEASE build"]
fn a_two_thousand_clip_project_opens_in_what_it_opens_in() {
    let session = big_session();
    let encoded = or_core::encode_project(session.project()).expect("the document encodes");
    let track_id = session.project().timeline().tracks()[0].id();

    let mut decode = Vec::new();
    let mut page = Vec::new();
    for _ in 0..5 {
        let started = Instant::now();
        let document = or_core::decode_project(&encoded).expect("the document decodes");
        decode.push(started.elapsed().as_secs_f64() * 1_000.0);
        let reopened = ProjectSession::open(document);
        let started = Instant::now();
        // The same query a panel sends, through the same door.
        let answered = reopened
            .execute_query(or_core::QueryEnvelope::timeline_clips_v2(
                reopened.project_id(),
                reopened.project_instance_id(),
                track_id,
                0,
                100,
            ))
            .expect("the first page answers")
            .timeline_clip_page_v2
            .expect("the answer carries a page");
        page.push(started.elapsed().as_secs_f64() * 1_000.0);
        assert_eq!(answered.items.len(), 100);
        assert_eq!(answered.total_count, CLIPS);
    }
    println!(
        "OR_PROJECT_OPEN clips={CLIPS} bytes={} decode={:.2}ms page={:.2}ms",
        encoded.len(),
        median(decode),
        median(page)
    );
}
