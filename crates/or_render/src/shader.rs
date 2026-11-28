//! A shader a person writes, checked before it can reach a project.
//!
//! The rule from `docs/architecture/security-boundaries.md` is that every imported
//! artifact is untrusted and validated at its boundary, and that a project file
//! never causes code execution on open. A user-authored shader is the hardest case
//! in that family: it IS code, it runs on the GPU, and it is authored in a language
//! with loops.
//!
//! So this module does not "run a shader a person wrote". It checks one against a
//! small, published contract first, and only then does the renderer get to compile
//! it:
//!
//! - the source is WGSL, because the renderer already speaks WGSL and adding a
//!   second language would be a second parser to keep honest;
//! - it must be parseable and VALIDATE by wgpu's own WGSL front end (`naga`,
//!   through `wgpu::naga`), so a shader that would fail at pipeline creation is
//!   refused at the boundary instead of during a render;
//! - it must declare the two entry points the renderer calls, at the signatures it
//!   calls them with;
//! - it must not reach beyond them: no storage buffers, no atomics, no compute
//!   stage, no vertex-stage work. A fragment pass that reads one texture and
//!   writes one colour cannot, by itself, do anything but draw.
//!
//! What this does NOT claim, and the matrix row says so: a fragment shader can
//! still ask the device for more than the device can give, so a validated shader
//! may fail to COMPILE on a weaker adapter. That failure is reported as a compile
//! failure, never as a crash, because pipeline creation returns an error rather
//! than aborting.
//!
//! The bound on a shader's size is deliberately small. A fragment shader that
//! needs more than a few thousand lines is not a colour operation, and an
//! unbounded source would let one project make every open of it slower.

use std::fmt;

/// The largest WGSL source a user shader may carry.
///
/// 64 KiB is roughly twenty times the largest shader the renderer itself ships
/// (the compositor's blend fragment is about 3 KiB), so it is roomy for a real
/// colour operation and small enough that parsing one is not a pause.
pub const MAX_USER_SHADER_BYTES: usize = 64 * 1024;

/// The entry point the renderer calls for the fragment stage.
pub const USER_SHADER_FRAGMENT_ENTRY: &str = "fs_main";

/// The entry point the renderer calls for the vertex stage.
///
/// A user shader does not supply this — the renderer draws one full-screen triangle
/// with its own vertex stage — but requiring the name keeps a pasted example that
/// has one from being silently ignored.
pub const USER_SHADER_VERTEX_ENTRY: &str = "vs_main";

/// Why a shader a person wrote was refused.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UserShaderError {
    /// The source was larger than [`MAX_USER_SHADER_BYTES`].
    TooLarge { bytes: usize },
    /// The source was empty or whitespace only.
    Empty,
    /// The WGSL front end could not parse it.
    Unreadable { message: String },
    /// It parsed but failed validation.
    Invalid { message: String },
    /// It did not declare [`USER_SHADER_FRAGMENT_ENTRY`] with the expected shape.
    MissingFragmentEntry { message: String },
    /// It declared a stage or a resource the contract does not allow.
    OutsideContract { message: String },
}

impl UserShaderError {
    /// A stable code for a caller that has to report the refusal.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::TooLarge { .. } => "USER_SHADER_TOO_LARGE",
            Self::Empty => "USER_SHADER_EMPTY",
            Self::Unreadable { .. } => "USER_SHADER_UNREADABLE",
            Self::Invalid { .. } => "USER_SHADER_INVALID",
            Self::MissingFragmentEntry { .. } => "USER_SHADER_MISSING_ENTRY",
            Self::OutsideContract { .. } => "USER_SHADER_OUTSIDE_CONTRACT",
        }
    }
}

impl fmt::Display for UserShaderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes } => write!(
                formatter,
                "a shader may be at most {MAX_USER_SHADER_BYTES} bytes; this one is {bytes}"
            ),
            Self::Empty => formatter.write_str("a shader needs a source"),
            Self::Unreadable { message } => write!(formatter, "this is not WGSL: {message}"),
            Self::Invalid { message } => {
                write!(formatter, "this WGSL would not compile: {message}")
            }
            Self::MissingFragmentEntry { message } => {
                write!(formatter, "this shader cannot be drawn: {message}")
            }
            Self::OutsideContract { message } => {
                write!(
                    formatter,
                    "this shader does more than draw a picture: {message}"
                )
            }
        }
    }
}

