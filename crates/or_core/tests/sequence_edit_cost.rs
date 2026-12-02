//! What one edit inside a shot costs, against the same edit on the root timeline.
//!
//! A scoped command swaps the held sequence's timeline into the root slot, runs the ordinary
//! dispatch table, swaps it back, and then re-validates the WHOLE registry — every held
//! sequence's timeline, every held sequence walked from itself for compound cycles. That is the
//! price of refusing a state the encoder would reject, and nobody had measured it. A drill-in is
//! how a person edits a nested shot, so this number is what they feel per keystroke.
//!
//! The comparison is the point: the root edit is the same verb on the same project, so the
//! difference is the scoping machinery rather than the command.

use std::time::Instant;

use or_core::{
    ClipContent, ClipId, ClipSettings, CommandEnvelope, ProjectDocument, ProjectSession,
    RationalRate, RationalTime, SequenceCanvas, SequenceId, TextFormatting, TrackId, TrackKind,
    VisualSettings,
};

/// The project every measurement runs against: one video track with a clip, and one shot whose
/// timeline holds a clip of its own.
fn project() -> (ProjectSession, TrackId, SequenceId) {
    let mut session = ProjectSession::open(ProjectDocument::new("Sequence edit cost"));
    // A text clip may not sit on a video track -- the pair rule refuses it with
    // `TimelineClipKindIncompatible` -- so the root half of the comparison needs a TEXT track,
    // which is what the drill-in's own "Add a title" door creates.
    let root_track = TrackId::generate();
    session
        .execute_command(CommandEnvelope::add_timeline_track(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            root_track,
            TrackKind::Text,
        ))
        .expect("a text track");
    let sequence = SequenceId::generate();
    session
        .execute_command(CommandEnvelope::create_timeline_sequence(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            sequence,
            "Shot".to_owned(),
            RationalRate::new(30, 1).expect("a rate"),
            SequenceCanvas::new(1280, 720).expect("a canvas"),
        ))
        .expect("a shot");
    (session, root_track, sequence)
}

fn text_clip() -> (ClipContent, ClipSettings) {
    (
        ClipContent::Text {
            text: "one".to_owned(),
            formatting: TextFormatting::DEFAULT,
        },
        ClipSettings::Visual(VisualSettings::default()),
    )
}

fn insert_graph(session: &mut ProjectSession, track: TrackId, start: i64) -> ClipId {
    let clip = ClipId::generate();
    let (content, settings) = text_clip();
    let mutation = CommandEnvelope::insert_timeline_clip_content(
        session.project_id(),
        session.project_instance_id(),
        session.project_revision(),
        clip,
        track,
        RationalTime::new(start, 1).expect("a time"),
        RationalTime::new(1, 1).expect("a time"),
        content,
        settings,
    );
    session.execute_command(mutation).expect("a clip");
    clip
}

fn insert_inner(session: &mut ProjectSession, sequence: SequenceId, start: i64) -> ClipId {
    let clip = ClipId::generate();
    let (content, settings) = text_clip();
    let inner = serde_json::json!({
        "clip_id": clip,
        "track_id": inner_track(session, sequence),
        "timeline_start": { "numerator": start, "denominator": 1 },
        "timeline_duration": { "numerator": 1, "denominator": 1 },
        "content": serde_json::to_value(&content).expect("content serialises"),
        "settings": serde_json::to_value(&settings).expect("settings serialise"),
    });
    let envelope = scoped(session, sequence, "timeline.clip.insert_content", 1, inner);
    session.execute_command(envelope).expect("an inner clip");
    clip
}

fn inner_track(session: &mut ProjectSession, sequence: SequenceId) -> TrackId {
    let track = TrackId::generate();
    let envelope = scoped(
        session,
        sequence,
        "timeline.track.add",
        2,
        serde_json::json!({ "track_id": track, "kind": "text" }),
    );
    session.execute_command(envelope).expect("an inner track");
    track
}

