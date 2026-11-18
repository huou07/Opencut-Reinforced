//! The generated bindings must keep opting out of the SAFETY-comment lint.
//!
//! `flutter_rust_bridge_codegen generate` rewrites `frb_generated.rs` whole, which
//! wipes the `#![allow(clippy::undocumented_unsafe_blocks)]` header that lets the
//! generator's own `unsafe` blocks through. That happened once in this mission: the
//! regeneration was correct, every gate was run, and the only symptom was a hundred
//! clippy errors in a file nobody may edit.
//!
//! A comment cannot hold that down, so this lane does: the header is a fact about a
//! generated file, and a fact about a file is testable.

/// The header the crate needs after every regeneration.
const REQUIRED_EXEMPTION: &str = "#![allow(clippy::undocumented_unsafe_blocks)]";

fn generated_source() -> (std::path::PathBuf, String) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/frb_generated.rs");
    let source = std::fs::read_to_string(&path).expect("the generated bindings must exist");
    (path, source)
}

#[test]
fn the_generated_bindings_still_exempt_themselves() {
    let (path, source) = generated_source();
    assert!(
        source.contains(REQUIRED_EXEMPTION),
        "{} lost its `{REQUIRED_EXEMPTION}` header. That header is wiped by \
         `flutter_rust_bridge_codegen generate`, so if the bindings were just \
         regenerated, put it back: without it `cargo clippy -- -D warnings` reports \
         every `unsafe` block in the generated file as missing a SAFETY comment.",
        path.display()
    );
}

/// The header has to be an inner attribute before any item to take effect.
///
/// A copy placed after the first item compiles and does nothing, which is worse than
/// a missing one: it looks like the exemption is in place.
#[test]
fn the_exemption_is_an_inner_attribute_before_any_item() {
    let (_, source) = generated_source();
    let Some(index) = source.find(REQUIRED_EXEMPTION) else {
        // The lane above reports a missing header; failing twice for one cause
        // would be noise.
        return;
    };
    let before = &source[..index];
    for item in ["\npub fn ", "\nfn ", "\nstruct ", "\nimpl "] {
        assert!(
            !before.contains(item),
            "the exemption must precede every item, or it attaches to that item \
             instead of to the file"
        );
    }
}