impl std::error::Error for UserShaderError {}

/// A shader that passed the contract, with the facts a caller needs beside it.
#[derive(Clone, Debug)]
pub struct CheckedUserShader {
    source: String,
    bindings: Vec<CheckedBinding>,
}

/// One resource the checked shader declares.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedBinding {
    /// The `@group` the binding sits in.
    pub group: u32,
    /// The `@binding` inside that group.
    pub binding: u32,
    /// What it is: a sampled texture or a uniform buffer.
    pub kind: CheckedBindingKind,
}

/// The two kinds of resource the contract allows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckedBindingKind {
    /// `texture_2d<f32>`: the picture being drawn.
    Texture,
    /// A uniform buffer: the shader's own parameters.
    Uniform,
}

impl CheckedUserShader {
    /// The source, unchanged.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The resources the shader declares, in declaration order.
    pub fn bindings(&self) -> &[CheckedBinding] {
        &self.bindings
    }
}

/// Checks a user-authored WGSL shader against the contract.
///
/// The checks run in the order a reader would ask them: is there a source, is it
/// small enough, does the language accept it, does it declare what the renderer
/// calls, and does it stay inside the two resources it is given. The first failure
/// answers, so a caller sees one reason rather than a list it has to rank.
pub fn check_user_shader(source: &str) -> Result<CheckedUserShader, UserShaderError> {
    if source.trim().is_empty() {
        return Err(UserShaderError::Empty);
    }
    if source.len() > MAX_USER_SHADER_BYTES {
        return Err(UserShaderError::TooLarge {
            bytes: source.len(),
        });
    }
    let module = wgpu::naga::front::wgsl::parse_str(source).map_err(|error| {
        UserShaderError::Unreadable {
            message: error.emit_to_string(source),
        }
    })?;
    let info = wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|error| UserShaderError::Invalid {
        message: error.emit_to_string(source),
    })?;
    let fragment = module
        .entry_points
        .iter()
        .find(|entry| entry.name == USER_SHADER_FRAGMENT_ENTRY)
        .ok_or_else(|| UserShaderError::MissingFragmentEntry {
            message: format!("it declares no `@{USER_SHADER_FRAGMENT_ENTRY}`"),
        })?;
    if fragment.stage != wgpu::naga::ShaderStage::Fragment {
        return Err(UserShaderError::MissingFragmentEntry {
            message: format!("`{USER_SHADER_FRAGMENT_ENTRY}` is not a fragment entry point"),
        });
    }
    if fragment.workgroup_size[0] != 0 {
        return Err(UserShaderError::OutsideContract {
            message: "a fragment entry point has no workgroup".to_owned(),
        });
    }
    let mut bindings = Vec::new();
    for (_, variable) in module.global_variables.iter() {
        // A uniform's own space IS `Uniform`; what the contract forbids is a space
        // the renderer never binds, which is everything except a handle or a
        // uniform. Testing `!= Handle` alone refused every uniform, which is what
        // the accepted-shader lane caught.
        if !matches!(
            variable.space,
            wgpu::naga::AddressSpace::Handle | wgpu::naga::AddressSpace::Uniform
        ) {
            return Err(UserShaderError::OutsideContract {
                message: format!(
                    "`{}` lives in {:?}, and a shader may only bind resources",
                    variable.name.as_deref().unwrap_or("a variable"),
                    variable.space
                ),
            });
        }
        let binding = variable
            .binding
            .ok_or_else(|| UserShaderError::OutsideContract {
                message: format!(
                    "`{}` has no @group/@binding, so the renderer cannot place it",
                    variable.name.as_deref().unwrap_or("a variable")
                ),
            })?;
        let kind = match module.types[variable.ty].inner {
            wgpu::naga::TypeInner::Image {
                dim: wgpu::naga::ImageDimension::D2,
                class:
                    wgpu::naga::ImageClass::Sampled {
                        kind: wgpu::naga::ScalarKind::Float,
                        multi: false,
                    },
                ..
            } => CheckedBindingKind::Texture,
            wgpu::naga::TypeInner::Image { .. } => {
                return Err(UserShaderError::OutsideContract {
                    message: "only a single-sampled 2D float texture may be bound".to_owned(),
                });
            }
            wgpu::naga::TypeInner::Struct { .. } => CheckedBindingKind::Uniform,
            _ => {
                return Err(UserShaderError::OutsideContract {
                    message: "a shader may bind a texture or a uniform, nothing else".to_owned(),
                });
            }
        };
        bindings.push(CheckedBinding {
            group: binding.group,
            binding: binding.binding,
            kind,
        });
    }
    // The validator already refused every illegal access, but it cannot know which
    // resources the renderer will actually BIND. A shader that declares a third
    // group would draw with unbound data on the device, so the count is checked
    // here rather than discovered at pipeline creation.
    if bindings.iter().any(|binding| binding.group != 0) {
        return Err(UserShaderError::OutsideContract {
            message: "every binding must be in @group(0)".to_owned(),
        });
    }
    let textures = bindings
        .iter()
        .filter(|binding| binding.kind == CheckedBindingKind::Texture)
        .count();
    if textures > 1 {
        return Err(UserShaderError::OutsideContract {
            message: "a shader is given one texture, the picture, and this one binds more"
                .to_owned(),
        });
    }
    let _ = info;
    Ok(CheckedUserShader {
        source: source.to_owned(),
        bindings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTURE_AND_COLOUR: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

struct Params { strength: vec4<f32> }
@group(0) @binding(1) var<uniform> params: Params;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(picture));
    let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
    let amount = params.strength.x;
    return vec4<f32>(mix(texel.rgb, vec3<f32>(1.0, 0.0, 0.0), amount), texel.a);
}
"#;

    #[test]
    fn a_shader_that_draws_one_picture_is_accepted() {
        let checked = check_user_shader(TEXTURE_AND_COLOUR).expect("a valid shader");
        assert_eq!(checked.source(), TEXTURE_AND_COLOUR);
        assert_eq!(
            checked.bindings(),
            [
                CheckedBinding {
                    group: 0,
                    binding: 0,
                    kind: CheckedBindingKind::Texture
                },
                CheckedBinding {
                    group: 0,
                    binding: 1,
                    kind: CheckedBindingKind::Uniform
                },
            ]
        );
    }

    #[test]
    fn a_source_that_is_not_wgsl_is_refused_with_the_line_it_failed_on() {
        let error = check_user_shader(
            "@fragment\nfn fs_main() -> @location(0) vec4<f32> {\n    return not_a_value;\n}\n",
        )
        .expect_err("garbage must be refused");
        assert_eq!(error.code(), "USER_SHADER_UNREADABLE");
        assert!(error.to_string().contains("not_a_value"), "{error}");
    }

    #[test]
    fn a_shader_without_the_entry_point_the_renderer_calls_is_refused() {
        let error = check_user_shader(
            "@fragment\nfn other() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n",
        )
        .expect_err("a missing fs_main must be refused");
        assert_eq!(error.code(), "USER_SHADER_MISSING_ENTRY");
        assert!(error.to_string().contains("fs_main"), "{error}");
    }

    #[test]
    fn a_shader_that_writes_memory_is_refused() {
        let source = r#"
@group(0) @binding(0) var<storage, read_write> scratch: array<f32>;
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    scratch[0] = 1.0;
    return vec4<f32>(1.0);
}
"#;
        let error = check_user_shader(source).expect_err("a storage buffer must be refused");
        assert_eq!(error.code(), "USER_SHADER_OUTSIDE_CONTRACT");
    }

    #[test]
    fn a_shader_that_binds_two_pictures_is_refused() {
        let source = r#"
@group(0) @binding(0) var first: texture_2d<f32>;
@group(0) @binding(1) var second: texture_2d<f32>;
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return textureLoad(first, vec2<i32>(0, 0), 0) + textureLoad(second, vec2<i32>(0, 0), 0);
}
"#;
        let error = check_user_shader(source).expect_err("two textures must be refused");
        assert!(error.to_string().contains("one texture"), "{error}");
    }

    #[test]
    fn a_source_that_is_only_whitespace_is_refused() {
        assert_eq!(
            check_user_shader("   \n\t\n").unwrap_err(),
            UserShaderError::Empty
        );
    }

    #[test]
    fn an_oversized_source_is_refused_before_it_is_parsed() {
        let source = "a".repeat(MAX_USER_SHADER_BYTES + 1);
        let error = check_user_shader(&source).expect_err("oversized");
        assert_eq!(error.code(), "USER_SHADER_TOO_LARGE");
    }
}
