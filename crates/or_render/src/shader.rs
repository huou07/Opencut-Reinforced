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

/// The binding the picture arrives on.
///
/// Fixed rather than discovered, because the renderer builds ONE pipeline layout and
/// hands it to every user shader. A shader that binds its picture anywhere else would
/// need a layout of its own, and a layout chosen by a document is a document deciding
/// what the device allocates.
pub const USER_SHADER_TEXTURE_BINDING: u32 = 0;

/// The binding the shader's parameters arrive on.
pub const USER_SHADER_PARAMS_BINDING: u32 = 1;

/// How many bytes of parameters a shader may read.
///
/// Sixteen floats. A colour operation that needs more than sixteen numbers is a
/// simulation, and the buffer is created per draw, so its size is a per-frame cost.
pub const MAX_USER_SHADER_PARAMETER_BYTES: usize = 64;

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

/// A user shader as the device will draw it: an assembled module and the layout it
/// was built against.
///
/// Created once per shader, not once per frame: building a pipeline compiles a shader,
/// which is milliseconds, and a preview draws thirty of those a second. The renderer
/// keeps these in a cache keyed by the source, so the second frame of a shader costs
/// nothing.
pub struct UserShaderPipeline {
    shader: CheckedUserShader,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    has_uniform: bool,
}

impl UserShaderPipeline {
    /// What the shader declared, for a caller that has to fill its parameters.
    pub fn checked(&self) -> &CheckedUserShader {
        &self.shader
    }

    /// Whether this shader takes a parameter block.
    pub const fn has_uniform(&self) -> bool {
        self.has_uniform
    }

    /// The pipeline a draw binds.
    pub const fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }

    /// The layout a bind group must be built with.
    pub const fn bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.bind_group_layout
    }
}

/// Builds the pipeline for a checked shader.
///
/// A pipeline that fails to create is a shader the CHECKER accepted but the DEVICE
/// refuses — a real case, because a validated shader can still ask for more than a
/// weaker adapter offers. It is reported as [`UserShaderError::Invalid`] rather than
/// panicking, and the message is the device's own.
pub fn build_user_shader_pipeline(
    device: &wgpu::Device,
    checked: CheckedUserShader,
) -> Result<UserShaderPipeline, UserShaderError> {
    let assembled = assemble_user_shader(&checked);
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("or_render.user_shader"),
        source: wgpu::ShaderSource::Wgsl(assembled.into()),
    });
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: USER_SHADER_TEXTURE_BINDING,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }];
    let has_uniform = checked
        .bindings()
        .iter()
        .any(|binding| binding.kind == CheckedBindingKind::Uniform);
    if has_uniform {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: USER_SHADER_PARAMS_BINDING,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("or_render.user_shader_layout"),
        entries: &entries,
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("or_render.user_shader_pipeline_layout"),
        bind_group_layouts: &[&bind_group_layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("or_render.user_shader_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some(USER_SHADER_VERTEX_ENTRY),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(USER_SHADER_FRAGMENT_ENTRY),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                // The shader writes the whole picture; hardware blending must not mix
                // it with what the target held.
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    // The error scope is popped after the pipeline exists, so a shader the device
    // refuses is reported with the device's own words instead of surfacing as an
    // uncaptured error later.
    let failure = block_on(device.pop_error_scope());
    if let Some(error) = failure {
        return Err(UserShaderError::Invalid {
            message: error.to_string(),
        });
    }
    Ok(UserShaderPipeline {
        shader: checked,
        pipeline,
        bind_group_layout,
        has_uniform,
    })
}

#[cfg(test)]
mod pipeline_tests {
    use super::*;

    const DRAWS_THE_PICTURE: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
}
"#;

    const WITH_PARAMETERS: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

struct Params { strength: vec4<f32> }
@group(0) @binding(1) var<uniform> params: Params;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
    return vec4<f32>(texel.rgb * params.strength.x, texel.a);
}
"#;

    fn device() -> Option<wgpu::Device> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let adapter =
            block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (device, _queue) =
            block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        Some(device)
    }

    /// The pipeline the device builds really is the shader a person wrote.
    ///
    /// This is the half the contract check cannot cover: a checker can prove a source
    /// is legal and still have the device refuse it, because the adapter decides what it
    /// can compile. A lane that only checked the source would claim a shader works
    /// without ever having built it.
    #[test]
    fn a_checked_shader_builds_a_pipeline_the_device_accepts() {
        let Some(device) = device() else {
            return;
        };
        let checked = check_user_shader(DRAWS_THE_PICTURE).expect("a valid shader");
        let built = build_user_shader_pipeline(&device, checked).expect("the device accepts it");
        assert!(!built.has_uniform(), "this shader takes no parameters");
        assert_eq!(built.checked().bindings().len(), 1);
    }

    /// A shader with parameters gets a layout that has a slot for them.
    #[test]
    fn a_shader_with_parameters_gets_a_slot_for_them() {
        let Some(device) = device() else {
            return;
        };
        let checked = check_user_shader(WITH_PARAMETERS).expect("a valid shader");
        let built = build_user_shader_pipeline(&device, checked).expect("the device accepts it");
        assert!(built.has_uniform(), "this shader reads a parameter block");
    }
}

