// The held-shader library: adding, editing and removing one.

use super::super::*;
use super::support::*;
use super::*;
use serde_json::json;
use std::str::FromStr;

const SHADER_A: &str = "99999999-9999-4999-8999-999999999999";
const SHADER_B: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

const FADE: &str = "@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n";

fn add_shader(
    session: &mut ProjectSession,
    shader_id: &str,
    name: &str,
    source: &str,
) -> Result<CommandResult, OperationError> {
    execute(
        session,
        "shader.add",
        json!({ "shader_id": shader_id, "name": name, "source": source }),
    )
}

fn remove_shader(
    session: &mut ProjectSession,
    shader_id: &str,
) -> Result<CommandResult, OperationError> {
    execute(session, "shader.remove", json!({ "shader_id": shader_id }))
}

#[test]
fn a_created_shader_is_held_with_its_name_and_source() {
    let mut session = session_with_state("shader-add", 0);
    let before = session.project_revision();
    let result = add_shader(&mut session, SHADER_A, "  Warm fade  ", FADE).unwrap();
    assert!(result.changed);
    assert_eq!(session.project_revision(), before.checked_next().unwrap());
    let shaders = session.project().shaders();
    assert_eq!(shaders.len(), 1);
    assert_eq!(shaders[0].name(), "Warm fade", "the name is trimmed");
    assert_eq!(shaders[0].source(), FADE);
}

#[test]
fn a_shader_refuses_a_name_or_source_it_cannot_hold() {
    let mut session = session_with_state("shader-bounds", 0);
    let blank_name = add_shader(&mut session, SHADER_A, "   ", FADE).unwrap_err();
    assert_eq!(blank_name.code, OperationErrorCode::InvalidArguments);
    let long_name = add_shader(&mut session, SHADER_A, &"a".repeat(201), FADE).unwrap_err();
    assert_eq!(long_name.code, OperationErrorCode::InvalidArguments);
    let blank_source = add_shader(&mut session, SHADER_A, "Fade", "   ").unwrap_err();
    assert_eq!(blank_source.code, OperationErrorCode::InvalidArguments);
    assert!(session.project().shaders().is_empty());
}

#[test]
fn adding_editing_and_removing_a_shader_is_one_undo_step_each() {
    let mut session = session_with_state("shader-undo", 0);
    add_shader(&mut session, SHADER_A, "Fade", FADE).unwrap();
    let edited = format!("{FADE}// a second line\n");
    execute(
        &mut session,
        "shader.update",
        json!({ "shader_id": SHADER_A, "name": "Fade", "source": edited }),
    )
    .unwrap();
    assert_eq!(session.project().shaders()[0].source(), edited);

    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(
        session.project().shaders()[0].source(),
        FADE,
        "undo restores the source, not only the name"
    );
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert!(session.project().shaders().is_empty());

    execute(&mut session, "history.redo", json!({})).unwrap();
    execute(&mut session, "history.redo", json!({})).unwrap();
    assert_eq!(session.project().shaders()[0].source(), edited);

    remove_shader(&mut session, SHADER_A).unwrap();
    assert!(session.project().shaders().is_empty());
    execute(&mut session, "history.undo", json!({})).unwrap();
    assert_eq!(session.project().shaders()[0].source(), edited);
}

#[test]
fn a_shader_no_one_holds_cannot_be_edited_or_removed() {
    let mut session = session_with_state("shader-missing", 0);
    let missing_edit = execute(
        &mut session,
        "shader.update",
        json!({ "shader_id": SHADER_B, "name": "Fade", "source": FADE }),
    )
    .unwrap_err();
    assert_eq!(missing_edit.code, OperationErrorCode::ShaderNotFound);
    let missing_remove = remove_shader(&mut session, SHADER_B).unwrap_err();
    assert_eq!(missing_remove.code, OperationErrorCode::ShaderNotFound);
}

#[test]
fn a_shader_a_layer_still_draws_cannot_be_removed() {
    let mut session = session_with_state("shader-in-use", 0);
    add_shader(&mut session, SHADER_A, "Fade", FADE).unwrap();
    let track = session
        .execute_command(CommandEnvelope::add_timeline_track(
            session.project_id(),
            session.project_instance_id(),
            session.project_revision(),
            TrackId::from_str(TRACK_A).unwrap(),
            TrackKind::Text,
        ))
        .expect("a text track");
    assert!(track.changed);
    // A layer naming the shader is created through the same command a person's edit
    // uses, so this lane cannot pass on a model the product never builds.
    let settings = VisualSettings {
        shader: Some(crate::ShaderReference {
            name: "Fade".to_owned(),
            amount_basis_points: 5_000,
            parameters: Vec::new(),
        }),
        ..VisualSettings::default()
    };
    let inserted = session.execute_command(CommandEnvelope::insert_timeline_clip_content(
        session.project_id(),
        session.project_instance_id(),
        session.project_revision(),
        ClipId::from_str(CLIP_A).unwrap(),
        TrackId::from_str(TRACK_A).unwrap(),
        RationalTime::new(0, 1).unwrap(),
        RationalTime::new(2, 1).unwrap(),
        ClipContent::Text {
            text: "Title".to_owned(),
            formatting: TextFormatting::default(),
        },
        ClipSettings::Visual(settings),
    ));
    inserted.expect("a title naming a held shader is inserted");
    let refused = remove_shader(&mut session, SHADER_A).unwrap_err();
    assert_eq!(refused.code, OperationErrorCode::ShaderInUse);
    assert_eq!(session.project().shaders().len(), 1);
}

#[test]
fn a_duplicated_shader_id_is_refused_rather_than_overwritten() {
    let mut session = session_with_state("shader-duplicate", 0);
    add_shader(&mut session, SHADER_A, "Fade", FADE).unwrap();
    let again = add_shader(&mut session, SHADER_A, "Another", FADE).unwrap_err();
    assert_eq!(again.code, OperationErrorCode::InvalidArguments);
    assert_eq!(session.project().shaders()[0].name(), "Fade");
}