/// A command envelope the way the engine's own tests build one.
///
/// `ProjectSession::execute_command` takes the struct, and there is no `run_sequence_command`
/// constructor: a scoped call is an ordinary envelope whose `command_id` is
/// `timeline.sequences.command` and whose arguments carry the inner call. Spell it once here.
fn envelope(
    session: &ProjectSession,
    command_id: &str,
    schema_version: u64,
    arguments: serde_json::Value,
) -> CommandEnvelope {
    CommandEnvelope {
        command_id: command_id.to_owned(),
        schema_version,
        project_id: session.project_id(),
        project_instance_id: session.project_instance_id(),
        expected_project_revision: session.project_revision(),
        arguments,
    }
}

fn scoped(
    session: &ProjectSession,
    sequence: SequenceId,
    inner_id: &str,
    inner_version: u64,
    inner: serde_json::Value,
) -> CommandEnvelope {
    envelope(
        session,
        "timeline.sequences.command",
        1,
        serde_json::json!({
            "sequence_id": sequence,
            "command": {
                "command_id": inner_id,
                "schema_version": inner_version,
                "arguments": inner,
            },
        }),
    )
}

/// The median of `samples`, which is what a person feels rather than the mean of one outlier.
fn median(mut samples: Vec<f64>) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|left, right| left.partial_cmp(right).expect("no NaN"));
    samples[samples.len() / 2]
}

#[test]
#[ignore = "measurement; run with --ignored --nocapture"]
fn an_edit_inside_a_shot_costs_what_an_edit_on_the_root_costs() {
    const ROUNDS: usize = 40;
    let (mut session, root_track, sequence) = project();
    // `timeline.clip.update` keeps the clip id, so one insert per level is enough for every
    // round.
    let root_clip = insert_graph(&mut session, root_track, 0);
    let inner_clip = insert_inner(&mut session, sequence, 0);

    let mut root_samples = Vec::with_capacity(ROUNDS);
    let mut scoped_samples = Vec::with_capacity(ROUNDS);

    for round in 0..ROUNDS {
        let text = format!("root {round}");
        let started = Instant::now();
        // `timeline.clip.update` is the verb a text retype goes through, and it takes the whole
        // content plus a duration — the same shape on both levels, which is what makes the two
        // numbers comparable.
        let (_, settings) = text_clip();
        let root_inner = serde_json::json!({
            "clip_id": root_clip,
            "timeline_duration": { "numerator": 1, "denominator": 1 },
            "content": serde_json::to_value(&ClipContent::Text {
                text: text.clone(),
                formatting: TextFormatting::DEFAULT,
            })
            .expect("content serialises"),
            "settings": serde_json::to_value(&settings).expect("settings serialise"),
        });

        let envelope = envelope(&session, "timeline.clip.update", 1, root_inner);
        session.execute_command(envelope).expect("a root edit");
        root_samples.push(started.elapsed().as_secs_f64() * 1_000.0);

        let started = Instant::now();
        let (_, inner_settings) = text_clip();
        let inner = serde_json::json!({
            "clip_id": inner_clip,
            "timeline_duration": { "numerator": 1, "denominator": 1 },
            "content": serde_json::to_value(&ClipContent::Text {
                text,
                formatting: TextFormatting::DEFAULT,
            })
            .expect("content serialises"),
            "settings": serde_json::to_value(&inner_settings).expect("settings serialise"),
        });
        let envelope = scoped(&session, sequence, "timeline.clip.update", 1, inner);
        session.execute_command(envelope).expect("a scoped edit");
        scoped_samples.push(started.elapsed().as_secs_f64() * 1_000.0);
    }

    let root = median(root_samples);
    let scoped = median(scoped_samples);
    println!(
        "OR_SEQUENCE_EDIT_COST root={root:.3}ms scoped={scoped:.3}ms delta={:.3}ms ratio={:.2}",
        scoped - root,
        scoped / root.max(f64::EPSILON)
    );
}
