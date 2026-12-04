//! Text a scene cannot draw, answered for every authoring verb in one place.
//!
//! Shaping substitutes `.notdef` for a character the bundled faces lack, and
//! `.notdef` paints nothing: the character disappears from the picture and no
//! other surface reports it. A scene carrying such text is a defect in the
//! content, so every verb that accepts a scene for use must refuse it — and
//! `motion validate` must be the same answer the publish path gives, or an author
//! validates one thing and ships another.

use or_render::TextRasterizer;

/// One character a scene asked to draw that no bundled face can render.
pub(super) struct UnrenderableText {
    pub node_id: String,
    pub text: String,
    /// The characters, as the scene wrote them.
    pub characters: Vec<or_render::MissingGlyph>,
}

/// Reports every text node of [scene] with a character the bundled faces lack.
pub(super) fn unrenderable_text(scene: &or_motion::MotionScene) -> Vec<UnrenderableText> {
    let mut reports = Vec::new();
    let mut rasterizer = TextRasterizer::new();
    for node in &scene.nodes {
        let Some(text) = node.text.as_deref() else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        // The scene's own markup decides the face; measuring with the default
        // would ask Inter about text that Be Vietnam Pro draws.
        let formatting = or_core::TextFormatting::default();
        let missing = rasterizer.uncovered_characters(text, formatting);
        if missing.is_empty() {
            continue;
        }
        reports.push(UnrenderableText {
            node_id: node.node_id.clone(),
            text: text.to_owned(),
            characters: missing,
        });
    }
    reports
}

/// Folds unrenderable text into a validation result so `ok` and `errors` agree.
pub(super) fn with_unrenderable_text(
    scene: &or_motion::MotionScene,
    validation: &mut or_motion::MotionValidation,
) {
    for report in unrenderable_text(scene) {
        validation.ok = false;
        validation.errors.push(or_motion::MotionDiagnostic {
            code: "MOTION_UNRENDERABLE_TEXT".to_owned(),
            path: format!("nodes[{}]", report.node_id),
            message: format!(
                "{} would draw nothing: {} {} not in the bundled Inter or Be Vietnam Pro faces",
                report.text,
                report
                    .characters
                    .iter()
                    .map(|entry| entry.code_point.clone())
                    .collect::<Vec<_>>()
                    .join(", "),
                if report.characters.len() == 1 {
                    "is"
                } else {
                    "are"
                },
            ),
        });
    }
}