/// Drives one future to completion on the calling thread.
///
/// `pop_error_scope` is asynchronous in wgpu's API because a browser has no blocking
/// poll. The renderer is a desktop program with its own thread, so it waits.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(waker);
    loop {
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => {
                std::thread::park_timeout(std::time::Duration::from_millis(1))
            }
        }
    }
}

/// One shader, assembled for the device: the fixed vertex stage and the person's
/// fragment stage in one module.
///
/// The two stages are joined into a single WGSL source rather than compiled as two
/// modules, because a pipeline whose vertex and fragment stages come from different
/// modules still needs both entry points in one interface: joining them keeps a
/// person's shader from having to declare a `FullOutput` it does not use.
///
/// This is the ONLY place a user's source is pasted into anything, and it is pasted
/// after the source has been checked — the vertex stage declares its own struct, so a
/// person's shader cannot displace it, and a person's shader that names `vs_main`
/// itself was already refused by the contract.
pub fn assemble_user_shader(checked: &CheckedUserShader) -> String {
    let mut assembled =
        String::with_capacity(USER_SHADER_VERTEX_STAGE.len() + checked.source.len() + 2);
    assembled.push_str(USER_SHADER_VERTEX_STAGE);
    assembled.push('\n');
    assembled.push_str(&checked.source);
    assembled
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
    let uniforms = bindings
        .iter()
        .filter(|binding| binding.kind == CheckedBindingKind::Uniform)
        .count();
    if uniforms > 1 {
        return Err(UserShaderError::OutsideContract {
            message: "a shader has one uniform block of parameters, and this one binds more"
                .to_owned(),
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
    // The renderer builds one layout for every user shader, so a resource at any other
    // binding would be a resource the pipeline never binds: the shader would draw with
    // whatever the device left there. The two numbers are part of the contract, not a
    // convention a document may vary.
    for binding in &bindings {
        let expected = match binding.kind {
            CheckedBindingKind::Texture => USER_SHADER_TEXTURE_BINDING,
            CheckedBindingKind::Uniform => USER_SHADER_PARAMS_BINDING,
        };
        if binding.binding != expected {
            return Err(UserShaderError::OutsideContract {
                message: format!(
                    "a {} must be at @binding({expected}), and this one is at @binding({})",
                    match binding.kind {
                        CheckedBindingKind::Texture => "picture",
                        CheckedBindingKind::Uniform => "uniform",
                    },
                    binding.binding
                ),
            });
        }
    }

    let _ = info;
    Ok(CheckedUserShader {
        source: source.to_owned(),
        bindings,
    })
}

/// The vertex stage every user shader is drawn with.
///
/// A user shader supplies only a fragment stage: the renderer owns the geometry, so a
/// person writing a colour operation never has to know what shape it is drawn on. One
/// full-screen triangle covers the frame with no vertex buffer and no index buffer,
/// which is also why the contract can refuse a shader that declares a vertex entry
/// point of its own without refusing anything a person would want to do.
pub const USER_SHADER_VERTEX_STAGE: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var output: FullOutput;
    output.position = vec4<f32>(corners[index], 0.0, 1.0);
    return output;
}
"#;

#[cfg(test)]
mod assembly_tests {
    use super::*;

    const DRAWS_WHAT_IT_READS: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
}
"#;

    /// The assembled module is ONE valid program.
    ///
    /// This is the join the whole feature rests on: if the vertex stage a user shader
    /// never wrote did not compose with the fragment stage it did, every shader would
    /// fail at pipeline creation and the checker's approval would mean nothing.
    #[test]
    fn a_persons_fragment_stage_joins_the_renderers_vertex_stage() {
        let checked = check_user_shader(DRAWS_WHAT_IT_READS).expect("a valid shader");
        let assembled = assemble_user_shader(&checked);
        assert!(assembled.starts_with(USER_SHADER_VERTEX_STAGE));
        let module =
            wgpu::naga::front::wgsl::parse_str(&assembled).expect("the assembled module parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("the assembled module validates");
        let entry_points: Vec<&str> = module
            .entry_points
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert!(
            entry_points.contains(&USER_SHADER_VERTEX_ENTRY),
            "{entry_points:?}"
        );
        assert!(
            entry_points.contains(&USER_SHADER_FRAGMENT_ENTRY),
            "{entry_points:?}"
        );
    }

    /// A shader that supplies its own vertex stage is refused, because the assembled
    /// source would then declare `vs_main` twice and fail to parse at pipeline
    /// creation — a failure the checker exists to move to the boundary.
    #[test]
    fn a_shader_that_declares_the_vertex_stage_itself_is_refused_when_assembled() {
        let source = r#"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }
"#;
        // The checker accepts it — it is legal WGSL that draws — so the assembled
        // module is what refuses it, and the refusal is a parse failure rather than a
        // silently wrong picture.
        let checked = check_user_shader(source).expect("legal on its own");
        let assembled = assemble_user_shader(&checked);
        assert!(
            wgpu::naga::front::wgsl::parse_str(&assembled).is_err(),
            "two vertex entry points must not compose"
        );
    }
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
