//! The shared wgpu render spine for the runtime plane.
//!
//! Phase 7B established a platform-neutral preview-surface contract,
//! deterministic synthetic render-graph inputs, an offscreen wgpu target, and
//! an explicit CPU readback path. Phase 7F adds GPU composition of decoded
//! software video layers. Native adapters own viewer presentation; full-rate
//! frame bytes remain outside the Flutter boundary.

use or_core::{
    BlendMode, ChromaKey, ColourWheels, CornerPin, Crop, EffectReference, Lut, Mask, Opacity,
    ToneCurves, Transform, TransitionArrival, TransitionKind,
};
use or_runtime::{
    FrameAccess, FrameColorInfo, FrameDescriptor, FrameMemoryDomain, FramePixelFormat, FrameTiming,
    RenderSnapshot,
};
use std::{
    error::Error,
    fmt,
    sync::{Mutex, mpsc},
};
use wgpu::util::DeviceExt;

mod fast_jpeg;
mod scene3d;
mod scene3d_csg;
mod scene3d_geometry;
mod scene3d_import;
mod scene3d_review;
mod scene3d_types;
mod scene3d_usd;

pub use scene3d::{
    Scene3dFrameStats, Scene3dOptions, Scene3dTexture, inspect_scene3d_model,
    render_scene_json_with_options, render_scene_texture, scene3d_bounds, scene3d_last_frame_stats,
    scene3d_last_frame_timing_ms, scene3d_object_facts, scene3d_stats, validate_scene3d_manifest,
};
pub use scene3d_review::{FrameStats, compose_contact_sheet_png, frame_png_stats};

/// The exact upstream wgpu version used by this render foundation.
pub const WGPU_VERSION: &str = "25.0.2";

/// A validated 2D render extent.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RenderSize {
    width: u32,
    height: u32,
}

impl RenderSize {
    pub const fn new(width: u32, height: u32) -> Result<Self, RenderSizeError> {
        if width == 0 {
            return Err(RenderSizeError::ZeroWidth);
        }
        if height == 0 {
            return Err(RenderSizeError::ZeroHeight);
        }
        Ok(Self { width, height })
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub const fn pixel_count(self) -> u64 {
        self.width as u64 * self.height as u64
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenderSizeError {
    ZeroWidth,
    ZeroHeight,
}

impl fmt::Display for RenderSizeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ZeroWidth => "render width must be positive",
            Self::ZeroHeight => "render height must be positive",
        })
    }
}

impl Error for RenderSizeError {}

/// Formats supported by the first offscreen render target.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RenderFormat {
    Rgba8Unorm,
}

impl RenderFormat {
    const fn wgpu(self) -> wgpu::TextureFormat {
        match self {
            Self::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        }
    }
}

/// Opaque presentation identity supplied by the native viewer adapter.
///
/// This is deliberately an application-level identity, not a raw Metal,
/// DX12, Vulkan, or OS handle. Native interop belongs in a runtime adapter.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ViewerSurfaceHandle(u64);

impl ViewerSurfaceHandle {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// The presentation destination described by a preview surface.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PreviewSurfaceTarget {
    Offscreen,
    Viewer(ViewerSurfaceHandle),
}

/// A platform-neutral preview-surface abstraction.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PreviewSurface {
    size: RenderSize,
    format: RenderFormat,
    target: PreviewSurfaceTarget,
}

impl PreviewSurface {
    pub const fn offscreen(size: RenderSize, format: RenderFormat) -> Self {
        Self {
            size,
            format,
            target: PreviewSurfaceTarget::Offscreen,
        }
    }

    pub const fn viewer(
        handle: ViewerSurfaceHandle,
        size: RenderSize,
        format: RenderFormat,
    ) -> Self {
        Self {
            size,
            format,
            target: PreviewSurfaceTarget::Viewer(handle),
        }
    }

    pub const fn size(self) -> RenderSize {
        self.size
    }

    pub const fn format(self) -> RenderFormat {
        self.format
    }

    pub const fn target(self) -> PreviewSurfaceTarget {
        self.target
    }
}

/// The viewer-facing contract. It contains only a surface identity and its
/// presentation description; it has no frame byte buffer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ViewerSurfaceContract {
    surface: PreviewSurface,
    handle: ViewerSurfaceHandle,
}

impl ViewerSurfaceContract {
    pub const fn new(handle: ViewerSurfaceHandle, size: RenderSize, format: RenderFormat) -> Self {
        Self {
            surface: PreviewSurface::viewer(handle, size, format),
            handle,
        }
    }

    pub const fn handle(self) -> ViewerSurfaceHandle {
        self.handle
    }

    pub const fn surface(self) -> PreviewSurface {
        self.surface
    }
}

/// A deterministic RGBA color used by synthetic scenes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SyntheticColor([u8; 4]);

impl SyntheticColor {
    pub const BLACK: Self = Self([0, 0, 0, 255]);
    pub const GREEN: Self = Self([0, 255, 0, 255]);
    /// Nothing has been drawn yet.
    ///
    /// The background a matte pass starts from. Opaque black is what a
    /// delivery starts from — see [`Self::BLACK`] — and the two differ in what
    /// the frame says about a pixel no layer covered: absent, or black.
    pub const TRANSPARENT: Self = Self([0, 0, 0, 0]);

    pub const fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self([red, green, blue, alpha])
    }

    pub const fn channels(self) -> [u8; 4] {
        self.0
    }

    fn wgpu(self) -> wgpu::Color {
        let [red, green, blue, alpha] = self.0;
        wgpu::Color {
            r: red as f64 / 255.0,
            g: green as f64 / 255.0,
            b: blue as f64 / 255.0,
            a: alpha as f64 / 255.0,
        }
    }
}

/// The first deterministic scene family. Later graph nodes can extend this
/// value without moving presentation or project state into the renderer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SyntheticScene {
    clear_color: SyntheticColor,
}

impl SyntheticScene {
    pub const fn solid(clear_color: SyntheticColor) -> Self {
        Self { clear_color }
    }

    pub const fn clear_color(self) -> SyntheticColor {
        self.clear_color
    }
}

/// Immutable inputs consumed by the render graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderGraphInput {
    snapshot: RenderSnapshot,
    surface: PreviewSurface,
    scene: SyntheticScene,
}

impl RenderGraphInput {
    pub const fn new(
        snapshot: RenderSnapshot,
        surface: PreviewSurface,
        scene: SyntheticScene,
    ) -> Self {
        Self {
            snapshot,
            surface,
            scene,
        }
    }

    pub const fn snapshot(self) -> RenderSnapshot {
        self.snapshot
    }

    pub const fn surface(self) -> PreviewSurface {
        self.surface
    }

    pub const fn scene(self) -> SyntheticScene {
        self.scene
    }
}

/// Copyable adapter metadata kept separate from native interop resources.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RenderAdapterInfo {
    name: String,
    driver: String,
    driver_info: String,
    backend: wgpu::Backend,
    device_type: wgpu::DeviceType,
}

impl RenderAdapterInfo {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn driver(&self) -> &str {
        &self.driver
    }

    pub fn driver_info(&self) -> &str {
        &self.driver_info
    }

    pub const fn backend(&self) -> wgpu::Backend {
        self.backend
    }

    pub const fn device_type(&self) -> wgpu::DeviceType {
        self.device_type
    }

    /// Wire name for reports and logs, e.g. `metal`.
    pub const fn backend_name(&self) -> &'static str {
        match self.backend {
            wgpu::Backend::Metal => "metal",
            wgpu::Backend::Vulkan => "vulkan",
            wgpu::Backend::Dx12 => "dx12",
            wgpu::Backend::Gl => "gles",
            _ => "other",
        }
    }

    /// Wire name for reports, e.g. `integrated` or `discrete`.
    pub const fn device_type_name(&self) -> &'static str {
        match self.device_type {
            wgpu::DeviceType::IntegratedGpu => "integrated",
            wgpu::DeviceType::DiscreteGpu => "discrete",
            wgpu::DeviceType::VirtualGpu => "virtual",
            wgpu::DeviceType::Cpu => "cpu",
            _ => "other",
        }
    }
}

/// A wgpu device/queue pair for the shared render spine.
pub struct RenderDevice {
    _instance: wgpu::Instance,
    _adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    video_bind_group_layout: wgpu::BindGroupLayout,
    video_pipeline: wgpu::RenderPipeline,
    video_sampler: wgpu::Sampler,
    nv12_bind_group_layout: wgpu::BindGroupLayout,
    nv12_luma_pipeline: wgpu::RenderPipeline,
    nv12_chroma_pipeline: wgpu::RenderPipeline,
    nv12_compute_bind_group_layout: wgpu::BindGroupLayout,
    nv12_compute_pipeline: wgpu::ComputePipeline,
    yuv10_compute_bind_group_layout: wgpu::BindGroupLayout,
    yuv10_compute_pipeline: wgpu::ComputePipeline,
    nv12_layer_bind_group_layout: wgpu::BindGroupLayout,
    nv12_layer_pipeline: wgpu::RenderPipeline,
    /// The blend-mode pipeline: same geometry as the blit, but it samples the
    /// accumulated picture and writes the result with blending disabled.
    blend_bind_group_layout: wgpu::BindGroupLayout,
    blend_pipeline: wgpu::RenderPipeline,
    /// The pointwise grade pass: samples a picture and writes the graded one, so
    /// a backdrop that needs effects never travels through the host to have them
    /// applied. Its uniform carries coefficients derived in Rust, which is what
    /// makes its output byte-identical to the CPU stack rather than merely close.
    grade_bind_group_layout: wgpu::BindGroupLayout,
    grade_pipeline: wgpu::RenderPipeline,
    /// Per-layer colour pass: pointwise effects, vignette, wheels, curves and LUT
    /// fused into one fragment pass with 1D/3D lookup textures.
    layer_grade_bind_group_layout: wgpu::BindGroupLayout,
    layer_grade_pipeline: wgpu::RenderPipeline,
    /// Full-frame transition pass used to keep a layer texture on the GPU.
    transition_bind_group_layout: wgpu::BindGroupLayout,
    transition_pipeline: wgpu::RenderPipeline,
    dummy_curve_view: wgpu::TextureView,
    dummy_lut_cube_view: wgpu::TextureView,
    dummy_lut_ramp_view: wgpu::TextureView,
    transition_dummy_buffer: wgpu::Buffer,
    grade_texture_cache: Mutex<GradeTextureCache>,
    /// The two-leg box blur, drawn on the device for an adjustment boundary.
    blur_bind_group_layout: wgpu::BindGroupLayout,
    blur_pipeline: wgpu::RenderPipeline,
    /// The local-contrast half of clarity: two pictures in, one out.
    clarity_bind_group_layout: wgpu::BindGroupLayout,
    clarity_pipeline: wgpu::RenderPipeline,
    /// Glow's two per-pixel ends: isolate the bright part, and add it back.
    glow_bind_group_layout: wgpu::BindGroupLayout,
    glow_isolate_pipeline: wgpu::RenderPipeline,
    glow_combine_pipeline: wgpu::RenderPipeline,
    /// Film grain: one integer hash per cell, one fused multiply-add per channel.
    grain_bind_group_layout: wgpu::BindGroupLayout,
    grain_pipeline: wgpu::RenderPipeline,
    /// The VHS look: one texture, one flag word, every address an integer.
    vhs_pipeline: wgpu::RenderPipeline,
    /// The unsharp mask: the picture and its blur, with the gain in a uniform.
    sharpen_pipeline: wgpu::RenderPipeline,
    /// The host's closing `un_premultiply_banded`, which sharpen ends with.
    unpremultiply_pipeline: wgpu::RenderPipeline,
    /// The host's opening `premultiply_banded`, which sharpen begins with.
    premultiply_pipeline: wgpu::RenderPipeline,
    /// Reusable NV12 conversion targets and readback buffers.
    ///
    /// An export renders hundreds of frames at one size. Creating two textures
    /// and one staging buffer per frame, then waiting on the GPU twice to read
    /// them back, spent more time in bookkeeping than in the colour conversion.
    /// A pool keyed by size keeps a delivery export's steady state to one
    /// submit per frame — and, because each pipelined frame holds its own
    /// entry, lets a frame be converted while the next one is being composited.
    nv12_scratches: std::sync::Arc<Nv12ScratchPool>,
    yuv10_scratches: std::sync::Arc<Yuv10ScratchPool>,
    /// Reusable packed readback buffers, keyed by size.
    rgba_readbacks: std::sync::Arc<RgbaReadbackPool>,
    /// Which conversion this device measured as faster: 0 unknown, 1 compute
    /// pass, 2 the older two render passes. Chosen once on the real frame size.
    nv12_mode: std::sync::atomic::AtomicU8,
    /// Compositor targets and source textures reused across frames.
    ///
    /// A frame used to allocate a fresh target, one texture per layer and a
    /// uniform buffer per layer, then drop them. The pool keeps the steady state
    /// of an export to uploads, one submit and one readback. Entries are
    /// checked out of the pool, so concurrent preview and export renders never
    /// share a texture.
    compositor_pool: std::sync::Arc<Mutex<CompositorPool>>,
    /// Pipelines for the shaders a project holds, keyed by source.
    ///
    /// Building one compiles WGSL, which is milliseconds; a preview draws thirty
    /// frames a second and would compile the same shader thirty times a second. The
    /// cache is bounded because a project may hold sixteen shaders and a session may
    /// open several projects.
    user_shader_pipelines: Mutex<UserShaderPipelineCache>,
    adapter_info: RenderAdapterInfo,
    limits: wgpu::Limits,
}

/// The shader that turns a composited RGBA target into NV12.
///
/// BT.709 primaries, limited (MPEG) range, which is what the hardware encoder
/// and the previous swscale path both expect. Luma is written per pixel; chroma
/// is written once per 2x2 block by averaging the four source texels, because
/// NV12 interleaves one chroma pair per block.
const NV12_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let point = positions[index];
    var output: VertexOutput;
    output.position = vec4<f32>(point, 0.0, 1.0);
    output.uv = vec2<f32>((point.x + 1.0) * 0.5, (1.0 - point.y) * 0.5);
    return output;
}

fn bt709_luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs_luma(input: VertexOutput) -> @location(0) vec4<f32> {
    let rgb = textureSample(source, source_sampler, input.uv).rgb;
    let luma = (16.0 + 219.0 * bt709_luma(rgb)) / 255.0;
    return vec4<f32>(luma, 0.0, 0.0, 1.0);
}

@fragment
fn fs_chroma(input: VertexOutput) -> @location(0) vec4<f32> {
    let dimensions = vec2<f32>(textureDimensions(source, 0));
    let texel = vec2<f32>(1.0) / dimensions;
    let corner = input.uv - texel * 0.5;
    let rgb = (
        textureSample(source, source_sampler, corner).rgb
        + textureSample(source, source_sampler, corner + vec2<f32>(texel.x, 0.0)).rgb
        + textureSample(source, source_sampler, corner + vec2<f32>(0.0, texel.y)).rgb
        + textureSample(source, source_sampler, corner + texel).rgb
    ) * 0.25;
    let luma = bt709_luma(rgb);
    let u = (128.0 + 224.0 * (rgb.b - luma) / 1.8556) / 255.0;
    let v = (128.0 + 224.0 * (rgb.r - luma) / 1.5748) / 255.0;
    return vec4<f32>(u, v, 0.0, 1.0);
}
"#;

/// Converts one composited RGBA frame into tight NV12 planes on the GPU.
///
/// One dispatch writes both planes into a single buffer: the luma plane at
/// `y * w + x` and the interleaved chroma plane at `w * h + (y / 2) * w + x`,
/// with no row padding, so the host copy is one contiguous range instead of
/// two padded ones. Each invocation covers a 4x2 pixel block, which keeps every
/// write a 4-byte-aligned `u32`; a width that is not a multiple of four uses
/// the older two-pass texture copy instead.
const NV12_COMPUTE_SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> planes: array<u32>;

fn luma_byte(rgb: vec3<f32>) -> u32 {
    let value = 16.0 + 219.0 * dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return u32(clamp(round(value), 0.0, 255.0));
}

fn chroma_pair(rgb: vec3<f32>) -> vec2<u32> {
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let u = 128.0 + 224.0 * (rgb.b - luma) / 1.8556;
    let v = 128.0 + 224.0 * (rgb.r - luma) / 1.5748;
    return vec2<u32>(
        u32(clamp(round(u), 0.0, 255.0)),
        u32(clamp(round(v), 0.0, 255.0)),
    );
}

fn load_rgb(x: i32, y: i32) -> vec3<f32> {
    return textureLoad(source, vec2<i32>(x, y), 0).rgb;
}

@compute @workgroup_size(8, 8)
fn convert(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(source, 0);
    let w = dims.x;
    let h = dims.y;
    let x = id.x * 4u;
    let y = id.y * 2u;
    if (x >= w || y >= h) {
        return;
    }
    let a = load_rgb(i32(x), i32(y));
    let b = load_rgb(i32(x + 1u), i32(y));
    let c = load_rgb(i32(x + 2u), i32(y));
    let d = load_rgb(i32(x + 3u), i32(y));
    let e = load_rgb(i32(x), i32(y + 1u));
    let f = load_rgb(i32(x + 1u), i32(y + 1u));
    let g = load_rgb(i32(x + 2u), i32(y + 1u));
    let k = load_rgb(i32(x + 3u), i32(y + 1u));
    planes[(y * w + x) / 4u] =
        luma_byte(a) | (luma_byte(b) << 8u) | (luma_byte(c) << 16u) | (luma_byte(d) << 24u);
    planes[((y + 1u) * w + x) / 4u] =
        luma_byte(e) | (luma_byte(f) << 8u) | (luma_byte(g) << 16u) | (luma_byte(k) << 24u);
    let uv0 = chroma_pair((a + b + e + f) * 0.25);
    let uv1 = chroma_pair((c + d + g + k) * 0.25);
    planes[(w * h + (y / 2u) * w + x) / 4u] =
        uv0.x | (uv0.y << 8u) | (uv1.x << 16u) | (uv1.y << 24u);
}
"#;

/// Converts an NV12 source layer to RGB while it is composited.
///
/// Decoding straight to NV12 and converting in the layer shader keeps the
/// software decode out of RGBA: a covering 1080p clip uploads 3.1 MB of planes
/// instead of 8.3 MB of pixels, and the encoder receives the composition in the
/// same BT.709 limited-range form it already expects.
/// Composites one NV12 layer the same way the RGBA layer shader composites
/// pixels, so a decoded video plane stack can join the text composition without
/// an RGBA decode on the CPU.
///
/// The decode side uses the BT.601 limited-range matrix. Frames carry no colour
/// metadata (`FrameColorInfo::default()` is unknown), and the software decoder
/// converts with libswscale's default matrix, which is BT.601. Matching it keeps
/// an export's picture identical to the pre-NV12 path instead of shifting every
/// saturated colour; the encode side converts back with BT.709 and tags it, as it
/// already did. A source that spells out BT.709 in its container needs the
/// metadata plumbed through before this inverse can follow it.
/// A layer composited over the picture already in the target, with a blend mode.
///
/// The fast path draws `Normal` layers straight into the target with hardware
/// alpha blending and never reads the backdrop. A layer that names another mode
/// needs the pixel underneath it, so the compositor copies the accumulated
/// picture into a scratch target, binds it as `backdrop`, and runs this shader
/// with blending switched off: the shader does the mode arithmetic and the
/// source-over in one step, so the result is identical whether one layer or
/// fifty of them used a mode.
const BLEND_LAYER_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct LayerSettings {
    translation_scale: vec4<f32>,
    rotation_anchor_aspect: vec4<f32>,
    crop: vec4<f32>,
    /// `x` is opacity; `y` is the blend mode code.
    opacity: vec4<f32>,
    /// Mask centre and size in basis points over 10 000.
    mask_rect: vec4<f32>,
    /// Mask shape code, rotation in radians, feather, inverted flag.
    mask_params: vec4<f32>,
    /// Key chroma in CbCr, then `.z` similarity, `.w` smoothness.
    key_chroma: vec4<f32>,
    /// Spill amount in `.x`; the rest is reserved.
    key_params: vec4<f32>,
    /// The pin's homography on one axis, `[a, b, c, g]`, where the mapped
    /// coordinate is `(a·u + b·v + c) / (g·u + h·v + 1)`.
    pin_x: vec4<f32>,
    /// The same on the other axis, `[d, e, f, h]`.
    pin_y: vec4<f32>,
}


/// Chroma-key coverage for a fragment, in 0..1.
///
/// Evaluated on the chroma plane rather than in RGB: a green screen is not evenly
/// lit, and two pixels that differ only in brightness must share a matte. `CbCr`
/// is the key colour's chroma, `params.x` is the inner edge of the matte,
/// `params.y` its width, and `params.z` pulls the keyed hue out of what is left
/// so a green rim does not survive on a person's shoulder.
fn chroma_coverage(rgb: vec3<f32>, key_chroma: vec2<f32>, params: vec2<f32>) -> f32 {
    let chroma = vec2<f32>(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.5 * rgb.b,
        0.5 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
    );
    let distance = distance(chroma, key_chroma);
    if (params.y <= 0.0) {
        return select(1.0, 0.0, distance <= params.x);
    }
    return smoothstep(params.x, params.x + params.y, distance);
}

/// Pulls the keyed hue out of a pixel that kept some of it.
///
/// A green screen leaves green on edges and reflections. Desaturating towards the
/// pixel's own luma by the spill amount removes the cast without changing what
/// the pixel is a picture of, which is why spill suppression is separate from the
/// matte: one decides where a pixel exists, the other what colour it is.
fn suppress_spill(rgb: vec3<f32>, key_chroma: vec2<f32>, amount: f32) -> vec3<f32> {
    if (amount <= 0.0) {
        return rgb;
    }
    let chroma = vec2<f32>(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.5 * rgb.b,
        0.5 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
    );
    let towards_key = dot(chroma, key_chroma) > 0.0;
    if (!towards_key) {
        return rgb;
    }
    let luma = 0.299 * rgb.r + 0.587 * rgb.g + 0.114 * rgb.b;
    return mix(rgb, vec3<f32>(luma), amount);
}

/// Mask coverage for a fragment, in the layer's own untransformed space.
///
/// The mask is a property of the layer, not of the canvas: `uv` runs 0..1 across
/// the source picture, so moving, scaling or rotating the clip carries the mask
/// with it. `inside` is the normalised distance from the shape's centre along
/// its own axes — 1.0 exactly at the edge for both shapes — which is what lets
/// one feather ramp serve a rectangle and an ellipse alike.
fn mask_coverage(uv: vec2<f32>, rect: vec4<f32>, params: vec4<f32>) -> f32 {
    let shape = u32(params.x + 0.5);
    if (shape == 0u) {
        return 1.0;
    }
    var delta = uv - rect.xy;
    let angle = params.y;
    let cosine = cos(angle);
    let sine = sin(angle);
    delta = vec2<f32>(
        cosine * delta.x + sine * delta.y,
        -sine * delta.x + cosine * delta.y,
    );
    let half_size = max(rect.zw * 0.5, vec2<f32>(0.000001));
    var inside = 0.0;
    if (shape == 2u) {
        inside = length(delta / half_size);
    } else {
        let normalised = abs(delta) / half_size;
        inside = max(normalised.x, normalised.y);
    }
    let feather = clamp(params.z, 0.0, 0.999);
    var coverage = 1.0 - smoothstep(1.0 - feather, 1.0, inside);
    if (params.w > 0.5) {
        coverage = 1.0 - coverage;
    }
    return coverage;
}


@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> settings: LayerSettings;
@group(0) @binding(3) var backdrop: texture_2d<f32>;
@group(0) @binding(4) var backdrop_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    // A QUAD, not the fullscreen triangle. The triangle's hypotenuse lies
    // outside the viewport only at full size: scale it to 50 % and the diagonal
    // runs from (1.5, -0.5) to (-0.5, 1.5), cutting a wedge out of the layer's
    // bottom-right corner. Every scaled or corner-placed layer was therefore a
    // triangle with one diagonal edge — the arithmetic below is unchanged, only
    // the geometry it is applied to.
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let corner = corners[index];
    let uv = vec2<f32>((corner.x + 1.0) * 0.5, (1.0 - corner.y) * 0.5);
    // The pin moves the layer's own four corners, so it is applied here at the
    // start of the chain: position, scale, rotation and anchor then act on the
    // warped quad rather than on the rectangle it began as. The identity
    // homography divides by one and lands exactly back on `corner`.
    let pin_denominator = settings.pin_x.w * uv.x + settings.pin_y.w * uv.y + 1.0;
    let pinned_uv = vec2<f32>(
        (settings.pin_x.x * uv.x + settings.pin_x.y * uv.y + settings.pin_x.z) / pin_denominator,
        (settings.pin_y.x * uv.x + settings.pin_y.y * uv.y + settings.pin_y.z) / pin_denominator,
    );
    let point = vec2<f32>(pinned_uv.x * 2.0 - 1.0, 1.0 - pinned_uv.y * 2.0);
    let anchor = vec2<f32>(
        settings.rotation_anchor_aspect.y * 2.0 - 1.0,
        1.0 - settings.rotation_anchor_aspect.z * 2.0,
    );
    let aspect = settings.rotation_anchor_aspect.w;
    let aspect_scale = vec2<f32>(aspect, 1.0);
    let delta = (point - anchor) * aspect_scale;
    let scaled = delta * settings.translation_scale.zw;
    let angle = settings.rotation_anchor_aspect.x;
    let cosine = cos(angle);
    let sine = sin(angle);
    let rotated = vec2<f32>(
        cosine * scaled.x + sine * scaled.y,
        -sine * scaled.x + cosine * scaled.y,
    );
    var output: VertexOutput;
    // The clip-space `w` carries the pin's own denominator, which is exactly the
    // weight projective texture mapping needs: the rasteriser interpolates an
    // attribute as `sum(t_i * a_i / w_i) / sum(t_i / w_i)`, and that quotient
    // reproduces `a = (a·u + b·v + c) / (g·u + h·v + 1)` only when `w_i` is the
    // denominator at that vertex. With `w = 1` the picture would be stretched
    // linearly across two triangles and a steep pin would show a seam down the
    // diagonal. The identity homography leaves the denominator at 1, so an
    // unpinned layer takes exactly the arithmetic it took before. A denominator
    // at or below zero has no finite preimage, so it is floored: the vertex then
    // lands far outside the viewport and is clipped, which is what a pin folded
    // inside out should do.
    let weight = max(pin_denominator, 0.000001);
    output.position = vec4<f32>(
        (anchor + rotated / aspect_scale + settings.translation_scale.xy) * weight,
        0.0,
        weight,
    );
    output.uv = uv;
    return output;
}

/// The separable blend formulas, on straight (un-premultiplied) colour.
///
/// `Overlay` uses the backdrop to choose between Multiply and Screen, which is
/// what makes it different from Hard Light; `Add` clamps, because a summed
/// channel above 1.0 has nowhere to go in an 8-bit target.
fn blend_channel(mode: u32, base: f32, blend: f32) -> f32 {
    if (mode == 1u) {
        return base * blend;
    }
    if (mode == 2u) {
        return base + blend - base * blend;
    }
    if (mode == 3u) {
        if (base <= 0.5) {
            return 2.0 * base * blend;
        }
        return 1.0 - 2.0 * (1.0 - base) * (1.0 - blend);
    }
    if (mode == 4u) {
        return min(base + blend, 1.0);
    }
    if (mode == 5u) {
        return min(base, blend);
    }
    if (mode == 6u) {
        return max(base, blend);
    }
    if (mode == 7u) {
        return abs(base - blend);
    }
    // Hard Light is Overlay with the roles swapped: the layer above decides
    // which half of the formula applies.
    if (mode == 8u) {
        if (blend <= 0.5) {
            return 2.0 * base * blend;
        }
        return base + (2.0 * blend - 1.0) - base * (2.0 * blend - 1.0);
    }
    // Soft Light is the W3C formula: a gentle, continuous version of Overlay
    // with no hard switch at the midpoint.
    if (mode == 9u) {
        if (blend <= 0.5) {
            return base - (1.0 - 2.0 * blend) * base * (1.0 - base);
        }
        let d = select(
            ((16.0 * base - 12.0) * base + 4.0) * base,
            sqrt(base),
            base > 0.25,
        );
        return base + (2.0 * blend - 1.0) * (d - base);
    }
    return blend;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let crop_size = vec2<f32>(1.0) - settings.crop.xy - settings.crop.zw;
    let source_uv = settings.crop.xy + input.uv * crop_size;
    var layer = textureSample(source, source_sampler, source_uv);
    layer.a *= settings.opacity.x;
    layer.a *= mask_coverage(input.uv, settings.mask_rect, settings.mask_params);
    if (settings.key_chroma.z > 0.0 || settings.key_chroma.w > 0.0) {
        let key_chroma = settings.key_chroma.xy;
        layer.a *= chroma_coverage(layer.rgb, key_chroma, settings.key_chroma.zw);
        layer = vec4<f32>(suppress_spill(layer.rgb, key_chroma, settings.key_params.x), layer.a);
    }
    // `textureLoad` on the pixel the fragment covers, not a filtered sample at
    // the pixel corner: a linear tap there averages the 2x2 neighbourhood, so a
    // Multiply read a blurred backdrop (a self-multiply measured 121 where the
    // arithmetic says 79.7). The backdrop is the same size as the target, so
    // the fragment's own coordinate is the exact texel.
    let base = textureLoad(backdrop, vec2<i32>(i32(input.position.x), i32(input.position.y)), 0);
    let mode = u32(settings.opacity.y + 0.5);
    if (mode == 0u) {
        return layer + base * (1.0 - layer.a);
    }
    let blend_rgb = vec3<f32>(
        blend_channel(mode, base.r, layer.r),
        blend_channel(mode, base.g, layer.g),
        blend_channel(mode, base.b, layer.b),
    );
    let blended = mix(layer.rgb, blend_rgb, base.a);
    return vec4<f32>(blended, 1.0) * layer.a + base * (1.0 - layer.a);
}
"#;

/// The pointwise grade, on the GPU, over a picture that is already a texture.
///
/// Every scalar it needs is derived in Rust by `pointwise_rows` — the same
/// expression `pointwise_pass` uses — so the shader only adds, multiplies, rounds
/// and clamps. That is what makes the result BYTE-IDENTICAL to the CPU pass
/// instead of merely close: measured over the whole 256-value domain, all nine
/// kinds answered zero differing bytes, while a shader that computed its own
/// `powf` for exposure answered 44 differing bytes from a 1 ULP difference.
///
/// `round` is written as `floor(x + 0.5)` because WGSL's builtin rounds half to
/// even and Rust's `f32::round` rounds half away from zero, so the two disagree
/// exactly at .5 — which a half-strength contrast hits constantly.
/// One separable box-blur pass over a texture, with the rounding the CPU uses.
///
/// The blur is the largest cost in a realistic effect stack and it is the one
/// neighbourhood effect whose arithmetic is entirely INTEGER: a running sum of
/// premultiplied bytes, divided by the clamped window width with
/// half-away-from-zero rounding. Integer addition is associative, so gathering
/// the window directly produces the SAME sum a running sum produces — which is
/// what makes a device implementation byte-identical rather than merely close.
///
/// `pass` 0 is the horizontal leg and premultiplies as it reads, because the
/// average has to be taken over premultiplied colour (a transparent neighbour
/// must not drag an opaque one towards black). `pass` 1 is the vertical leg and
/// divides the premultiplied average back out once, at the end, exactly where
/// `un_premultiply_in_place` does.
const BLUR_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Blur {
    /// `xy` is the surface size, `z` the radius in pixels, and `w` is a flag word:
    /// bit 0 is the leg, bit 1 means "leave the average premultiplied" (clarity reads it
    /// that way, because its band is where the division belongs), and bit 2 means "the
    /// input is ALREADY premultiplied" — which sharpen and glow both need, since their
    /// host counterparts prepare a premultiplied copy before blurring it.
    header: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> blur: Blur;

/// `(channel * alpha + 127) / 255`, the exact integer premultiply the host uses.
fn premultiply_one(channel: u32, alpha: u32) -> u32 {
    return (channel * alpha + 127u) / 255u;
}

fn round_average(sum: u32, count: u32) -> u32 {
    // `write_average` adds half the divisor then divides, and integer division
    // truncates — which for a non-negative sum IS round-half-up.
    return (sum + count / 2u) / count;
}

/// `(channel * 255 + alpha / 2) / alpha`, clamped to 255, the host's inverse.
fn un_premultiply_one(channel: u32, alpha: u32) -> u32 {
    if (alpha == 0u) {
        return 0u;
    }
    if (alpha == 255u) {
        return channel;
    }
    return min((channel * 255u + alpha / 2u) / alpha, 255u);
}

fn texel(x: i32, y: i32) -> vec4<u32> {
    let value = textureLoad(source, vec2<i32>(x, y), 0);
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)),
    );
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: FullOutput;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let width = i32(blur.header.x + 0.5);
    let height = i32(blur.header.y + 0.5);
    let radius = i32(blur.header.z + 0.5);
    let flags = u32(blur.header.w + 0.5);
    let leg = flags & 1u;
    let keep = (flags & 2u) != 0u;
    let already = (flags & 4u) != 0u;
    let x = i32(position.x);
    let y = i32(position.y);
    if (x >= width || y >= height) {
        return vec4<f32>(0.0);
    }
    let horizontal = leg == 0u;
    let limit = select(height, width, horizontal);
    let along = select(y, x, horizontal);
    let low = max(0, along - radius);
    let high = min(limit - 1, along + radius);
    let count = u32(high - low + 1);
    var sum = vec4<u32>(0u);
    for (var step = low; step <= high; step = step + 1) {
        // A ternary reads the same on both legs without a second loop.
        let value = select(texel(x, step), texel(step, y), horizontal);
        if (horizontal && !already) {
            // Premultiply as the window is gathered, so the sum is over exactly
            // the values the host premultiplied before its running sum.
            let alpha = value.a;
            sum = sum + vec4<u32>(
                premultiply_one(value.r, alpha),
                premultiply_one(value.g, alpha),
                premultiply_one(value.b, alpha),
                alpha,
            );
        } else {
            sum = sum + value;
        }
    }
    var average = vec4<u32>(
        round_average(sum.r, count),
        round_average(sum.g, count),
        round_average(sum.b, count),
        round_average(sum.a, count),
    );
    if (!horizontal && !keep) {
        // The vertical leg is the last one, so the divided-out colour is written
        // here rather than in a third pass over the frame — unless the caller's next
        // pass is the local-contrast band, which divides per pixel itself.
        average = vec4<u32>(
            un_premultiply_one(average.r, average.a),
            un_premultiply_one(average.g, average.a),
            un_premultiply_one(average.b, average.a),
            average.a,
        );
    }
    return vec4<f32>(average) / 255.0;
}
"#;

/// The local-contrast half of clarity, drawn over two textures.
///
/// Clarity is a blur of the picture and then a per-pixel difference against it: the
/// difference is a LUMINANCE difference, so an edge keeps its hue, and it is added
/// back at the effect's strength. The blur half is `BLUR_SHADER`; this is the half
/// that reads both pictures.
///
/// Two things make it reproducible rather than merely close. The average arrives
/// still PREMULTIPLIED — the blur's vertical leg was told to keep it that way — and
/// the division back out happens here with the same integer expression the host uses,
/// because it is the same division. And every value the fragment rounds is then
/// clamped to `0..=255`, where Rust's `round` (half away from zero) and this file's
/// `floor(x + 0.5)` (half up) agree: they only disagree in `(-0.5, 0)`, which clamps to
/// zero either way.
///
/// The one remaining assumption is that the luminance sum is not contracted into
/// fused multiply-adds by a backend that chooses to. Measured byte-identical over
/// every code value on this host; the lanes run on all three hosts for that reason.
const CLARITY_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Contrast {
    /// `x` is the strength as a multiplier, `yzw` unused.
    header: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var average: texture_2d<f32>;
@group(0) @binding(2) var<uniform> contrast: Contrast;

fn decode(value: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)),
    );
}

/// `(channel * 255 + alpha / 2) / alpha`, clamped, the host's inverse of premultiply.
fn un_premultiply_one(channel: u32, alpha: u32) -> u32 {
    if (alpha == 0u) {
        return 0u;
    }
    if (alpha == 255u) {
        return channel;
    }
    return min((channel * 255u + alpha / 2u) / alpha, 255u);
}

/// The host's luminance, in the host's order of operations.
fn luma(r: f32, g: f32, b: f32) -> f32 {
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: FullOutput;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let pixel = decode(textureLoad(picture, at, 0));
    let blurred = decode(textureLoad(average, at, 0));
    // Divide the average back out here, per pixel, exactly where the host's
    // local-contrast band does it.
    let average_colour = vec3<f32>(
        f32(un_premultiply_one(blurred.r, blurred.a)),
        f32(un_premultiply_one(blurred.g, blurred.a)),
        f32(un_premultiply_one(blurred.b, blurred.a)),
    );
    let pixel_colour = vec3<f32>(f32(pixel.r), f32(pixel.g), f32(pixel.b));
    let difference = luma(pixel_colour.r, pixel_colour.g, pixel_colour.b)
        - luma(average_colour.r, average_colour.g, average_colour.b);
    if (abs(difference) < 1.1920929e-7) {
        return vec4<f32>(pixel_colour, f32(pixel.a)) / 255.0;
    }
    let shift = contrast.header.x * difference;
    let shifted = pixel_colour + vec3<f32>(shift);
    let rounded = clamp(floor(shifted + vec3<f32>(0.5)), vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>(rounded, f32(pixel.a)) / 255.0;
}
"#;

/// The two per-pixel halves of glow: isolate the bright part, add it back.
///
/// Glow is a threshold of the picture's own bright part, a blur of that, and an
/// addition — so its device form is three passes, and the blur in the middle is
/// `BLUR_SHADER`. This shader is the two ends.
///
/// Both halves are `f32` and both round, and neither is trivially reproducible: the
/// threshold divides by `1.0 - threshold` and the luma sum is a multiply-add chain.
/// Three things make it agree. The division is IEEE-754 division, which is exactly
/// rounded in WGSL as in Rust; every rounded value is clamped to `0..=255`, where
/// `floor(x + 0.5)` and Rust's `round` coincide; and `threshold` arrives already
/// computed, so the two sides never derive a constant differently.
///
/// The one assumption is the same as clarity's: that the multiply-add chain is not
/// contracted into fused multiply-adds by a backend that chooses to. Measured
/// byte-identical over the whole code-value domain on this host, and the lanes run on
/// all three hosts for that reason.
const GLOW_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Glow {
    /// `x` is the threshold for the isolate pass, the amount for the combine pass.
    header: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
// The combine pass reads the spread picture too; the isolate pass binds the same
// texture to both slots, which costs nothing and keeps one layout.
@group(0) @binding(1) var spread: texture_2d<f32>;
@group(0) @binding(2) var<uniform> glow: Glow;

fn decode(value: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)),
    );
}

/// `clamp(round(value), 0, 255)` with the host's rounding.
fn clamp_round(value: f32) -> u32 {
    return u32(clamp(floor(value + 0.5), 0.0, 255.0));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: FullOutput;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

/// `glow_threshold_band`: the bright part as a fraction of the way to white.
@fragment
fn fs_isolate(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let pixel = decode(textureLoad(picture, at, 0));
    let alpha = f32(pixel.a) / 255.0;
    let red = f32(pixel.r) * alpha;
    let green = f32(pixel.g) * alpha;
    let blue = f32(pixel.b) * alpha;
    let luma = (red * 0.2126 + green * 0.7152 + blue * 0.0722) / 255.0;
    let threshold = glow.header.x;
    let weight = clamp((luma - threshold) / (1.0 - threshold), 0.0, 1.0);
    return vec4<f32>(
        f32(clamp_round(red * weight)),
        f32(clamp_round(green * weight)),
        f32(clamp_round(blue * weight)),
        255.0,
    ) / 255.0;
}

/// `glow_combine_band`: add the spread picture back at the effect's strength.
@fragment
fn fs_combine(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let pixel = decode(textureLoad(picture, at, 0));
    let extra = decode(textureLoad(spread, at, 0));
    let amount = glow.header.x;
    return vec4<f32>(
        f32(clamp_round(f32(pixel.r) + f32(extra.r) * amount)),
        f32(clamp_round(f32(pixel.g) + f32(extra.g) * amount)),
        f32(clamp_round(f32(pixel.b) + f32(extra.b) * amount)),
        f32(pixel.a),
    ) / 255.0;
}
"#;

/// A deterministic film grain: one value per cell, shared by the cell's pixels.
///
/// The whole effect is INTEGER hashing followed by one fused multiply-add, which is why
/// it is the easiest of the neighbourhood effects to reproduce: `cell_grain` is a pure
/// function of `(row, column)` written with wrapping multiplications and XOR shifts, and
/// every one of those is exact on a device. The only `f32` step is
/// `channel + grain * strength`, and it is written as `fma` here and `mul_add` on the
/// host so both sides perform the same rounded operation.
///
/// `x` is the cell's size in pixels, `y` the strength in code values, and the fragment
/// divides the pixel coordinate by the cell to find which grain it belongs to — so a
/// coarse grain looks like film rather than like per-pixel noise, and the pattern does
/// not move between frames because nothing in it depends on time.
const GRAIN_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Grain {
    /// `x` is the cell size in pixels, `y` the strength in code values.
    header: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> grain: Grain;

fn decode(value: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)),
    );
}

/// The host's `cell_grain`, operation for operation.
fn cell_grain(row: u32, column: u32) -> f32 {
    var value = row * 0x9E3779B9u ^ column * 0x85EBCA6Bu;
    value = value ^ (value >> 13u);
    value = value * 0xC2B2AE35u;
    value = value ^ (value >> 16u);
    return (f32(value) / 4294967295.0) * 2.0 - 1.0;
}

fn clamp_round(value: f32) -> u32 {
    return u32(clamp(floor(value + 0.5), 0.0, 255.0));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: FullOutput;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let pixel = decode(textureLoad(picture, at, 0));
    let step = u32(grain.header.x + 0.5);
    let strength = grain.header.y;
    let sample = cell_grain(u32(at.y) / step, u32(at.x) / step);
    return vec4<f32>(
        f32(clamp_round(fma(sample, strength, f32(pixel.r)))),
        f32(clamp_round(fma(sample, strength, f32(pixel.g)))),
        f32(clamp_round(fma(sample, strength, f32(pixel.b)))),
        f32(pixel.a),
    ) / 255.0;
}
"#;

/// The unsharp mask: the picture plus a gain times its difference from a blur.
///
/// Sharpen is the last of the blur-class effects that reads its neighbours, and it is
/// the one with the most per-pixel work on the ends: the original is PREMULTIPLIED
/// before either pass (the mask has to compare premultiplied values or a transparent
/// neighbour drags it), the blur is taken of the premultiplied copy, and the result is
/// clamped so colour never exceeds alpha.
///
/// `x` is the gain. The difference and the addition are BOTH fused, and that is not
/// decoration: `a + g * (a - b)` is a multiply-add a driver may contract, and the host
/// computes it as two roundings unless it says otherwise. Both sides name `fma` /
/// `mul_add` so they perform the same exact operation.
const SHARPEN_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Sharpen {
    /// `x` is the gain, and nothing else is used.
    header: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var blurred: texture_2d<f32>;
@group(0) @binding(2) var<uniform> sharpen: Sharpen;

fn decode(value: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)),
    );
}

fn clamp_round(value: f32) -> u32 {
    return u32(clamp(floor(value + 0.5), 0.0, 255.0));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: FullOutput;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let sharp = decode(textureLoad(picture, at, 0));
    let soft = decode(textureLoad(blurred, at, 0));
    let gain = sharpen.header.x;
    // `sharp + gain * (sharp - soft)`: an unsharp mask ADDS its difference back to the
    // ORIGINAL, not to the blur — adding to the blur would be a sharpened blur, which is
    // a different picture and was 17 544 differing bytes before this line was right.
    var out = vec4<u32>(
        clamp_round(fma(gain, f32(sharp.r) - f32(soft.r), f32(sharp.r))),
        clamp_round(fma(gain, f32(sharp.g) - f32(soft.g), f32(sharp.g))),
        clamp_round(fma(gain, f32(sharp.b) - f32(soft.b), f32(sharp.b))),
        clamp_round(fma(gain, f32(sharp.a) - f32(soft.a), f32(sharp.a))),
    );
    // Premultiplied colour cannot represent a channel above its alpha.
    out = vec4<u32>(min(out.r, out.a), min(out.g, out.a), min(out.b, out.a), out.a);
    return vec4<f32>(out) / 255.0;
}

/// `(channel * alpha + 127) / 255`, the exact integer premultiply the host uses.
fn premultiply_one(channel: u32, alpha: u32) -> u32 {
    return (channel * alpha + 127u) / 255u;
}

/// The host's `premultiply_banded`, one pixel at a time — sharpen's first step.
@fragment
fn fs_premultiply(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let pixel = decode(textureLoad(picture, at, 0));
    return vec4<f32>(
        f32(premultiply_one(pixel.r, pixel.a)),
        f32(premultiply_one(pixel.g, pixel.a)),
        f32(premultiply_one(pixel.b, pixel.a)),
        f32(pixel.a),
    ) / 255.0;
}

/// `(channel * 255 + alpha / 2) / alpha`, clamped — the host's inverse of premultiply.
fn un_premultiply_one(channel: u32, alpha: u32) -> u32 {
    if (alpha == 0u) {
        return 0u;
    }
    if (alpha == 255u) {
        return channel;
    }
    return min((channel * 255u + alpha / 2u) / alpha, 255u);
}

/// The host's closing `un_premultiply_banded`, one pixel at a time.
@fragment
fn fs_unpremultiply(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let pixel = decode(textureLoad(picture, at, 0));
    return vec4<f32>(
        f32(un_premultiply_one(pixel.r, pixel.a)),
        f32(un_premultiply_one(pixel.g, pixel.a)),
        f32(un_premultiply_one(pixel.b, pixel.a)),
        f32(pixel.a),
    ) / 255.0;
}
"#;

/// The VHS look: a horizontal chroma displacement, then per-row darkening.
///
/// Every address in this effect is an integer — `min(column + chroma, width - 1)` for the
/// red channel and `column.saturating_sub(chroma)` for blue — so the device reads the same
/// texels the host reads, with no sampling or filtering involved. Green and alpha are
/// never displaced; only red and blue are.
///
/// The darkening alternates by ROW PARITY, so the coefficients are computed in Rust and
/// passed in: `y` is the factor for a bright row and `z` for a dark one, both exactly the
/// values the host multiplies by. The shader only chooses between them and rounds, which
/// keeps the one rounding on both sides the same operation.
///
/// `x` is the displacement in pixels.
const VHS_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Vhs {
    /// `x` is the chroma shift in pixels, `y` the bright-row factor, `z` the dark-row
    /// factor.
    header: vec4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> vhs: Vhs;

fn decode(value: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)),
    );
}

fn clamp_round(value: f32) -> u32 {
    return u32(clamp(floor(value + 0.5), 0.0, 255.0));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: FullOutput;
    out.position = vec4<f32>(corners[index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(i32(position.x), i32(position.y));
    let limit = i32(textureDimensions(picture).x) - 1;
    let shift = i32(vhs.header.x + 0.5);
    let red_at = vec2<i32>(min(at.x + shift, limit), at.y);
    let blue_at = vec2<i32>(max(at.x - shift, 0), at.y);
    let centre = decode(textureLoad(picture, at, 0));
    // A field is two lines interleaved, so the darker line is every second one.
    let dark = (u32(at.y) & 1u) != 0u;
    let factor = select(vhs.header.y, vhs.header.z, dark);
    return vec4<f32>(
        f32(clamp_round(f32(decode(textureLoad(picture, red_at, 0)).r) * factor)),
        f32(clamp_round(f32(centre.g) * factor)),
        f32(clamp_round(f32(decode(textureLoad(picture, blue_at, 0)).b) * factor)),
        f32(centre.a),
    ) / 255.0;
}
"#;

const GRADE_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct Effects {
    /// `x` is how many entries follow.
    header: vec4<f32>,
    /// Three rows per effect, stride 3: the scalars Rust already derived.
    rows: array<vec4<f32>, 48>,
}

/// The BT.709 luma of a colour, as a NAMED dot product.
///
/// `a * 0.2126 + b * 0.7152 + c * 0.0722` written inline is an expression a driver may
/// reassociate or contract; `dot` against a literal vector is what the language defines,
/// and the host multiplies and adds in the same order. Both sides of the identity lanes
/// then perform the same operations rather than two that happen to agree.
/// BT.709 luma with sixteen fractional bits, as an INTEGER.
///
/// The host's `bt709_luma_65536` is the same function. A float luma cannot be compared
/// byte for byte against a shader: a multiply and an add may be fused, in more than one
/// order, and that freedom reached the output as one wrong code value at a texel of
/// (195, 76, 58) for a gain of 0.9.
fn bt709_luma_65536_here(rgb: vec3<f32>) -> i32 {
    let r = i32(round_half_away(clamp255(rgb.r)));
    let g = i32(round_half_away(clamp255(rgb.g)));
    let b = i32(round_half_away(clamp255(rgb.b)));
    return 13933 * r + 46886 * g + 4717 * b;
}

/// A weighted sum of three code values, in 2^16 units, rounded once.
///
/// The host's `shade_by` is the same function.
fn shade_by(r: i32, g: i32, b: i32, wr: i32, wg: i32, wb: i32) -> i32 {
    let total = r * wr + g * wg + b * wb + 32768;
    return clamp(total >> 16, 0, 255);
}

/// The host's `gain_stage`, in integers.
///
/// Ten fractional bits on the luma keeps the `i32` intermediate in range (a raw 16-bit
/// luma times 1000 overflows) and still resolves every difference a 0..=255 result holds.
fn gain_stage_here(luma_65536: i32, value: i32, gain_milli: i32) -> f32 {
    let luma_1024 = luma_65536 / 64;
    let numerator = luma_1024 * 1000 + (value * 1024 - luma_1024) * gain_milli;
    let denominator = 1024000;
    let rounded = select((numerator - denominator / 2) / denominator,
                         (numerator + denominator / 2) / denominator,
                         numerator >= 0);
    return f32(clamp(rounded, 0, 255));
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> fx: Effects;

fn round_half_away(x: f32) -> f32 {
    return floor(x + 0.5);
}

fn clamp255(x: f32) -> f32 {
    return clamp(x, 0.0, 255.0);
}

fn graded(rgb_in: vec3<f32>) -> vec3<f32> {
    var c = rgb_in;
    let count = u32(fx.header.x + 0.5);
    for (var i = 0u; i < count; i = i + 1u) {
        let base = i * 3u;
        let row = fx.rows[base];
        let kind = u32(row.w + 0.5);
        if (kind == 0u) {
            // brightness: row.x is the offset already in code values.
            c = vec3<f32>(
                round_half_away(clamp255(c.r + row.x)),
                round_half_away(clamp255(c.g + row.x)),
                round_half_away(clamp255(c.b + row.x)));
        } else if (kind == 1u) {
            // contrast: row.x is the gain. `fma`, never `(c.r - 128.0) * row.x + 128.0`:
            // a driver may contract that expression into a fused multiply-add, and the
            // fused value differs from the two-rounding value exactly where the result
            // lands on .5 — measured as `v=13, gain=1.1` computing 1.4999972 fused
            // against 1.5 unfused, one code value apart after rounding. Asking for the
            // fused operation explicitly makes both sides perform the SAME exact
            // operation instead of hoping they agree.
            c = vec3<f32>(
                round_half_away(clamp255(fma(c.r - 128.0, row.x, 128.0))),
                round_half_away(clamp255(fma(c.g - 128.0, row.x, 128.0))),
                round_half_away(clamp255(fma(c.b - 128.0, row.x, 128.0))));
        } else if (kind == 2u) {
            // saturation: row.x is the gain.
            //
            // `luma + (value - luma) * gain` is a two-rounding expression on the host and
            // a driver may CONTRACT the multiply-and-add into one, exactly the defect
            // `kind == 1` (contrast) carried until it was found: `Saturation { 900 }`
            // differed in 3 bytes by 1 code value on a Mesa/LLVM driver and matched on the
            // Intel driver the effects were written against. Both sides now NAME `fma`, so
            // IEEE-754 correct rounding makes them equal by construction instead of by
            // luck. `bt709_luma` is the same named form for the dot product, because
            // `a*b + c*d + e*f` has the same freedom.
            let gain = i32(round_half_away(row.x));
            let luma = bt709_luma_65536_here(c);
            c = vec3<f32>(
                gain_stage_here(luma, i32(round_half_away(clamp255(c.r))), gain),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.g))), gain),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.b))), gain));
        } else if (kind == 3u) {
            // exposure: row.x is `2^stops` derived in Rust, never `pow` here.
            c = vec3<f32>(
                round_half_away(clamp255(c.r * row.x)),
                round_half_away(clamp255(c.g * row.x)),
                round_half_away(clamp255(c.b * row.x)));
        } else if (kind == 4u) {
            // temperature: row.x red gain, row.y blue gain, green untouched.
            c = vec3<f32>(
                round_half_away(clamp255(c.r * row.x)),
                round_half_away(clamp255(c.g)),
                round_half_away(clamp255(c.b * row.y)));
        } else if (kind == 5u) {
            // tint: row.x green gain, row.y magenta gain on red and blue.
            c = vec3<f32>(
                round_half_away(clamp255(c.r * row.y)),
                round_half_away(clamp255(c.g * row.x)),
                round_half_away(clamp255(c.b * row.y)));
        } else if (kind == 6u) {
            // vibrance: row.x is the amount; the gain depends on the pixel.
            let maximum = max(max(c.r, c.g), c.b);
            let minimum = min(min(c.r, c.g), c.b);
            var current = 0.0;
            if (maximum > 0.0) {
                current = (maximum - minimum) / maximum;
            }
            let peak = i32(round_half_away(clamp255(maximum)));
            let floor = i32(round_half_away(clamp255(minimum)));
            let current_milli = select(0, ((peak - floor) * 1000) / peak, peak > 0);
            let factor_milli = 1000 + (i32(round_half_away(row.x)) * (1000 - current_milli)) / 1000;
            let luma = bt709_luma_65536_here(c);
            c = vec3<f32>(
                gain_stage_here(luma, i32(round_half_away(clamp255(c.r))), factor_milli),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.g))), factor_milli),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.b))), factor_milli));
        } else if (kind == 7u) {
            // posterize: row.x is the step.
            c = vec3<f32>(
                round_half_away(clamp255(round_half_away(c.r / row.x) * row.x)),
                round_half_away(clamp255(round_half_away(c.g / row.x) * row.x)),
                round_half_away(clamp255(round_half_away(c.b / row.x) * row.x)));
        } else if (kind == 8u) {
            // hue rotate: the nine weights were built in Rust.
            let g1 = fx.rows[base + 1u];
            let b1 = fx.rows[base + 2u];
            // INTEGER, in 2^16 units: a float sum of products may be fused in more than
            // one order, and that freedom is what made this differ by one code value.
            let ri = i32(round_half_away(clamp255(c.r)));
            let gi = i32(round_half_away(clamp255(c.g)));
            let bi = i32(round_half_away(clamp255(c.b)));
            c = vec3<f32>(
                f32(shade_by(ri, gi, bi, i32(round_half_away(row.x)), i32(round_half_away(row.y)), i32(round_half_away(row.z)))),
                f32(shade_by(ri, gi, bi, i32(round_half_away(g1.x)), i32(round_half_away(g1.y)), i32(round_half_away(g1.z)))),
                f32(shade_by(ri, gi, bi, i32(round_half_away(b1.x)), i32(round_half_away(b1.y)), i32(round_half_away(b1.z)))));
        }
    }
    return c;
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

@fragment
fn fs_main(input: FullOutput) -> @location(0) vec4<f32> {
    // `textureLoad` on the pixel the fragment covers, so no filtering can make
    // this pass disagree with one that walked the same bytes.
    let at = vec2<i32>(i32(input.position.x), i32(input.position.y));
    let texel = textureLoad(source, at, 0);
    let rgb = graded(texel.rgb * 255.0) / 255.0;
    return vec4<f32>(rgb, texel.a);
}
"#;

/// Converts one composited RGBA frame into 10-bit YUV planes on the GPU.
///
/// BT.709 primaries, limited (MPEG) range: Y is 64..940, chroma is 512±448.
/// `layout` selects P010LE (interleaved UV, samples left-shifted by `shift`)
/// or planar YUV420P10LE (three planes, low-aligned), writing into one tight
/// buffer whose total size is `width * height * 3` bytes in both layouts.
const YUV10_COMPUTE_SHADER: &str = r#"
struct Yuv10Params {
    /// width, height, shift (6 for P010, 0 for planar), layout (0 P010, 1 planar)
    header: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> planes: array<u32>;
@group(0) @binding(2) var<uniform> params: Yuv10Params;

fn bt709_luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn luma10(rgb: vec3<f32>) -> u32 {
    let value = 64.0 + 876.0 * bt709_luma(rgb);
    return u32(clamp(round(value), 0.0, 1023.0));
}

fn chroma10(rgb: vec3<f32>) -> vec2<u32> {
    let luma = bt709_luma(rgb);
    let u = 512.0 + 896.0 * (rgb.b - luma) / 1.8556;
    let v = 512.0 + 896.0 * (rgb.r - luma) / 1.5748;
    return vec2<u32>(
        u32(clamp(round(u), 0.0, 1023.0)),
        u32(clamp(round(v), 0.0, 1023.0)),
    );
}

fn pack16(low: u32, high: u32) -> u32 {
    return (low & 0xffffu) | ((high & 0xffffu) << 16u);
}

fn load_rgb(x: i32, y: i32) -> vec3<f32> {
    return textureLoad(source, vec2<i32>(x, y), 0).rgb;
}

@compute @workgroup_size(8, 8)
fn convert(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = u32(params.header.x + 0.5);
    let h = u32(params.header.y + 0.5);
    let shift = u32(params.header.z + 0.5);
    let planar = params.header.w > 0.5;
    let x = id.x * 4u;
    let y = id.y * 2u;
    if (x >= w || y >= h) {
        return;
    }
    let a = load_rgb(i32(x), i32(y));
    let b = load_rgb(i32(x + 1u), i32(y));
    let c = load_rgb(i32(x + 2u), i32(y));
    let d = load_rgb(i32(x + 3u), i32(y));
    let e = load_rgb(i32(x), i32(y + 1u));
    let f = load_rgb(i32(x + 1u), i32(y + 1u));
    let g = load_rgb(i32(x + 2u), i32(y + 1u));
    let k = load_rgb(i32(x + 3u), i32(y + 1u));
    let luma_word = (y * w + x) / 2u;
    planes[luma_word] = pack16(luma10(a) << shift, luma10(b) << shift);
    planes[luma_word + 1u] = pack16(luma10(c) << shift, luma10(d) << shift);
    let next_row = ((y + 1u) * w + x) / 2u;
    planes[next_row] = pack16(luma10(e) << shift, luma10(f) << shift);
    planes[next_row + 1u] = pack16(luma10(g) << shift, luma10(k) << shift);
    let uv0 = chroma10((a + b + e + f) * 0.25);
    let uv1 = chroma10((c + d + g + k) * 0.25);
    if (!planar) {
        let chroma_word = (w * h + (y / 2u) * w + x) / 2u;
        planes[chroma_word] = pack16(uv0.x << shift, uv0.y << shift);
        planes[chroma_word + 1u] = pack16(uv1.x << shift, uv1.y << shift);
    } else {
        let u_word = (w * h) / 2u + (y / 2u) * (w / 4u) + x / 4u;
        planes[u_word] = pack16(uv0.x << shift, uv1.x << shift);
        let v_word = (w * h * 5u) / 8u + (y / 2u) * (w / 4u) + x / 4u;
        planes[v_word] = pack16(uv0.y << shift, uv1.y << shift);
    }
}
"#;

/// The unified per-layer colour pass: pointwise effects (including the
/// position-dependent vignette), colour wheels, tone curves and a 1D/3D LUT in
/// ONE fragment pass. Tables travel as 1D/3D textures so a frame never walks
/// the table in a per-pixel CPU loop; when a control is absent a 1x1 dummy
/// texture is bound and the shader's flag skips it.
const LAYER_GRADE_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct LayerGradeUniform {
    /// `x` effect count, `y` flags (1 wheels, 2 curves, 4 lut), `z` lut kind
    /// (1 ramp, 2 cube), `w` lut amount in basis points.
    header: vec4<f32>,
    /// Three rows per effect, stride 3: the scalars Rust already derived.
    rows: array<vec4<f32>, 48>,
    /// Shadow, midtone and highlight wheel offsets, RGB in `.xyz`.
    wheels: array<vec4<f32>, 3>,
    /// `x` is the LUT size.
    lut_info: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> fx: LayerGradeUniform;
@group(0) @binding(2) var curve_table: texture_1d<f32>;
@group(0) @binding(3) var lut_cube: texture_3d<f32>;
@group(0) @binding(4) var lut_ramp: texture_1d<f32>;

fn round_half_away(x: f32) -> f32 {
    return floor(x + 0.5);
}

fn clamp255(x: f32) -> f32 {
    return clamp(x, 0.0, 255.0);
}

fn bt709_luma_65536_here(rgb: vec3<f32>) -> i32 {
    let r = i32(round_half_away(clamp255(rgb.r)));
    let g = i32(round_half_away(clamp255(rgb.g)));
    let b = i32(round_half_away(clamp255(rgb.b)));
    return 13933 * r + 46886 * g + 4717 * b;
}

fn shade_by(r: i32, g: i32, b: i32, wr: i32, wg: i32, wb: i32) -> i32 {
    let total = r * wr + g * wg + b * wb + 32768;
    return clamp(total >> 16, 0, 255);
}

fn gain_stage_here(luma_65536: i32, value: i32, gain_milli: i32) -> f32 {
    let luma_1024 = luma_65536 / 64;
    let numerator = luma_1024 * 1000 + (value * 1024 - luma_1024) * gain_milli;
    let denominator = 1024000;
    let rounded = select((numerator - denominator / 2) / denominator,
                         (numerator + denominator / 2) / denominator,
                         numerator >= 0);
    return f32(clamp(rounded, 0, 255));
}

fn graded(rgb_in: vec3<f32>, at: vec2<f32>) -> vec3<f32> {
    var c = rgb_in;
    let count = u32(fx.header.x + 0.5);
    for (var i = 0u; i < count; i = i + 1u) {
        let base = i * 3u;
        let row = fx.rows[base];
        let kind = u32(row.w + 0.5);
        if (kind == 0u) {
            c = vec3<f32>(
                round_half_away(clamp255(c.r + row.x)),
                round_half_away(clamp255(c.g + row.x)),
                round_half_away(clamp255(c.b + row.x)));
        } else if (kind == 1u) {
            c = vec3<f32>(
                round_half_away(clamp255(fma(c.r - 128.0, row.x, 128.0))),
                round_half_away(clamp255(fma(c.g - 128.0, row.x, 128.0))),
                round_half_away(clamp255(fma(c.b - 128.0, row.x, 128.0))));
        } else if (kind == 2u) {
            let gain = i32(round_half_away(row.x));
            let luma = bt709_luma_65536_here(c);
            c = vec3<f32>(
                gain_stage_here(luma, i32(round_half_away(clamp255(c.r))), gain),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.g))), gain),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.b))), gain));
        } else if (kind == 3u) {
            c = vec3<f32>(
                round_half_away(clamp255(c.r * row.x)),
                round_half_away(clamp255(c.g * row.x)),
                round_half_away(clamp255(c.b * row.x)));
        } else if (kind == 4u) {
            c = vec3<f32>(
                round_half_away(clamp255(c.r * row.x)),
                round_half_away(clamp255(c.g)),
                round_half_away(clamp255(c.b * row.y)));
        } else if (kind == 5u) {
            c = vec3<f32>(
                round_half_away(clamp255(c.r * row.y)),
                round_half_away(clamp255(c.g * row.x)),
                round_half_away(clamp255(c.b * row.y)));
        } else if (kind == 6u) {
            let maximum = max(max(c.r, c.g), c.b);
            let minimum = min(min(c.r, c.g), c.b);
            let peak = i32(round_half_away(clamp255(maximum)));
            let floor = i32(round_half_away(clamp255(minimum)));
            let current_milli = select(0, ((peak - floor) * 1000) / peak, peak > 0);
            let factor_milli = 1000 + (i32(round_half_away(row.x)) * (1000 - current_milli)) / 1000;
            let luma = bt709_luma_65536_here(c);
            c = vec3<f32>(
                gain_stage_here(luma, i32(round_half_away(clamp255(c.r))), factor_milli),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.g))), factor_milli),
                gain_stage_here(luma, i32(round_half_away(clamp255(c.b))), factor_milli));
        } else if (kind == 7u) {
            c = vec3<f32>(
                round_half_away(clamp255(round_half_away(c.r / row.x) * row.x)),
                round_half_away(clamp255(round_half_away(c.g / row.x) * row.x)),
                round_half_away(clamp255(round_half_away(c.b / row.x) * row.x)));
        } else if (kind == 8u) {
            let g1 = fx.rows[base + 1u];
            let b1 = fx.rows[base + 2u];
            let ri = i32(round_half_away(clamp255(c.r)));
            let gi = i32(round_half_away(clamp255(c.g)));
            let bi = i32(round_half_away(clamp255(c.b)));
            c = vec3<f32>(
                f32(shade_by(ri, gi, bi, i32(round_half_away(row.x)), i32(round_half_away(row.y)), i32(round_half_away(row.z)))),
                f32(shade_by(ri, gi, bi, i32(round_half_away(g1.x)), i32(round_half_away(g1.y)), i32(round_half_away(g1.z)))),
                f32(shade_by(ri, gi, bi, i32(round_half_away(b1.x)), i32(round_half_away(b1.y)), i32(round_half_away(b1.z)))));
        } else if (kind == 9u) {
            let dx = at.x - row.y;
            let dy = at.y - row.z;
            let distance = sqrt(dx * dx + dy * dy) / fx.rows[base + 1u].x;
            let darkening = 1.0 - row.x * distance * distance;
            c = vec3<f32>(
                round_half_away(clamp255(c.r * darkening)),
                round_half_away(clamp255(c.g * darkening)),
                round_half_away(clamp255(c.b * darkening)));
        }
    }
    return c;
}

fn lerp3(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    return a + (b - a) * t;
}

fn lut_sample_cube(colour: vec3<f32>, size: i32) -> vec3<f32> {
    let last = size - 1;
    let scaled = clamp(colour, vec3<f32>(0.0), vec3<f32>(1.0)) * f32(last);
    let low = vec3<i32>(i32(floor(scaled.x)), i32(floor(scaled.y)), i32(floor(scaled.z)));
    let high = min(low + vec3<i32>(1), vec3<i32>(last));
    let t = scaled - vec3<f32>(f32(low.x), f32(low.y), f32(low.z));
    let c000 = textureLoad(lut_cube, vec3<i32>(low.x, low.y, low.z), 0).rgb;
    let c100 = textureLoad(lut_cube, vec3<i32>(high.x, low.y, low.z), 0).rgb;
    let c010 = textureLoad(lut_cube, vec3<i32>(low.x, high.y, low.z), 0).rgb;
    let c110 = textureLoad(lut_cube, vec3<i32>(high.x, high.y, low.z), 0).rgb;
    let c001 = textureLoad(lut_cube, vec3<i32>(low.x, low.y, high.z), 0).rgb;
    let c101 = textureLoad(lut_cube, vec3<i32>(high.x, low.y, high.z), 0).rgb;
    let c011 = textureLoad(lut_cube, vec3<i32>(low.x, high.y, high.z), 0).rgb;
    let c111 = textureLoad(lut_cube, vec3<i32>(high.x, high.y, high.z), 0).rgb;
    let c00 = lerp3(c000, c100, t.x);
    let c10 = lerp3(c010, c110, t.x);
    let c01 = lerp3(c001, c101, t.x);
    let c11 = lerp3(c011, c111, t.x);
    let c0 = lerp3(c00, c10, t.y);
    let c1 = lerp3(c01, c11, t.y);
    return lerp3(c0, c1, t.z);
}

fn lut_sample_ramp(colour: vec3<f32>, size: i32) -> vec3<f32> {
    let last = size - 1;
    let scaled = clamp(colour, vec3<f32>(0.0), vec3<f32>(1.0)) * f32(last);
    let low = vec3<i32>(i32(floor(scaled.x)), i32(floor(scaled.y)), i32(floor(scaled.z)));
    let high = min(low + vec3<i32>(1), vec3<i32>(last));
    let t = scaled - vec3<f32>(f32(low.x), f32(low.y), f32(low.z));
    let r0 = textureLoad(lut_ramp, low.x, 0);
    let r1 = textureLoad(lut_ramp, high.x, 0);
    let g0 = textureLoad(lut_ramp, low.y, 0);
    let g1 = textureLoad(lut_ramp, high.y, 0);
    let b0 = textureLoad(lut_ramp, low.z, 0);
    let b1 = textureLoad(lut_ramp, high.z, 0);
    return vec3<f32>(
        r0.r + (r1.r - r0.r) * t.x,
        g0.g + (g1.g - g0.g) * t.y,
        b0.b + (b1.b - b0.b) * t.z);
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

@fragment
fn fs_main(input: FullOutput) -> @location(0) vec4<f32> {
    let at_i = vec2<i32>(i32(input.position.x), i32(input.position.y));
    let texel = textureLoad(source, at_i, 0);
    let alpha = round_half_away(clamp255(texel.a * 255.0));
    let at = vec2<f32>(f32(at_i.x), f32(at_i.y));
    var c = graded(texel.rgb * 255.0, at);
    let flags = u32(fx.header.y + 0.5);
    if ((flags & 1u) != 0u && alpha != 0.0) {
        let luma = c.r * 0.2126 + c.g * 0.7152 + c.b * 0.0722;
        let normalised = clamp(luma / 255.0, 0.0, 1.0);
        let shadows = clamp(1.0 - 2.0 * normalised, 0.0, 1.0);
        let highlights = clamp(2.0 * normalised - 1.0, 0.0, 1.0);
        let midtones = 1.0 - shadows - highlights;
        let offset = fx.wheels[0].xyz * shadows + fx.wheels[1].xyz * midtones + fx.wheels[2].xyz * highlights;
        c = vec3<f32>(
            min(round_half_away(clamp255(c.r + offset.x)), alpha),
            min(round_half_away(clamp255(c.g + offset.y)), alpha),
            min(round_half_away(clamp255(c.b + offset.z)), alpha));
    }
    if ((flags & 2u) != 0u) {
        let ri = i32(round_half_away(clamp255(c.r)));
        let gi = i32(round_half_away(clamp255(c.g)));
        let bi = i32(round_half_away(clamp255(c.b)));
        let mapped = textureLoad(curve_table, ri, 0);
        let mapped_g = textureLoad(curve_table, gi, 0);
        let mapped_b = textureLoad(curve_table, bi, 0);
        c = vec3<f32>(
            min(round_half_away(mapped.r * 255.0), alpha),
            min(round_half_away(mapped_g.g * 255.0), alpha),
            min(round_half_away(mapped_b.b * 255.0), alpha));
    }
    if ((flags & 4u) != 0u) {
        let input = c / 255.0;
        let lut_kind = u32(fx.header.z + 0.5);
        let size = i32(fx.lut_info.x + 0.5);
        var mapped = vec3<f32>(input.x, input.y, input.z);
        if (lut_kind == 1u) {
            mapped = lut_sample_ramp(input, size);
        } else if (lut_kind == 2u) {
            mapped = lut_sample_cube(input, size);
        }
        let amount = fx.header.w / 10000.0;
        let keep = 1.0 - amount;
        c = vec3<f32>(
            min(round_half_away(clamp(input.x * keep + mapped.x * amount, 0.0, 1.0) * 255.0), alpha),
            min(round_half_away(clamp(input.y * keep + mapped.y * amount, 0.0, 1.0) * 255.0), alpha),
            min(round_half_away(clamp(input.z * keep + mapped.z * amount, 0.0, 1.0) * 255.0), alpha));
    }
    return vec4<f32>(c / 255.0, alpha / 255.0);
}
"#;

/// One full-frame transition pass.
///
/// `info.x` selects the kind using the renderer's own enum order; the weighted
/// whip-pan samples are computed in Rust and passed in `whip` so both paths use
/// the same weights rather than two `exp` implementations.
const TRANSITION_SHADER: &str = r#"
struct FullOutput {
    @builtin(position) position: vec4<f32>,
}

struct TransitionUniform {
    /// width, height, progress, entering (1 or 0)
    header: vec4<f32>,
    /// kind code, unused, unused, unused
    info: vec4<f32>,
    /// 8 offsets then 8 weights for whip pan.
    whip: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> tr: TransitionUniform;
@group(0) @binding(2) var<storage, read> glitch_shifts: array<i32>;

fn decode(value: vec4<f32>) -> vec4<u32> {
    return vec4<u32>(
        u32(floor(value.r * 255.0 + 0.5)),
        u32(floor(value.g * 255.0 + 0.5)),
        u32(floor(value.b * 255.0 + 0.5)),
        u32(floor(value.a * 255.0 + 0.5)));
}

fn round_half_away(x: f32) -> f32 {
    return floor(x + 0.5);
}

fn sample(x: i32, y: i32, w: i32, h: i32) -> vec4<u32> {
    if (x < 0 || y < 0 || x >= w || y >= h) {
        return vec4<u32>(0u);
    }
    return decode(textureLoad(source, vec2<i32>(x, y), 0));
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

@fragment
fn fs_main(input: FullOutput) -> @location(0) vec4<f32> {
    let w = i32(tr.header.x + 0.5);
    let h = i32(tr.header.y + 0.5);
    let progress = tr.header.z;
    let entering = tr.header.w > 0.5;
    let kind = u32(tr.info.x + 0.5);
    let col = i32(input.position.x);
    let row = i32(input.position.y);
    var pixel = sample(col, row, w, h);
    if (kind == 0u) {
        // Cross dissolve: scale alpha only.
        pixel.a = u32(round_half_away(f32(pixel.a) * progress));
    } else if (kind == 1u || kind == 3u) {
        let backdrop_colour = select(0.0, 255.0, kind == 3u);
        let floor_value = backdrop_colour * (1.0 - progress);
        pixel.r = u32(round_half_away(clamp(f32(pixel.r) * progress + floor_value, 0.0, 255.0)));
        pixel.g = u32(round_half_away(clamp(f32(pixel.g) * progress + floor_value, 0.0, 255.0)));
        pixel.b = u32(round_half_away(clamp(f32(pixel.b) * progress + floor_value, 0.0, 255.0)));
    } else if (kind == 2u) {
        let visible = i32(round_half_away(progress * f32(w)));
        var start = 0;
        var end = visible;
        if (!entering) {
            start = w - visible;
            end = w;
        }
        if (col < start || col >= end) {
            pixel.a = 0u;
        }
    } else if (kind == 4u) {
        let span = f32(w) + f32(h);
        let cut = progress * span;
        let along = f32(col) + f32(row);
        let keep = select(along > span - cut, along < cut, entering);
        if (!keep) {
            pixel.a = 0u;
        }
    } else if (kind == 5u) {
        let cx = (f32(w) - 1.0) / 2.0;
        let cy = (f32(h) - 1.0) / 2.0;
        let radius = progress * sqrt(cx * cx + cy * cy);
        let dx = f32(col) - cx;
        let dy = f32(row) - cy;
        let inside = sqrt(dx * dx + dy * dy) <= radius;
        if (inside != entering) {
            pixel.a = 0u;
        }
    } else if (kind == 6u) {
        let half = i32(round_half_away(progress * f32(w) / 2.0));
        let centre = w / 2;
        let start = centre - half;
        let end = min(centre + half, w);
        if (col < start || col >= end) {
            pixel.a = 0u;
        }
    } else if (kind == 7u) {
        let cx = (f32(w) - 1.0) / 2.0;
        let cy = (f32(h) - 1.0) / 2.0;
        let swept = progress * 6.283185307179586;
        let dx = f32(col) - cx;
        let dy = f32(row) - cy;
        var angle = atan2(dy, dx);
        if (angle < 0.0) {
            angle = angle + 6.283185307179586;
        }
        let keep = select(angle > 6.283185307179586 - swept, angle < swept, entering);
        if (!keep) {
            pixel.a = 0u;
        }
    } else if (kind == 8u) {
        let shift = i32(round_half_away((1.0 - progress) * f32(w)));
        let source_col = col - shift;
        if (source_col < 0 || source_col >= w) {
            pixel = vec4<u32>(0u);
        } else {
            pixel = sample(source_col, row, w, h);
        }
    } else if (kind == 9u) {
        let shift = glitch_shifts[row];
        let source_col = col - shift;
        if (source_col >= 0 && source_col < w) {
            pixel = sample(source_col, row, w, h);
            pixel.a = u32(round_half_away(f32(pixel.a) * progress));
        } else {
            pixel = vec4<u32>(0u);
        }
    } else if (kind == 10u) {
        let travel = (1.0 - progress) * f32(w);
        let basis = f32(col) + travel;
        var accumulated = vec4<f32>(0.0);
        var weight_total = 0.0;
        let offsets = array<f32, 8>(
            tr.whip[0].x, tr.whip[0].y, tr.whip[0].z, tr.whip[0].w,
            tr.whip[1].x, tr.whip[1].y, tr.whip[1].z, tr.whip[1].w);
        let weights = array<f32, 8>(
            tr.whip[2].x, tr.whip[2].y, tr.whip[2].z, tr.whip[2].w,
            tr.whip[3].x, tr.whip[3].y, tr.whip[3].z, tr.whip[3].w);
        for (var s = 0; s < 8; s = s + 1) {
            let source_column = basis + offsets[s];
            if (source_column < 0.0 || source_column >= f32(w)) {
                continue;
            }
            let source_col = min(i32(source_column), w - 1);
            let value = decode(textureLoad(source, vec2<i32>(source_col, row), 0));
            accumulated = accumulated + vec4<f32>(f32(value.r), f32(value.g), f32(value.b), f32(value.a)) * weights[s];
            weight_total = weight_total + weights[s];
        }
        if (weight_total > 0.0) {
            let out = accumulated / weight_total;
            pixel = vec4<u32>(
                u32(clamp(out.r, 0.0, 255.0)),
                u32(clamp(out.g, 0.0, 255.0)),
                u32(clamp(out.b, 0.0, 255.0)),
                u32(clamp(out.a, 0.0, 255.0)));
        } else {
            pixel = vec4<u32>(0u);
        }
    } else if (kind == 11u) {
        let horizontal = f32(col) / f32(max(w, 1));
        let vertical = f32(row) / f32(max(h, 1));
        var field = 0.0;
        let sources = array<vec2<f32>, 2>(vec2<f32>(0.16, 0.68), vec2<f32>(0.84, 0.34));
        for (var i = 0; i < 2; i = i + 1) {
            let dx = horizontal - sources[i].x;
            let dy = vertical - sources[i].y;
            field = field + max(1.0 - sqrt(dx * dx + dy * dy) * 1.9, 0.0);
        }
        var amount = clamp((1.0 - progress) * (1.0 + field * 0.85), 0.0, 1.0);
        if (progress <= 0.0) {
            amount = max(amount, 1.0);
        }
        if (amount > 0.0) {
            let warm = vec3<f32>(255.0, 186.0, 122.0);
            let existing = vec3<f32>(f32(pixel.r), f32(pixel.g), f32(pixel.b));
            let mixed = existing * (1.0 - amount) + warm * amount;
            pixel.r = u32(clamp(mixed.r, 0.0, 255.0));
            pixel.g = u32(clamp(mixed.g, 0.0, 255.0));
            pixel.b = u32(clamp(mixed.b, 0.0, 255.0));
        }
    } else if (kind == 12u) {
        let edge = max(f32(w) * 0.06, 2.0);
        let front = progress * (f32(w) + edge * 2.0) - edge * 1.5;
        let wobble = (sin(f32(row) * 0.7) * 0.5 + 0.5) * edge * 0.8;
        let behind = f32(col) - (front - wobble);
        if (behind >= edge) {
            pixel.r = 26u;
            pixel.g = 18u;
            pixel.b = 14u;
        } else if (behind > 0.0) {
            let heat = 1.0 - behind / edge;
            let base = vec3<f32>(26.0, 18.0, 14.0);
            let cold = vec3<f32>(f32(pixel.r), f32(pixel.g), f32(pixel.b));
            let mixed = base + (vec3<f32>(255.0) - base) * heat * heat;
            let out = mixed * 0.82 + cold * 0.18;
            pixel.r = u32(clamp(out.r, 0.0, 255.0));
            pixel.g = u32(clamp(out.g, 0.0, 255.0));
            pixel.b = u32(clamp(out.b, 0.0, 255.0));
        }
    } else if (kind == 13u) {
        let cx = (f32(w) - 1.0) / 2.0;
        let cy = (f32(h) - 1.0) / 2.0;
        let scale = 0.72 + 0.28 * progress;
        let sx = cx + (f32(col) - cx) / scale;
        let sy = cy + (f32(row) - cy) / scale;
        if (sx < 0.0 || sy < 0.0 || sx >= f32(w) || sy >= f32(h)) {
            pixel = vec4<u32>(0u);
        } else {
            let source_col = min(i32(round_half_away(sx)), w - 1);
            let source_row = min(i32(round_half_away(sy)), h - 1);
            pixel = sample(source_col, source_row, w, h);
            pixel.a = u32(round_half_away(f32(pixel.a) * progress));
        }
    }
    return vec4<f32>(f32(pixel.r), f32(pixel.g), f32(pixel.b), f32(pixel.a)) / 255.0;
}
"#;

const NV12_LAYER_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct LayerSettings {
    translation_scale: vec4<f32>,
    rotation_anchor_aspect: vec4<f32>,
    crop: vec4<f32>,
    /// `x` is opacity; `y` is the blend mode code.
    opacity: vec4<f32>,
    /// Mask centre and size in basis points over 10 000.
    mask_rect: vec4<f32>,
    /// Mask shape code, rotation in radians, feather, inverted flag.
    mask_params: vec4<f32>,
    /// Key chroma in CbCr, then `.z` similarity, `.w` smoothness.
    key_chroma: vec4<f32>,
    /// Spill amount in `.x`; the rest is reserved.
    key_params: vec4<f32>,
    /// The pin's homography on one axis, `[a, b, c, g]`, where the mapped
    /// coordinate is `(a·u + b·v + c) / (g·u + h·v + 1)`.
    pin_x: vec4<f32>,
    /// The same on the other axis, `[d, e, f, h]`.
    pin_y: vec4<f32>,
}


/// Chroma-key coverage for a fragment, in 0..1.
///
/// Evaluated on the chroma plane rather than in RGB: a green screen is not evenly
/// lit, and two pixels that differ only in brightness must share a matte. `CbCr`
/// is the key colour's chroma, `params.x` is the inner edge of the matte,
/// `params.y` its width, and `params.z` pulls the keyed hue out of what is left
/// so a green rim does not survive on a person's shoulder.
fn chroma_coverage(rgb: vec3<f32>, key_chroma: vec2<f32>, params: vec2<f32>) -> f32 {
    let chroma = vec2<f32>(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.5 * rgb.b,
        0.5 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
    );
    let distance = distance(chroma, key_chroma);
    if (params.y <= 0.0) {
        return select(1.0, 0.0, distance <= params.x);
    }
    return smoothstep(params.x, params.x + params.y, distance);
}

/// Pulls the keyed hue out of a pixel that kept some of it.
///
/// A green screen leaves green on edges and reflections. Desaturating towards the
/// pixel's own luma by the spill amount removes the cast without changing what
/// the pixel is a picture of, which is why spill suppression is separate from the
/// matte: one decides where a pixel exists, the other what colour it is.
fn suppress_spill(rgb: vec3<f32>, key_chroma: vec2<f32>, amount: f32) -> vec3<f32> {
    if (amount <= 0.0) {
        return rgb;
    }
    let chroma = vec2<f32>(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.5 * rgb.b,
        0.5 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
    );
    let towards_key = dot(chroma, key_chroma) > 0.0;
    if (!towards_key) {
        return rgb;
    }
    let luma = 0.299 * rgb.r + 0.587 * rgb.g + 0.114 * rgb.b;
    return mix(rgb, vec3<f32>(luma), amount);
}

/// Mask coverage for a fragment, in the layer's own untransformed space.
///
/// The mask is a property of the layer, not of the canvas: `uv` runs 0..1 across
/// the source picture, so moving, scaling or rotating the clip carries the mask
/// with it. `inside` is the normalised distance from the shape's centre along
/// its own axes — 1.0 exactly at the edge for both shapes — which is what lets
/// one feather ramp serve a rectangle and an ellipse alike.
fn mask_coverage(uv: vec2<f32>, rect: vec4<f32>, params: vec4<f32>) -> f32 {
    let shape = u32(params.x + 0.5);
    if (shape == 0u) {
        return 1.0;
    }
    var delta = uv - rect.xy;
    let angle = params.y;
    let cosine = cos(angle);
    let sine = sin(angle);
    delta = vec2<f32>(
        cosine * delta.x + sine * delta.y,
        -sine * delta.x + cosine * delta.y,
    );
    let half_size = max(rect.zw * 0.5, vec2<f32>(0.000001));
    var inside = 0.0;
    if (shape == 2u) {
        inside = length(delta / half_size);
    } else {
        let normalised = abs(delta) / half_size;
        inside = max(normalised.x, normalised.y);
    }
    let feather = clamp(params.z, 0.0, 0.999);
    var coverage = 1.0 - smoothstep(1.0 - feather, 1.0, inside);
    if (params.w > 0.5) {
        coverage = 1.0 - coverage;
    }
    return coverage;
}


@group(0) @binding(0) var luma: texture_2d<f32>;
@group(0) @binding(1) var chroma: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;
@group(0) @binding(3) var<uniform> settings: LayerSettings;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    // A QUAD, not the fullscreen triangle. The triangle's hypotenuse lies
    // outside the viewport only at full size: scale it to 50 % and the diagonal
    // runs from (1.5, -0.5) to (-0.5, 1.5), cutting a wedge out of the layer's
    // bottom-right corner. Every scaled or corner-placed layer was therefore a
    // triangle with one diagonal edge — the arithmetic below is unchanged, only
    // the geometry it is applied to.
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let corner = corners[index];
    let uv = vec2<f32>((corner.x + 1.0) * 0.5, (1.0 - corner.y) * 0.5);
    // The pin moves the layer's own four corners, so it is applied here at the
    // start of the chain: position, scale, rotation and anchor then act on the
    // warped quad rather than on the rectangle it began as. The identity
    // homography divides by one and lands exactly back on `corner`.
    let pin_denominator = settings.pin_x.w * uv.x + settings.pin_y.w * uv.y + 1.0;
    let pinned_uv = vec2<f32>(
        (settings.pin_x.x * uv.x + settings.pin_x.y * uv.y + settings.pin_x.z) / pin_denominator,
        (settings.pin_y.x * uv.x + settings.pin_y.y * uv.y + settings.pin_y.z) / pin_denominator,
    );
    let point = vec2<f32>(pinned_uv.x * 2.0 - 1.0, 1.0 - pinned_uv.y * 2.0);
    let anchor = vec2<f32>(
        settings.rotation_anchor_aspect.y * 2.0 - 1.0,
        1.0 - settings.rotation_anchor_aspect.z * 2.0,
    );
    let aspect = settings.rotation_anchor_aspect.w;
    let aspect_scale = vec2<f32>(aspect, 1.0);
    let delta = (point - anchor) * aspect_scale;
    let scaled = delta * settings.translation_scale.zw;
    let angle = settings.rotation_anchor_aspect.x;
    let cosine = cos(angle);
    let sine = sin(angle);
    let rotated = vec2<f32>(
        cosine * scaled.x + sine * scaled.y,
        -sine * scaled.x + cosine * scaled.y,
    );
    var output: VertexOutput;
    // The clip-space `w` carries the pin's own denominator, which is exactly the
    // weight projective texture mapping needs: the rasteriser interpolates an
    // attribute as `sum(t_i * a_i / w_i) / sum(t_i / w_i)`, and that quotient
    // reproduces `a = (a·u + b·v + c) / (g·u + h·v + 1)` only when `w_i` is the
    // denominator at that vertex. With `w = 1` the picture would be stretched
    // linearly across two triangles and a steep pin would show a seam down the
    // diagonal. The identity homography leaves the denominator at 1, so an
    // unpinned layer takes exactly the arithmetic it took before. A denominator
    // at or below zero has no finite preimage, so it is floored: the vertex then
    // lands far outside the viewport and is clipped, which is what a pin folded
    // inside out should do.
    let weight = max(pin_denominator, 0.000001);
    output.position = vec4<f32>(
        (anchor + rotated / aspect_scale + settings.translation_scale.xy) * weight,
        0.0,
        weight,
    );
    output.uv = uv;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let crop_size = vec2<f32>(1.0) - settings.crop.xy - settings.crop.zw;
    let source_uv = settings.crop.xy + input.uv * crop_size;
    let luma_sample = textureSample(luma, source_sampler, source_uv).r;
    let chroma_sample = textureSample(chroma, source_sampler, source_uv).rg;
    let y = (luma_sample * 255.0 - 16.0) / 219.0;
    let u = (chroma_sample.x * 255.0 - 128.0) / 224.0;
    let v = (chroma_sample.y * 255.0 - 128.0) / 224.0;
    let rgb = vec3<f32>(
        y + 1.4020 * v,
        y - 0.3441 * u - 0.7141 * v,
        y + 1.7720 * u,
    );
    let coverage = mask_coverage(input.uv, settings.mask_rect, settings.mask_params);
    var tinted = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    var alpha = settings.opacity.x * coverage;
    if (settings.key_chroma.z > 0.0 || settings.key_chroma.w > 0.0) {
        let key_chroma = settings.key_chroma.xy;
        alpha *= chroma_coverage(tinted, key_chroma, settings.key_chroma.zw);
        tinted = suppress_spill(tinted, key_chroma, settings.key_params.x);
    }
    return vec4<f32>(tinted, alpha);
}
"#;

/// How the device draws one adjustment boundary: pointwise runs around a blur.
///
/// `before` and `after` are the effect runs on either side of the blur, in the
/// order the CPU applies them. `None` for a side means nothing to draw there.
struct BoundaryPlan {
    /// The boundary's passes, in the order the host applies them.
    steps: Vec<PlanStep>,
}

/// One pass of a boundary plan.
///
/// A boundary is a LIST rather than a before-run, one stage and an after-run,
/// because a stack may hold two neighbourhood effects — a sharpen followed by a
/// clarity, say — and the host applies them in order. Each step is individually
/// byte-identical to the host's own pass, so a list of them is byte-identical
/// without any new argument: composition of exact functions is exact.
enum PlanStep {
    /// A run of per-pixel effects, drawn in ONE pass.
    Pointwise(Vec<EffectReference>),
    /// One neighbourhood effect and the passes it costs.
    Stage(NeighbourhoodStage),
}

/// Which of sharpen's three per-pixel steps a pass draws.
///
/// One shader rather than three, because they share the two-texture-and-a-uniform
/// layout and differ only in arithmetic: the host's sharpen is
/// `premultiply_banded` → blur → mask → `un_premultiply_banded`, so the device draws the
/// same four things in the same order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SharpenStep {
    /// Premultiply the picture before the blur.
    Premultiply,
    /// The mask itself: picture plus gain times its difference from the blur.
    Mask,
    /// The host's closing un-premultiply.
    Unpremultiply,
}

/// The neighbourhood effect a plan draws, once it is known to be drawable.
///
/// One field rather than a radius plus two options: the effect either blurs, reads a
/// blurred copy beside the picture, or thresholds and adds — and those are three
/// different pass counts, so encoding them as independent optional fields would admit
/// states that cannot exist.
enum NeighbourhoodStage {
    /// Two box legs at this radius.
    Blur(u32),
    /// Two legs, then a luminance difference against the picture.
    Clarity { radius: u32, amount: f32 },
    /// Isolate, two legs, add back.
    Glow { radius: u32, amount: f32 },
    /// A neighbourhood effect whose radius scaled to zero: it draws nothing, so the
    /// runs around it are the whole boundary.
    Nothing,
    /// Film grain: one fragment per pixel over a cell hash, so ONE pass.
    Grain { amount: f32, cell: u8 },
    /// The unsharp mask: a blur of the premultiplied picture, the mask, and the host's
    /// closing un-premultiply.
    Sharpen { radius: u32, amount: f32 },
    /// The VHS look: integer chroma displacement plus per-row darkening, ONE pass.
    Vhs { chroma: usize, scanlines: u16 },
}

impl NeighbourhoodStage {
    /// How many device passes the stage itself costs.
    pub(crate) const fn passes(&self) -> usize {
        match self {
            Self::Blur(_) => 2,
            Self::Clarity { .. } => 3,
            Self::Glow { .. } => 4,
            Self::Nothing => 0,
            Self::Grain { .. } => 1,
            Self::Sharpen { .. } => 4,
            Self::Vhs { .. } => 1,
        }
    }
}

impl BoundaryPlan {
    /// How many device passes this plan costs, so a lane can assert the count.
    ///
    /// The lanes read the count back through `RenderDevice::blurred_adjustments`
    /// rather than through this method, so it is the plan's own record of its cost
    /// and `pub(crate)` keeps it honest for the unit tests beside it.
    pub(crate) fn passes(&self) -> usize {
        self.steps
            .iter()
            .map(|step| match step {
                PlanStep::Pointwise(_) => 1,
                PlanStep::Stage(stage) => stage.passes(),
            })
            .sum()
    }
}

/// The picture a GPU layer pass starts from: decoded RGBA pixels or a texture
/// that is already on the device (the 3D scene target).
#[derive(Clone, Copy)]
pub enum LayerImage<'a> {
    Pixels {
        width: u32,
        height: u32,
        pixels: &'a [u8],
    },
    Texture {
        texture: &'a wgpu::Texture,
        width: u32,
        height: u32,
    },
}

/// Everything a per-clip visual pass may apply, in the same order the CPU
/// pipeline uses: clip effects, wheels/curves/LUT, transitions, then track
/// effects.
pub struct LayerRequest<'a> {
    pub effects: &'a [EffectReference],
    pub bypassed: u32,
    pub transitions: &'a [VisualTransition],
    pub scale: RenderScale,
    pub grade: GradeControls<'a>,
    pub track_effects: &'a [EffectReference],
    pub track_bypassed: u32,
}

/// One pass of a GPU layer plan.
enum LayerPlanStep<'a> {
    Pointwise {
        effects: Vec<EffectReference>,
        grade: Option<GradeControls<'a>>,
    },
    Stage(NeighbourhoodStage),
    Transition(VisualTransition),
}

/// Whether a clip's stack can run entirely on the GPU. Exposed so the 3D route
/// can decide before rendering whether to keep its texture or take the readback
/// fallback.
pub fn layer_gpu_supported(
    width: u32,
    height: u32,
    effects: &[EffectReference],
    bypassed: u32,
    transitions: &[VisualTransition],
    scale: RenderScale,
    grade: GradeControls<'_>,
    track_effects: &[EffectReference],
    track_bypassed: u32,
) -> bool {
    matches!(
        build_layer_plan(
            width,
            height,
            effects,
            bypassed,
            transitions,
            scale,
            grade,
            track_effects,
            track_bypassed,
        ),
        Ok(Some(plan)) if !plan.is_empty()
    )
}

impl RenderDevice {
    /// Returns the backends compiled into this crate for the current target.
    pub const fn compiled_backends() -> wgpu::Backends {
        wgpu::Instance::enabled_backend_features()
    }

    /// Names of the native backends this build can open, in report order.
    ///
    /// The Settings report and the logs share these names instead of letting
    /// each caller format `wgpu::Backend` its own way.
    pub fn compiled_backend_names() -> Vec<&'static str> {
        let backends = Self::compiled_backends();
        [
            (wgpu::Backends::METAL, "metal"),
            (wgpu::Backends::VULKAN, "vulkan"),
            (wgpu::Backends::DX12, "dx12"),
            (wgpu::Backends::GL, "gles"),
        ]
        .into_iter()
        .filter_map(|(flag, name)| backends.contains(flag).then_some(name))
        .collect()
    }

    /// Maps a backend wire name to the flag it selects.
    ///
    /// Settings stores the name the report prints, so both sides agree on
    /// `metal`, `vulkan`, `dx12` and `gles`; unknown names select nothing.
    pub fn backend_flag(name: &str) -> Option<wgpu::Backends> {
        match name {
            "metal" => Some(wgpu::Backends::METAL),
            "vulkan" => Some(wgpu::Backends::VULKAN),
            "dx12" => Some(wgpu::Backends::DX12),
            "gles" => Some(wgpu::Backends::GL),
            _ => None,
        }
    }

    /// Creates a device using the compiled native backends.
    pub async fn new() -> Result<Self, RenderError> {
        Self::new_with_backends(Self::compiled_backends()).await
    }

    /// Creates a headless device using a caller-selected subset of compiled
    /// backends. No window or surface handle is required.
    pub async fn new_with_backends(backends: wgpu::Backends) -> Result<Self, RenderError> {
        let backends = backends & Self::compiled_backends();
        if backends.is_empty() {
            return Err(RenderError::NoCompiledBackend);
        }

        let mut trace_init = crate::trace::start();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        crate::trace::record_at("rd_instance", trace_init.take());
        trace_init = crate::trace::start();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
            })
            .await
            .map_err(|error| RenderError::AdapterUnavailable {
                message: error.to_string(),
            })?;
        crate::trace::record_at("rd_adapter", trace_init.take());
        trace_init = crate::trace::start();
        let adapter_info = adapter.get_info();
        let limits = adapter.limits();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("or_render"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(limits.clone()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|error| RenderError::DeviceUnavailable {
                message: error.to_string(),
            })?;
        crate::trace::record_at("rd_device", trace_init.take());
        trace_init = crate::trace::start();
        let video_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.video_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let video_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.video_blit"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct LayerSettings {
    translation_scale: vec4<f32>,
    rotation_anchor_aspect: vec4<f32>,
    crop: vec4<f32>,
    /// `x` is opacity; `y` is the blend mode code.
    opacity: vec4<f32>,
    /// Mask centre and size in basis points over 10 000.
    mask_rect: vec4<f32>,
    /// Mask shape code, rotation in radians, feather, inverted flag.
    mask_params: vec4<f32>,
    /// Key chroma in CbCr, then `.z` similarity, `.w` smoothness.
    key_chroma: vec4<f32>,
    /// Spill amount in `.x`; the rest is reserved.
    key_params: vec4<f32>,
    /// The pin's homography on one axis, `[a, b, c, g]`, where the mapped
    /// coordinate is `(a·u + b·v + c) / (g·u + h·v + 1)`.
    pin_x: vec4<f32>,
    /// The same on the other axis, `[d, e, f, h]`.
    pin_y: vec4<f32>,
}


/// Chroma-key coverage for a fragment, in 0..1.
///
/// Evaluated on the chroma plane rather than in RGB: a green screen is not evenly
/// lit, and two pixels that differ only in brightness must share a matte. `CbCr`
/// is the key colour's chroma, `params.x` is the inner edge of the matte,
/// `params.y` its width, and `params.z` pulls the keyed hue out of what is left
/// so a green rim does not survive on a person's shoulder.
fn chroma_coverage(rgb: vec3<f32>, key_chroma: vec2<f32>, params: vec2<f32>) -> f32 {
    let chroma = vec2<f32>(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.5 * rgb.b,
        0.5 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
    );
    let distance = distance(chroma, key_chroma);
    if (params.y <= 0.0) {
        return select(1.0, 0.0, distance <= params.x);
    }
    return smoothstep(params.x, params.x + params.y, distance);
}

/// Pulls the keyed hue out of a pixel that kept some of it.
///
/// A green screen leaves green on edges and reflections. Desaturating towards the
/// pixel's own luma by the spill amount removes the cast without changing what
/// the pixel is a picture of, which is why spill suppression is separate from the
/// matte: one decides where a pixel exists, the other what colour it is.
fn suppress_spill(rgb: vec3<f32>, key_chroma: vec2<f32>, amount: f32) -> vec3<f32> {
    if (amount <= 0.0) {
        return rgb;
    }
    let chroma = vec2<f32>(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.5 * rgb.b,
        0.5 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
    );
    let towards_key = dot(chroma, key_chroma) > 0.0;
    if (!towards_key) {
        return rgb;
    }
    let luma = 0.299 * rgb.r + 0.587 * rgb.g + 0.114 * rgb.b;
    return mix(rgb, vec3<f32>(luma), amount);
}

/// Mask coverage for a fragment, in the layer's own untransformed space.
///
/// The mask is a property of the layer, not of the canvas: `uv` runs 0..1 across
/// the source picture, so moving, scaling or rotating the clip carries the mask
/// with it. `inside` is the normalised distance from the shape's centre along
/// its own axes — 1.0 exactly at the edge for both shapes — which is what lets
/// one feather ramp serve a rectangle and an ellipse alike.
fn mask_coverage(uv: vec2<f32>, rect: vec4<f32>, params: vec4<f32>) -> f32 {
    let shape = u32(params.x + 0.5);
    if (shape == 0u) {
        return 1.0;
    }
    var delta = uv - rect.xy;
    let angle = params.y;
    let cosine = cos(angle);
    let sine = sin(angle);
    delta = vec2<f32>(
        cosine * delta.x + sine * delta.y,
        -sine * delta.x + cosine * delta.y,
    );
    let half_size = max(rect.zw * 0.5, vec2<f32>(0.000001));
    var inside = 0.0;
    if (shape == 2u) {
        inside = length(delta / half_size);
    } else {
        let normalised = abs(delta) / half_size;
        inside = max(normalised.x, normalised.y);
    }
    let feather = clamp(params.z, 0.0, 0.999);
    var coverage = 1.0 - smoothstep(1.0 - feather, 1.0, inside);
    if (params.w > 0.5) {
        coverage = 1.0 - coverage;
    }
    return coverage;
}


@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> settings: LayerSettings;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    // A QUAD, not the fullscreen triangle. The triangle's hypotenuse lies
    // outside the viewport only at full size: scale it to 50 % and the diagonal
    // runs from (1.5, -0.5) to (-0.5, 1.5), cutting a wedge out of the layer's
    // bottom-right corner. Every scaled or corner-placed layer was therefore a
    // triangle with one diagonal edge — the arithmetic below is unchanged, only
    // the geometry it is applied to.
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let corner = corners[index];
    let uv = vec2<f32>((corner.x + 1.0) * 0.5, (1.0 - corner.y) * 0.5);
    // The pin moves the layer's own four corners, so it is applied here at the
    // start of the chain: position, scale, rotation and anchor then act on the
    // warped quad rather than on the rectangle it began as. The identity
    // homography divides by one and lands exactly back on `corner`.
    let pin_denominator = settings.pin_x.w * uv.x + settings.pin_y.w * uv.y + 1.0;
    let pinned_uv = vec2<f32>(
        (settings.pin_x.x * uv.x + settings.pin_x.y * uv.y + settings.pin_x.z) / pin_denominator,
        (settings.pin_y.x * uv.x + settings.pin_y.y * uv.y + settings.pin_y.z) / pin_denominator,
    );
    let point = vec2<f32>(pinned_uv.x * 2.0 - 1.0, 1.0 - pinned_uv.y * 2.0);
    let anchor = vec2<f32>(
        settings.rotation_anchor_aspect.y * 2.0 - 1.0,
        1.0 - settings.rotation_anchor_aspect.z * 2.0,
    );
    let aspect = settings.rotation_anchor_aspect.w;
    let aspect_scale = vec2<f32>(aspect, 1.0);
    let delta = (point - anchor) * aspect_scale;
    let scaled = delta * settings.translation_scale.zw;
    let angle = settings.rotation_anchor_aspect.x;
    let cosine = cos(angle);
    let sine = sin(angle);
    let rotated = vec2<f32>(
        cosine * scaled.x + sine * scaled.y,
        -sine * scaled.x + cosine * scaled.y,
    );
    var output: VertexOutput;
    // The clip-space `w` carries the pin's own denominator, which is exactly the
    // weight projective texture mapping needs: the rasteriser interpolates an
    // attribute as `sum(t_i * a_i / w_i) / sum(t_i / w_i)`, and that quotient
    // reproduces `a = (a·u + b·v + c) / (g·u + h·v + 1)` only when `w_i` is the
    // denominator at that vertex. With `w = 1` the picture would be stretched
    // linearly across two triangles and a steep pin would show a seam down the
    // diagonal. The identity homography leaves the denominator at 1, so an
    // unpinned layer takes exactly the arithmetic it took before. A denominator
    // at or below zero has no finite preimage, so it is floored: the vertex then
    // lands far outside the viewport and is clipped, which is what a pin folded
    // inside out should do.
    let weight = max(pin_denominator, 0.000001);
    output.position = vec4<f32>(
        (anchor + rotated / aspect_scale + settings.translation_scale.xy) * weight,
        0.0,
        weight,
    );
    output.uv = uv;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let crop_size = vec2<f32>(1.0) - settings.crop.xy - settings.crop.zw;
    let source_uv = settings.crop.xy + input.uv * crop_size;
    var color = textureSample(source, source_sampler, source_uv);
    color.a *= settings.opacity.x;
    color.a *= mask_coverage(input.uv, settings.mask_rect, settings.mask_params);
    if (settings.key_chroma.z > 0.0 || settings.key_chroma.w > 0.0) {
        let key_chroma = settings.key_chroma.xy;
        color.a *= chroma_coverage(color.rgb, key_chroma, settings.key_chroma.zw);
        color = vec4<f32>(suppress_spill(color.rgb, key_chroma, settings.key_params.x), color.a);
    }
    return color;
}
"#
                .into(),
            ),
        });
        let video_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.video_pipeline_layout"),
                bind_group_layouts: &[&video_bind_group_layout],
                push_constant_ranges: &[],
            });
        let video_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.video_pipeline"),
            layout: Some(&video_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &video_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &video_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let video_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("or_render.video_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let nv12_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.nv12_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        crate::trace::record_at("rd_video_pipeline", trace_init.take());
        trace_init = crate::trace::start();
        let nv12_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.nv12_shader"),
            source: wgpu::ShaderSource::Wgsl(NV12_SHADER.into()),
        });
        let nv12_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("or_render.nv12_pipeline_layout"),
            bind_group_layouts: &[&nv12_bind_group_layout],
            push_constant_ranges: &[],
        });
        let nv12_pipeline =
            |label: &str, entry_point: &str, format: wgpu::TextureFormat| -> wgpu::RenderPipeline {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&nv12_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &nv12_shader,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &nv12_shader,
                        entry_point: Some(entry_point),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
            };
        let nv12_luma_pipeline = nv12_pipeline(
            "or_render.nv12_luma_pipeline",
            "fs_luma",
            wgpu::TextureFormat::R8Unorm,
        );
        let nv12_chroma_pipeline = nv12_pipeline(
            "or_render.nv12_chroma_pipeline",
            "fs_chroma",
            wgpu::TextureFormat::Rg8Unorm,
        );

        let nv12_compute_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.nv12_compute_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        crate::trace::record_at("rd_nv12_pipelines", trace_init.take());
        trace_init = crate::trace::start();
        let nv12_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.nv12_compute_shader"),
            source: wgpu::ShaderSource::Wgsl(NV12_COMPUTE_SHADER.into()),
        });
        let nv12_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.nv12_compute_pipeline_layout"),
                bind_group_layouts: &[&nv12_compute_bind_group_layout],
                push_constant_ranges: &[],
            });
        let nv12_compute_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("or_render.nv12_compute_pipeline"),
                layout: Some(&nv12_compute_pipeline_layout),
                module: &nv12_compute_shader,
                entry_point: Some("convert"),
                compilation_options: Default::default(),
                cache: None,
            });

        let yuv10_compute_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.yuv10_compute_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let yuv10_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.yuv10_compute_shader"),
            source: wgpu::ShaderSource::Wgsl(YUV10_COMPUTE_SHADER.into()),
        });
        let yuv10_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.yuv10_compute_pipeline_layout"),
                bind_group_layouts: &[&yuv10_compute_bind_group_layout],
                push_constant_ranges: &[],
            });
        let yuv10_compute_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("or_render.yuv10_compute_pipeline"),
                layout: Some(&yuv10_compute_pipeline_layout),
                module: &yuv10_compute_shader,
                entry_point: Some("convert"),
                compilation_options: Default::default(),
                cache: None,
            });

        let nv12_layer_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.nv12_layer_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        crate::trace::record_at("rd_nv12_compute", trace_init.take());
        trace_init = crate::trace::start();
        let nv12_layer_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.nv12_layer_shader"),
            source: wgpu::ShaderSource::Wgsl(NV12_LAYER_SHADER.into()),
        });
        let nv12_layer_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.nv12_layer_pipeline_layout"),
                bind_group_layouts: &[&nv12_layer_bind_group_layout],
                push_constant_ranges: &[],
            });
        let nv12_layer_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.nv12_layer_pipeline"),
            layout: Some(&nv12_layer_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &nv12_layer_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &nv12_layer_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // The blend pipeline copies the RGBA layout and adds the backdrop the
        // fragment stage samples. Blending is off because the shader does the
        // composite itself; leaving hardware alpha blending on would apply the
        // source-over a second time.
        let blend_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.blend_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let blend_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.blend_layer"),
            source: wgpu::ShaderSource::Wgsl(BLEND_LAYER_SHADER.into()),
        });
        let blend_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.blend_pipeline_layout"),
                bind_group_layouts: &[&blend_bind_group_layout],
                push_constant_ranges: &[],
            });
        let blend_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.blend_pipeline"),
            layout: Some(&blend_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blend_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &blend_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    // The shader composites; hardware blending must not.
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

        let grade_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.grade_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let grade_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.grade"),
            source: wgpu::ShaderSource::Wgsl(GRADE_SHADER.into()),
        });
        let grade_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.grade_pipeline_layout"),
                bind_group_layouts: &[&grade_bind_group_layout],
                push_constant_ranges: &[],
            });
        let grade_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.grade_pipeline"),
            layout: Some(&grade_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &grade_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &grade_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    // The pass rewrites the picture; hardware blending must not
                    // mix it with what the target held.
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

        let layer_grade_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.layer_grade_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D1,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D1,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        let layer_grade_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.layer_grade"),
            source: wgpu::ShaderSource::Wgsl(LAYER_GRADE_SHADER.into()),
        });
        let layer_grade_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.layer_grade_pipeline_layout"),
                bind_group_layouts: &[&layer_grade_bind_group_layout],
                push_constant_ranges: &[],
            });
        let layer_grade_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.layer_grade_pipeline"),
            layout: Some(&layer_grade_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &layer_grade_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &layer_grade_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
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

        let transition_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.transition_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let transition_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.transition"),
            source: wgpu::ShaderSource::Wgsl(TRANSITION_SHADER.into()),
        });
        let transition_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.transition_pipeline_layout"),
                bind_group_layouts: &[&transition_bind_group_layout],
                push_constant_ranges: &[],
            });
        let transition_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.transition_pipeline"),
            layout: Some(&transition_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &transition_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &transition_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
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

        let make_dummy_texture = |label: &str,
                                  dimension: wgpu::TextureDimension,
                                  size: wgpu::Extent3d,
                                  format: wgpu::TextureFormat| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        };
        let dummy_curve_view = make_dummy_texture(
            "or_render.dummy_curves",
            wgpu::TextureDimension::D1,
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let dummy_lut_cube_view = make_dummy_texture(
            "or_render.dummy_lut_cube",
            wgpu::TextureDimension::D3,
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            wgpu::TextureFormat::Rgba32Float,
        );
        let dummy_lut_ramp_view = make_dummy_texture(
            "or_render.dummy_lut_ramp",
            wgpu::TextureDimension::D1,
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            wgpu::TextureFormat::Rgba32Float,
        );
        let transition_dummy_buffer =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.transition_dummy_shifts"),
                contents: &0_i32.to_le_bytes(),
                usage: wgpu::BufferUsages::STORAGE,
            });

        // The blur pipeline shares the grade pipeline's shape — one texture in,
        // one uniform, one full-frame triangle out — because a boundary that can
        // afford one can afford the other.
        let blur_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.blur_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let blur_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.blur"),
            source: wgpu::ShaderSource::Wgsl(BLUR_SHADER.into()),
        });
        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("or_render.blur_pipeline_layout"),
            bind_group_layouts: &[&blur_bind_group_layout],
            push_constant_ranges: &[],
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.blur_pipeline"),
            layout: Some(&blur_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blur_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &blur_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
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

        let clarity_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.clarity_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let clarity_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.clarity"),
            source: wgpu::ShaderSource::Wgsl(CLARITY_SHADER.into()),
        });
        let clarity_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.clarity_pipeline_layout"),
                bind_group_layouts: &[&clarity_bind_group_layout],
                push_constant_ranges: &[],
            });
        let clarity_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.clarity_pipeline"),
            layout: Some(&clarity_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &clarity_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &clarity_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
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

        // Glow shares the clarity layout's SHAPE — two textures and a uniform — so
        // the two pipelines share one bind group layout rather than declaring a
        // second identical one.
        let glow_bind_group_layout = clarity_bind_group_layout.clone();
        let glow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.glow"),
            source: wgpu::ShaderSource::Wgsl(GLOW_SHADER.into()),
        });
        let glow_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("or_render.glow_pipeline_layout"),
            bind_group_layouts: &[&glow_bind_group_layout],
            push_constant_ranges: &[],
        });
        let glow_targets = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let glow_isolate_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("or_render.glow_isolate_pipeline"),
                layout: Some(&glow_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &glow_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &glow_shader,
                    entry_point: Some("fs_isolate"),
                    compilation_options: Default::default(),
                    targets: &glow_targets,
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
        let glow_combine_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("or_render.glow_combine_pipeline"),
                layout: Some(&glow_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &glow_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &glow_shader,
                    entry_point: Some("fs_combine"),
                    compilation_options: Default::default(),
                    targets: &glow_targets,
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        // Grain needs one texture and one uniform, so it declares its own layout
        // rather than borrowing the two-texture one.
        let grain_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("or_render.grain_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let grain_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.grain"),
            source: wgpu::ShaderSource::Wgsl(GRAIN_SHADER.into()),
        });
        let grain_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.grain_pipeline_layout"),
                bind_group_layouts: &[&grain_bind_group_layout],
                push_constant_ranges: &[],
            });
        let grain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.grain_pipeline"),
            layout: Some(&grain_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &grain_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &grain_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &glow_targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Sharpen reads two pictures and a uniform, so it shares the clarity
        // layout's shape exactly and borrows it.
        let sharpen_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.sharpen"),
            source: wgpu::ShaderSource::Wgsl(SHARPEN_SHADER.into()),
        });
        let sharpen_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("or_render.sharpen_pipeline_layout"),
                bind_group_layouts: &[&clarity_bind_group_layout],
                push_constant_ranges: &[],
            });
        let sharpen_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.sharpen_pipeline"),
            layout: Some(&sharpen_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &sharpen_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sharpen_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &glow_targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let premultiply_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.premultiply_pipeline"),
            layout: Some(&sharpen_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &sharpen_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sharpen_shader,
                entry_point: Some("fs_premultiply"),
                compilation_options: Default::default(),
                targets: &glow_targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let unpremultiply_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("or_render.unpremultiply_pipeline"),
                layout: Some(&sharpen_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &sharpen_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &sharpen_shader,
                    entry_point: Some("fs_unpremultiply"),
                    compilation_options: Default::default(),
                    targets: &glow_targets,
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let vhs_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("or_render.vhs"),
            source: wgpu::ShaderSource::Wgsl(VHS_SHADER.into()),
        });
        let vhs_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("or_render.vhs_pipeline_layout"),
            bind_group_layouts: &[&grain_bind_group_layout],
            push_constant_ranges: &[],
        });
        let vhs_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("or_render.vhs_pipeline"),
            layout: Some(&vhs_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vhs_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &vhs_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &glow_targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        crate::trace::record_at("rd_nv12_layer", trace_init.take());
        let adapter_info = RenderAdapterInfo {
            name: adapter_info.name,
            driver: adapter_info.driver,
            driver_info: adapter_info.driver_info,
            backend: adapter_info.backend,
            device_type: adapter_info.device_type,
        };
        eprintln!(
            "OR_RENDER_ADAPTER name={} type={} backend={} driver={}",
            adapter_info.name(),
            adapter_info.device_type_name(),
            adapter_info.backend_name(),
            adapter_info.driver()
        );
        Ok(Self {
            _instance: instance,
            _adapter: adapter,
            device,
            queue,
            video_bind_group_layout,
            video_pipeline,
            video_sampler,
            nv12_bind_group_layout,
            nv12_luma_pipeline,
            nv12_chroma_pipeline,
            nv12_compute_bind_group_layout,
            nv12_compute_pipeline,
            yuv10_compute_bind_group_layout,
            yuv10_compute_pipeline,
            nv12_layer_bind_group_layout,
            nv12_layer_pipeline,
            blend_bind_group_layout,
            blend_pipeline,
            grade_bind_group_layout,
            grade_pipeline,
            layer_grade_bind_group_layout,
            layer_grade_pipeline,
            transition_bind_group_layout,
            transition_pipeline,
            dummy_curve_view,
            dummy_lut_cube_view,
            dummy_lut_ramp_view,
            transition_dummy_buffer,
            grade_texture_cache: Mutex::new(GradeTextureCache::default()),
            blur_bind_group_layout,
            blur_pipeline,
            clarity_bind_group_layout,
            clarity_pipeline,
            glow_bind_group_layout,
            glow_isolate_pipeline,
            glow_combine_pipeline,
            grain_bind_group_layout,
            grain_pipeline,
            vhs_pipeline,
            sharpen_pipeline,
            unpremultiply_pipeline,
            premultiply_pipeline,
            nv12_scratches: std::sync::Arc::new(Nv12ScratchPool::default()),
            yuv10_scratches: std::sync::Arc::new(Yuv10ScratchPool::default()),
            rgba_readbacks: std::sync::Arc::new(RgbaReadbackPool::default()),
            nv12_mode: std::sync::atomic::AtomicU8::new(0),
            compositor_pool: std::sync::Arc::new(Mutex::new(CompositorPool::default())),
            user_shader_pipelines: Mutex::new(UserShaderPipelineCache::default()),
            adapter_info,
            limits,
        })
    }

    /// The device this process renders with, created once.
    ///
    /// A verb that draws one picture should not pay to stand up a Vulkan device twice,
    /// and two devices on one integrated GPU is the shape that crashed the test binaries
    /// (see `crates/or_render/tests/support/mod.rs`). Reported as a `String` because the
    /// first failure is remembered: a host with no adapter must not retry for every call.
    pub fn shared() -> Result<&'static Self, String> {
        static DEVICE: std::sync::OnceLock<Result<RenderDevice, String>> =
            std::sync::OnceLock::new();
        DEVICE
            .get_or_init(|| block_on_ready(Self::new()).map_err(|error| error.to_string()))
            .as_ref()
            .map_err(String::clone)
    }

    pub fn adapter_info(&self) -> &RenderAdapterInfo {
        &self.adapter_info
    }

    pub const fn limits(&self) -> &wgpu::Limits {
        &self.limits
    }

    /// Renders one immutable graph input to an owned offscreen target.
    pub fn render(&self, input: RenderGraphInput) -> Result<RenderedFrame, RenderError> {
        RenderGraph.render(self, input)
    }

    /// Copies an offscreen target into a tightly-packed CPU buffer.
    ///
    /// This is an explicit diagnostic/readback path for headless tests and
    /// future encoders. Viewer presentation uses the surface contract instead
    /// and does not call this method per frame.
    pub fn readback(&self, frame: &RenderedFrame) -> Result<OffscreenReadback, RenderError> {
        if frame.surface.target() != PreviewSurfaceTarget::Offscreen {
            return Err(RenderError::ViewerSurfaceNotImplemented);
        }
        let pixels = self.readback_texture(&frame.target.texture, frame.surface.size())?;
        Ok(OffscreenReadback {
            surface: frame.surface,
            pixels,
        })
    }

    /// Copies one offscreen texture into a tightly-packed CPU buffer.
    fn readback_texture(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
    ) -> Result<Vec<u8>, RenderError> {
        // One implementation: the waiting form is the queued form resolved
        // immediately, so a difference between them cannot be a difference in how
        // a frame is copied or repacked.
        self.begin_texture_rgba(texture, size)?.resolve()
    }

    /// Composites software-decoded RGBA layers through wgpu and reads back the
    /// bounded CPU presentation frame required by the desktop texture fallback.
    pub fn render_rgba_layers(
        &self,
        snapshot: RenderSnapshot,
        size: RenderSize,
        layers: &[RgbaVideoLayer<'_>],
    ) -> Result<OffscreenReadback, RenderError> {
        let frame = RenderGraph.render_rgba_layers(self, snapshot, size, layers)?;
        self.readback(&frame)
    }

    /// Composites the same layers and returns an NV12 picture instead of RGBA.
    ///
    /// The conversion happens on the GPU, so an export reads back 3.1 MB of
    /// planes at 1080p instead of 8.3 MB of RGBA and then converts on the CPU.
    /// The pixels are the same composition: one renderer, one graph, two output
    /// layouts.
    pub fn render_rgba_layers_nv12(
        &self,
        snapshot: RenderSnapshot,
        size: RenderSize,
        layers: &[RgbaVideoLayer<'_>],
    ) -> Result<Nv12Planes, RenderError> {
        let frame = RenderGraph.render_rgba_layers(self, snapshot, size, layers)?;
        self.readback_nv12(&frame)
    }

    /// Converts an offscreen target into NV12 and reads back both planes.
    pub fn readback_nv12(&self, frame: &RenderedFrame) -> Result<Nv12Planes, RenderError> {
        if frame.surface.target() != PreviewSurfaceTarget::Offscreen {
            return Err(RenderError::ViewerSurfaceNotImplemented);
        }
        self.readback_texture_nv12(&frame.target.texture, frame.surface.size())
    }

    /// Starts the one-pass compute conversion into a tight NV12 buffer.
    ///
    /// The dispatch writes the luma plane and the interleaved chroma plane into
    /// one storage buffer, so the host copy is a single contiguous range and the
    /// compositor does not pay for two full-screen conversion passes plus two
    /// padded texture copies.
    fn begin_nv12_readback_compute(
        &self,
        source_view: &wgpu::TextureView,
        size: RenderSize,
    ) -> Result<PendingNv12Planes, RenderError> {
        let width = size.width();
        let height = size.height();
        let lease = self.nv12_scratches.lease(&self.device, size)?;
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.nv12_compute_bind_group"),
            layout: &self.nv12_compute_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lease.tight_buffer.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.nv12_compute_encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("or_render.nv12_compute_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.nv12_compute_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                width.div_ceil(4).div_ceil(8),
                height.div_ceil(2).div_ceil(8),
                1,
            );
        }
        encoder.copy_buffer_to_buffer(&lease.tight_buffer, 0, &lease.buffer, 0, lease.tight_size);
        let layout = Nv12ReadbackLayout::Tight {
            bytes: lease.tight_size,
        };
        self.submit_nv12_readback(lease, size, encoder, layout)
    }

    /// Starts the conversion with the two original render passes, for devices
    /// where that is measurably faster (the Windows Intel driver is one).
    fn begin_nv12_readback_passes(
        &self,
        source_view: &wgpu::TextureView,
        size: RenderSize,
    ) -> Result<PendingNv12Planes, RenderError> {
        let width = size.width();
        let height = size.height();
        let (chroma_width, chroma_height) = (width / 2, height / 2);
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("or_render.nv12_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            // Linear is required by the filtering slot this layout declares. Every
            // sample below lands on a texel centre, so the weights collapse and the
            // reading stays exact: one texel per output pixel, four per chroma pair.
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let lease = self.nv12_scratches.lease(&self.device, size)?;
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.nv12_bind_group"),
            layout: &self.nv12_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        // One encoder, one submit, one wait. Each of the two planes used to cost
        // its own submit and its own device poll, which put the render thread to
        // sleep twice per frame for work the GPU had already finished.
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.nv12_encoder"),
            });
        for (pipeline, view) in [
            (&self.nv12_luma_pipeline, &lease.luma_view),
            (&self.nv12_chroma_pipeline, &lease.chroma_view),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("or_render.nv12_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &lease.luma,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &lease.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(lease.luma_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &lease.chroma,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &lease.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: lease.chroma_offset,
                    bytes_per_row: Some(lease.chroma_row_bytes),
                    rows_per_image: Some(chroma_height),
                },
            },
            wgpu::Extent3d {
                width: chroma_width,
                height: chroma_height,
                depth_or_array_layers: 1,
            },
        );
        let layout = Nv12ReadbackLayout::Padded {
            luma_row_bytes: lease.luma_row_bytes,
            chroma_row_bytes: lease.chroma_row_bytes,
            chroma_offset: lease.chroma_offset,
        };
        self.submit_nv12_readback(lease, size, encoder, layout)
    }

    /// Submits one conversion and registers the readback mapping without
    /// waiting for it.
    ///
    /// Everything the frame needs is now either queued on the device or held by
    /// the returned [`PendingNv12Planes`], so the caller is free to start the
    /// next frame's decode and compositing while this conversion is still
    /// running. That is the whole point: the old readback blocked the render
    /// thread inside `poll` for the length of the GPU pass, and no CPU work was
    /// left to overlap with it.
    fn submit_nv12_readback(
        &self,
        lease: Nv12ScratchLease,
        size: RenderSize,
        encoder: wgpu::CommandEncoder,
        layout: Nv12ReadbackLayout,
    ) -> Result<PendingNv12Planes, RenderError> {
        let submission = self.queue.submit(Some(encoder.finish()));
        let (sender, mapping) = std::sync::mpsc::channel();
        lease
            .buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result.map_err(|error| error.to_string()));
            });
        Ok(PendingNv12Planes {
            size,
            lease: Some(lease),
            layout,
            submission,
            mapping: Some(mapping),
            device: self.device.clone(),
            resolved: false,
        })
    }

    /// Converts one offscreen RGBA texture into NV12 and reads back both planes.
    ///
    /// Both conversions produce the same bytes. Which one runs is measured once
    /// on this device with the frame size the export is about to use: the
    /// compute pass wins on Intel's Linux driver, the two render passes win on
    /// Intel's Windows driver, and neither is assumed from the backend name
    /// (both report Vulkan).
    fn readback_texture_nv12(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
    ) -> Result<Nv12Planes, RenderError> {
        self.begin_texture_nv12(texture, size)?.resolve()
    }

    /// Queues the conversion of one RGBA texture and returns the pending
    /// readback instead of waiting for it.
    fn begin_texture_nv12(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
    ) -> Result<PendingNv12Planes, RenderError> {
        let trace_begin = crate::trace::start();
        let pending = self.begin_texture_nv12_inner(texture, size);
        crate::trace::record_at("nv12_begin", trace_begin);
        pending
    }

    fn begin_texture_nv12_inner(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
    ) -> Result<PendingNv12Planes, RenderError> {
        let width = size.width();
        let height = size.height();
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(RenderError::OddSizeForNv12 { size });
        }
        let source_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        if !width.is_multiple_of(4) {
            return self.begin_nv12_readback_passes(&source_view, size);
        }
        match self.nv12_mode.load(std::sync::atomic::Ordering::Relaxed) {
            1 => self.begin_nv12_readback_compute(&source_view, size),
            2 => self.begin_nv12_readback_passes(&source_view, size),
            _ => match self.choose_nv12_mode(&source_view, size) {
                1 => self.begin_nv12_readback_compute(&source_view, size),
                _ => self.begin_nv12_readback_passes(&source_view, size),
            },
        }
    }

    /// Times both conversions on this frame and remembers the faster one.
    ///
    /// Runs once per device. Each path converts twice: the first call pays for
    /// the lazily built scratch buffers and bind groups, the second is the
    /// steady state the export will see.
    fn choose_nv12_mode(&self, source_view: &wgpu::TextureView, size: RenderSize) -> u8 {
        let run = |compute: bool| -> Option<std::time::Duration> {
            let begin = |this: &Self| {
                if compute {
                    this.begin_nv12_readback_compute(source_view, size)
                } else {
                    this.begin_nv12_readback_passes(source_view, size)
                }
            };
            begin(self).ok()?.resolve().ok()?;
            let started = std::time::Instant::now();
            begin(self).ok()?.resolve().ok()?;
            Some(started.elapsed())
        };
        let compute_time = run(true);
        let passes_time = run(false);
        let mode = match (compute_time, passes_time) {
            (Some(compute), Some(passes)) => {
                if compute <= passes {
                    1
                } else {
                    2
                }
            }
            (Some(_), None) => 1,
            (None, Some(_)) => 2,
            (None, None) => 2,
        };
        self.nv12_mode
            .store(mode, std::sync::atomic::Ordering::Relaxed);
        mode
    }

    /// Composites a stack and QUEUES the RGBA readback instead of waiting for it.
    ///
    /// The NV12 export path has been pipelined since the pending-conversion
    /// round: the conversion is submitted and the frame is resolved on the
    /// writer thread a frame later, so the GPU pass overlaps the next frame's
    /// decode and compositing. The packed path — which is every FFV1 and VP9
    /// delivery — never got that, and the same measurement says it should: on
    /// the Debian host's UHD 770 at 1920x1080 the wait inside this call is
    /// 7.9 ms of a 15.3 ms render, and a lane that interleaves CPU work with a
    /// queued readback measures it 1.80x faster than waiting inside the call.
    ///
    /// The contract is the same as the NV12 one: everything is queued or held by
    /// the returned [`PendingRgbaPixels`], and the caller may start the next
    /// frame before resolving this one.
    pub fn composite_layers_pending(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        background: SyntheticColor,
    ) -> Result<PendingRgbaPixels, RenderError> {
        let target = self.checkout_target(size)?;
        let pending = self
            .compose_into_on(size, layers, &target.view, background)
            .and_then(|()| self.begin_texture_rgba(&target.texture, size));
        // The copy is submitted, so the queue still reads this target after it
        // goes back to the pool; a later frame reusing it is ordered behind that
        // read by the queue, not by this function.
        self.return_target(target);
        pending
    }

    /// Queues a copy of one composited texture into a CPU-readable buffer.
    fn begin_texture_rgba(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
    ) -> Result<PendingRgbaPixels, RenderError> {
        let trace_alloc = crate::trace::start();
        let lease = self.rgba_readbacks.lease(&self.device, size)?;
        crate::trace::record_at("rb_alloc", trace_alloc);
        let padded_bytes_per_row = lease.padded_bytes_per_row;
        let trace_copy = crate::trace::start();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.readback_pending_encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &lease.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(size.height()),
                },
            },
            wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
        );
        let submission = self.queue.submit(Some(encoder.finish()));
        crate::trace::record_at("rb_copy_submit", trace_copy);
        let (sender, mapping) = mpsc::channel();
        lease
            .buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result.map_err(|error| error.to_string()));
            });
        Ok(PendingRgbaPixels {
            size,
            lease: Some(lease),
            submission,
            mapping: Some(mapping),
            device: self.device.clone(),
            resolved: false,
        })
    }

    /// Composites a mixed RGBA/NV12 layer stack and reads the result back as
    /// RGBA. Targets and source textures come from the pool, so a long export
    /// stops allocating a texture per layer per frame.
    pub fn composite_layers(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
    ) -> Result<OffscreenReadback, RenderError> {
        self.composite_layers_on(size, layers, SyntheticColor::BLACK)
    }

    /// Composites over a stated background instead of opaque black.
    ///
    /// The clear colour is what a frame with nothing under it becomes. Opaque
    /// black is right for a delivery: every pixel of a picture must be a pixel.
    /// It is WRONG for a matte pass — a PNG sequence, an overlay, a render whose
    /// alpha somebody erases a background with — because the first clear then
    /// decides the result, and every frame comes back fully opaque no matter how
    /// little was drawn on it. The clear carries the colour, and a transparent
    /// background also needs the accumulated alpha divided back out on the way
    /// home: hardware alpha blending accumulates premultiplied, so a half-covering
    /// glyph on a transparent frame would otherwise be stored as half-dark.
    pub fn composite_layers_on(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        background: SyntheticColor,
    ) -> Result<OffscreenReadback, RenderError> {
        let mut pixels = self.composite_segmented_on(size, layers, background)?;
        if background.channels()[3] != u8::MAX {
            un_premultiply_in_place(&mut pixels);
        }
        Ok(OffscreenReadback {
            surface: PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
            pixels,
        })
    }

    /// Composites a stack whose every boundary is a device-drawable grade.
    ///
    /// `Ok(None)` means at least one boundary cannot be drawn on the device — a
    /// blur, a mask, a curve — and the caller must take the CPU path. It is a
    /// separate function rather than a branch inside the CPU loop because the two
    /// shapes keep their backdrop in different places: this one in a texture, that
    /// one in a `Vec<u8>`, and neither can be written in terms of the other.
    fn composite_segmented_graded(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        background: SyntheticColor,
    ) -> Result<Option<TargetTexture>, RenderError> {
        if !Self::has_adjustment(layers) {
            return Ok(None);
        }
        // Refuse the whole stack rather than the boundaries one at a time: a path
        // that drew two boundaries on the device and a third in the host would be
        // two implementations of the same grade in one frame, which is exactly the
        // drift the byte-identity lanes exist to prevent.
        for layer in layers {
            let CompositorLayer::Adjustment(adjustment) = layer else {
                continue;
            };
            // A boundary is drawable when the device can draw it EXACTLY: a PLAN of
            // ordered steps (runs of per-pixel effects around one or more
            // neighbourhood stages), or — for a stack that is per-pixel throughout —
            // the coefficient shader alone. Anything else refuses the whole stack,
            // because a path that drew some boundaries on the device and others in the
            // host would be two implementations of one grade in one frame.
            if Self::adjustment_device_plan(adjustment, adjustment.scale).is_none()
                && (!Self::adjustment_is_pointwise(adjustment)
                    || grade_uniform(adjustment.effects, adjustment.bypassed).is_none())
            {
                return Ok(None);
            }
        }
        let mut accumulation: Option<TargetTexture> = None;
        let mut start = 0_usize;
        let mut spare: Vec<TargetTexture> = Vec::new();
        let outcome = (|| -> Result<TargetTexture, RenderError> {
            let mut index = 0_usize;
            while index < layers.len() {
                if !matches!(layers[index], CompositorLayer::Adjustment(_)) {
                    index += 1;
                    continue;
                }
                // Adjacent boundaries have nothing between them, so the picture the
                // second one grades is the picture the first one produced. Two
                // per-pixel runs back to back are one per-pixel run, so the pair is
                // drawn ONCE — byte for byte identical, because no per-pixel pass
                // can see a neighbour. `fused_run` answers how many boundaries one
                // grade can carry and the effect list that draws them.
                // A blur boundary is its own pass: it draws a neighbourhood, so it
                // cannot be fused with a per-pixel one, and two blur boundaries in a
                // row would need a scratch target between them rather than a shared
                // coefficient table. `fused_run` therefore answers one for it.
                let CompositorLayer::Adjustment(boundary) = layers[index] else {
                    unreachable!("index starts on a boundary")
                };
                let plan = Self::adjustment_device_plan(&boundary, boundary.scale);
                let (run, effects, bypassed) = if plan.is_some() {
                    (1, boundary.effects.to_vec(), boundary.bypassed)
                } else {
                    fused_run(layers, index)
                        .unwrap_or_else(|| (1, boundary.effects.to_vec(), boundary.bypassed))
                };
                let composed = self.checkout_target(size)?;
                self.compose_into_over(
                    size,
                    &layers[start..index],
                    &composed.view,
                    background,
                    accumulation.as_ref().map(|backdrop| &backdrop.view),
                )?;
                if let Some(previous) = accumulation.take() {
                    spare.push(previous);
                }
                // A grade reads one view and writes another, so the segmented
                // picture ping-pongs between two pooled targets and nothing is
                // allocated per boundary.
                let graded = self.checkout_target(size)?;
                match plan {
                    Some(plan) => {
                        self.draw_boundary_plan(size, &plan, &composed.view, &graded.view)?;
                        BLURRED_ADJUSTMENTS.set(BLURRED_ADJUSTMENTS.get() + 1);
                    }
                    None => {
                        if !self.grade_target(
                            size,
                            &composed.view,
                            &graded.view,
                            &effects,
                            bypassed,
                        ) {
                            return Err(RenderError::InvalidVideoSettings);
                        }
                        GRADED_ADJUSTMENTS.set(GRADED_ADJUSTMENTS.get() + run);
                        GRADE_PASSES.set(GRADE_PASSES.get() + 1);
                    }
                }
                spare.push(composed);
                accumulation = Some(graded);
                start = index + run;
                index = start;
            }
            // A stack that ENDS on a boundary has nothing left to draw over the
            // graded picture, so reading that picture back directly saves a
            // full-frame blit. It is the common shape — an adjustment layer
            // dropped on the top of the stack — and the blit is 0.4-0.6 ms a frame
            // at 1080p, more than the grade itself.
            if start == layers.len()
                && let Some(graded) = accumulation.take()
            {
                return Ok(graded);
            }
            let finished = self.checkout_target(size)?;
            self.compose_into_over(
                size,
                &layers[start..],
                &finished.view,
                background,
                accumulation.as_ref().map(|backdrop| &backdrop.view),
            )?;
            Ok(finished)
        })();
        for target in spare.drain(..) {
            self.return_target(target);
        }
        if let Some(accumulation) = accumulation {
            self.return_target(accumulation);
        }
        outcome.map(Some)
    }

    /// Composites a stack that may contain adjustment layers.
    ///
    /// An adjustment layer has no picture: it marks a boundary. Everything before
    /// it composes into one picture, that picture is graded, and the graded
    /// picture becomes the floor of everything after it. A stack with no such
    /// layer is one pass and costs exactly what `compose_into` costs, which is why
    /// every existing project is unaffected.
    ///
    /// The backdrop travels through the host when the boundary cannot be drawn on
    /// the device — a blur, a mask, a curve, a wheel — because then the grade IS the
    /// CPU pipeline: the same twelve effects, four curves, three wheels and lookup
    /// table an exported frame takes, so an adjustment layer cannot grade
    /// differently from the clip grade it reuses. A boundary that is only
    /// colour arithmetic never makes that trip: `composite_segmented_graded` draws it
    /// in a fragment shader, which measured 4.73 ms per frame where this shape
    /// measured 47.36 ms at 1920x1080.
    fn composite_segmented(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
    ) -> Result<Vec<u8>, RenderError> {
        self.composite_segmented_on(size, layers, SyntheticColor::BLACK)
    }

    fn composite_segmented_on(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        background: SyntheticColor,
    ) -> Result<Vec<u8>, RenderError> {
        // The device path first: when every boundary is a grade this shader can
        // draw, the accumulated picture never leaves the GPU and an adjustment
        // layer costs one full-frame pass instead of a readback, a CPU rewrite and
        // an upload. Measured at 1920x1080 on the Debian host's UHD 770: the CPU
        // shape cost 21.39 ms per boundary, the device shape 0.61 ms.
        if let Some(graded) = self.composite_segmented_graded(size, layers, background)? {
            let pixels = self.readback_texture(&graded.texture, size);
            self.return_target(graded);
            return pixels;
        }
        let mut accumulation: Option<Vec<u8>> = None;
        let mut start = 0_usize;
        for index in 0..layers.len() {
            let CompositorLayer::Adjustment(adjustment) = layers[index] else {
                continue;
            };
            let composed = self.compose_segment(
                size,
                accumulation.as_deref(),
                &layers[start..index],
                background,
            )?;
            accumulation = Some(grade_adjustment(&composed, size, &adjustment)?);
            start = index + 1;
        }
        self.compose_segment(size, accumulation.as_deref(), &layers[start..], background)
    }

    /// Whether an adjustment layer can be drawn by the GPU pass, exactly.
    ///
    /// Two conditions, and both are about identity rather than speed: every live
    /// effect must have a coefficient form (so a blur or a glow falls back), and
    /// the layer's own opacity, mask and grade controls must be absent or neutral,
    /// because the GPU pass applies the effects and nothing else. A partial GPU
    /// path that ignored a mask or a curve would be a different grade.
    fn adjustment_is_pointwise(adjustment: &AdjustmentLayer<'_>) -> bool {
        let grade_is_neutral = adjustment
            .grade
            .wheels
            .is_none_or(|wheels| wheels.is_neutral())
            && adjustment
                .grade
                .curves
                .is_none_or(|curves| curves.is_identity())
            && adjustment.grade.lut.is_none_or(|(_, amount)| amount == 0);
        adjustment.mask.is_none_or(|mask| mask.is_identity())
            && adjustment.opacity == Opacity::OPAQUE
            && grade_is_neutral
            && adjustment
                .effects
                .iter()
                .enumerate()
                .all(|(index, effect)| {
                    // A bypassed entry keeps its slot and is not drawn, so it needs no
                    // coefficient; a live one must have a form the shader can hold.
                    index < u32::BITS as usize && adjustment.bypassed & (1 << index) != 0
                        || pointwise_rows(effect).is_some()
                })
    }

    /// How the device would draw a boundary, when it can draw it exactly.
    ///
    /// The CPU applies a stack in ORDER, so a boundary whose effects are a run of
    /// pointwise kinds, then a gaussian blur, then another run of pointwise kinds is
    /// three passes in a known sequence: a pointwise run cannot see a neighbour and
    /// the blur's arithmetic is integer, so each pass reproduces its host
    /// counterpart byte for byte. That is the whole claim, and it is why the split
    /// is legitimate rather than an approximation.
    ///
    /// One blur and no others: two blurs in a row would need a third texture in the
    /// rotation for no argument this file can currently make, and a second blur with
    /// pointwise effects between them is not a shape worth a special case.
    fn adjustment_device_plan(
        adjustment: &AdjustmentLayer<'_>,
        scale: RenderScale,
    ) -> Option<BoundaryPlan> {
        let grade_is_neutral = adjustment
            .grade
            .wheels
            .is_none_or(|wheels| wheels.is_neutral())
            && adjustment
                .grade
                .curves
                .is_none_or(|curves| curves.is_identity())
            && adjustment.grade.lut.is_none_or(|(_, amount)| amount == 0);
        if adjustment.mask.is_some_and(|mask| !mask.is_identity())
            || adjustment.opacity != Opacity::OPAQUE
            || !grade_is_neutral
        {
            return None;
        }
        let live: Vec<EffectReference> = adjustment
            .effects
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                *index >= u32::BITS as usize || adjustment.bypassed & (1 << index) == 0
            })
            .map(|(_, effect)| *effect)
            .filter(|effect| effect.changes_the_picture())
            .collect();
        if live.is_empty() {
            return None;
        }
        // `scale_milli` answers a `u32` that is already clamped at `u32::MAX`, so the
        // conversion this used to spell was the identity. The `div_ceil` is not: a radius
        // under one pixel still has to become one, or a blur asked for at a fractional
        // scale would round to nothing and the boundary would take the host route for an
        // effect the device can draw.
        let radius_of = |radius_milli: u32| -> Option<u32> {
            Some(scale.scale_milli(radius_milli).div_ceil(1_000))
        };
        // Walk the stack in order and cut it into runs of per-pixel effects and
        // single neighbourhood effects. A run cannot see a neighbour, so a run is
        // ONE pass however many effects it holds; a stage reads neighbours, so it
        // is its own passes and everything after it starts a new run.
        let mut steps: Vec<PlanStep> = Vec::new();
        let mut run: Vec<EffectReference> = Vec::new();
        for effect in live {
            let Some(stage) = Self::neighbourhood_stage(&effect, &radius_of) else {
                // Not a neighbourhood effect: it must be per-pixel, or this
                // boundary is not one the device can draw.
                pointwise_rows(&effect)?;
                run.push(effect);
                continue;
            };
            if !run.is_empty() {
                if run.len() > MAX_GRADE_EFFECTS {
                    return None;
                }
                steps.push(PlanStep::Pointwise(std::mem::take(&mut run)));
            }
            if steps.len() >= MAX_PLAN_STEPS {
                return None;
            }
            // A neutral radius draws nothing, so it becomes no step at all. That is
            // also what keeps the runs on either side in order: the host would run
            // them as one sequence, and two adjacent pointwise runs are one run.
            if !matches!(stage, NeighbourhoodStage::Nothing) {
                steps.push(PlanStep::Stage(stage));
            }
        }
        if !run.is_empty() {
            // Trailing per-pixel effects join the previous run when it is the last
            // step, because two per-pixel runs in a row are one run.
            match steps.last_mut() {
                Some(PlanStep::Pointwise(previous)) => {
                    if previous.len() + run.len() > MAX_GRADE_EFFECTS {
                        return None;
                    }
                    previous.extend(run);
                }
                _ => {
                    if run.len() > MAX_GRADE_EFFECTS {
                        return None;
                    }
                    steps.push(PlanStep::Pointwise(run));
                }
            }
        }
        // A single pointwise run is the grade shader's own job, so this is not a
        // plan: `composite_segmented_graded` fuses those with `fused_run` instead.
        if steps.len() == 1 && matches!(steps[0], PlanStep::Pointwise(_)) {
            return None;
        }
        if steps.is_empty() {
            return None;
        }
        let plan = BoundaryPlan { steps };
        // The bound is on PASSES, not on steps, because that is what the frame pays:
        // two four-pass stages and a run on each side is ten passes and is fine,
        // while a stack of four stages is sixteen and is not. A plan over the bound
        // takes the host route as a WHOLE, so no effect is ever silently dropped.
        if plan.passes() > MAX_PLAN_PASSES {
            return None;
        }
        Some(plan)
    }

    /// The neighbourhood stage one effect draws, or `None` when it is per-pixel.
    ///
    /// A separate function so the plan walk and the stage's own guard cannot
    /// disagree about which kinds read their neighbours.
    fn neighbourhood_stage(
        effect: &EffectReference,
        radius_of: &impl Fn(u32) -> Option<u32>,
    ) -> Option<NeighbourhoodStage> {
        Some(match *effect {
            EffectReference::GaussianBlur { radius_milli } => {
                let radius = radius_of(radius_milli)?;
                if radius == 0 {
                    NeighbourhoodStage::Nothing
                } else {
                    NeighbourhoodStage::Blur(radius)
                }
            }
            EffectReference::Clarity {
                amount_basis_points,
                radius_milli,
            } => {
                let radius = radius_of(radius_milli)?;
                if radius == 0 {
                    NeighbourhoodStage::Nothing
                } else {
                    NeighbourhoodStage::Clarity {
                        radius,
                        amount: f32::from(amount_basis_points) / 10_000.0,
                    }
                }
            }
            EffectReference::Glow {
                radius_milli,
                amount_basis_points,
            } => {
                let radius = radius_of(radius_milli)?;
                if radius == 0 {
                    NeighbourhoodStage::Nothing
                } else {
                    NeighbourhoodStage::Glow {
                        radius,
                        amount: f32::from(amount_basis_points) / 10_000.0,
                    }
                }
            }
            EffectReference::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => {
                // The plan is an `Option`, not a `Result`: a shift that cannot be a
                // pixel offset leaves the boundary to the host, which reports the refusal
                // properly. A `?` here does not compile for exactly that reason.
                let chroma = usize::try_from(radius_of(chroma_shift_milli)?).ok()?;
                if chroma == 0 && scanline_basis_points == 0 {
                    NeighbourhoodStage::Nothing
                } else {
                    NeighbourhoodStage::Vhs {
                        chroma,
                        scanlines: scanline_basis_points,
                    }
                }
            }
            EffectReference::Sharpen {
                amount_milli,
                radius_milli,
            } => {
                let radius = radius_of(radius_milli)?;
                if radius == 0 || amount_milli == 0 {
                    NeighbourhoodStage::Nothing
                } else {
                    NeighbourhoodStage::Sharpen {
                        radius,
                        amount: f32::from(amount_milli) / 1_000.0,
                    }
                }
            }
            EffectReference::Grain {
                amount_basis_points,
                size_hundredths,
            } => NeighbourhoodStage::Grain {
                // The host multiplies by 64 after the basis-point conversion, and so
                // does the device header, so the constant lives in one place per side.
                amount: f32::from(amount_basis_points) / 10_000.0 * 64.0,
                cell: size_hundredths,
            },
            _ => return None,
        })
    }

    /// One pass of `composite_segmented`: the segment's layers over the picture
    /// the previous segments built, if any.
    fn compose_segment(
        &self,
        size: RenderSize,
        backdrop: Option<&[u8]>,
        layers: &[CompositorLayer<'_>],
        background: SyntheticColor,
    ) -> Result<Vec<u8>, RenderError> {
        // The picture so far is handed back as an ordinary opaque layer, so the
        // second pass is the first pass with one more source under the stack. A
        // separate path would be a second implementation of compositing.
        let base =
            match backdrop {
                Some(pixels) => Some(
                    RgbaVideoLayer::new(size.width(), size.height(), pixels)?
                        .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)?,
                ),
                None => None,
            };
        let mut pass: Vec<CompositorLayer<'_>> = Vec::with_capacity(layers.len() + 1);
        if let Some(base) = base {
            pass.push(CompositorLayer::Rgba(base));
        }
        pass.extend_from_slice(layers);
        let trace_checkout = crate::trace::start();
        let target = self.checkout_target(size)?;
        crate::trace::record_at("target_checkout", trace_checkout);
        let pixels = self
            .compose_into_on(size, &pass, &target.view, background)
            .and_then(|()| self.readback_texture(&target.texture, size));
        self.return_target(target);
        pixels
    }

    /// Composites the same stack and reads it back as NV12 planes.
    pub fn composite_layers_nv12(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
    ) -> Result<Nv12Planes, RenderError> {
        if Self::has_adjustment(layers) {
            // A device-drawn grade leaves its picture in a texture, so the NV12
            // conversion the export needs runs on the device exactly as it does for
            // a stack with no boundary: the frame never comes back as RGBA at all.
            // Only a boundary the shader cannot draw pays the detour.
            if let Some(graded) =
                self.composite_segmented_graded(size, layers, SyntheticColor::BLACK)?
            {
                let planes = self.readback_texture_nv12(&graded.texture, size);
                self.return_target(graded);
                return planes;
            }
            let pixels = self.composite_segmented(size, layers)?;
            return self.nv12_from_rgba(size, &pixels);
        }
        let target = self.checkout_target(size)?;
        let planes = self
            .compose_into(size, layers, &target.view)
            .and_then(|()| self.readback_texture_nv12(&target.texture, size));
        self.return_target(target);
        planes
    }

    /// Converts one finished RGBA picture into NV12 planes.
    ///
    /// The one caller outside this crate is the app bridge's temporal motion
    /// blur: it composites several samples and averages them in RGBA, so by the
    /// time it wants NV12 there is no scene left to composite and the only thing
    /// to do is convert the picture it built. Exposing the conversion the grade
    /// path already uses keeps a single RGBA-to-NV12 implementation; a second one
    /// could convert the same picture differently from every other frame.
    pub fn nv12_from_pixels(
        &self,
        size: RenderSize,
        pixels: &[u8],
    ) -> Result<Nv12Planes, RenderError> {
        self.nv12_from_rgba(size, pixels)
    }

    /// Whether any layer in the stack is a grade boundary.
    fn has_adjustment(layers: &[CompositorLayer<'_>]) -> bool {
        layers
            .iter()
            .any(|layer| matches!(layer, CompositorLayer::Adjustment(_)))
    }

    /// Converts a graded RGBA picture into NV12 planes.
    ///
    /// The segmented path has to read its backdrop back as RGBA to grade it, so a
    /// stack with an adjustment layer reaches this with pixels rather than a
    /// texture. Uploading them and running the same conversion the direct path
    /// uses keeps one implementation of RGBA-to-NV12: a second one here could
    /// convert the same picture differently from the path every other frame takes.
    fn nv12_from_rgba(&self, size: RenderSize, pixels: &[u8]) -> Result<Nv12Planes, RenderError> {
        let mut source = self.checkout_source(
            size.width(),
            size.height(),
            wgpu::TextureFormat::Rgba8Unorm,
            None,
        );
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width() * 4),
                rows_per_image: Some(size.height()),
            },
            wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
        );
        let planes = self.readback_texture_nv12(&source.texture, size);
        source.cache_key = None;
        self.return_source(source);
        planes
    }

    /// Composites the same stack and queues the NV12 readback without waiting
    /// for it.
    ///
    /// The caller resolves the returned readback on whichever thread is about
    /// to encode, so this frame's colour conversion overlaps the next frame's
    /// decode and compositing instead of stopping the render thread inside a
    /// device poll.
    pub fn composite_layers_nv12_pending(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
    ) -> Result<PendingNv12Planes, RenderError> {
        if Self::has_adjustment(layers) {
            // A device-drawn grade keeps its backdrop on the GPU, so the conversion
            // queues behind it exactly as it does for a stack with no boundary and
            // this path stays pipelined. Only a boundary the shader cannot draw
            // still has to wait for the picture to come back, and that waits inside
            // a function whose contract is "returns immediately" — so it refuses
            // instead, keeping the slowness visible to the caller.
            if let Some(graded) =
                self.composite_segmented_graded(size, layers, SyntheticColor::BLACK)?
            {
                let pending = self.begin_texture_nv12(&graded.texture, size);
                // The conversion is already submitted, so the queue still reads this
                // target after it goes back to the pool; a later frame reusing it is
                // ordered behind that read.
                self.return_target(graded);
                return pending;
            }
            return Err(RenderError::AdjustmentLayerNv12Unsupported);
        }
        let target = self.checkout_target(size)?;
        let pending = self
            .compose_into(size, layers, &target.view)
            .and_then(|()| self.begin_texture_nv12(&target.texture, size));
        // The conversion is already submitted, so the queue still reads this
        // target after it goes back to the pool; a later frame reusing it is
        // ordered behind that read.
        self.return_target(target);
        pending
    }

    /// Queues the GPU conversion of one RGBA texture into 10-bit YUV planes.
    fn begin_texture_yuv10(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
        layout: Yuv10Layout,
    ) -> Result<PendingYuv10Planes, RenderError> {
        let width = size.width();
        let height = size.height();
        if !width.is_multiple_of(4) || !height.is_multiple_of(2) {
            return Err(RenderError::OddSizeForNv12 { size });
        }
        let source_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let lease = self.yuv10_scratches.lease(&self.device, size)?;
        let (shift, layout_code) = match layout {
            Yuv10Layout::P010Le => (6.0_f32, 0.0_f32),
            Yuv10Layout::Yuv420P10Le => (0.0_f32, 1.0_f32),
        };
        let mut params = Vec::with_capacity(16);
        for value in [width as f32, height as f32, shift, layout_code] {
            params.extend_from_slice(&value.to_le_bytes());
        }
        let uniform = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.yuv10_params"),
                contents: &params,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.yuv10_compute_bind_group"),
            layout: &self.yuv10_compute_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lease.tight_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.yuv10_compute_encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("or_render.yuv10_compute_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.yuv10_compute_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                width.div_ceil(4).div_ceil(8),
                height.div_ceil(2).div_ceil(8),
                1,
            );
        }
        encoder.copy_buffer_to_buffer(&lease.tight_buffer, 0, &lease.buffer, 0, lease.tight_size);
        let submission = self.queue.submit(Some(encoder.finish()));
        let (sender, mapping) = std::sync::mpsc::channel();
        lease
            .buffer
            .slice(..lease.tight_size)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result.map_err(|error| error.to_string()));
            });
        Ok(PendingYuv10Planes {
            size,
            layout,
            lease: Some(lease),
            submission,
            mapping: Some(mapping),
            device: self.device.clone(),
            resolved: false,
        })
    }

    /// Converts one RGBA texture into 10-bit YUV planes and waits for the copy.
    pub fn readback_texture_yuv10(
        &self,
        texture: &wgpu::Texture,
        size: RenderSize,
        layout: Yuv10Layout,
    ) -> Result<Yuv10Planes, RenderError> {
        self.begin_texture_yuv10(texture, size, layout)?.resolve()
    }

    /// Converts packed RGBA pixels into 10-bit YUV planes on the GPU.
    pub fn yuv10_from_pixels(
        &self,
        size: RenderSize,
        pixels: &[u8],
        layout: Yuv10Layout,
    ) -> Result<Yuv10Planes, RenderError> {
        let expected = (size.width() as usize)
            .checked_mul(size.height() as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(RenderError::InvalidSourceFrame)?;
        if pixels.len() != expected {
            return Err(RenderError::InvalidSourceFrame);
        }
        let mut source = self.checkout_source(
            size.width(),
            size.height(),
            wgpu::TextureFormat::Rgba8Unorm,
            None,
        );
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width() * 4),
                rows_per_image: Some(size.height()),
            },
            wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
        );
        let planes = self.readback_texture_yuv10(&source.texture, size, layout);
        source.cache_key = None;
        self.return_source(source);
        planes
    }

    /// Composites the same stack and queues 10-bit YUV conversion without waiting.
    pub fn composite_layers_yuv10_pending(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        layout: Yuv10Layout,
    ) -> Result<PendingYuv10Planes, RenderError> {
        if Self::has_adjustment(layers) {
            if let Some(graded) =
                self.composite_segmented_graded(size, layers, SyntheticColor::BLACK)?
            {
                let pending = self.begin_texture_yuv10(&graded.texture, size, layout);
                self.return_target(graded);
                return pending;
            }
            return Err(RenderError::AdjustmentLayerNv12Unsupported);
        }
        let target = self.checkout_target(size)?;
        let pending = self
            .compose_into(size, layers, &target.view)
            .and_then(|()| self.begin_texture_yuv10(&target.texture, size, layout));
        self.return_target(target);
        pending
    }

    /// Composites the stack and reads back 10-bit YUV planes eagerly.
    pub fn composite_layers_yuv10(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        layout: Yuv10Layout,
    ) -> Result<Yuv10Planes, RenderError> {
        if Self::has_adjustment(layers) {
            if let Some(graded) =
                self.composite_segmented_graded(size, layers, SyntheticColor::BLACK)?
            {
                let planes = self.readback_texture_yuv10(&graded.texture, size, layout);
                self.return_target(graded);
                return planes;
            }
            let pixels = self.composite_segmented(size, layers)?;
            return self.yuv10_from_pixels(size, &pixels, layout);
        }
        let target = self.checkout_target(size)?;
        let planes = self
            .compose_into(size, layers, &target.view)
            .and_then(|()| self.readback_texture_yuv10(&target.texture, size, layout));
        self.return_target(target);
        planes
    }

    /// Renders `layers` into a freshly allocated target owned by the frame.
    fn compose_layers_into_frame(
        &self,
        snapshot: RenderSnapshot,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
    ) -> Result<RenderedFrame, RenderError> {
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.viewer_target"),
            size: wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            // TEXTURE_BINDING so an NV12 export can sample the composited target
            // for its colour conversion instead of reading it back to the CPU.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.compose_into(size, layers, &view)?;
        let descriptor = FrameDescriptor::new(
            FrameMemoryDomain::HardwareSurface,
            size.width(),
            size.height(),
            FramePixelFormat::Rgba8,
            FrameColorInfo::default(),
            FrameTiming::at(snapshot.requested_range().start()),
            FrameAccess::ReadOnly,
        )
        .map_err(|error| RenderError::FrameDescriptor {
            message: error.to_string(),
        })?;
        Ok(RenderedFrame {
            snapshot,
            surface: PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
            descriptor,
            target: RenderTarget { texture: target },
        })
    }

    /// Draws every layer into `target_view`: one pass, one submit.
    fn compose_into(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        target_view: &wgpu::TextureView,
    ) -> Result<(), RenderError> {
        self.compose_into_on(size, layers, target_view, SyntheticColor::BLACK)
    }

    /// Draws every layer into `target_view`, clearing to `background` first.
    ///
    /// The clearing colour is the only thing `background` changes: the layers
    /// themselves are drawn identically, so an opaque background gives exactly
    /// the picture this function has always given.
    fn compose_into_on(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        target_view: &wgpu::TextureView,
        background: SyntheticColor,
    ) -> Result<(), RenderError> {
        self.compose_into_over(size, layers, target_view, background, None)
    }

    /// The one compositor, with an optional picture already under the stack.
    ///
    /// A backdrop is a texture the caller already holds — the accumulated picture
    /// of a previous segment — so a segmented stack can carry its backdrop from one
    /// pass to the next without a readback. It is drawn first, through the same
    /// blit a blended layer's backdrop takes, and then the layers load over it.
    fn compose_into_over(
        &self,
        size: RenderSize,
        layers: &[CompositorLayer<'_>],
        target_view: &wgpu::TextureView,
        background: SyntheticColor,
        backdrop: Option<&wgpu::TextureView>,
    ) -> Result<(), RenderError> {
        if size.width() > self.limits.max_texture_dimension_2d
            || size.height() > self.limits.max_texture_dimension_2d
        {
            return Err(RenderError::SizeExceedsDeviceLimit {
                size,
                limit: self.limits.max_texture_dimension_2d,
            });
        }

        let mut sources: Vec<SourceTexture> = Vec::with_capacity(layers.len() * 2);
        let mut uniforms: Vec<wgpu::Buffer> = Vec::with_capacity(layers.len());
        // One entry per layer. The source and uniform indices let a blend pass
        // rebuild its bind group against a backdrop once every source exists.
        let mut draws: Vec<Draw> = Vec::with_capacity(layers.len());
        crate::trace::count("compose_layers", layers.len() as u64);
        let outcome = (|| -> Result<(), RenderError> {
            let trace_upload = crate::trace::start();
            for layer in layers {
                layer.validate()?;
                let (width, height) = layer.source_size();
                if width > self.limits.max_texture_dimension_2d
                    || height > self.limits.max_texture_dimension_2d
                {
                    return Err(RenderError::SourceSizeExceedsDeviceLimit {
                        width,
                        height,
                        limit: self.limits.max_texture_dimension_2d,
                    });
                }
                let uniform = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("or_render.viewer_layer_settings"),
                        contents: &layer.settings_uniform(size),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                let (nv12, source_index) = match *layer {
                    // `composite_layers` splits the stack at every adjustment
                    // layer and grades the backdrop between the segments, so the
                    // draw path only ever sees layers with a picture. Reaching
                    // here means a caller used `compose_into` directly.
                    CompositorLayer::Adjustment(_) => {
                        return Err(RenderError::InvalidSourceFrame);
                    }
                    CompositorLayer::Rgba(rgba) => {
                        let mut source = self.checkout_source(
                            rgba.width,
                            rgba.height,
                            wgpu::TextureFormat::Rgba8Unorm,
                            rgba.cache_key,
                        );
                        if rgba.cache_key.is_none() || source.cache_key != rgba.cache_key {
                            self.queue.write_texture(
                                source.texture.as_image_copy(),
                                rgba.pixels,
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(rgba.width * 4),
                                    rows_per_image: Some(rgba.height),
                                },
                                wgpu::Extent3d {
                                    width: rgba.width,
                                    height: rgba.height,
                                    depth_or_array_layers: 1,
                                },
                            );
                        }
                        source.cache_key = rgba.cache_key;
                        let source_index = sources.len();
                        sources.push(source);
                        (false, source_index)
                    }
                    CompositorLayer::Texture(texture) => {
                        // Already on the device in Rgba8Unorm: bind it as it is.
                        let source_index = sources.len();
                        sources.push(SourceTexture::from_texture(texture.texture.clone()));
                        (false, source_index)
                    }
                    CompositorLayer::Nv12(nv12) => {
                        let (chroma_width, chroma_height) = (nv12.width / 2, nv12.height / 2);
                        let mut luma = self.checkout_source(
                            nv12.width,
                            nv12.height,
                            wgpu::TextureFormat::R8Unorm,
                            None,
                        );
                        let mut chroma = self.checkout_source(
                            chroma_width,
                            chroma_height,
                            wgpu::TextureFormat::Rg8Unorm,
                            None,
                        );
                        self.queue.write_texture(
                            luma.texture.as_image_copy(),
                            nv12.luma,
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(nv12.width),
                                rows_per_image: Some(nv12.height),
                            },
                            wgpu::Extent3d {
                                width: nv12.width,
                                height: nv12.height,
                                depth_or_array_layers: 1,
                            },
                        );
                        self.queue.write_texture(
                            chroma.texture.as_image_copy(),
                            nv12.chroma,
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(chroma_width * 2),
                                rows_per_image: Some(chroma_height),
                            },
                            wgpu::Extent3d {
                                width: chroma_width,
                                height: chroma_height,
                                depth_or_array_layers: 1,
                            },
                        );
                        luma.cache_key = None;
                        chroma.cache_key = None;
                        let source_index = sources.len();
                        sources.push(luma);
                        sources.push(chroma);
                        (true, source_index)
                    }
                };
                let uniform_index = uniforms.len();
                uniforms.push(uniform);
                let scissor = match *layer {
                    CompositorLayer::Rgba(rgba) => rgba.scissor,
                    CompositorLayer::Texture(texture) => texture.scissor,
                    CompositorLayer::Nv12(_) | CompositorLayer::Adjustment(_) => None,
                };
                let blend = match *layer {
                    CompositorLayer::Rgba(rgba) => rgba.blend,
                    CompositorLayer::Texture(texture) => texture.blend,
                    // An NV12 layer has no mode of its own: the YUV shader has
                    // no backdrop binding, so there is nothing to name. A caller
                    // that wants a mode hands the layer over as RGBA, which
                    // `layer_wants_planes` refuses to do otherwise.
                    CompositorLayer::Nv12(_) | CompositorLayer::Adjustment(_) => BlendMode::Normal,
                };
                draws.push(Draw {
                    nv12,
                    blend,
                    source_index,
                    uniform_index,
                    scissor,
                });
            }
            crate::trace::record_at("compose_upload", trace_upload);

            let trace_draw = crate::trace::start();
            // Bind groups can only be built once every source is uploaded, and a
            // blend pass needs a fresh one per backdrop.
            let bind_groups: Vec<wgpu::BindGroup> = draws
                .iter()
                .map(|draw| match draw.nv12 {
                    false => self.create_layer_bind_group(
                        &self.video_bind_group_layout,
                        &sources[draw.source_index].view,
                        &uniforms[draw.uniform_index],
                    ),
                    true => self.create_nv12_layer_bind_group(
                        &sources[draw.source_index].view,
                        &sources[draw.source_index + 1].view,
                        &uniforms[draw.uniform_index],
                    ),
                })
                .collect();
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("or_render.viewer_encoder"),
                });
            // A layer that names a blend mode needs the picture already under it,
            // and a render pass cannot sample its own attachment. When any layer
            // asks for a mode the stack accumulates in a pooled target: before a
            // blended layer draws, the accumulation is copied into a scratch
            // target that the shader then reads as the backdrop, and the
            // destination loads so pixels the layer does not cover survive.
            // A stack that names no mode still draws straight into the caller's
            // target and pays nothing for any of this.
            let has_blend = draws
                .iter()
                .any(|draw| !draw.nv12 && draw.blend != BlendMode::Normal);
            // Targets checked out below are returned to the pool AT THE END, after the
            // submit. Returning one here would publish a texture the unsubmitted encoder
            // still writes into, and a second thread compositing at the same moment
            // would check it out and be overwritten by this thread's command buffer —
            // a blended frame that silently loses its blend under load, which is how
            // `darken_and_lighten_pick_per_channel` failed once on the Windows gate.
            let mut returned: Vec<TargetTexture> = Vec::new();
            let recording = TargetRecording::begin();
            if has_blend {
                let accum = self.checkout_target(size)?;
                // A caller that already holds the picture under this stack hands it
                // over as a texture, so a previous segment's result is drawn by the
                // same blit a blended layer's backdrop takes and nothing has to make
                // the round trip through the host.
                if let Some(view) = backdrop {
                    self.blit_into(&mut encoder, view, &accum.view, background, size);
                }
                let mut pending_start = 0_usize;
                let mut first_clear = backdrop.is_none();
                for index in 0..draws.len() {
                    if draws[index].nv12 || draws[index].blend == BlendMode::Normal {
                        continue;
                    }
                    self.draw_normal_run(
                        &mut encoder,
                        &accum.view,
                        &draws[pending_start..index],
                        &bind_groups[pending_start..index],
                        first_clear,
                        background,
                        size,
                    )?;
                    first_clear = false;
                    let scratch = self.checkout_target(size)?;
                    // Only the layer's own scissor is copied aside, and only when the
                    // layer has one. The blended shader runs inside that rect and reads
                    // the backdrop there, so the pixels it never looks at do not have to
                    // be copied; the accumulation outside the rect is never written
                    // either. A full-frame copy here cost ~3.5 ms per blended layer at
                    // 1080p.
                    match clamped_scissor(draws[index].scissor, size) {
                        Some(rect) => self.blit_rect_into(
                            &mut encoder,
                            &accum.view,
                            &scratch.view,
                            size,
                            rect,
                        ),
                        // No scissor means the layer covers the whole frame, which is
                        // the case a full copy IS right for.
                        None => self.blit_into(
                            &mut encoder,
                            &accum.view,
                            &scratch.view,
                            background,
                            size,
                        ),
                    }
                    self.draw_blended_layer(
                        &mut encoder,
                        &accum.view,
                        &scratch.view,
                        &draws[index],
                        Uploaded {
                            sources: &sources,
                            uniforms: &uniforms,
                        },
                        size,
                    )?;
                    returned.push(scratch);
                    pending_start = index + 1;
                }
                self.draw_normal_run(
                    &mut encoder,
                    &accum.view,
                    &draws[pending_start..],
                    &bind_groups[pending_start..],
                    first_clear,
                    background,
                    size,
                )?;
                self.blit_into_loading(&mut encoder, &accum.view, target_view, size);
                returned.push(accum);
            } else {
                // The same rule without any blend mode: the backdrop is blitted
                // first, then the layers load over it. A stack with no backdrop
                // still clears, so a frame nobody covers is the background and not
                // whatever the pooled target happened to hold.
                if let Some(view) = backdrop {
                    self.blit_into(&mut encoder, view, target_view, background, size);
                }
                self.draw_normal_run(
                    &mut encoder,
                    target_view,
                    &draws,
                    &bind_groups,
                    backdrop.is_none(),
                    background,
                    size,
                )?;
            }
            self.queue.submit(Some(encoder.finish()));
            // The recording is over the moment the command buffer is submitted; a
            // target may only be published after that, and the guard says so.
            drop(recording);
            for target in returned {
                self.return_target(target);
            }
            crate::trace::record_at("compose_draw", trace_draw);
            Ok(())
        })();
        for source in sources.drain(..) {
            if !source.external {
                self.return_source(source);
            }
        }
        outcome
    }

    /// Draws a consecutive run of `Normal` layers in one pass.
    ///
    /// `first_clear` is true only when this run starts the frame, so a run that
    /// follows a blended layer loads what that layer wrote instead of wiping it.
    #[allow(clippy::too_many_arguments)]
    fn draw_normal_run(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        draws: &[Draw],
        bind_groups: &[wgpu::BindGroup],
        first_clear: bool,
        background: SyntheticColor,
        size: RenderSize,
    ) -> Result<(), RenderError> {
        if draws.is_empty() && !first_clear {
            return Ok(());
        }
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if first_clear {
                    wgpu::LoadOp::Clear(background.wgpu())
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.viewer_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        for (draw, bind_group) in draws.iter().zip(bind_groups) {
            pass.set_pipeline(if draw.nv12 {
                &self.nv12_layer_pipeline
            } else {
                &self.video_pipeline
            });
            pass.set_bind_group(0, bind_group, &[]);
            let Some((x, y, width, height)) = clamped_scissor(draw.scissor, size) else {
                continue;
            };
            pass.set_scissor_rect(x, y, width, height);
            pass.draw(0..6, 0..1);
        }
        Ok(())
    }

    /// Draws one layer that names a blend mode over `backdrop`.
    ///
    /// The destination loads what it already holds, so pixels outside the
    /// layer's scissor and footprint survive; the shader writes inside them.
    fn draw_blended_layer(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        backdrop: &wgpu::TextureView,
        draw: &Draw,
        uploaded: Uploaded<'_>,
        size: RenderSize,
    ) -> Result<(), RenderError> {
        let Some((x, y, width, height)) = clamped_scissor(draw.scissor, size) else {
            return Ok(());
        };
        let bind_group = self.create_blend_bind_group(backdrop, draw, uploaded);
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.viewer_blend_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.blend_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_scissor_rect(x, y, width, height);
        pass.draw(0..6, 0..1);
        Ok(())
    }

    /// Builds the blend bind group: the layer's own source, sampler and uniform,
    /// plus the backdrop texture the fragment stage reads.
    /// Applies a pointwise effect stack to a texture that is ALREADY on the GPU.
    ///
    /// This is the shape that wins: the picture is a texture because compositing
    /// put it there, so grading it costs one more pass and no transfer. Measuring
    /// the alternative first is what decided it — at 1920x1080 an upload plus a
    /// readback floor at 13.95 ms, while nine effects on the GPU cost 2.77 ms and
    /// the same nine on the CPU cost 20.07 ms. A standalone "upload, grade, read
    /// back" helper therefore LOSES to just using the CPU, and only a pass over a
    /// picture that is already a texture wins by the whole CPU cost.
    ///
    /// `source` and `destination` may be the same texture: the shader reads the
    /// texel it is about to write and never samples a neighbour, so the pass is a
    /// pure per-pixel map. Returns `Ok(false)` when the stack cannot be written as
    /// coefficients (a blur, a glow, anything that reads neighbouring pixels), in
    /// which case nothing is drawn and the caller must grade on the CPU.
    fn grade_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        effects: &[EffectReference],
        bypassed: u32,
    ) -> bool {
        let Some(uniform) = grade_uniform(effects, bypassed) else {
            return false;
        };
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.grade_coefficients"),
                contents: &uniform,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.grade"),
            layout: &self.grade_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                // The pass writes every pixel of the frame, so loading what the
                // destination held would read memory nobody sees.
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.grade_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.grade_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
        true
    }

    /// Draws one leg of the two-leg box blur from `source` into `destination`.
    ///
    /// Returns whether it drew: `false` when the radius is zero, which is the
    /// effect's neutral value and means the picture passes through untouched.
    ///
    /// The two legs ping-pong through a scratch target the caller owns, so a
    /// boundary that blurs allocates nothing per frame beyond the uniform.
    /// Eight parameters because a blur leg is four independent facts: where it reads,
    /// where it writes, how wide, and three policies about premultiplied alpha that
    /// each exist for a caller that would otherwise need a second pass. A struct would
    /// be built at twelve call sites to be read once, and would hide which of the four
    /// policies a given stage actually turns on.
    #[allow(clippy::too_many_arguments)]
    fn blur_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        radius: u32,
        horizontal: bool,
        keep_premultiplied: bool,
        already_premultiplied: bool,
    ) -> bool {
        if radius == 0 {
            return false;
        }
        let mut flags = if horizontal { 0.0 } else { 1.0 };
        if keep_premultiplied {
            flags += 2.0;
        }
        if already_premultiplied {
            flags += 4.0;
        }
        let uniform = [
            size.width() as f32,
            size.height() as f32,
            radius as f32,
            flags,
        ];
        let mut bytes = Vec::with_capacity(16);
        for value in uniform {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.blur_header"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.blur"),
            layout: &self.blur_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                // Every pixel is written, so loading the destination would read
                // memory nobody sees.
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.blur_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.blur_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
        true
    }

    /// Draws one boundary's plan: pointwise runs around a blur, in CPU order.
    ///
    /// The sequence is the host's: `before` run, blur, `after` run. A plan with no
    /// blur (a neutral radius) is one folded run, which is why the runs are joined
    /// when the radius is zero — two adjacent per-pixel passes are one per-pixel
    /// pass and drawing them separately would cost a target for nothing.
    ///
    /// Every intermediate is a pooled target, so a boundary allocates no picture of
    /// its own however many passes it takes.
    fn draw_boundary_plan(
        &self,
        size: RenderSize,
        plan: &BoundaryPlan,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
    ) -> Result<(), RenderError> {
        // The steps run in the order the host applies them, because a stack is
        // applied in order and a blur computed from the ungraded picture is a
        // different effect entirely. That ORDER is what the compositor lanes'
        // brightness-blur-contrast, saturation-clarity-brightness and
        // two-neighbourhood cases exist to catch.
        //
        // Every intermediate picture is checked out BEFORE the first pass, so no
        // pass holds a borrow of the list it is writing into, and every pooled
        // target is returned however the plan ends.
        let count = plan.steps.len();
        let mut owned: Vec<TargetTexture> = Vec::with_capacity(count.saturating_sub(1));
        for _ in 0..count.saturating_sub(1) {
            owned.push(self.checkout_target(size)?);
        }
        let outcome = (|| -> Result<(), RenderError> {
            for (index, step) in plan.steps.iter().enumerate() {
                let input = if index == 0 {
                    source
                } else {
                    &owned[index - 1].view
                };
                let is_last = index + 1 == count;
                let output = if is_last {
                    destination
                } else {
                    &owned[index].view
                };
                match step {
                    PlanStep::Pointwise(effects) => {
                        if !self.grade_target(size, input, output, effects, 0) {
                            return Err(RenderError::InvalidVideoSettings);
                        }
                    }
                    PlanStep::Stage(stage) => {
                        self.draw_boundary_stage(size, stage, input, output)?;
                    }
                }
            }
            Ok(())
        })();
        for target in owned {
            self.return_target(target);
        }
        outcome
    }

    /// Draws one neighbourhood stage from `source` into `destination`.
    ///
    /// The caller guarantees `source` and `destination` are different textures, so
    /// every arm may read and write in one encoder without a parking copy for the
    /// stage itself.
    fn draw_boundary_stage(
        &self,
        size: RenderSize,
        stage: &NeighbourhoodStage,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
    ) -> Result<(), RenderError> {
        let mut scratch: Vec<TargetTexture> = Vec::new();
        let outcome = (|| -> Result<(), RenderError> {
            match *stage {
                NeighbourhoodStage::Nothing => {
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_publish"),
                            });
                    self.blit_into(
                        &mut encoder,
                        source,
                        destination,
                        SyntheticColor::TRANSPARENT,
                        size,
                    );
                    self.queue.submit(Some(encoder.finish()));
                }
                NeighbourhoodStage::Vhs { chroma, scanlines } => {
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_vhs_encoder"),
                            });
                    self.vhs_texture(&mut encoder, size, source, destination, chroma, scanlines);
                    self.queue.submit(Some(encoder.finish()));
                }
                NeighbourhoodStage::Grain { amount, cell } => {
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_grain_encoder"),
                            });
                    self.grain_texture(&mut encoder, size, source, destination, cell, amount);
                    self.queue.submit(Some(encoder.finish()));
                }
                NeighbourhoodStage::Blur(radius) => {
                    let horizontal = self.checkout_target(size)?;
                    scratch.push(horizontal);
                    let horizontal_view = &scratch.last().expect("just pushed").view;
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_blur_encoder"),
                            });
                    self.blur_texture(
                        &mut encoder,
                        size,
                        source,
                        horizontal_view,
                        radius,
                        true,
                        false,
                        false,
                    );
                    self.blur_texture(
                        &mut encoder,
                        size,
                        horizontal_view,
                        destination,
                        radius,
                        false,
                        false,
                        false,
                    );
                    self.queue.submit(Some(encoder.finish()));
                }
                NeighbourhoodStage::Clarity { radius, amount } => {
                    let horizontal = self.checkout_target(size)?;
                    let vertical = self.checkout_target(size)?;
                    scratch.push(horizontal);
                    scratch.push(vertical);
                    let horizontal_view = &scratch[0].view;
                    let vertical_view = &scratch[1].view;
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_clarity_encoder"),
                            });
                    // The average stays premultiplied: the division is the contrast
                    // fragment's first act, which is where the host does it.
                    self.blur_texture(
                        &mut encoder,
                        size,
                        source,
                        horizontal_view,
                        radius,
                        true,
                        false,
                        false,
                    );
                    self.blur_texture(
                        &mut encoder,
                        size,
                        horizontal_view,
                        vertical_view,
                        radius,
                        false,
                        true,
                        false,
                    );
                    self.clarity_texture(
                        &mut encoder,
                        size,
                        source,
                        vertical_view,
                        destination,
                        amount,
                    );
                    self.queue.submit(Some(encoder.finish()));
                }
                NeighbourhoodStage::Glow { radius, amount } => {
                    let isolated = self.checkout_target(size)?;
                    let horizontal = self.checkout_target(size)?;
                    let vertical = self.checkout_target(size)?;
                    scratch.push(isolated);
                    scratch.push(horizontal);
                    scratch.push(vertical);
                    let isolated_view = &scratch[0].view;
                    let horizontal_view = &scratch[1].view;
                    let vertical_view = &scratch[2].view;
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_glow_encoder"),
                            });
                    let threshold = f32::from(or_core::GLOW_THRESHOLD_BASIS_POINTS) / 10_000.0;
                    self.glow_texture(
                        &mut encoder,
                        size,
                        source,
                        source,
                        isolated_view,
                        threshold,
                        true,
                    );
                    self.blur_texture(
                        &mut encoder,
                        size,
                        isolated_view,
                        horizontal_view,
                        radius,
                        true,
                        false,
                        false,
                    );
                    self.blur_texture(
                        &mut encoder,
                        size,
                        horizontal_view,
                        vertical_view,
                        radius,
                        false,
                        false,
                        false,
                    );
                    self.glow_texture(
                        &mut encoder,
                        size,
                        source,
                        vertical_view,
                        destination,
                        amount,
                        false,
                    );
                    self.queue.submit(Some(encoder.finish()));
                }
                NeighbourhoodStage::Sharpen { radius, amount } => {
                    // Four device passes, in the host's order: premultiply, two blur
                    // legs, mask, un-premultiply. A first draft read the picture back
                    // to reuse `premultiply_banded`, which is exactly the round trip
                    // ADR 0021 says loses — so the premultiply has its own fragment.
                    let premultiplied = self.checkout_target(size)?;
                    let horizontal = self.checkout_target(size)?;
                    let vertical = self.checkout_target(size)?;
                    let masked = self.checkout_target(size)?;
                    scratch.push(premultiplied);
                    scratch.push(horizontal);
                    scratch.push(vertical);
                    scratch.push(masked);
                    let premultiplied_view = &scratch[0].view;
                    let horizontal_view = &scratch[1].view;
                    let vertical_view = &scratch[2].view;
                    let masked_view = &scratch[3].view;
                    let mut encoder =
                        self.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("or_render.boundary_sharpen_encoder"),
                            });
                    self.sharpen_texture(
                        &mut encoder,
                        size,
                        source,
                        source,
                        premultiplied_view,
                        0.0,
                        SharpenStep::Premultiply,
                    );
                    self.blur_texture(
                        &mut encoder,
                        size,
                        premultiplied_view,
                        horizontal_view,
                        radius,
                        true,
                        false,
                        true,
                    );
                    self.blur_texture(
                        &mut encoder,
                        size,
                        horizontal_view,
                        vertical_view,
                        radius,
                        false,
                        true,
                        true,
                    );
                    self.sharpen_texture(
                        &mut encoder,
                        size,
                        premultiplied_view,
                        vertical_view,
                        masked_view,
                        amount,
                        SharpenStep::Mask,
                    );
                    self.sharpen_texture(
                        &mut encoder,
                        size,
                        masked_view,
                        masked_view,
                        destination,
                        0.0,
                        SharpenStep::Unpremultiply,
                    );
                    self.queue.submit(Some(encoder.finish()));
                }
            }
            Ok(())
        })();
        for target in scratch {
            self.return_target(target);
        }
        outcome
    }

    /// Draws the unsharp mask from the picture and its blur into an output.
    #[allow(clippy::too_many_arguments)]
    fn sharpen_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        picture: &wgpu::TextureView,
        blurred: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        gain: f32,
        step: SharpenStep,
    ) {
        let mut bytes = Vec::with_capacity(16);
        for value in [gain, 0.0, 0.0, 0.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.sharpen_header"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.sharpen"),
            layout: &self.clarity_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(picture),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(blurred),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.sharpen_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(match step {
            SharpenStep::Mask => &self.sharpen_pipeline,
            SharpenStep::Premultiply => &self.premultiply_pipeline,
            SharpenStep::Unpremultiply => &self.unpremultiply_pipeline,
        });
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
    }

    /// Draws the VHS look from one texture into another.
    #[allow(clippy::too_many_arguments)]
    fn vhs_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        chroma: usize,
        scanline_basis_points: u16,
    ) {
        // The host derives the darkening exactly this way, and the shader receives both
        // row factors so it never evaluates a `*` a driver could reassociate.
        let darkening = f32::from(scanline_basis_points) / 10_000.0 * 0.6;
        let mut bytes = Vec::with_capacity(16);
        for value in [chroma as f32, 1.0_f32, 1.0_f32 - darkening, 0.0_f32] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.vhs_header"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.vhs"),
            layout: &self.grain_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.vhs_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.vhs_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
    }

    /// Draws film grain from one texture into another.
    #[allow(clippy::too_many_arguments)]
    fn grain_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        cell_size: u8,
        strength: f32,
    ) {
        let mut bytes = Vec::with_capacity(16);
        for value in [f32::from(cell_size), strength, 0.0, 0.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.grain_header"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.grain"),
            layout: &self.grain_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.grain_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.grain_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
    }

    /// Draws one of glow's two per-pixel ends from two textures into one.
    ///
    /// `isolate` picks the fragment entry point and what the header means: the
    /// threshold for the first pass, the strength for the second. Everything else
    /// about the two is identical, which is why they share a pipeline layout.
    #[allow(clippy::too_many_arguments)]
    fn glow_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        picture: &wgpu::TextureView,
        spread: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        header: f32,
        isolate: bool,
    ) {
        let mut bytes = Vec::with_capacity(16);
        for value in [header, 0.0, 0.0, 0.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.glow_header"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.glow"),
            layout: &self.glow_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(picture),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(spread),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.glow_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(if isolate {
            &self.glow_isolate_pipeline
        } else {
            &self.glow_combine_pipeline
        });
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
    }

    /// Draws the local-contrast half of clarity from two textures into one.
    ///
    /// The average arrives premultiplied and stays that way in the texture: the
    /// division back out is the fragment's first act, which is exactly where the
    /// host's `clarity_band` does it. Doing it in a pass of its own would be the
    /// extra traversal this project removed from the host path months ago.
    fn clarity_texture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        picture: &wgpu::TextureView,
        average: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        amount: f32,
    ) {
        let mut bytes = Vec::with_capacity(16);
        for value in [amount, 0.0, 0.0, 0.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.clarity_header"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.clarity"),
            layout: &self.clarity_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(picture),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(average),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: buffer.as_entire_binding(),
                },
            ],
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.clarity_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.clarity_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
    }

    /// Runs a pointwise grade from one texture to another and waits for it.
    ///
    /// Kept separate from `grade_texture` so a caller that is already recording a
    /// command buffer can fold the pass into it, while the segmented compositor —
    /// which builds one encoder per segment — can grade between two of them.
    fn grade_target(
        &self,
        size: RenderSize,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        effects: &[EffectReference],
        bypassed: u32,
    ) -> bool {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.grade_encoder"),
            });
        if !self.grade_texture(&mut encoder, size, source, destination, effects, bypassed) {
            return false;
        }
        self.queue.submit(Some(encoder.finish()));
        true
    }

    fn create_blend_bind_group(
        &self,
        backdrop: &wgpu::TextureView,
        draw: &Draw,
        uploaded: Uploaded<'_>,
    ) -> wgpu::BindGroup {
        let source = &uploaded.sources[draw.source_index];
        let uniform = &uploaded.uniforms[draw.uniform_index];
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.blend_layer"),
            layout: &self.blend_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.video_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(backdrop),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.video_sampler),
                },
            ],
        })
    }

    /// Draws `source` over all of `view` and clears what it does not cover.
    fn blit_into(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        view: &wgpu::TextureView,
        background: SyntheticColor,
        size: RenderSize,
    ) {
        self.blit_pass(
            encoder,
            source,
            view,
            size,
            wgpu::LoadOp::Clear(background.wgpu()),
            None,
        );
    }

    /// Copies `source` into `view`, but only inside `rect`.
    ///
    /// This exists for exactly one caller: the backdrop a blended layer samples.
    /// A render pass cannot sample its own attachment, so the accumulated picture is
    /// copied aside first — and the copy used to be the WHOLE frame even when the
    /// layer covered a corner of it. The blended shader only runs inside the layer's
    /// scissor and only reads the backdrop there, and it only WRITES the accumulation
    /// there, so a copy of any smaller region leaves every pixel either path produces
    /// identical: outside the rect the shader never looks, and outside it the
    /// destination is never written.
    ///
    /// Measured at 1920x1080 over a 320x180 title: the round trip a blended layer
    /// costs fell from 9.6 ms to 6.1 ms of the blended stack, because the copy became
    /// a fortieth of the pixels instead of all of them.
    ///
    /// `LoadOp::Load`, never `Clear`: clearing is a whole-target operation and would
    /// defeat the point, writing the background into the pooled target's pixels the
    /// scissor protects. The bytes outside `rect` are left as the pool had them, which
    /// is why a caller must be the shader that never reads them.
    fn blit_rect_into(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        view: &wgpu::TextureView,
        size: RenderSize,
        rect: (u32, u32, u32, u32),
    ) {
        self.blit_pass(encoder, source, view, size, wgpu::LoadOp::Load, Some(rect));
    }

    /// Draws `source` over `view`, keeping what `view` already holds.
    fn blit_into_loading(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        view: &wgpu::TextureView,
        size: RenderSize,
    ) {
        self.blit_pass(encoder, source, view, size, wgpu::LoadOp::Load, None);
    }

    fn blit_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        view: &wgpu::TextureView,
        size: RenderSize,
        load: wgpu::LoadOp<wgpu::Color>,
        scissor: Option<(u32, u32, u32, u32)>,
    ) {
        // A blit copies the accumulated frame, so nothing about the layer
        // settings may move, crop or fade it: identity transform, no crop, full
        // opacity, Normal mode.
        let uniform = layer_settings_uniform(
            Transform::IDENTITY,
            Crop::NONE,
            Opacity::OPAQUE,
            BlendMode::Normal,
            None,
            None,
            None,
            size,
        );
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.blit_settings"),
                contents: &uniform,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind_group =
            self.create_layer_bind_group(&self.video_bind_group_layout, source, &buffer);
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.viewer_blit_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.video_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        if let Some((x, y, width, height)) = scissor {
            pass.set_scissor_rect(x, y, width, height);
        }
        pass.draw(0..6, 0..1);
    }

    fn create_layer_bind_group(
        &self,
        layout: &wgpu::BindGroupLayout,
        source: &wgpu::TextureView,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.viewer_layer"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.video_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }

    fn create_nv12_layer_bind_group(
        &self,
        luma: &wgpu::TextureView,
        chroma: &wgpu::TextureView,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.nv12_layer"),
            layout: &self.nv12_layer_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(luma),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(chroma),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.video_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }

    /// How many pooled targets have been published while their thread was recording.
    ///
    /// Zero on a compositor that returns a target only after the submit that writes
    /// it. A lane asserts this rather than trying to win the race, because the race
    /// fires about once in four thousand frames — measured — which is exactly how a
    /// green lane on a broken build happens.
    pub fn premature_target_returns() -> usize {
        PREMATURE_TARGET_RETURNS.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Forgets every premature return counted so far, so a lane starts from zero.
    pub fn forget_premature_target_returns() {
        PREMATURE_TARGET_RETURNS.store(0, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many adjustment layers have been graded by the device pass.
    pub fn graded_adjustments() -> usize {
        GRADED_ADJUSTMENTS.get()
    }

    /// How many device grade PASSES were drawn, as opposed to boundaries folded into
    /// them. Two numbers that only differ when a run was fused, which is the whole
    /// claim a fusion lane makes.
    pub fn grade_passes() -> usize {
        GRADE_PASSES.get()
    }

    /// Forgets the device-grade counts so far, so a lane starts from zero.
    /// How many boundaries a blur drew on the device.
    pub fn blurred_adjustments() -> usize {
        BLURRED_ADJUSTMENTS.get()
    }

    pub fn forget_graded_adjustments() {
        GRADED_ADJUSTMENTS.set(0);
        GRADE_PASSES.set(0);
        BLURRED_ADJUSTMENTS.set(0);
    }

    fn checkout_target(&self, size: RenderSize) -> Result<TargetTexture, RenderError> {
        {
            let mut pool = self
                .compositor_pool
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(index) = pool
                .targets
                .iter()
                .position(|target| target.width == size.width() && target.height == size.height())
            {
                return Ok(pool.targets.remove(index));
            }
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.compositor_target"),
            size: wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            // COPY_DST because a blend-mode layer seeds its destination with a
            // copy of the accumulated picture before it draws over it.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(TargetTexture {
            width: size.width(),
            height: size.height(),
            texture,
            view,
        })
    }

    fn return_target(&self, target: TargetTexture) {
        // A target handed back while this thread's command buffer still writes into
        // it is published in the pool one submit too early: another thread compositing
        // at that moment checks it out and is overwritten. That is a blend silently
        // losing its backdrop under load, which the Windows gate saw once as
        // `darken_and_lighten_pick_per_channel` returning the picture BEFORE the blend.
        if TARGET_WRITE_IN_FLIGHT.with(|recording| recording.get()) {
            PREMATURE_TARGET_RETURNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let mut pool = self
            .compositor_pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool.targets.len() < CompositorPool::MAX_TARGETS {
            pool.targets.push(target);
        }
    }

    fn checkout_layer_target(&self, size: RenderSize) -> Result<TargetTexture, RenderError> {
        {
            let mut pool = self
                .compositor_pool
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(index) = pool
                .layer_targets
                .iter()
                .position(|target| target.width == size.width() && target.height == size.height())
            {
                return Ok(pool.layer_targets.remove(index));
            }
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.prepared_layer_target"),
            size: wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(TargetTexture {
            width: size.width(),
            height: size.height(),
            texture,
            view,
        })
    }

    fn return_layer_target(&self, target: TargetTexture) {
        let mut pool = self
            .compositor_pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool
            .layer_targets
            .first()
            .is_some_and(|held| held.width != target.width || held.height != target.height)
        {
            pool.layer_targets.clear();
        }
        if pool.layer_targets.len() < CompositorPool::MAX_LAYER_TARGETS {
            pool.layer_targets.push(target);
        }
    }

    /// Builds the bind group for the unified layer grade pass, creating and
    /// caching the 1D curve and 1D/3D LUT textures when their tables change.
    #[allow(clippy::too_many_arguments)]
    fn create_layer_grade_bind_group(
        &self,
        source: &wgpu::TextureView,
        width: u32,
        height: u32,
        effects: &[EffectReference],
        grade: Option<GradeControls<'_>>,
    ) -> wgpu::BindGroup {
        let mut rows = [[0.0_f32; 4]; MAX_GRADE_EFFECTS * 3];
        let mut count = 0_usize;
        for effect in effects {
            if !effect.changes_the_picture() {
                continue;
            }
            if let Some(effect_rows) = layer_pointwise_rows(effect, width, height) {
                if count < MAX_GRADE_EFFECTS {
                    rows[count * 3..count * 3 + 3].copy_from_slice(&effect_rows);
                    count += 1;
                }
            }
        }
        let mut flags = 0_u32;
        let mut wheel_rows = [[0.0_f32; 4]; 3];
        if let Some(wheels) = grade.and_then(|grade| grade.wheels)
            && !wheels.is_neutral()
        {
            flags |= 1;
            for (slot, offsets) in wheel_rows.iter_mut().zip(wheels.zone_offsets()) {
                *slot = [offsets[0], offsets[1], offsets[2], 0.0];
            }
        }
        let mut need_curves = false;
        if let Some(curves) = grade.and_then(|grade| grade.curves)
            && !curves.is_identity()
        {
            flags |= 2;
            need_curves = true;
        }
        let mut lut_parts: Option<(u32, bool)> = None;
        let mut lut_amount = 0_u32;
        if let Some((lut, amount)) = grade.and_then(|grade| grade.lut)
            && amount > 0
        {
            flags |= 4;
            lut_amount = u32::from(amount);
            lut_parts = Some((lut.size() as u32, lut.is_3d()));
        }
        let lut_kind = match lut_parts {
            Some((_, true)) => 2.0_f32,
            Some((_, false)) => 1.0_f32,
            None => 0.0,
        };
        let lut_size = lut_parts.map_or(0.0, |(size, _)| size as f32);
        let mut bytes = Vec::with_capacity(16 + rows.len() * 16 + 3 * 16 + 16);
        for value in [count as f32, flags as f32, lut_kind, lut_amount as f32]
            .iter()
            .chain(rows.iter().flatten())
            .chain(wheel_rows.iter().flatten())
            .chain([lut_size, 0.0, 0.0, 0.0].iter())
        {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("or_render.layer_grade_uniform"),
                contents: &bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let mut cache = self
            .grade_texture_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let curve_index = if need_curves {
            let curves = grade
                .and_then(|grade| grade.curves)
                .expect("curves flag set only when curves are present");
            let master = curves.master.lookup_table();
            let per_channel = [
                curves.red.lookup_table(),
                curves.green.lookup_table(),
                curves.blue.lookup_table(),
            ];
            let mut table = vec![0_u8; 256 * 4];
            for value in 0..256_usize {
                table[value * 4] = per_channel[0][master[value] as usize];
                table[value * 4 + 1] = per_channel[1][master[value] as usize];
                table[value * 4 + 2] = per_channel[2][master[value] as usize];
                table[value * 4 + 3] = 255;
            }
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            for byte in &table {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            let existing = cache
                .curves
                .iter()
                .position(|(cached_hash, cached_table, _)| {
                    *cached_hash == hash && *cached_table == table
                });
            let index = match existing {
                Some(index) => index,
                None => {
                    let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("or_render.curves_1d"),
                        size: wgpu::Extent3d {
                            width: 256,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D1,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    self.queue.write_texture(
                        texture.as_image_copy(),
                        &table,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(256 * 4),
                            rows_per_image: Some(1),
                        },
                        wgpu::Extent3d {
                            width: 256,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                    );
                    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                    cache.curves.push((hash, table, view));
                    if cache.curves.len() > 8 {
                        cache.curves.remove(0);
                    }
                    cache.curves.len() - 1
                }
            };
            Some(index)
        } else {
            None
        };
        let lut_index = if let Some((lut, _amount)) = grade.and_then(|grade| grade.lut)
            && lut_amount > 0
        {
            let values = match lut {
                Lut::Ramp1d { values, .. } | Lut::Cube3d { values, .. } => values,
            };
            let size = lut.size();
            let is_3d = lut.is_3d();
            let step = (values.len() / 512).max(1);
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            let mut index = 0_usize;
            while index < values.len() {
                hash ^= u64::from(values[index].to_bits());
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                index += step;
            }
            if let Some(last) = values.last() {
                hash ^= u64::from(last.to_bits());
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
            let pointer = lut as *const Lut as usize;
            let existing = cache.luts.iter().position(
                |(cached_ptr, cached_hash, cached_size, cached_3d, _)| {
                    *cached_ptr == pointer
                        && *cached_hash == hash
                        && *cached_size == size
                        && *cached_3d == is_3d
                },
            );
            let entry_index = match existing {
                Some(index) => index,
                None => {
                    let (width, height, depth) = if is_3d {
                        (size as u32, size as u32, size as u32)
                    } else {
                        (size as u32, 1, 1)
                    };
                    let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("or_render.lut_texture"),
                        size: wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: depth,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: if is_3d {
                            wgpu::TextureDimension::D3
                        } else {
                            wgpu::TextureDimension::D1
                        },
                        format: wgpu::TextureFormat::Rgba32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    let row_bytes = width as usize * 16;
                    let padded_row = row_bytes.div_ceil(256) * 256;
                    let rows = height as usize * depth as usize;
                    let mut upload = vec![0_u8; padded_row * rows];
                    let texels = (size * size * if is_3d { size } else { 1 }) as usize;
                    if is_3d {
                        for b in 0..size {
                            for g in 0..size {
                                let row = b * size + g;
                                for r in 0..size {
                                    let source = ((b * size + g) * size + r) * 3;
                                    let at = row * padded_row + r * 16;
                                    upload[at..at + 4]
                                        .copy_from_slice(&values[source].to_le_bytes());
                                    upload[at + 4..at + 8]
                                        .copy_from_slice(&values[source + 1].to_le_bytes());
                                    upload[at + 8..at + 12]
                                        .copy_from_slice(&values[source + 2].to_le_bytes());
                                    upload[at + 12..at + 16]
                                        .copy_from_slice(&1.0_f32.to_le_bytes());
                                }
                            }
                        }
                    } else {
                        for r in 0..size {
                            let source = r * 3;
                            let at = r * 16;
                            upload[at..at + 4].copy_from_slice(&values[source].to_le_bytes());
                            upload[at + 4..at + 8]
                                .copy_from_slice(&values[source + 1].to_le_bytes());
                            upload[at + 8..at + 12]
                                .copy_from_slice(&values[source + 2].to_le_bytes());
                            upload[at + 12..at + 16].copy_from_slice(&1.0_f32.to_le_bytes());
                        }
                    }
                    let _ = texels;
                    self.queue.write_texture(
                        texture.as_image_copy(),
                        &upload,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_row as u32),
                            rows_per_image: Some(height),
                        },
                        wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: depth,
                        },
                    );
                    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                    cache.luts.push((pointer, hash, size, is_3d, view));
                    if cache.luts.len() > 4 {
                        cache.luts.remove(0);
                    }
                    cache.luts.len() - 1
                }
            };
            Some(entry_index)
        } else {
            None
        };
        let curve_view = match curve_index {
            Some(index) => &cache.curves[index].2,
            None => &self.dummy_curve_view,
        };
        let (cube_view, ramp_view) = match lut_index {
            Some(index) => {
                let entry = &cache.luts[index];
                if entry.3 {
                    (&entry.4, &self.dummy_lut_ramp_view)
                } else {
                    (&self.dummy_lut_cube_view, &entry.4)
                }
            }
            None => (&self.dummy_lut_cube_view, &self.dummy_lut_ramp_view),
        };
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("or_render.layer_grade"),
            layout: &self.layer_grade_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(curve_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(cube_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(ramp_view),
                },
            ],
        })
    }

    fn draw_layer_grade(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        size: RenderSize,
        destination: &wgpu::TextureView,
        bind_group: &wgpu::BindGroup,
    ) {
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: destination,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("or_render.layer_grade_pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.layer_grade_pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_viewport(
            0.0,
            0.0,
            size.width() as f32,
            size.height() as f32,
            0.0,
            1.0,
        );
        pass.draw(0..3, 0..1);
    }

    /// Runs a per-layer visual stack on the GPU. Returns `Ok(None)` when the
    /// stack contains something the device cannot draw exactly, so the caller
    /// keeps the CPU path rather than receiving a half-applied grade.
    pub fn prepare_layer(
        &self,
        image: LayerImage<'_>,
        request: &LayerRequest<'_>,
    ) -> Result<Option<PreparedLayer>, RenderError> {
        let (width, height) = match image {
            LayerImage::Pixels {
                width,
                height,
                pixels,
            } => {
                let expected = (width as usize)
                    .checked_mul(height as usize)
                    .and_then(|pixels| pixels.checked_mul(4))
                    .ok_or(RenderError::InvalidSourceFrame)?;
                if width == 0 || height == 0 || pixels.len() != expected {
                    return Err(RenderError::InvalidSourceFrame);
                }
                (width, height)
            }
            LayerImage::Texture {
                texture,
                width,
                height,
            } => {
                if width == 0
                    || height == 0
                    || texture.width() != width
                    || texture.height() != height
                    || texture.format() != wgpu::TextureFormat::Rgba8Unorm
                {
                    return Err(RenderError::InvalidSourceFrame);
                }
                (width, height)
            }
        };
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        if width > self.limits.max_texture_dimension_2d
            || height > self.limits.max_texture_dimension_2d
        {
            return Err(RenderError::SizeExceedsDeviceLimit {
                size,
                limit: self.limits.max_texture_dimension_2d,
            });
        }
        if let Some((lut, amount)) = request.grade.lut
            && amount > 0
        {
            let lut_size = lut.size() as u32;
            let fits = if lut.is_3d() {
                lut_size <= self.limits.max_texture_dimension_3d
            } else {
                lut_size <= self.limits.max_texture_dimension_1d
            };
            if !fits {
                return Ok(None);
            }
        }
        let plan = match build_layer_plan(
            width,
            height,
            request.effects,
            request.bypassed,
            request.transitions,
            request.scale,
            request.grade,
            request.track_effects,
            request.track_bypassed,
        )? {
            Some(plan) => plan,
            None => return Ok(None),
        };
        if plan.is_empty() {
            return Ok(None);
        }
        let external_view = match image {
            LayerImage::Texture { texture, .. } => {
                Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
            }
            LayerImage::Pixels { .. } => None,
        };
        let mut current: Option<TargetTexture> = None;
        if let LayerImage::Pixels {
            width: source_width,
            height: source_height,
            pixels,
        } = image
        {
            let target = self.checkout_layer_target(size)?;
            self.queue.write_texture(
                target.texture.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(source_width * 4),
                    rows_per_image: Some(source_height),
                },
                wgpu::Extent3d {
                    width: source_width,
                    height: source_height,
                    depth_or_array_layers: 1,
                },
            );
            current = Some(target);
        }
        for step in &plan {
            let destination = match self.checkout_layer_target(size) {
                Ok(target) => target,
                Err(error) => {
                    if let Some(old) = current.take() {
                        self.return_layer_target(old);
                    }
                    return Err(error);
                }
            };
            let outcome: Result<(), RenderError> = (|| {
                let source_view = match &current {
                    Some(target) => &target.view,
                    None => external_view
                        .as_ref()
                        .expect("a layer with no uploaded pixels has an external texture"),
                };
                match step {
                    LayerPlanStep::Pointwise { effects, grade } => {
                        let bind_group = self.create_layer_grade_bind_group(
                            source_view,
                            width,
                            height,
                            effects,
                            *grade,
                        );
                        let mut encoder =
                            self.device
                                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                    label: Some("or_render.layer_grade_encoder"),
                                });
                        self.draw_layer_grade(&mut encoder, size, &destination.view, &bind_group);
                        self.queue.submit(Some(encoder.finish()));
                        Ok(())
                    }
                    LayerPlanStep::Stage(stage) => {
                        self.draw_boundary_stage(size, stage, source_view, &destination.view)
                    }
                    LayerPlanStep::Transition(transition) => {
                        let uniform = transition_uniform(transition, width, height);
                        let buffer =
                            self.device
                                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                    label: Some("or_render.transition_uniform"),
                                    contents: &uniform,
                                    usage: wgpu::BufferUsages::UNIFORM,
                                });
                        let shift_buffer = glitch_shifts(transition, width, height).map(|shifts| {
                            let mut bytes = Vec::with_capacity(shifts.len() * 4);
                            for shift in shifts {
                                bytes.extend_from_slice(&shift.to_le_bytes());
                            }
                            self.device
                                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                    label: Some("or_render.glitch_shifts"),
                                    contents: &bytes,
                                    usage: wgpu::BufferUsages::STORAGE,
                                })
                        });
                        let shifts = shift_buffer
                            .as_ref()
                            .unwrap_or(&self.transition_dummy_buffer);
                        let bind_group =
                            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("or_render.transition"),
                                layout: &self.transition_bind_group_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(source_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: buffer.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: shifts.as_entire_binding(),
                                    },
                                ],
                            });
                        let mut encoder =
                            self.device
                                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                    label: Some("or_render.transition_encoder"),
                                });
                        {
                            let attachments = [Some(wgpu::RenderPassColorAttachment {
                                view: &destination.view,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                    store: wgpu::StoreOp::Store,
                                },
                            })];
                            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("or_render.transition_pass"),
                                color_attachments: &attachments,
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            pass.set_pipeline(&self.transition_pipeline);
                            pass.set_bind_group(0, &bind_group, &[]);
                            pass.set_viewport(
                                0.0,
                                0.0,
                                size.width() as f32,
                                size.height() as f32,
                                0.0,
                                1.0,
                            );
                            pass.draw(0..3, 0..1);
                        }
                        self.queue.submit(Some(encoder.finish()));
                        Ok(())
                    }
                }
            })();
            if let Err(error) = outcome {
                if let Some(old) = current.take() {
                    self.return_layer_target(old);
                }
                self.return_layer_target(destination);
                return Err(error);
            }
            if let Some(old) = current.take() {
                self.return_layer_target(old);
            }
            current = Some(destination);
        }
        let target = current.expect("a non-empty plan draws at least one pass");
        Ok(Some(PreparedLayer {
            target: Some(target),
            pool: std::sync::Arc::clone(&self.compositor_pool),
        }))
    }

    /// The compiled pipeline for a shader, building it only the first time.
    ///
    /// A source that the contract or the device refuses is returned as the refusal; it
    /// is NOT cached, so a person fixing their shader in the editor gets a fresh
    /// attempt rather than a remembered failure.
    pub fn user_shader_pipeline(
        &self,
        source: &str,
    ) -> Result<std::sync::Arc<crate::shader::UserShaderPipeline>, crate::shader::UserShaderError>
    {
        let key = user_shader_cache_key(source);
        {
            let cache = self
                .user_shader_pipelines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((_, pipeline)) = cache.entries.iter().find(|(cached, _)| *cached == key) {
                return Ok(std::sync::Arc::clone(pipeline));
            }
        }
        let checked = crate::shader::check_user_shader(source)?;
        let pipeline = std::sync::Arc::new(crate::shader::build_user_shader_pipeline(
            &self.device,
            checked,
        )?);
        {
            let mut cache = self
                .user_shader_pipelines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.entries.len() >= UserShaderPipelineCache::MAX_ENTRIES {
                cache.entries.remove(0);
            }
            cache.entries.push((key, std::sync::Arc::clone(&pipeline)));
        }
        Ok(pipeline)
    }

    /// Takes a matching texture, preferring one that already holds `cache_key`
    /// so a static layer keeps its upload, and one that holds nothing so an
    /// unkeyed layer does not evict it.
    fn checkout_source(
        &self,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        cache_key: Option<u64>,
    ) -> SourceTexture {
        {
            let mut pool = self
                .compositor_pool
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let matching = |source: &SourceTexture| {
                source.width == width && source.height == height && source.format == format
            };
            if let Some(key) = cache_key
                && let Some(index) = pool
                    .sources
                    .iter()
                    .position(|source| matching(source) && source.cache_key == Some(key))
            {
                return pool.sources.remove(index);
            }
            if let Some(index) = pool
                .sources
                .iter()
                .position(|source| matching(source) && source.cache_key.is_none())
            {
                return pool.sources.remove(index);
            }
            if let Some(index) = pool.sources.iter().position(matching) {
                return pool.sources.remove(index);
            }
        }
        SourceTexture::new(&self.device, width, height, format)
    }

    fn return_source(&self, source: SourceTexture) {
        let mut pool = self
            .compositor_pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool.sources.len() < CompositorPool::MAX_SOURCES {
            pool.sources.push(source);
        }
    }
}

impl RenderDevice {
    /// Draws one picture through a shader a person wrote.
    ///
    /// The picture arrives as packed RGBA and comes back the same way, because the
    /// caller is a clip's frame or a swatch: what a shader path must be able to do is
    /// take the picture the rest of the pipeline has and hand back the one the rest of
    /// the pipeline expects. Inside, the pass is a fragment draw over the uploaded
    /// picture with the shader's own pipeline — the same one the preview draws with, so
    /// a swatch and a frame cannot disagree.
    ///
    /// Refusals are the shader's own, unchanged: a source the contract rejects, or a
    /// pipeline the device will not build, is reported rather than drawn badly. A
    /// source that is fine on one host and too much for another fails HERE, where the
    /// caller can say which shader it was.
    /// Draws sharpen on the device and reads it back.
    ///
    /// Four passes: premultiply the picture, two blur legs, then the mask. The
    /// premultiply is a pass of its own because the mask compares PREMULTIPLIED values
    /// — the host premultiplies into a copy for exactly the same reason.
    pub fn render_sharpened_rgba(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        radius: u32,
        amount_milli: u16,
    ) -> Result<Vec<u8>, RenderError> {
        if radius == 0 || amount_milli == 0 {
            return Ok(pixels.to_vec());
        }
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let source = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let premultiplied = self.checkout_target(size)?;
        let horizontal = self.checkout_target(size)?;
        let vertical = self.checkout_target(size)?;
        let masked = self.checkout_target(size)?;
        let output = self.checkout_target(size)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.sharpen_readback_encoder"),
            });
        self.sharpen_texture(
            &mut encoder,
            size,
            &source.view,
            &source.view,
            &premultiplied.view,
            0.0,
            SharpenStep::Premultiply,
        );
        // Both flags, for two different reasons found by measurement rather than by
        // reading. `already_premultiplied`, because the picture was premultiplied above
        // and a second premultiply squares alpha; and `keep_premultiplied`, because the
        // HOST'S sharpen never un-premultiplies its average — the mask compares
        // premultiplied against premultiplied, unlike clarity, whose contrast band does
        // the division itself. Getting this wrong changed 13 384 bytes, worst 113.
        self.blur_texture(
            &mut encoder,
            size,
            &premultiplied.view,
            &horizontal.view,
            radius,
            true,
            false,
            true,
        );
        self.blur_texture(
            &mut encoder,
            size,
            &horizontal.view,
            &vertical.view,
            radius,
            false,
            true,
            true,
        );
        self.sharpen_texture(
            &mut encoder,
            size,
            &premultiplied.view,
            &vertical.view,
            &masked.view,
            f32::from(amount_milli) / 1_000.0,
            SharpenStep::Mask,
        );
        self.sharpen_texture(
            &mut encoder,
            size,
            &masked.view,
            &masked.view,
            &output.view,
            0.0,
            SharpenStep::Unpremultiply,
        );
        self.queue.submit(Some(encoder.finish()));
        let picture = self.readback_texture(&output.texture, size);
        for target in [output, masked, vertical, horizontal, premultiplied] {
            self.return_target(target);
        }
        self.return_source(source);
        picture
    }

    /// Draws the VHS look on the device and reads it back.
    pub fn render_vhs_rgba(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        chroma_shift_milli: u32,
        scanline_basis_points: u16,
    ) -> Result<Vec<u8>, RenderError> {
        let chroma = usize::try_from(
            RenderScale::UNITY
                .scale_milli(chroma_shift_milli)
                .div_ceil(1_000),
        )
        .map_err(|_| RenderError::InvalidVideoSettings)?;
        if chroma == 0 && scanline_basis_points == 0 {
            return Ok(pixels.to_vec());
        }
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let source = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let target = self.checkout_target(size)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.vhs_readback_encoder"),
            });
        self.vhs_texture(
            &mut encoder,
            size,
            &source.view,
            &target.view,
            chroma,
            scanline_basis_points,
        );
        self.queue.submit(Some(encoder.finish()));
        let picture = self.readback_texture(&target.texture, size);
        self.return_target(target);
        self.return_source(source);
        picture
    }

    /// Draws film grain on the device and reads it back.
    ///
    /// Not a neighbourhood effect at all once the hash is written out: it is one
    /// fragment per pixel, reading the cell's grain and adding it. It is here because
    /// the same `fma` rule applies, and because a grain pass that disagrees with the
    /// host by one code value is a picture that changes when an export switches paths.
    pub fn render_grain_rgba(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        amount_basis_points: u16,
        size_hundredths: u8,
    ) -> Result<Vec<u8>, RenderError> {
        if amount_basis_points == 0 || size_hundredths == 0 {
            return Ok(pixels.to_vec());
        }
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let source = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let target = self.checkout_target(size)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.grain_readback_encoder"),
            });
        self.grain_texture(
            &mut encoder,
            size,
            &source.view,
            &target.view,
            size_hundredths,
            f32::from(amount_basis_points) / 10_000.0 * 64.0,
        );
        self.queue.submit(Some(encoder.finish()));
        let picture = self.readback_texture(&target.texture, size);
        self.return_target(target);
        self.return_source(source);
        picture
    }

    /// Draws glow on the device and reads it back.
    ///
    /// Three passes: isolate the bright part, spread it with the same two-leg box the
    /// gaussian uses, then add it back at the effect's strength.
    pub fn render_glow_rgba(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        radius: u32,
        amount_basis_points: u16,
    ) -> Result<Vec<u8>, RenderError> {
        if radius == 0 || amount_basis_points == 0 {
            return Ok(pixels.to_vec());
        }
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let source = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let isolated = self.checkout_target(size)?;
        let horizontal = self.checkout_target(size)?;
        let vertical = self.checkout_target(size)?;
        let output = self.checkout_target(size)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.glow_readback_encoder"),
            });
        let threshold = f32::from(or_core::GLOW_THRESHOLD_BASIS_POINTS) / 10_000.0;
        self.glow_texture(
            &mut encoder,
            size,
            &source.view,
            &source.view,
            &isolated.view,
            threshold,
            true,
        );
        self.blur_texture(
            &mut encoder,
            size,
            &isolated.view,
            &horizontal.view,
            radius,
            true,
            false,
            false,
        );
        self.blur_texture(
            &mut encoder,
            size,
            &horizontal.view,
            &vertical.view,
            radius,
            false,
            false,
            false,
        );
        self.glow_texture(
            &mut encoder,
            size,
            &source.view,
            &vertical.view,
            &output.view,
            f32::from(amount_basis_points) / 10_000.0,
            false,
        );
        self.queue.submit(Some(encoder.finish()));
        let picture = self.readback_texture(&output.texture, size);
        for target in [output, vertical, horizontal, isolated] {
            self.return_target(target);
        }
        self.return_source(source);
        picture
    }

    /// Draws clarity on the device and reads it back.
    ///
    /// Public for the same reason the blur's readback entry is: the identity a lane
    /// has to prove is against `process_visual_rgba`, which takes and returns pixels.
    pub fn render_clarity_rgba(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        radius: u32,
        amount_basis_points: u16,
    ) -> Result<Vec<u8>, RenderError> {
        if radius == 0 || amount_basis_points == 0 {
            return Ok(pixels.to_vec());
        }
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let source = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let horizontal = self.checkout_target(size)?;
        let vertical = self.checkout_target(size)?;
        let output = self.checkout_target(size)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.clarity_readback_encoder"),
            });
        // The blur keeps the average premultiplied: the division is the contrast
        // fragment's first act, which is where the host does it.
        self.blur_texture(
            &mut encoder,
            size,
            &source.view,
            &horizontal.view,
            radius,
            true,
            false,
            false,
        );
        self.blur_texture(
            &mut encoder,
            size,
            &horizontal.view,
            &vertical.view,
            radius,
            false,
            true,
            false,
        );
        self.clarity_texture(
            &mut encoder,
            size,
            &source.view,
            &vertical.view,
            &output.view,
            f32::from(amount_basis_points) / 10_000.0,
        );
        self.queue.submit(Some(encoder.finish()));
        let picture = self.readback_texture(&output.texture, size);
        self.return_target(output);
        self.return_target(vertical);
        self.return_target(horizontal);
        self.return_source(source);
        picture
    }

    /// Blurs one picture on the device and reads it back.
    ///
    /// Public for the same reason `render_user_shader` is: the identity a lane has
    /// to prove is against `process_visual_rgba`, which takes and returns pixels,
    /// and a lane that had to route through the compositor would be asserting on a
    /// bigger machine than the claim.
    pub fn render_blurred_rgba(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        radius: u32,
    ) -> Result<Vec<u8>, RenderError> {
        if radius == 0 {
            return Ok(pixels.to_vec());
        }
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.blur_readback_encoder"),
            });
        let source = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            source.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let scratch = self.checkout_target(size)?;
        let destination = self.checkout_target(size)?;
        self.blur_texture(
            &mut encoder,
            size,
            &source.view,
            &scratch.view,
            radius,
            true,
            false,
            false,
        );
        self.blur_texture(
            &mut encoder,
            size,
            &scratch.view,
            &destination.view,
            radius,
            false,
            false,
            false,
        );
        self.queue.submit(Some(encoder.finish()));
        let output = self.readback_texture(&destination.texture, size);
        self.return_target(destination);
        self.return_target(scratch);
        self.return_source(source);
        output
    }

    pub fn render_user_shader(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        source: &str,
        parameters: &[f32],
    ) -> Result<Vec<u8>, RenderError> {
        if pixels.len() != rgba_length(width, height)? {
            return Err(RenderError::InvalidSourceFrame);
        }
        let shader =
            self.user_shader_pipeline(source)
                .map_err(|error| RenderError::UserShader {
                    message: error.to_string(),
                    code: error.code(),
                })?;
        let size = RenderSize::new(width, height).map_err(|_| RenderError::InvalidSourceFrame)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.user_shader_encoder"),
            });
        let picture = self.checkout_source(width, height, wgpu::TextureFormat::Rgba8Unorm, None);
        self.queue.write_texture(
            picture.texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let target = self.checkout_target(size)?;
        let parameters = if shader.has_uniform() {
            let mut block = [0.0_f32; crate::shader::MAX_USER_SHADER_PARAMETER_BYTES / 4];
            let count = parameters.len().min(block.len());
            block[..count].copy_from_slice(&parameters[..count]);
            Some(
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("or_render.user_shader_parameters"),
                        contents: &bytemuck_slice(&block),
                        usage: wgpu::BufferUsages::UNIFORM,
                    }),
            )
        } else {
            None
        };
        {
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: crate::shader::USER_SHADER_TEXTURE_BINDING,
                resource: wgpu::BindingResource::TextureView(&picture.view),
            }];
            if let Some(buffer) = &parameters {
                entries.push(wgpu::BindGroupEntry {
                    binding: crate::shader::USER_SHADER_PARAMS_BINDING,
                    resource: buffer.as_entire_binding(),
                });
            }
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("or_render.user_shader_bind_group"),
                layout: shader.bind_group_layout(),
                entries: &entries,
            });
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    // The shader writes every pixel it is drawn over, so loading what
                    // the target held would read memory nobody sees.
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("or_render.user_shader_pass"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(shader.pipeline());
            pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        let pixels = self.readback_texture(&target.texture, size)?;
        self.return_target(target);
        self.return_source(picture);
        Ok(pixels)
    }
}

/// Drives one future to completion on the calling thread.
///
/// `RenderDevice::new` is asynchronous because wgpu's API is shared with a browser that
/// has no blocking poll. A desktop verb that wants a device has no event loop to give it
/// one, so it parks.
fn block_on_ready<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(waker);
    loop {
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => {
                std::thread::park_timeout(std::time::Duration::from_millis(1));
            }
        }
    }
}

/// A float block as bytes, in the order the device reads them.
///
/// The parameters arrive as `f32` and a uniform buffer takes bytes; a reinterpretation
/// is what the shader's `vec4<f32>` block expects, so no conversion happens between.
/// Draws `source` over `pixels` and mixes the result back by `amount_basis_points`.
///
/// A shader is a look, and a look at full strength is often the wrong look — the same
/// argument that made a lookup table take an intensity. The mix happens here rather
/// than in the shader so the person who wrote the shader writes only the picture they
/// meant; mixing is the renderer's job and every shader gets it the same way.
///
/// The mix is a lerp over PREMULTIPLIED channels, which is what the picture is in: a
/// straight-alpha lerp would pull the colour of a transparent pixel into a visible one
/// and leave a dark fringe wherever the layer has soft edges.
pub fn mix_premultiplied_into(pixels: &mut [u8], shaded: &[u8], amount_basis_points: u16) {
    let amount = amount_basis_points.min(10_000);
    if amount == 0 || pixels.len() != shaded.len() {
        return;
    }
    if amount == 10_000 {
        pixels.copy_from_slice(shaded);
        return;
    }
    // Integer weights, so the two ends are exact: at 10 000 the picture IS the
    // shaded one and at 0 it is untouched, rather than one code value away from it.
    let weight = u32::from(amount);
    let remainder = 10_000 - weight;
    // `as_chunks_mut`/`as_chunks` rather than `chunks_exact*`: the width is a constant
    // the signature can state, and a four-byte pixel as `&[u8; 4]` needs no re-shaping
    // inside the loop.
    let (pixels, pixel_rest) = pixels.as_chunks_mut::<4>();
    let (shaded, shaded_rest) = shaded.as_chunks::<4>();
    debug_assert!(pixel_rest.is_empty() && shaded_rest.is_empty());
    for (kept, drawn) in pixels.iter_mut().zip(shaded) {
        for channel in 0..4 {
            let mixed =
                (u32::from(kept[channel]) * remainder + u32::from(drawn[channel]) * weight + 5_000)
                    / 10_000;
            kept[channel] = mixed as u8;
        }
    }
}

fn bytemuck_slice(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(values));
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// The packed readback buffers this renderer reuses, keyed by size.
///
/// Each entry is one buffer plus its mapping state, so a queued copy holds its
/// own buffer the way a queued NV12 conversion holds its own scratch. Without a
/// pool a 1080p packed export allocated 8.3 MB per frame and dropped it, which is
/// the cost this pool exists to remove.
#[derive(Default)]
struct RgbaReadbackPool {
    entries: Mutex<Vec<RgbaReadbackBuffer>>,
}

/// One reusable packed staging buffer and the row layout it was made for.
struct RgbaReadbackBuffer {
    size: RenderSize,
    buffer: wgpu::Buffer,
    /// The picture's own row length, which is what the caller receives.
    unpadded_bytes_per_row: u32,
    /// The row length the copy uses, padded to the backend's alignment.
    padded_bytes_per_row: u32,
}

impl RgbaReadbackPool {
    fn lease(
        self: &std::sync::Arc<Self>,
        device: &wgpu::Device,
        size: RenderSize,
    ) -> Result<RgbaReadbackLease, RenderError> {
        {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(index) = entries.iter().position(|entry| entry.size == size) {
                return Ok(RgbaReadbackLease {
                    pool: std::sync::Arc::clone(self),
                    entry: Some(entries.swap_remove(index)),
                });
            }
        }
        Ok(RgbaReadbackLease {
            pool: std::sync::Arc::clone(self),
            entry: Some(RgbaReadbackBuffer::new(device, size)?),
        })
    }

    fn give_back(&self, entry: RgbaReadbackBuffer) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(held) = entries.first()
            && held.size != entry.size
        {
            // A new picture size: the buffers that served the last one cannot
            // serve this one, and keeping them would only hold GPU memory.
            entries.clear();
        }
        if entries.len() < CompositorPool::MAX_TARGETS {
            entries.push(entry);
        }
    }
}

impl RgbaReadbackBuffer {
    fn new(device: &wgpu::Device, size: RenderSize) -> Result<Self, RenderError> {
        let unpadded_bytes_per_row = size
            .width()
            .checked_mul(4)
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        let padded_bytes_per_row = align_to_copy_row(unpadded_bytes_per_row)?;
        let buffer_size = u64::from(padded_bytes_per_row)
            .checked_mul(u64::from(size.height()))
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        Ok(Self {
            size,
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("or_render.readback_buffer"),
                size: buffer_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            unpadded_bytes_per_row,
            padded_bytes_per_row,
        })
    }
}

/// One checked-out entry of the packed readback pool, returned when it is
/// dropped so an error path cannot leak a buffer.
struct RgbaReadbackLease {
    pool: std::sync::Arc<RgbaReadbackPool>,
    entry: Option<RgbaReadbackBuffer>,
}

impl std::ops::Deref for RgbaReadbackLease {
    type Target = RgbaReadbackBuffer;

    fn deref(&self) -> &Self::Target {
        self.entry
            .as_ref()
            .expect("a lease holds its entry until it is dropped")
    }
}

impl RgbaReadbackLease {
    /// Drops the entry instead of returning it to the pool.
    ///
    /// Used when the device could not settle the buffer's mapping: a
    /// half-mapped entry handed back would fail every later frame.
    fn discard(mut self) {
        self.entry = None;
    }
}

impl Drop for RgbaReadbackLease {
    fn drop(&mut self) {
        if let Some(entry) = self.entry.take() {
            self.pool.give_back(entry);
        }
    }
}

/// The set of NV12 conversion targets this renderer reuses, keyed by size.
///
/// An entry is checked out for as long as one conversion is in flight, so a
/// pipelined export holds one per frame it has queued and never converts two
/// frames into the same staging buffer.
#[derive(Default)]
struct Nv12ScratchPool {
    entries: Mutex<Vec<Nv12Scratch>>,
}

/// Whether a scratch pool should keep the entry it is being handed back.
///
/// A free function because proving it needs no GPU: the pool's contents are textures, so a lane
/// that built real entries would need a device and would then be skipped on a host without one.
/// The rule is the thing worth pinning — the same bound the RGBA pool has, which the NV12 pool
/// lacked. Nothing holds more than one pending plane today, so the unbounded version was
/// UNREACHED rather than safe, and two pools that exist for the same reason disagreeing is the
/// kind of thing a future caller trusts and should not.
const fn holds_another(held: usize) -> bool {
    held < CompositorPool::MAX_TARGETS
}

impl Nv12ScratchPool {
    fn lease(
        self: &std::sync::Arc<Self>,
        device: &wgpu::Device,
        size: RenderSize,
    ) -> Result<Nv12ScratchLease, RenderError> {
        let mut entry = None;
        {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            while let Some(candidate) = entries.pop() {
                if candidate.size == size {
                    entry = Some(candidate);
                    break;
                }
            }
        }
        let entry = match entry {
            Some(entry) => entry,
            None => Nv12Scratch::new(device, size)?,
        };
        Ok(Nv12ScratchLease {
            pool: std::sync::Arc::clone(self),
            entry: Some(entry),
        })
    }

    fn give_back(&self, entry: Nv12Scratch) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if entries.first().is_some_and(|held| held.size != entry.size) {
            // A new picture size: the targets that served the last one cannot
            // serve this one, and keeping them would only hold GPU memory.
            entries.clear();
        }
        if holds_another(entries.len()) {
            entries.push(entry);
        }
    }
}

/// One checked-out entry of the NV12 target pool, returned when it is dropped
/// so an error path cannot leak a staging buffer.
struct Nv12ScratchLease {
    pool: std::sync::Arc<Nv12ScratchPool>,
    entry: Option<Nv12Scratch>,
}

impl std::ops::Deref for Nv12ScratchLease {
    type Target = Nv12Scratch;

    fn deref(&self) -> &Self::Target {
        self.entry
            .as_ref()
            .expect("a lease holds its entry until it is dropped")
    }
}

impl Nv12ScratchLease {
    /// Drops the entry instead of returning it to the pool.
    ///
    /// Used when the device could not settle the buffer's mapping: a
    /// half-mapped entry handed back would fail every later frame.
    fn discard(mut self) {
        self.entry = None;
    }
}

impl Drop for Nv12ScratchLease {
    fn drop(&mut self) {
        if let Some(entry) = self.entry.take() {
            self.pool.give_back(entry);
        }
    }
}

/// Packed RGBA the GPU has copied but the host has not waited for.
///
/// The packed sibling of [`PendingNv12Planes`], and for the same reason: a
/// delivery that encodes RGBA spends 7.9 ms of a 15.3 ms frame inside the GPU
/// wait at 1920x1080 on the measured host, and none of the next frame's decode or
/// compositing can overlap it while the render thread is blocked in `poll`.
pub struct PendingRgbaPixels {
    size: RenderSize,
    /// Taken by `resolve`; a pending readback is never resolved twice.
    lease: Option<RgbaReadbackLease>,
    submission: wgpu::SubmissionIndex,
    mapping: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    device: wgpu::Device,
    resolved: bool,
}

impl Drop for PendingRgbaPixels {
    fn drop(&mut self) {
        if self.resolved {
            return;
        }
        // An abandoned frame still holds a mapping in flight — a cancelled
        // export drops the frame the writer had already queued. Waiting for
        // exactly this frame's submission keeps the buffer honest.
        let waited = self
            .device
            .poll(wgpu::PollType::WaitForSubmissionIndex(
                self.submission.clone(),
            ))
            .is_ok();
        if waited && let Some(mapping) = self.mapping.take() {
            let _ = mapping.recv();
        }
        match (waited, self.lease.take()) {
            (true, Some(lease)) => lease.buffer.unmap(),
            // A lost device can never settle the mapping. Returning a
            // half-mapped buffer to the pool would poison the next frame, so the
            // entry is dropped with it.
            (false, Some(lease)) => lease.discard(),
            (_, None) => {}
        }
    }
}

impl PendingRgbaPixels {
    /// The picture size these pixels will have.
    pub const fn size(&self) -> RenderSize {
        self.size
    }

    /// Waits for this frame's copy and repacks it into a tight RGBA buffer.
    pub fn resolve(mut self) -> Result<Vec<u8>, RenderError> {
        let mapping = self
            .mapping
            .take()
            .expect("a pending readback holds its mapping until it resolves");
        let trace_wait = crate::trace::start();
        if let Err(error) = self.device.poll(wgpu::PollType::WaitForSubmissionIndex(
            self.submission.clone(),
        )) {
            // Put the receiver back: `Drop` still owns this frame's buffer and
            // needs the mapping to drain before it can unmap.
            self.mapping = Some(mapping);
            return Err(RenderError::DevicePoll {
                message: error.to_string(),
            });
        }
        mapping
            .recv()
            .map_err(|error| RenderError::ReadbackMap {
                message: error.to_string(),
            })?
            .map_err(|message| RenderError::ReadbackMap { message })?;
        crate::trace::record_at("rb_gpu_wait", trace_wait);

        let trace_repack = crate::trace::start();
        let height = self.size.height();
        let lease = self
            .lease
            .as_ref()
            .expect("a pending readback holds its lease until it resolves");
        let row_bytes = usize::try_from(lease.unpadded_bytes_per_row)
            .map_err(|_| RenderError::ReadbackSizeOverflow)?;
        let padded_row_bytes = usize::try_from(lease.padded_bytes_per_row)
            .map_err(|_| RenderError::ReadbackSizeOverflow)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(
                row_bytes
                    .checked_mul(usize::try_from(height).unwrap_or(usize::MAX))
                    .ok_or(RenderError::ReadbackSizeOverflow)?,
            )
            .map_err(|_| RenderError::AllocationFailed)?;
        {
            // One row at a time, always. A single `extend_from_slice` over the whole mapped
            // range when the row is already tight was tried and MEASURED on 2026-11-30: the
            // repack is not where the round trip goes. Splitting the floor
            // (`OR_FLOOR whole=13.4ms before_wait=2.0ms wait_and_repack=11.3ms`) showed the
            // 11 ms is the submission being waited for, not this loop — so the branch bought
            // nothing and was removed rather than kept for its shape.
            let mapped = lease.buffer.slice(..).get_mapped_range();
            for row in mapped.chunks_exact(padded_row_bytes) {
                pixels.extend_from_slice(&row[..row_bytes]);
            }
        }
        // Unmapping is a property of the buffer, not of this frame's slice, and
        // the next checkout maps the same range again. Only now, with the picture
        // copied out and the buffer unmapped, is this frame resolved.
        if let Some(lease) = self.lease.take() {
            lease.buffer.unmap();
        }
        self.resolved = true;
        crate::trace::record_at("rb_repack", trace_repack);
        Ok(pixels)
    }
}

/// How the two planes sit in the staging buffer this conversion wrote.
#[derive(Clone, Copy)]
enum Nv12ReadbackLayout {
    /// Luma then chroma, no padding: the compute path.
    Tight { bytes: u64 },
    /// Each plane row-padded to the copy alignment: the render-pass path.
    Padded {
        luma_row_bytes: u32,
        chroma_row_bytes: u32,
        chroma_offset: u64,
    },
}

/// NV12 planes the GPU is still producing.
///
/// Resolving waits for exactly the submission that converted this frame, not
/// for every submission queued behind it, so a renderer can queue the next
/// frame before this one has been read back.
pub struct PendingNv12Planes {
    size: RenderSize,
    /// Taken by `resolve`; a pending readback is never resolved twice.
    lease: Option<Nv12ScratchLease>,
    layout: Nv12ReadbackLayout,
    submission: wgpu::SubmissionIndex,
    mapping: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    device: wgpu::Device,
    resolved: bool,
}

impl Drop for PendingNv12Planes {
    fn drop(&mut self) {
        if self.resolved {
            return;
        }
        // An abandoned frame still owns a checked-out buffer with a mapping in
        // flight — a cancelled export drops the frame the writer had already
        // queued. Waiting for exactly this frame's submission keeps the pool
        // honest: the next frame that checks this entry out must be able to map
        // it again.
        let waited = self
            .device
            .poll(wgpu::PollType::WaitForSubmissionIndex(
                self.submission.clone(),
            ))
            .is_ok();
        if waited && let Some(mapping) = self.mapping.take() {
            // The poll above waited for the submission that started this map,
            // so the callback has run or is about to. A frame nobody is
            // waiting for has no deadline to miss.
            let _ = mapping.recv();
        }
        match (waited, self.lease.take()) {
            (true, Some(lease)) => lease.buffer.unmap(),
            // A lost device can never settle the mapping. Returning a
            // half-mapped buffer to the pool would poison the next frame, so
            // the entry is dropped with it.
            (false, Some(lease)) => lease.discard(),
            (_, None) => {}
        }
    }
}

impl PendingNv12Planes {
    /// The picture size these planes will have.
    pub fn size(&self) -> RenderSize {
        self.size
    }

    /// Waits for this frame's conversion and reads the two planes back.
    pub fn resolve(mut self) -> Result<Nv12Planes, RenderError> {
        let size = self.size;
        let layout = self.layout;
        let mapping = self
            .mapping
            .take()
            .expect("a pending readback holds its mapping until it resolves");
        let trace_wait = crate::trace::start();
        if let Err(error) = self.device.poll(wgpu::PollType::WaitForSubmissionIndex(
            self.submission.clone(),
        )) {
            // Put the receiver back: `Drop` still owns this frame's buffer and
            // needs the mapping to drain before it can unmap.
            self.mapping = Some(mapping);
            return Err(RenderError::DevicePoll {
                message: error.to_string(),
            });
        }
        mapping
            .recv()
            .map_err(|error| RenderError::ReadbackMap {
                message: error.to_string(),
            })?
            .map_err(|message| RenderError::ReadbackMap { message })?;
        crate::trace::record_at("nv12_gpu_wait", trace_wait);

        let trace_copy = crate::trace::start();
        let width = size.width();
        let height = size.height();
        let pixels = usize::try_from(width)
            .ok()
            .and_then(|width| width.checked_mul(usize::try_from(height).ok()?))
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        let slice = self
            .lease
            .as_ref()
            .expect("a pending readback holds its lease until it resolves")
            .buffer
            .slice(..);
        let (luma, chroma) = {
            let mapped = slice.get_mapped_range();
            match layout {
                Nv12ReadbackLayout::Tight { bytes } => {
                    let total =
                        usize::try_from(bytes).map_err(|_| RenderError::ReadbackSizeOverflow)?;
                    if mapped.len() < total || total < pixels + pixels / 2 {
                        return Err(RenderError::ReadbackSizeOverflow);
                    }
                    (
                        mapped[..pixels].to_vec(),
                        mapped[pixels..pixels + pixels / 2].to_vec(),
                    )
                }
                Nv12ReadbackLayout::Padded {
                    luma_row_bytes,
                    chroma_row_bytes,
                    chroma_offset,
                } => {
                    let chroma_offset = usize::try_from(chroma_offset)
                        .map_err(|_| RenderError::ReadbackSizeOverflow)?;
                    let luma =
                        repack_plane(&mapped, luma_row_bytes, width as usize, height as usize)?;
                    let chroma = repack_plane(
                        &mapped[chroma_offset..],
                        chroma_row_bytes,
                        (width / 2) as usize * 2,
                        (height / 2) as usize,
                    )?;
                    (luma, chroma)
                }
            }
        };
        // Unmapping is a property of the buffer, not of this frame's slice, and
        // the next checkout maps the same range again. Only now, with the
        // picture copied out and the buffer unmapped, is this frame resolved:
        // every failure above returns with the lease still held, so `Drop`
        // drains the mapping and unmaps instead of leaving the pool poisoned.
        if let Some(lease) = self.lease.take() {
            lease.buffer.unmap();
        }
        self.resolved = true;
        crate::trace::record_at("nv12_repack", trace_copy);
        Ok(Nv12Planes {
            width,
            height,
            luma: PlaneBytes::Owned(luma),
            chroma: PlaneBytes::Owned(chroma),
        })
    }
}

/// The reusable NV12 render targets and readback buffer for one picture size.
///
/// Textures and the staging buffer outlive a frame: an export renders hundreds
/// of frames at one size, and re-creating three GPU allocations per frame cost
/// more than the colour conversion they served.
struct Nv12Scratch {
    size: RenderSize,
    luma: wgpu::Texture,
    luma_view: wgpu::TextureView,
    chroma: wgpu::Texture,
    chroma_view: wgpu::TextureView,
    /// Luma rows, padded to the copy row alignment the backend requires.
    luma_row_bytes: u32,
    /// Chroma rows, padded the same way.
    chroma_row_bytes: u32,
    /// Where the chroma plane starts in `buffer`; copy offsets must be aligned.
    chroma_offset: u64,
    buffer: wgpu::Buffer,
    /// Tight NV12 output for the compute path: luma then chroma, no padding.
    tight_buffer: wgpu::Buffer,
    /// Bytes of real picture in `tight_buffer`, rounded to a four-byte copy.
    tight_size: u64,
}

impl Nv12Scratch {
    fn new(device: &wgpu::Device, size: RenderSize) -> Result<Self, RenderError> {
        let width = size.width();
        let height = size.height();
        let (chroma_width, chroma_height) = (width / 2, height / 2);
        let luma_row_bytes = align_to_copy_row(
            width
                .checked_mul(1)
                .ok_or(RenderError::ReadbackSizeOverflow)?,
        )?;
        let chroma_row_bytes = align_to_copy_row(
            chroma_width
                .checked_mul(2)
                .ok_or(RenderError::ReadbackSizeOverflow)?,
        )?;
        let luma_bytes = u64::from(luma_row_bytes)
            .checked_mul(u64::from(height))
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        let chroma_bytes = u64::from(chroma_row_bytes)
            .checked_mul(u64::from(chroma_height))
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        // A texture-to-buffer copy may only start at a 256-byte boundary, so the
        // chroma plane begins on the next one after the luma plane.
        let chroma_offset = luma_bytes.div_ceil(256) * 256;
        let buffer_size = chroma_offset
            .checked_add(chroma_bytes)
            .ok_or(RenderError::ReadbackSizeOverflow)?;

        let luma = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.nv12_luma"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let chroma = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.nv12_chroma"),
            size: wgpu::Extent3d {
                width: chroma_width,
                height: chroma_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let luma_view = luma.create_view(&wgpu::TextureViewDescriptor::default());
        let chroma_view = chroma.create_view(&wgpu::TextureViewDescriptor::default());
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("or_render.nv12_readback"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let tight = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(3))
            .map(|bytes| bytes / 2)
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        let tight_size = tight.div_ceil(4) * 4;
        let tight_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("or_render.nv12_tight"),
            size: tight_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Ok(Self {
            size,
            luma,
            luma_view,
            chroma,
            chroma_view,
            luma_row_bytes,
            chroma_row_bytes,
            chroma_offset,
            buffer,
            tight_buffer,
            tight_size,
        })
    }
}

/// Copies one padded plane out of a mapped readback buffer.
///
/// The backend aligns every copy row, so a tight plane is the leading
/// `usable_row_bytes` of each `row_bytes`-wide row.
fn repack_plane(
    mapped: &[u8],
    row_bytes: u32,
    usable_row_bytes: usize,
    rows: usize,
) -> Result<Vec<u8>, RenderError> {
    let row_bytes = usize::try_from(row_bytes).map_err(|_| RenderError::ReadbackSizeOverflow)?;
    let plane_bytes = usable_row_bytes
        .checked_mul(rows)
        .ok_or(RenderError::ReadbackSizeOverflow)?;
    let mut pixels = Vec::with_capacity(plane_bytes);
    for row in mapped.chunks_exact(row_bytes).take(rows) {
        pixels.extend_from_slice(&row[..usable_row_bytes]);
    }
    Ok(pixels)
}

/// One NV12 picture: tightly packed luma at full resolution and interleaved
/// chroma at half resolution.
///
/// This is the layout the hardware H.264 encoder takes, so an export can hand the
/// media engine planes it already has instead of a CPU colour conversion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Nv12Planes {
    width: u32,
    height: u32,
    luma: PlaneBytes,
    chroma: PlaneBytes,
}

/// One plane's storage: either bytes this crate owns, or a window into a buffer
/// the decoder still holds. The shared form lets a decoded frame reach the
/// encoder without a 3 MiB copy per frame at 1080p.
#[derive(Clone, Debug, Eq, PartialEq)]
enum PlaneBytes {
    Owned(Vec<u8>),
    Shared {
        bytes: std::sync::Arc<Vec<u8>>,
        start: usize,
        end: usize,
    },
}

impl PlaneBytes {
    fn as_slice(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => bytes,
            Self::Shared { bytes, start, end } => &bytes[*start..*end],
        }
    }
}

impl Nv12Planes {
    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Full-resolution luma, `width * height` bytes.
    pub fn luma(&self) -> &[u8] {
        self.luma.as_slice()
    }

    /// Half-resolution interleaved chroma, `(width / 2) * (height / 2) * 2` bytes.
    pub fn chroma(&self) -> &[u8] {
        self.chroma.as_slice()
    }

    /// Builds planes from one contiguous NV12 buffer: `width * height` luma
    /// bytes followed by `width * height / 2` interleaved chroma bytes.
    ///
    /// This is the layout the decoder produces so a CPU decode can reach the
    /// hardware encoder without an intermediate RGBA copy.
    pub fn from_contiguous(width: u32, height: u32, bytes: &[u8]) -> Option<Self> {
        let luma_len = nv12_luma_length(width, height)?;
        if bytes.len() != luma_len + luma_len / 2 {
            return None;
        }
        Some(Self {
            width,
            height,
            luma: PlaneBytes::Owned(bytes[..luma_len].to_vec()),
            chroma: PlaneBytes::Owned(bytes[luma_len..].to_vec()),
        })
    }

    /// Builds planes over a buffer the caller already owns, without copying it.
    ///
    /// The layout is the same as [`Self::from_contiguous`]; the buffer stays
    /// alive for as long as any plane of this picture is held.
    pub fn from_shared(width: u32, height: u32, bytes: std::sync::Arc<Vec<u8>>) -> Option<Self> {
        let luma_len = nv12_luma_length(width, height)?;
        if bytes.len() != luma_len + luma_len / 2 {
            return None;
        }
        Some(Self {
            width,
            height,
            luma: PlaneBytes::Shared {
                bytes: std::sync::Arc::clone(&bytes),
                start: 0,
                end: luma_len,
            },
            chroma: PlaneBytes::Shared {
                bytes,
                start: luma_len,
                end: luma_len + luma_len / 2,
            },
        })
    }
}

/// Validates NV12 geometry and returns the luma plane length in bytes.
fn nv12_luma_length(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return None;
    }
    (width as usize).checked_mul(height as usize)
}

/// Which 10-bit 4:2:0 layout a frame was converted into.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Yuv10Layout {
    /// Semi-planar P010LE: 16-bit samples left-aligned in the high 10 bits,
    /// luma plane then interleaved chroma pairs.
    P010Le,
    /// Planar YUV420P10LE: luma, U and V planes, samples in the low 10 bits.
    Yuv420P10Le,
}

/// One 10-bit YUV picture: a single tight buffer in the requested layout.
///
/// Total size is `width * height * 3` bytes in both layouts (2 bytes per luma
/// sample plus one byte of chroma per luma sample).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Yuv10Planes {
    width: u32,
    height: u32,
    layout: Yuv10Layout,
    data: Vec<u8>,
}

impl Yuv10Planes {
    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub const fn layout(&self) -> Yuv10Layout {
        self.layout
    }

    /// The whole tight picture buffer, in the layout this frame carries.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    pub const fn plane_count(&self) -> usize {
        match self.layout {
            Yuv10Layout::P010Le => 2,
            Yuv10Layout::Yuv420P10Le => 3,
        }
    }

    /// One plane's bytes. Plane 0 is luma; for P010 plane 1 is interleaved UV,
    /// for planar planes 1 and 2 are U and V.
    pub fn plane(&self, index: usize) -> Option<&[u8]> {
        let luma = (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(2)?;
        match (self.layout, index) {
            (_, 0) => self.data.get(..luma),
            (Yuv10Layout::P010Le, 1) => self.data.get(luma..),
            (Yuv10Layout::Yuv420P10Le, 1) => {
                let half = luma / 2;
                self.data.get(luma..luma + half / 2)
            }
            (Yuv10Layout::Yuv420P10Le, 2) => {
                let half = luma / 2;
                self.data.get(luma + half / 2..luma + half)
            }
            _ => None,
        }
    }
}

/// Reusable tight 10-bit conversion buffer and readback staging buffer.
struct Yuv10Scratch {
    size: RenderSize,
    tight_buffer: wgpu::Buffer,
    buffer: wgpu::Buffer,
    tight_size: u64,
}

impl Yuv10Scratch {
    fn new(device: &wgpu::Device, size: RenderSize) -> Result<Self, RenderError> {
        let width = size.width();
        let height = size.height();
        if !width.is_multiple_of(4) || !height.is_multiple_of(2) {
            return Err(RenderError::OddSizeForNv12 { size });
        }
        let tight = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        let tight_size = tight.div_ceil(4) * 4;
        let tight_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("or_render.yuv10_tight"),
            size: tight_size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("or_render.yuv10_readback"),
            size: tight_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Self {
            size,
            tight_buffer,
            buffer,
            tight_size,
        })
    }
}

#[derive(Default)]
struct Yuv10ScratchPool {
    entries: Mutex<Vec<Yuv10Scratch>>,
}

impl Yuv10ScratchPool {
    fn lease(
        self: &std::sync::Arc<Self>,
        device: &wgpu::Device,
        size: RenderSize,
    ) -> Result<Yuv10ScratchLease, RenderError> {
        {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(index) = entries.iter().position(|entry| entry.size == size) {
                return Ok(Yuv10ScratchLease {
                    pool: std::sync::Arc::clone(self),
                    entry: Some(entries.swap_remove(index)),
                });
            }
        }
        Ok(Yuv10ScratchLease {
            pool: std::sync::Arc::clone(self),
            entry: Some(Yuv10Scratch::new(device, size)?),
        })
    }

    fn give_back(&self, entry: Yuv10Scratch) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if entries.first().is_some_and(|held| held.size != entry.size) {
            entries.clear();
        }
        if holds_another(entries.len()) {
            entries.push(entry);
        }
    }
}

struct Yuv10ScratchLease {
    pool: std::sync::Arc<Yuv10ScratchPool>,
    entry: Option<Yuv10Scratch>,
}

impl std::ops::Deref for Yuv10ScratchLease {
    type Target = Yuv10Scratch;

    fn deref(&self) -> &Self::Target {
        self.entry
            .as_ref()
            .expect("a lease holds its entry until it is dropped")
    }
}

impl Yuv10ScratchLease {
    fn discard(mut self) {
        self.entry = None;
    }
}

impl Drop for Yuv10ScratchLease {
    fn drop(&mut self) {
        if let Some(entry) = self.entry.take() {
            self.pool.give_back(entry);
        }
    }
}

/// 10-bit YUV planes the GPU is still producing.
pub struct PendingYuv10Planes {
    size: RenderSize,
    layout: Yuv10Layout,
    lease: Option<Yuv10ScratchLease>,
    submission: wgpu::SubmissionIndex,
    mapping: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    device: wgpu::Device,
    resolved: bool,
}

impl Drop for PendingYuv10Planes {
    fn drop(&mut self) {
        if self.resolved {
            return;
        }
        let waited = self
            .device
            .poll(wgpu::PollType::WaitForSubmissionIndex(
                self.submission.clone(),
            ))
            .is_ok();
        if waited && let Some(mapping) = self.mapping.take() {
            let _ = mapping.recv();
        }
        match (waited, self.lease.take()) {
            (true, Some(lease)) => lease.buffer.unmap(),
            (false, Some(lease)) => lease.discard(),
            (_, None) => {}
        }
    }
}

impl PendingYuv10Planes {
    pub const fn size(&self) -> RenderSize {
        self.size
    }

    pub fn resolve(mut self) -> Result<Yuv10Planes, RenderError> {
        let mapping = self
            .mapping
            .take()
            .expect("a pending readback holds its mapping until it resolves");
        let trace_wait = crate::trace::start();
        if let Err(error) = self.device.poll(wgpu::PollType::WaitForSubmissionIndex(
            self.submission.clone(),
        )) {
            self.mapping = Some(mapping);
            return Err(RenderError::DevicePoll {
                message: error.to_string(),
            });
        }
        mapping
            .recv()
            .map_err(|error| RenderError::ReadbackMap {
                message: error.to_string(),
            })?
            .map_err(|message| RenderError::ReadbackMap { message })?;
        crate::trace::record_at("rb_gpu_wait", trace_wait);
        let lease = self
            .lease
            .as_ref()
            .expect("a pending readback holds its lease until it resolves");
        let usable = (self.size.width() as usize)
            .checked_mul(self.size.height() as usize)
            .and_then(|pixels| pixels.checked_mul(3))
            .ok_or(RenderError::ReadbackSizeOverflow)?;
        let mut data = Vec::new();
        data.try_reserve_exact(usable)
            .map_err(|_| RenderError::AllocationFailed)?;
        {
            let mapped = lease.buffer.slice(..).get_mapped_range();
            data.extend_from_slice(&mapped[..usable]);
        }
        if let Some(lease) = self.lease.take() {
            lease.buffer.unmap();
        }
        self.resolved = true;
        Ok(Yuv10Planes {
            width: self.size.width(),
            height: self.size.height(),
            layout: self.layout,
            data,
        })
    }
}

impl fmt::Debug for RenderDevice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderDevice")
            .field("adapter_info", &self.adapter_info)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// The shared wgpu graph entry point for this checkpoint.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderGraph;

impl RenderGraph {
    pub fn render(
        &self,
        renderer: &RenderDevice,
        input: RenderGraphInput,
    ) -> Result<RenderedFrame, RenderError> {
        let surface = input.surface();
        if surface.target() != PreviewSurfaceTarget::Offscreen {
            return Err(RenderError::ViewerSurfaceNotImplemented);
        }

        let size = surface.size();
        if size.width() > renderer.limits.max_texture_dimension_2d
            || size.height() > renderer.limits.max_texture_dimension_2d
        {
            return Err(RenderError::SizeExceedsDeviceLimit {
                size,
                limit: renderer.limits.max_texture_dimension_2d,
            });
        }

        let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.synthetic_target"),
            size: wgpu::Extent3d {
                width: size.width(),
                height: size.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: surface.format().wgpu(),
            // TEXTURE_BINDING lets a later NV12 conversion sample this target
            // instead of reading it back to the CPU first.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let color_attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(input.scene().clear_color().wgpu()),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("or_render.synthetic_encoder"),
            });
        {
            let _render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("or_render.synthetic_pass"),
                color_attachments: &color_attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }
        renderer.queue.submit(Some(encoder.finish()));

        let descriptor = FrameDescriptor::new(
            FrameMemoryDomain::HardwareSurface,
            size.width(),
            size.height(),
            FramePixelFormat::Rgba8,
            FrameColorInfo::default(),
            FrameTiming::at(input.snapshot().requested_range().start()),
            FrameAccess::ReadOnly,
        )
        .map_err(|error| RenderError::FrameDescriptor {
            message: error.to_string(),
        })?;

        Ok(RenderedFrame {
            snapshot: input.snapshot(),
            surface,
            descriptor,
            target: RenderTarget { texture },
        })
    }

    fn render_rgba_layers(
        &self,
        renderer: &RenderDevice,
        snapshot: RenderSnapshot,
        size: RenderSize,
        layers: &[RgbaVideoLayer<'_>],
    ) -> Result<RenderedFrame, RenderError> {
        let layers: Vec<CompositorLayer<'_>> =
            layers.iter().copied().map(CompositorLayer::Rgba).collect();
        renderer.compose_layers_into_frame(snapshot, size, &layers)
    }
}

/// One covering video layer decoded straight to NV12 planes.
///
/// A clip that fills the canvas at the output size loses nothing by being
/// decoded as NV12: the planes are already what the encoder wants, and the
/// layer shader converts to RGB while it composites. Partial-canvas clips stay
/// on [`RgbaVideoLayer`] so their source resolution is not thrown away.
#[derive(Clone, Copy, Debug)]
pub struct Nv12VideoLayer<'a> {
    width: u32,
    height: u32,
    luma: &'a [u8],
    chroma: &'a [u8],
    transform: Transform,
    crop: Crop,
    opacity: Opacity,
    mask: Option<Mask>,
    chroma_key: Option<ChromaKey>,
    corner_pin: Option<CornerPin>,
}

impl<'a> Nv12VideoLayer<'a> {
    pub fn new(
        width: u32,
        height: u32,
        luma: &'a [u8],
        chroma: &'a [u8],
    ) -> Result<Self, RenderError> {
        let layer = Self {
            width,
            height,
            luma,
            chroma,
            transform: Transform::IDENTITY,
            crop: Crop::NONE,
            opacity: Opacity::OPAQUE,
            mask: None,
            chroma_key: None,
            corner_pin: None,
        };
        layer.validate()?;
        Ok(layer)
    }

    /// Hides everything outside `mask`, in the layer's own space.
    #[must_use]
    pub const fn with_mask(mut self, mask: Option<Mask>) -> Self {
        self.mask = mask;
        self
    }

    /// Makes `key`'s colour transparent in this layer.
    #[must_use]
    pub const fn with_chroma_key(mut self, key: Option<ChromaKey>) -> Self {
        self.chroma_key = key;
        self
    }

    /// Warps this layer's four corners, so a flat source can sit on a surface
    /// that is not parallel to the camera.
    #[must_use]
    pub const fn with_corner_pin(mut self, pin: Option<CornerPin>) -> Self {
        self.corner_pin = pin;
        self
    }

    /// Splits one contiguous NV12 buffer: luma first, then interleaved chroma.
    pub fn from_contiguous(width: u32, height: u32, bytes: &'a [u8]) -> Result<Self, RenderError> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(RenderError::InvalidSourceFrame);
        }
        let luma_length = usize::try_from(
            width
                .checked_mul(height)
                .ok_or(RenderError::InvalidSourceFrame)?,
        )
        .map_err(|_| RenderError::InvalidSourceFrame)?;
        if bytes.len() < luma_length {
            return Err(RenderError::InvalidSourceFrame);
        }
        let (luma, chroma) = bytes.split_at(luma_length);
        Self::new(width, height, luma, chroma)
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub fn with_visual_settings(
        mut self,
        transform: Transform,
        crop: Crop,
        opacity: Opacity,
    ) -> Result<Self, RenderError> {
        if !transform.is_valid() || !crop.is_valid() || !opacity.is_valid() {
            return Err(RenderError::InvalidVideoSettings);
        }
        self.transform = transform;
        self.crop = crop;
        self.opacity = opacity;
        Ok(self)
    }

    fn validate(&self) -> Result<(), RenderError> {
        if !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return Err(RenderError::InvalidSourceFrame);
        }
        let luma_length = (self.width as usize) * (self.height as usize);
        if self.luma.len() != luma_length || self.chroma.len() != luma_length / 2 {
            return Err(RenderError::InvalidSourceFrame);
        }
        Ok(())
    }
}

/// One layer of a composition, whatever the source pixel layout is.
#[derive(Clone, Copy, Debug)]
pub enum CompositorLayer<'a> {
    Rgba(RgbaVideoLayer<'a>),
    Nv12(Nv12VideoLayer<'a>),
    /// A layer whose picture already lives in a GPU texture (a 3D scene
    /// rendered on the same device this frame).
    ///
    /// Same geometry and grade as an RGBA layer, but no `queue.write_texture`:
    /// the texture a `RenderDevice::render_scene3d_frame` returned is bound
    /// where it is. A 3D frame therefore stays on the GPU from scene draw to
    /// the composite target, instead of going GPU → CPU (8.3 MB readback, a
    /// `poll(Wait)` per frame) → GPU (8.3 MB upload) again.
    Texture(TextureVideoLayer<'a>),
    /// A layer with no picture that grades what is under it.
    ///
    /// Unlike the two above it draws nothing: it marks a boundary in the stack.
    /// Everything before it composites into one picture, that picture is graded
    /// by `grade`, and the graded picture becomes the backdrop for everything
    /// after it. `opacity` and `mask` shape the graded result rather than a
    /// source, so a mask on an adjustment layer confines *the grade* to a region
    /// and leaves the rest of the picture as it was.
    Adjustment(AdjustmentLayer<'a>),
}

/// The grade an adjustment layer applies to the picture beneath it.
#[derive(Clone, Copy, Debug)]
pub struct AdjustmentLayer<'a> {
    pub effects: &'a [EffectReference],
    pub bypassed: u32,
    pub grade: GradeControls<'a>,
    /// How much of the graded picture replaces the ungraded one.
    pub opacity: Opacity,
    /// What part of the frame receives the grade.
    ///
    /// An adjustment layer has no source, so a mask here cannot behave like a
    /// clip's mask — hiding the layer's own pixels, of which it has none. It says
    /// where the grade applies instead, which is what a person drawing a shape on
    /// a grade means and what every colour tool's power window does.
    pub mask: Option<Mask>,
    /// The scale a pixel-space effect is measured against, so a blur on an
    /// adjustment layer is the same blur at any canvas size.
    pub scale: RenderScale,
}

impl CompositorLayer<'_> {
    fn validate(self) -> Result<(), RenderError> {
        match self {
            Self::Rgba(layer) => layer.validate(),
            Self::Nv12(layer) => layer.validate(),
            Self::Texture(layer) => layer.validate(),
            // An adjustment layer has no source to validate: its own parameters
            // were checked by the project's rule before the frame was built.
            Self::Adjustment(_) => Ok(()),
        }
    }

    fn settings_uniform(self, size: RenderSize) -> [u8; LAYER_SETTINGS_BYTES] {
        match self {
            // Never drawn: `composite_layers` splits the stack at an adjustment
            // layer and grades the backdrop between the segments, so the draw
            // path below is only ever handed layers with a picture.
            Self::Adjustment(layer) => layer_settings_uniform(
                Transform::IDENTITY,
                Crop::NONE,
                layer.opacity,
                BlendMode::Normal,
                None,
                None,
                None,
                size,
            ),
            Self::Rgba(layer) => layer_settings_uniform(
                layer.transform,
                layer.crop,
                layer.opacity,
                layer.blend,
                layer.mask,
                layer.chroma_key,
                layer.corner_pin,
                size,
            ),
            Self::Texture(layer) => layer_settings_uniform(
                layer.transform,
                layer.crop,
                layer.opacity,
                layer.blend,
                layer.mask,
                layer.chroma_key,
                layer.corner_pin,
                size,
            ),
            // NV12 layers never blend: they are video sources composited with
            // source-over, and the plane path has no backdrop to read. A mask is
            // still a mask, though, so the plane shader applies it too.
            Self::Nv12(layer) => layer_settings_uniform(
                layer.transform,
                layer.crop,
                layer.opacity,
                BlendMode::Normal,
                layer.mask,
                layer.chroma_key,
                layer.corner_pin,
                size,
            ),
        }
    }

    fn source_size(self) -> (u32, u32) {
        match self {
            Self::Rgba(layer) => (layer.width, layer.height),
            Self::Nv12(layer) => (layer.width, layer.height),
            Self::Texture(layer) => (layer.width, layer.height),
            // An adjustment layer uploads nothing, so it has no source size. The
            // draw path refuses it before this is asked; the zero is what makes
            // that refusal the only way to reach the draw path, rather than a
            // texture of no size being created and failing elsewhere.
            Self::Adjustment(_) => (0, 0),
        }
    }
}

/// A compositor target texture kept alive between frames of the same size.
/// Everything a layer uploaded for the draw phase.
///
/// Sources and uniforms are indexed by `Draw`; a blend pass rebuilds its bind
/// group from them because it also binds the backdrop.
struct Uploaded<'a> {
    sources: &'a [SourceTexture],
    uniforms: &'a [wgpu::Buffer],
}

/// One layer queued for the draw phase.
///
/// The bind group is built after every source is uploaded, because a blend pass
/// needs a second group that also binds the backdrop.
struct Draw {
    nv12: bool,
    blend: BlendMode,
    source_index: usize,
    uniform_index: usize,
    scissor: Option<LayerScissor>,
}

/// Clamps a layer's scissor to the frame, or `None` when it covers nothing.
fn clamped_scissor(
    scissor: Option<LayerScissor>,
    size: RenderSize,
) -> Option<(u32, u32, u32, u32)> {
    let (x, y, width, height) = scissor.unwrap_or((0, 0, size.width(), size.height()));
    let x = x.min(size.width());
    let y = y.min(size.height());
    let width = width.min(size.width().saturating_sub(x));
    let height = height.min(size.height().saturating_sub(y));
    if width == 0 || height == 0 {
        return None;
    }
    Some((x, y, width, height))
}

struct TargetTexture {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// One uploaded layer texture, reused while its size, format and key agree.
struct SourceTexture {
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    cache_key: Option<u64>,
    /// Borrowed from a `CompositorLayer::Texture`: a reference to a texture
    /// this device already holds, never returned to the upload pool.
    external: bool,
}

impl SourceTexture {
    fn new(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("or_render.compositor_source"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            width,
            height,
            format,
            texture,
            view,
            cache_key: None,
            external: false,
        }
    }

    /// Wraps a texture that is already on the device (no allocation, no upload).
    fn from_texture(texture: wgpu::Texture) -> Self {
        let width = texture.width();
        let height = texture.height();
        let format = texture.format();
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            width,
            height,
            format,
            texture,
            view,
            cache_key: None,
            external: true,
        }
    }
}

/// Compositor resources reused across frames.
///
/// Entries are checked out, never lent: two concurrent renders get different
/// textures, and the pool only ever holds what those renders returned.
#[derive(Default)]
struct CompositorPool {
    targets: Vec<TargetTexture>,
    sources: Vec<SourceTexture>,
    /// Final textures of GPU-prepared layers, held until the frame has been
    /// composited. Kept separate from `targets` so the compositor's own two-slot
    /// budget (and its lane) stays unchanged while a frame with several processed
    /// layers reuses their pictures instead of allocating 8.3 MB per layer.
    layer_targets: Vec<TargetTexture>,
}

/// One reusable texture for a GPU-processed layer, returned when dropped.
///
/// The pool is bounded: a frame holds at most a handful of processed layers, and
/// dropping the excess keeps RSS bounded at 4K/8K. The texture is already
/// Rgba8Unorm with the usages every pass and the compositor need.
pub struct PreparedLayer {
    target: Option<TargetTexture>,
    pool: std::sync::Arc<Mutex<CompositorPool>>,
}

impl PreparedLayer {
    pub fn texture(&self) -> &wgpu::Texture {
        &self
            .target
            .as_ref()
            .expect("a prepared layer holds its texture until it is dropped")
            .texture
    }

    pub const fn width(&self) -> u32 {
        match &self.target {
            Some(target) => target.width,
            None => 0,
        }
    }

    pub const fn height(&self) -> u32 {
        match &self.target {
            Some(target) => target.height,
            None => 0,
        }
    }
}

impl Drop for PreparedLayer {
    fn drop(&mut self) {
        let Some(target) = self.target.take() else {
            return;
        };
        let mut pool = self
            .pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pool
            .layer_targets
            .first()
            .is_some_and(|held| held.width != target.width || held.height != target.height)
        {
            pool.layer_targets.clear();
        }
        if pool.layer_targets.len() < CompositorPool::MAX_LAYER_TARGETS {
            pool.layer_targets.push(target);
        }
    }
}

/// Curves and LUT textures compiled once per table, bounded so a session that
/// edits many tables keeps only the most recent ones.
#[derive(Default)]
struct GradeTextureCache {
    curves: Vec<(u64, Vec<u8>, wgpu::TextureView)>,
    luts: Vec<(usize, u64, usize, bool, wgpu::TextureView)>,
}

/// Compiled user shaders, keyed by the source they were built from.
///
/// Keyed by the WHOLE source rather than by a shader id, because a pipeline depends on
/// nothing else: two projects holding byte-identical shaders genuinely share one
/// pipeline, and one project editing a shader gets a new one without any invalidation
/// step to forget.
#[derive(Default)]
struct UserShaderPipelineCache {
    entries: Vec<(u64, std::sync::Arc<crate::shader::UserShaderPipeline>)>,
}

impl UserShaderPipelineCache {
    /// Enough for every shader one project may hold.
    const MAX_ENTRIES: usize = crate::MAX_CACHED_USER_SHADERS;
}

/// A stable key for a shader source, so one device compiles it once.
///
/// FNV-1a rather than a cryptographic digest: the key only has to separate the sources
/// one device sees in a session, and a collision would mean two different shaders
/// drawing as each other — which is why the FULL source is compared on a hit as well,
/// not just the key.
fn user_shader_cache_key(source: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in source.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl CompositorPool {
    /// Bounds the memory a stalled or many-layer export can pin.
    const MAX_TARGETS: usize = 2;
    const MAX_SOURCES: usize = 8;
    /// Processed-layer pictures held until compositing: enough for a base, two
    /// overlays and a caption, without letting a long project grow the pool.
    const MAX_LAYER_TARGETS: usize = 4;
}

/// A scissor rectangle in canvas pixels, `(x, y, width, height)`.
type LayerScissor = (u32, u32, u32, u32);

/// One software-decoded RGBA source layer passed to the render graph.
#[derive(Clone, Copy, Debug)]
pub struct RgbaVideoLayer<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
    transform: Transform,
    crop: Crop,
    opacity: Opacity,
    /// How this layer combines with the picture under it. `Normal` keeps the
    /// hardware alpha-blend fast path; every other mode needs the backdrop, so
    /// the compositor takes the two-pass route for that layer.
    blend: BlendMode,
    /// What part of this layer stays visible, or `None` for all of it. The
    /// geometry is in the layer's own space, so it follows the picture through
    /// every transform.
    mask: Option<Mask>,
    /// A colour in this layer that becomes transparent, or `None`.
    chroma_key: Option<ChromaKey>,
    /// Where this layer's four corners go, or `None` for the frame as shot.
    corner_pin: Option<CornerPin>,
    /// Identifies pixels the caller already knows are unchanged since the last
    /// frame, so the compositor can skip re-uploading them (a static title, for
    /// example, is 8 MB of RGBA at 1080p that would otherwise cross the bus
    /// every frame).
    cache_key: Option<u64>,
    /// The part of the canvas this layer can paint, in target pixels.
    ///
    /// A text canvas is mostly transparent, so scissoring the blend to the ink
    /// turns a full-frame blend into one over the glyph rectangle. `None` paints
    /// the whole layer, which is what a video layer needs.
    scissor: Option<LayerScissor>,
}

/// A compositor layer backed by a `wgpu::Texture` (Rgba8Unorm) instead of CPU pixels.
///
/// Everything an `RgbaVideoLayer` carries for placement and grading, minus a
/// pixel slice: the texture is already on the device, in
/// `wgpu::TextureFormat::Rgba8Unorm`, sized `width` × `height`.
#[derive(Clone, Copy)]
pub struct TextureVideoLayer<'a> {
    texture: &'a wgpu::Texture,
    width: u32,
    height: u32,
    transform: Transform,
    crop: Crop,
    opacity: Opacity,
    blend: BlendMode,
    mask: Option<Mask>,
    chroma_key: Option<ChromaKey>,
    corner_pin: Option<CornerPin>,
    scissor: Option<LayerScissor>,
}

impl std::fmt::Debug for TextureVideoLayer<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TextureVideoLayer")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

impl<'a> TextureVideoLayer<'a> {
    pub fn new(texture: &'a wgpu::Texture, width: u32, height: u32) -> Result<Self, RenderError> {
        let layer = Self {
            texture,
            width,
            height,
            transform: Transform::IDENTITY,
            crop: Crop::NONE,
            opacity: Opacity::OPAQUE,
            blend: BlendMode::Normal,
            mask: None,
            chroma_key: None,
            corner_pin: None,
            scissor: None,
        };
        layer.validate()?;
        Ok(layer)
    }

    #[must_use]
    pub const fn with_scissor(mut self, x: u32, y: u32, width: u32, height: u32) -> Self {
        self.scissor = Some((x, y, width, height));
        self
    }

    #[must_use]
    pub const fn with_mask(mut self, mask: Option<Mask>) -> Self {
        self.mask = mask;
        self
    }

    #[must_use]
    pub const fn with_chroma_key(mut self, key: Option<ChromaKey>) -> Self {
        self.chroma_key = key;
        self
    }

    #[must_use]
    pub const fn with_corner_pin(mut self, pin: Option<CornerPin>) -> Self {
        self.corner_pin = pin;
        self
    }

    #[must_use]
    pub const fn with_blend(mut self, blend: BlendMode) -> Self {
        self.blend = blend;
        self
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub fn with_visual_settings(
        mut self,
        transform: Transform,
        crop: Crop,
        opacity: Opacity,
    ) -> Result<Self, RenderError> {
        if !transform.is_valid() || !crop.is_valid() || !opacity.is_valid() {
            return Err(RenderError::InvalidVideoSettings);
        }
        self.transform = transform;
        self.crop = crop;
        self.opacity = opacity;
        Ok(self)
    }

    fn validate(&self) -> Result<(), RenderError> {
        if self.width == 0 || self.height == 0 {
            return Err(RenderError::InvalidSourceFrame);
        }
        if self.texture.width() != self.width
            || self.texture.height() != self.height
            || self.texture.format() != wgpu::TextureFormat::Rgba8Unorm
        {
            return Err(RenderError::InvalidSourceFrame);
        }
        Ok(())
    }
}

/// A typed transition stage applied to one RGBA layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VisualTransition {
    pub kind: TransitionKind,
    /// Visible progress in basis points, from 0 through 10,000.
    pub visibility_basis_points: u16,
    pub entering: bool,
}

/// Applies the closed Phase 8 visual-effect set and transitions to a bounded
/// RGBA frame before it enters the shared compositor.
/// Shapes every pixel through a curve set, master first and then per channel.
///
/// The four curves are sampled once into lookup tables rather than once per
/// pixel: a 256-entry table is 1 KiB and turns three spline evaluations per
/// channel into three array reads. The alpha channel is untouched — a curve is a
/// grade, and a grade that changed opacity would be a second, hidden opacity
/// control.
fn apply_tone_curves(pixels: &mut [u8], curves: &ToneCurves) {
    let master = curves.master.lookup_table();
    let per_channel = [
        curves.red.lookup_table(),
        curves.green.lookup_table(),
        curves.blue.lookup_table(),
    ];
    let master_is_identity = master.iter().enumerate().all(|(i, v)| *v as usize == i);
    let channels_are_identity = per_channel
        .iter()
        .all(|table| table.iter().enumerate().all(|(i, v)| *v as usize == i));
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        for channel in 0..3 {
            let mut value = pixel[channel];
            if !master_is_identity {
                value = master[value as usize];
            }
            if !channels_are_identity {
                value = per_channel[channel][value as usize];
            }
            pixel[channel] = value;
        }
        // A curve may lift colour above alpha, which premultiplied colour cannot
        // represent; the same clamp the effects apply keeps the frame legal.
        let alpha = pixel[3];
        for channel in &mut pixel[..3] {
            *channel = (*channel).min(alpha);
        }
    }
}

/// Applies the three wheels: a zone-weighted offset, added in code values.
///
/// The weight comes from the pixel's own luma before the offset is applied, and
/// the three weights sum to one, so a pixel can never receive more than one
/// wheel's full push. This runs on straight colour rather than premultiplied,
/// because it is an offset rather than an average: a transparent pixel holds no
/// colour to shift, and shifting its RGB would invent colour in a place the alpha
/// says has none.
fn apply_colour_wheels(pixels: &mut [u8], wheels: &ColourWheels) {
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let luma = f32::from(pixel[0]) * 0.2126
            + f32::from(pixel[1]) * 0.7152
            + f32::from(pixel[2]) * 0.0722;
        let offset = wheels.offset_for(luma);
        let alpha = pixel[3];
        for channel in 0..3 {
            let value = f32::from(pixel[channel]) + offset[channel];
            pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
        }
        // Lifting colour above alpha is not a legal premultiplied pixel; the same
        // clamp the effects, curves and table apply keeps the frame legal.
        for channel in &mut pixel[..3] {
            *channel = (*channel).min(alpha);
        }
    }
}

/// Applies a lookup table to every pixel, mixing by intensity.
///
/// The table is sampled in the frame's own 8-bit values scaled to 0..1, which is
/// what a `.cube` describes: its domain is the normalised input. The result mixes
/// back toward the input by `10 000 - amount` basis points, so full intensity is
/// the table exactly and half is halfway — a table's look at half strength, not a
/// different table.
fn apply_lut(pixels: &mut [u8], lut: &Lut, amount_basis_points: u16) {
    let amount = f32::from(amount_basis_points) / 10_000.0;
    let keep = 1.0 - amount;
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        let input = [
            f32::from(pixel[0]) / 255.0,
            f32::from(pixel[1]) / 255.0,
            f32::from(pixel[2]) / 255.0,
        ];
        let mapped = lut.sample(input[0], input[1], input[2]);
        for channel in 0..3 {
            let value = input[channel] * keep + mapped[channel] * amount;
            pixel[channel] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        // A LUT can lift colour above alpha, which premultiplied colour cannot
        // represent; the same clamp the effects and curves apply keeps it legal.
        let alpha = pixel[3];
        for channel in &mut pixel[..3] {
            *channel = (*channel).min(alpha);
        }
    }
}

pub fn process_visual_rgba(
    width: u32,
    height: u32,
    pixels: &[u8],
    effects: &[EffectReference],
    transitions: &[VisualTransition],
) -> Result<Vec<u8>, RenderError> {
    process_visual_rgba_scaled(
        width,
        height,
        pixels,
        effects,
        transitions,
        RenderScale::UNITY,
    )
}

/// Apply effects and transitions to a surface that may be smaller or larger than
/// the composition it belongs to.
///
/// A blur radius is authored in composition pixels, so a surface rendered at a
/// different size has to scale it: the radius is a distance, and a distance that
/// covers 2.5 % of the frame cannot stay a fixed number of pixels when the frame
/// changes size. Measured before this existed: a 4 px radius produced an 8 px
/// ramp at 320 wide and an 8 px ramp at 160 wide — the same pixel count, so twice
/// the softness relative to the picture.
pub fn process_visual_rgba_scaled(
    width: u32,
    height: u32,
    pixels: &[u8],
    effects: &[EffectReference],
    transitions: &[VisualTransition],
    scale: RenderScale,
) -> Result<Vec<u8>, RenderError> {
    process_visual_rgba_bypassed(width, height, pixels, effects, 0, transitions, scale)
}

/// The same processing with a bypass mask: bit `n` set means `effects[n]` is
/// switched off.
///
/// A bypassed effect is skipped rather than removed, so the stack keeps its
/// order and every parameter. The mask is applied here, at the one place that
/// runs the stack, so preview and export cannot disagree about what "off"
/// means.
pub fn process_visual_rgba_bypassed(
    width: u32,
    height: u32,
    pixels: &[u8],
    effects: &[EffectReference],
    bypassed: u32,
    transitions: &[VisualTransition],
    scale: RenderScale,
) -> Result<Vec<u8>, RenderError> {
    process_visual_rgba_graded(
        width,
        height,
        pixels,
        effects,
        bypassed,
        transitions,
        scale,
        None,
    )
}

/// The same processing with tone curves.
///
/// Curves run **after** the effect stack and **before** the transitions, and the
/// order is the contract. After the stack, because the stack's exposure and
/// temperature are grades too and a curve is the last word on the shape; before
/// the transitions, because a transition blends two finished pictures and a
/// curve applied to the blend would be a curve on the join rather than on either
/// side of it. Master runs before the per-channel curves, so correcting a cast
/// cannot undo the shape.
#[allow(clippy::too_many_arguments)]
pub fn process_visual_rgba_graded(
    width: u32,
    height: u32,
    pixels: &[u8],
    effects: &[EffectReference],
    bypassed: u32,
    transitions: &[VisualTransition],
    scale: RenderScale,
    curves: Option<&ToneCurves>,
) -> Result<Vec<u8>, RenderError> {
    process_visual_rgba_fully_graded(
        width,
        height,
        pixels,
        effects,
        bypassed,
        transitions,
        scale,
        GradeControls {
            curves,
            ..GradeControls::default()
        },
    )
}

/// The grade controls that run after the effect stack and before the joins.
///
/// They travel together because their order is one contract, not three
/// independent arguments: wheels, then curves, then the table. Passing them as a
/// struct is what stops a caller from getting the order wrong by passing them in
/// a different sequence, and it keeps the pipeline from growing a positional
/// parameter for every control a colourist asks for next.
#[derive(Clone, Copy, Debug, Default)]
pub struct GradeControls<'a> {
    /// Shadows, midtones and highlights. First, because a wheel is the coarse
    /// correction a colourist makes before shaping anything.
    pub wheels: Option<&'a ColourWheels>,
    /// Master and per-channel curves. Second, because the shape of the transfer
    /// function is decided after the cast is removed.
    pub curves: Option<&'a ToneCurves>,
    /// A lookup table and its intensity. Last, because a table is a finished
    /// look and the thing most likely to be swapped for another.
    pub lut: Option<(&'a Lut, u16)>,
}

impl<'a> GradeControls<'a> {
    /// Whether running them would change any pixel.
    ///
    /// The renderer does not need this, but every caller that decides whether to
    /// skip processing does, and a caller that answers by looking at only one of
    /// the three is the defect this project has now made five times.
    pub fn changes_the_picture(&self) -> bool {
        self.wheels.is_some_and(|wheels| !wheels.is_neutral())
            || self.curves.is_some_and(|curves| !curves.is_identity())
            || self.lut.is_some_and(|(_, amount)| amount > 0)
    }
}

/// Effects whose result for one pixel depends on that pixel alone.
///
/// Named so one list decides both what can be fused and what must not be: an
/// effect that reads a neighbour, a whole-frame average or a random draw is not on
/// this list and keeps its own pass.
const fn is_pointwise(effect: &EffectReference) -> bool {
    matches!(
        effect,
        EffectReference::Brightness { .. }
            | EffectReference::Contrast { .. }
            | EffectReference::Saturation { .. }
            | EffectReference::Exposure { .. }
            | EffectReference::Temperature { .. }
            | EffectReference::Tint { .. }
            | EffectReference::Vibrance { .. }
            | EffectReference::HueRotate { .. }
            | EffectReference::Posterize { .. }
    )
}

/// The scalars one pointwise effect needs for the GPU pass, as three rows of four.
///
/// Every number here is computed with the SAME expression `pointwise_pass` uses,
/// because that is the whole trick: the shader is handed finished coefficients and
/// only adds, multiplies, rounds and clamps. A shader that evaluated `2^stops`
/// itself would answer from a different `powf` than the CPU's and land one code
/// value away on some pixels — measured as 44 differing bytes out of 16 384 for
/// exposure alone.
///
/// `None` means the effect is not pointwise and has no GPU form at all; the
/// caller falls back to the CPU stack rather than approximating a neighbourhood
/// effect as if it were per-pixel.
fn pointwise_rows(effect: &EffectReference) -> Option<[[f32; 4]; 3]> {
    let mut rows = [[0.0_f32; 4]; 3];
    match *effect {
        EffectReference::Brightness { amount_milli } => {
            rows[0] = [f32::from(amount_milli) * (255.0 / 1_000.0), 0.0, 0.0, 0.0];
        }
        EffectReference::Contrast { amount_milli } => {
            rows[0] = [f32::from(amount_milli) / 1_000.0, 0.0, 0.0, 1.0];
        }
        EffectReference::Saturation { amount_milli } => {
            // THOUSANDTHS: kind 2 is an integer gain stage and reads this as `i32`.
            rows[0] = [f32::from(amount_milli), 0.0, 0.0, 2.0];
        }
        EffectReference::Exposure { stops_milli } => {
            rows[0] = [
                2.0_f32.powf(f32::from(stops_milli) / 1_000.0),
                0.0,
                0.0,
                3.0,
            ];
        }
        EffectReference::Temperature { amount_milli } => {
            let amount = f32::from(amount_milli) / 1_000.0;
            rows[0] = [1.0 + amount * 0.25, 1.0 - amount * 0.25, 0.0, 4.0];
        }
        EffectReference::Tint { amount_milli } => {
            let amount = f32::from(amount_milli) / 1_000.0;
            rows[0] = [1.0 - amount * 0.25, 1.0 + amount * 0.125, 0.0, 5.0];
        }
        EffectReference::Vibrance { amount_milli } => {
            // THOUSANDTHS, as kind 2 explains.
            rows[0] = [f32::from(amount_milli), 0.0, 0.0, 6.0];
        }
        EffectReference::Posterize { levels } => {
            let levels = u32::from(levels).max(2);
            rows[0] = [
                255.0 / f32::from(u8::try_from(levels - 1).unwrap_or(255)),
                0.0,
                0.0,
                7.0,
            ];
        }
        EffectReference::HueRotate { degrees_milli } => {
            let angle = degrees_milli as f32 / 1_000.0 * std::f32::consts::PI / 180.0;
            let (sin, cos) = angle.sin_cos();
            let weights = [
                0.213 + cos * 0.787 - sin * 0.213,
                0.715 - cos * 0.715 - sin * 0.715,
                0.072 - cos * 0.072 + sin * 0.928,
                0.213 - cos * 0.213 + sin * 0.143,
                0.715 + cos * 0.285 + sin * 0.140,
                0.072 - cos * 0.072 - sin * 0.283,
                0.213 - cos * 0.213 - sin * 0.787,
                0.715 - cos * 0.715 + sin * 0.715,
                0.072 + cos * 0.928 + sin * 0.072,
            ];
            // 2^16 units, so kind 8 is an INTEGER product. A float 3x3 has the same fusion
            // freedom the gain stage had, and it reached CI as `HueRotate { 60000 }`
            // differing by one code value. Every value is below 2^24, so `f32` carries the
            // scaled weight exactly and both sides round it to the same `i32`.
            let scaled = |value: f32| (value * 65_536.0).round();
            rows[0] = [
                scaled(weights[0]),
                scaled(weights[1]),
                scaled(weights[2]),
                8.0,
            ];
            rows[1] = [
                scaled(weights[3]),
                scaled(weights[4]),
                scaled(weights[5]),
                0.0,
            ];
            rows[2] = [
                scaled(weights[6]),
                scaled(weights[7]),
                scaled(weights[8]),
                0.0,
            ];
        }
        // A bypassed effect keeps its slot but is not drawn, and a non-pointwise
        // effect has no GPU form: either way there is no row to build here.
        _ => return None,
    }
    Some(rows)
}

/// The GPU row form for a per-layer pointwise effect. The nine colour controls
/// share `pointwise_rows`; vignette is position-dependent and therefore needs
/// the frame size and pixel coordinate, so its rows are built here.
fn layer_pointwise_rows(
    effect: &EffectReference,
    width: u32,
    height: u32,
) -> Option<[[f32; 4]; 3]> {
    if let EffectReference::Vignette { amount_milli } = *effect {
        let amount = f32::from(amount_milli) / 4_000.0;
        let centre_x = (width as f32 - 1.0) / 2.0;
        let centre_y = (height as f32 - 1.0) / 2.0;
        let half_diagonal = (centre_x * centre_x + centre_y * centre_y).sqrt();
        return Some([
            [amount, centre_x, centre_y, 9.0],
            [half_diagonal, 0.0, 0.0, 0.0],
            [0.0; 4],
        ]);
    }
    pointwise_rows(effect)
}

/// Appends a run of a clip's or track's effects to a plan. Returns `Ok(false)`
/// when a live effect has no GPU form (the caller must take the CPU path) and
/// `Err` when a live effect's parameters are invalid, matching the CPU pipe.
#[allow(clippy::too_many_arguments)]
fn append_layer_effects<'a>(
    steps: &mut Vec<LayerPlanStep<'a>>,
    effects: &[EffectReference],
    bypassed: u32,
    scale: RenderScale,
    width: u32,
    height: u32,
) -> Result<bool, RenderError> {
    let radius_of = |radius_milli: u32| -> Option<u32> {
        Some(scale.scale_milli(radius_milli).div_ceil(1_000))
    };
    let mut run: Vec<EffectReference> = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        if index < u32::BITS as usize && bypassed & (1 << index) != 0 {
            continue;
        }
        if !effect.is_valid() {
            return Err(RenderError::InvalidVideoSettings);
        }
        if !effect.changes_the_picture() {
            continue;
        }
        if let Some(stage) = RenderDevice::neighbourhood_stage(effect, &radius_of) {
            if !run.is_empty() {
                if run.len() > MAX_GRADE_EFFECTS {
                    return Ok(false);
                }
                steps.push(LayerPlanStep::Pointwise {
                    effects: std::mem::take(&mut run),
                    grade: None,
                });
            }
            if !matches!(stage, NeighbourhoodStage::Nothing) {
                steps.push(LayerPlanStep::Stage(stage));
            }
            continue;
        }
        if layer_pointwise_rows(effect, width, height).is_none() {
            return Ok(false);
        }
        run.push(*effect);
    }
    if !run.is_empty() {
        if run.len() > MAX_GRADE_EFFECTS {
            return Ok(false);
        }
        steps.push(LayerPlanStep::Pointwise {
            effects: run,
            grade: None,
        });
    }
    Ok(true)
}

fn attach_layer_grade<'a>(steps: &mut Vec<LayerPlanStep<'a>>, grade: GradeControls<'a>) {
    if let Some(LayerPlanStep::Pointwise { grade: slot, .. }) = steps.last_mut() {
        *slot = Some(grade);
        return;
    }
    steps.push(LayerPlanStep::Pointwise {
        effects: Vec::new(),
        grade: Some(grade),
    });
}

/// Builds the ordered GPU passes for one layer, or `None` when the stack holds
/// an effect with no GPU form. The order is the CPU contract: clip effects,
/// then wheels/curves/LUT, then transitions, then track effects.
#[allow(clippy::too_many_arguments)]
fn build_layer_plan<'a>(
    width: u32,
    height: u32,
    effects: &[EffectReference],
    bypassed: u32,
    transitions: &[VisualTransition],
    scale: RenderScale,
    grade: GradeControls<'a>,
    track_effects: &[EffectReference],
    track_bypassed: u32,
) -> Result<Option<Vec<LayerPlanStep<'a>>>, RenderError> {
    let mut steps: Vec<LayerPlanStep<'a>> = Vec::new();
    if !append_layer_effects(&mut steps, effects, bypassed, scale, width, height)? {
        return Ok(None);
    }
    if grade.changes_the_picture() {
        attach_layer_grade(&mut steps, grade);
    }
    for transition in transitions {
        if transition.visibility_basis_points > 10_000 {
            return Err(RenderError::InvalidVideoSettings);
        }
        steps.push(LayerPlanStep::Transition(*transition));
    }
    if !append_layer_effects(
        &mut steps,
        track_effects,
        track_bypassed,
        RenderScale::UNITY,
        width,
        height,
    )? {
        return Ok(None);
    }
    Ok(Some(steps))
}

/// How many adjacent adjustment boundaries one device grade can draw, and the
/// effect list that draws them.
///
/// Two boundaries with nothing between them grade the same picture in sequence.
/// Every pointwise effect is a function of ONE pixel, so a run of them is a run of
/// functions of one pixel and composing the functions is exact — the second pass
/// would read nothing the first one wrote to a neighbour, because it does not read
/// neighbours at all. That is why this is byte-identical rather than close, and why
/// it is refused the moment a boundary cannot be drawn that way.
///
/// `None` means "do not fuse": the first boundary is not a per-pixel grade, or the
/// union of the run's effects is longer than the shader can hold. Fusing only ever
/// removes full-frame passes, so refusing is always safe.
///
/// A boundary whose own effect list is empty after identity effects are dropped, or
/// whose mask/opacity/grade controls are not neutral, is not fused with anything:
/// it is a grade with a shape, and two shaped grades are two passes by definition.
fn fused_run(
    layers: &[CompositorLayer<'_>],
    first: usize,
) -> Option<(usize, Vec<EffectReference>, u32)> {
    let CompositorLayer::Adjustment(adjustment) = &layers[first] else {
        return None;
    };
    if !RenderDevice::adjustment_is_pointwise(adjustment) {
        return None;
    }
    let mut effects: Vec<EffectReference> = Vec::new();
    let mut run = 0_usize;
    let mut index = first;
    while let Some(CompositorLayer::Adjustment(adjustment)) = layers.get(index) {
        if !RenderDevice::adjustment_is_pointwise(adjustment) {
            break;
        }
        let live: Vec<EffectReference> = adjustment
            .effects
            .iter()
            .enumerate()
            .filter(|(slot, _)| {
                *slot >= u32::BITS as usize || adjustment.bypassed & (1 << slot) == 0
            })
            .filter(|(_, effect)| effect.changes_the_picture())
            .map(|(_, effect)| *effect)
            .collect();
        if live.is_empty() {
            // A boundary whose own effects all sit at their identity draws the
            // picture it was given. Inside a run it contributes nothing, so it is
            // folded in and counted; on its own it is left to the caller, which
            // draws one pass that changes nothing instead of two that each do.
            if run == 0 {
                return None;
            }
            run += 1;
            index += 1;
            continue;
        }
        if effects.len() + live.len() > MAX_GRADE_EFFECTS {
            break;
        }
        effects.extend(live);
        run += 1;
        index += 1;
    }
    if run < 2 {
        return None;
    }
    Some((run, effects, 0))
}

/// The uniform the grade shader reads: a header, then three rows per effect.
///
/// `None` when any live effect cannot be written as rows, so a caller cannot
/// accidentally hand the shader a stack it would silently under-apply.
fn grade_uniform(effects: &[EffectReference], bypassed: u32) -> Option<Vec<u8>> {
    let live: Vec<&EffectReference> = effects
        .iter()
        .enumerate()
        .filter(|(index, _)| *index >= u32::BITS as usize || bypassed & (1 << index) == 0)
        .map(|(_, effect)| effect)
        .collect();
    if live.len() > MAX_GRADE_EFFECTS {
        return None;
    }
    let mut rows = [[0.0_f32; 4]; MAX_GRADE_EFFECTS * 3];
    let mut count = 0_usize;
    for effect in &live {
        // An effect whose value IS the identity draws the frame it was given, so
        // it is left out of the run for the same reason the CPU fusion leaves it
        // out: running it would be a rewrite that produces the same bytes.
        if !effect.changes_the_picture() {
            continue;
        }
        let effect_rows = pointwise_rows(effect)?;
        rows[count * 3..count * 3 + 3].copy_from_slice(&effect_rows);
        count += 1;
    }
    let mut bytes = Vec::with_capacity(16 + rows.len() * 16);
    for value in [count as f32, 0.0, 0.0, 0.0]
        .iter()
        .chain(rows.iter().flatten())
    {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    Some(bytes)
}
/// One gain stage in integers: `luma + (value - luma) * gain`, exactly.
///
/// `luma` carries SIXTEEN fractional bits and `gain_milli` is the parameter's own
/// thousandths, so every product is exact and the single division rounds with a constant.
///
/// Why integers at all: this expression was written in `f32` and compared byte for byte
/// against the shader. It cannot be. A multiply and an add may be fused, in more than one
/// order, and the software Vulkan adapter this product's lanes run against produces ONE
/// wrong code value out of 16 777 216 — naming `fma` on both sides reduced the count from
/// 3 bytes to 1 and could not remove it, because `fma` on a driver without the instruction
/// is itself two operations. Spelled in integers there is no operation left to fuse.
///
/// The luma is divided to ten fractional bits first, which still resolves every
/// difference a 0..=255 result can hold and keeps the shader's `i32` intermediate from
/// overflowing.
#[must_use]
pub fn gain_stage(luma_65536: i64, value: i64, gain_milli: i64) -> u8 {
    let luma_1024 = luma_65536 / 64;
    let numerator = luma_1024 * 1_000 + (value * 1_024 - luma_1024) * gain_milli;
    let denominator = 1_024_000_i64;
    let rounded = if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        -((-numerator + denominator / 2) / denominator)
    };
    rounded.clamp(0, 255) as u8
}

/// A weighted sum of three code values, in 2^16 units, rounded once.
///
/// The shader's `shade_by` is the same function; a float 3x3 product has the same
/// fusion freedom the gain stage had.
#[must_use]
pub fn shade_by(red: i64, green: i64, blue: i64, wr: i64, wg: i64, wb: i64) -> u8 {
    let total = red * wr + green * wg + blue * wb + 32_768;
    (total >> 16).clamp(0, 255) as u8
}

/// BT.709 luma with sixteen fractional bits.
///
/// The coefficients are 0.2126 / 0.7152 / 0.0722 in 2^16 units and sum to 65 536 exactly,
/// so a neutral grey keeps its luma and white stays white.
#[must_use]
pub fn bt709_luma_65536(red: i64, green: i64, blue: i64) -> i64 {
    (13_933 * red + 46_886 * green + 4_717 * blue).clamp(0, 255 * 65_536)
}

/// One pointwise effect over a slice of pixels.
///
/// The match is OUTSIDE the loop, which is the whole point: measured first as a
/// per-pixel call, a four-effect run took 25 ms a frame against 8 ms for the four
/// separate passes it was supposed to beat, because every pixel re-decided which
/// formula to run. Dispatching once per effect and looping inside is what makes a
/// fused run faster than the sum of its parts.
fn pointwise_pass(pixels: &mut [[u8; 4]], effect: &EffectReference) {
    match *effect {
        EffectReference::Brightness { amount_milli } => {
            let offset = f32::from(amount_milli) * (255.0 / 1_000.0);
            for pixel in pixels.iter_mut() {
                for channel in &mut pixel[..3] {
                    *channel = (f32::from(*channel) + offset).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        EffectReference::Contrast { amount_milli } => {
            let factor = f32::from(amount_milli) / 1_000.0;
            for pixel in pixels.iter_mut() {
                for channel in &mut pixel[..3] {
                    // `mul_add`, never `(v - 128.0) * factor + 128.0`: a device may
                    // contract the latter into one fused multiply-add, and the fused
                    // value differs from this two-rounding form exactly where the result
                    // lands on .5. Measured: `v = 13`, gain 1.1 gives 1.4999972 fused
                    // against 1.5 here, one code value apart after rounding. Naming the
                    // fused operation on BOTH sides makes them equal by construction
                    // rather than by luck — the same standard the device shaders are
                    // held to everywhere else.
                    *channel = (f32::from(*channel) - 128.0)
                        .mul_add(factor, 128.0)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
        EffectReference::Saturation { amount_milli } => {
            for pixel in pixels.iter_mut() {
                let luma = bt709_luma_65536(
                    i64::from(pixel[0]),
                    i64::from(pixel[1]),
                    i64::from(pixel[2]),
                );
                for channel in &mut pixel[..3] {
                    *channel = gain_stage(luma, i64::from(*channel), i64::from(amount_milli));
                }
            }
        }
        EffectReference::Exposure { stops_milli } => {
            let factor = 2.0_f32.powf(f32::from(stops_milli) / 1_000.0);
            for pixel in pixels.iter_mut() {
                for channel in &mut pixel[..3] {
                    *channel = (f32::from(*channel) * factor).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        EffectReference::Temperature { amount_milli } => {
            let amount = f32::from(amount_milli) / 1_000.0;
            let red = 1.0 + amount * 0.25;
            let blue = 1.0 - amount * 0.25;
            for pixel in pixels.iter_mut() {
                pixel[0] = (f32::from(pixel[0]) * red).round().clamp(0.0, 255.0) as u8;
                pixel[2] = (f32::from(pixel[2]) * blue).round().clamp(0.0, 255.0) as u8;
            }
        }
        EffectReference::Tint { amount_milli } => {
            let amount = f32::from(amount_milli) / 1_000.0;
            let green = 1.0 - amount * 0.25;
            let magenta = 1.0 + amount * 0.125;
            for pixel in pixels.iter_mut() {
                pixel[0] = (f32::from(pixel[0]) * magenta).round().clamp(0.0, 255.0) as u8;
                pixel[1] = (f32::from(pixel[1]) * green).round().clamp(0.0, 255.0) as u8;
                pixel[2] = (f32::from(pixel[2]) * magenta).round().clamp(0.0, 255.0) as u8;
            }
        }
        EffectReference::Vibrance { amount_milli } => {
            for pixel in pixels.iter_mut() {
                let peak = i64::from(pixel[0].max(pixel[1]).max(pixel[2]));
                let floor = i64::from(pixel[0].min(pixel[1]).min(pixel[2]));
                let current_milli = if peak > 0 {
                    ((peak - floor) * 1_000) / peak
                } else {
                    0
                };
                let factor_milli =
                    1_000 + (i64::from(amount_milli) * (1_000 - current_milli)) / 1_000;
                let luma = bt709_luma_65536(
                    i64::from(pixel[0]),
                    i64::from(pixel[1]),
                    i64::from(pixel[2]),
                );
                for channel in &mut pixel[..3] {
                    *channel = gain_stage(luma, i64::from(*channel), factor_milli);
                }
            }
        }
        EffectReference::HueRotate { degrees_milli } => {
            let angle = degrees_milli as f32 / 1_000.0 * std::f32::consts::PI / 180.0;
            let (sin, cos) = angle.sin_cos();
            let weights = [
                0.213 + cos * 0.787 - sin * 0.213,
                0.715 - cos * 0.715 - sin * 0.715,
                0.072 - cos * 0.072 + sin * 0.928,
                0.213 - cos * 0.213 + sin * 0.143,
                0.715 + cos * 0.285 + sin * 0.140,
                0.072 - cos * 0.072 - sin * 0.283,
                0.213 - cos * 0.213 - sin * 0.787,
                0.715 - cos * 0.715 + sin * 0.715,
                0.072 + cos * 0.928 + sin * 0.072,
            ];
            for pixel in pixels.iter_mut() {
                let rgb = [
                    f32::from(pixel[0]),
                    f32::from(pixel[1]),
                    f32::from(pixel[2]),
                ];
                let (red, green, blue) = (
                    i64::from(pixel[0]),
                    i64::from(pixel[1]),
                    i64::from(pixel[2]),
                );
                let _ = rgb;
                for (channel, row) in pixel[..3].iter_mut().zip(weights.as_chunks::<3>().0) {
                    *channel = shade_by(
                        red,
                        green,
                        blue,
                        (row[0] * 65_536.0).round() as i64,
                        (row[1] * 65_536.0).round() as i64,
                        (row[2] * 65_536.0).round() as i64,
                    );
                }
            }
        }
        EffectReference::Posterize { levels } => {
            let levels = u32::from(levels).max(2);
            let step = 255.0 / f32::from(u8::try_from(levels - 1).unwrap_or(255));
            for pixel in pixels.iter_mut() {
                for channel in &mut pixel[..3] {
                    *channel = ((f32::from(*channel) / step).round() * step)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
        _ => {}
    }
}

/// Pixels handled between two effects of a fused run.
///
/// A tile fits in cache, so each effect's tight loop still reads and writes memory
/// that is already there, and the buffer is walked once instead of once per effect.
const POINTWISE_TILE_PIXELS: usize = 256;

/// Grade entries the GPU pass can hold in one uniform: three rows of four floats
/// each, and 48 rows total.
///
/// The uniform is 16 bytes of header plus 48 rows of 16, which is 784 bytes — far
/// inside the 64 KiB a uniform buffer is guaranteed. `MAX_CLIP_EFFECTS` is 16, but
/// a clip stack and its track stack are two separate calls, and this bound leaves
/// room for both to grow without the shader's array silently truncating.
const MAX_GRADE_EFFECTS: usize = 16;

/// How many steps one adjustment boundary may cost before the host takes it.
///
/// Each step but the last needs its own pooled target, so the bound is also the
/// number of full-size pictures a boundary can hold at once: eight at 1080p is
/// 66 MB, which is the same order as the compositor's in-flight ceiling and is
/// what a stack of two neighbourhood effects and their runs actually needs (six).
/// A deeper stack is not refused an EFFECT, only the device route.
const MAX_PLAN_STEPS: usize = 8;

/// How many device PASSES one adjustment boundary may cost before the host takes it.
///
/// Twelve covers the shape a real grade takes — a run, two four-pass stages and a
/// run, which is ten — and refuses a stack of four neighbourhood effects, whose
/// sixteen passes over one picture would cost more than the host route it replaces.
const MAX_PLAN_PASSES: usize = 12;

/// How many compiled user shaders one device keeps.
///
/// Sixteen is the number a project may hold, and the cache is keyed by source rather
/// than by project, so one device typically holds fewer. The bound exists because a
/// session may open several projects; an eviction costs one recompile.
pub const MAX_CACHED_USER_SHADERS: usize = 16;

/// A run of pointwise effects applied while the buffer is in cache.
///
/// Measured at 1920x1080 on this host: each pointwise effect cost about 2 ms of its
/// own, so a four-effect grade spent 27 ms a frame rewriting the same buffer four
/// times. Tiling brings that to one walk of the buffer per tile, and the arithmetic
/// is the same arithmetic — `pointwise_pass` is the only copy of it.
fn apply_pointwise_run(output: &mut [u8], width: usize, run: &[&EffectReference]) {
    if run.is_empty() {
        return;
    }
    // A run is per-pixel by definition — that is what makes it fusable — so the
    // rows are independent and the run bands exactly as every other per-pixel pass
    // here does. Measured at 1920x1080 on the Debian host, a five-effect run went
    // from 61.11 ms serial to 8.76 ms banded; one effect alone went 15.35 → 3.59.
    let rows = output.len() / (width * 4).max(1);
    let bands = band_override(blur_band_count(width, rows, true));
    let stride = width * 4;
    if bands <= 1 || stride == 0 || rows <= 1 {
        for tile in output
            .as_chunks_mut::<4>()
            .0
            .chunks_mut(POINTWISE_TILE_PIXELS)
        {
            for effect in run {
                pointwise_pass(tile, effect);
            }
        }
        return;
    }
    let rows_per_band = rows.div_ceil(bands).max(1);
    std::thread::scope(|scope| {
        for band in output.chunks_mut(rows_per_band * stride) {
            scope.spawn(move || {
                for tile in band
                    .as_chunks_mut::<4>()
                    .0
                    .chunks_mut(POINTWISE_TILE_PIXELS)
                {
                    for effect in run {
                        pointwise_pass(tile, effect);
                    }
                }
            });
        }
    });
}

/// The same processing with tone curves, wheels and a lookup table.
///
/// The order is wheels, then curves, then the table, then the transitions, and it
/// is the contract. The grade runs after the effect stack because the stack's
/// exposure and temperature are grades too and these controls are the last word;
/// before the transitions because a transition blends two finished pictures and a
/// grade applied to the blend would be a grade on the join rather than on either
/// side of it. A table sits after the curves because a table is normally the
/// finished look, and a curve after it would be shaping somebody else's grade.
/// How many samples a whip pan smears across its trail.
///
/// Eight is the shipped count, kept because the trail's appearance was judged with
/// it. What changed is only WHERE the weights are computed: they are properties of
/// the transition and the frame width, so a per-pixel loop has no business calling
/// `exp` for them.
const WHIP_SAMPLES: usize = 8;

/// The weight one whip-pan sample carries, falling off exponentially down the trail.
///
/// A function rather than a literal array so the contract lane can assert the
/// sequence the renderer uses — eight weights that strictly decrease and sum to a
/// finite positive number — instead of a copy of the numbers.
fn whip_weight(sample: usize) -> f32 {
    (-(sample as f32) / 2.0).exp()
}

/// The code the transition shader switches on, in the enum's own order.
const fn transition_kind_code(kind: TransitionKind) -> u32 {
    match kind {
        TransitionKind::CrossDissolve => 0,
        TransitionKind::FadeThroughBlack => 1,
        TransitionKind::Wipe => 2,
        TransitionKind::FadeThroughWhite => 3,
        TransitionKind::WipeDiagonal => 4,
        TransitionKind::IrisCircle => 5,
        TransitionKind::BarnDoor => 6,
        TransitionKind::WipeRadial => 7,
        TransitionKind::PushLeft => 8,
        TransitionKind::Glitch => 9,
        TransitionKind::WhipPan => 10,
        TransitionKind::LightLeak => 11,
        TransitionKind::FilmBurn => 12,
        TransitionKind::Morph => 13,
    }
}

/// Packs one transition's uniform. The whip-pan offsets and weights are derived
/// here with the same expressions the CPU uses, so the shader never has to ask
/// its own `exp` implementation for them.
/// Per-row pixel displacement for the glitch transition, computed on the host
/// with the CPU's own `f32` arithmetic so the shader's `sin` cannot make a row
/// land on a different column.
fn glitch_shifts(transition: &VisualTransition, width: u32, height: u32) -> Option<Vec<i32>> {
    if !matches!(transition.kind, TransitionKind::Glitch) {
        return None;
    }
    let progress = f32::from(transition.visibility_basis_points) / 10_000.0;
    let mut shifts = Vec::with_capacity(height as usize);
    for row in 0..height {
        let wobble = ((row as f32 * 12.9898 + progress * 78.233).sin() * 4_371.0).fract();
        let shift = (wobble * 6.0 * (1.0 - progress) * width as f32) as isize;
        shifts.push(shift as i32);
    }
    Some(shifts)
}

fn transition_uniform(transition: &VisualTransition, width: u32, height: u32) -> Vec<u8> {
    let progress = f32::from(transition.visibility_basis_points) / 10_000.0;
    let mut whip = [0.0_f32; 16];
    if matches!(transition.kind, TransitionKind::WhipPan) {
        let travel = (1.0 - progress) * width as f32;
        let trail = (1.0 - progress) * (width as f32 * 0.18);
        let _ = travel;
        for sample in 0..WHIP_SAMPLES {
            whip[sample] = trail * (sample as f32 / (WHIP_SAMPLES - 1) as f32);
            whip[8 + sample] = whip_weight(sample);
        }
    }
    let values = [
        width as f32,
        height as f32,
        progress,
        if transition.entering { 1.0 } else { 0.0 },
        transition_kind_code(transition.kind) as f32,
        0.0,
        0.0,
        0.0,
        whip[0],
        whip[1],
        whip[2],
        whip[3],
        whip[4],
        whip[5],
        whip[6],
        whip[7],
        whip[8],
        whip[9],
        whip[10],
        whip[11],
        whip[12],
        whip[13],
        whip[14],
        whip[15],
    ];
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

#[allow(clippy::too_many_arguments)]
pub fn process_visual_rgba_fully_graded(
    width: u32,
    height: u32,
    pixels: &[u8],
    effects: &[EffectReference],
    bypassed: u32,
    transitions: &[VisualTransition],
    scale: RenderScale,
    grade: GradeControls<'_>,
) -> Result<Vec<u8>, RenderError> {
    let length = rgba_length(width, height)?;
    if pixels.len() != length {
        return Err(RenderError::InvalidSourceFrame);
    }
    let mut output = allocate_rgba(length)?;
    output.copy_from_slice(pixels);
    let mut scratch = None;
    // A glow needs a picture of its own as well as the shared scratch: it has to
    // hold the isolated bright part while the spread is built from it.
    let mut glow_scratch: Vec<u8> = Vec::new();
    // A bypassed entry keeps its slot and its parameters and is simply not drawn,
    // which is what makes a before/after comparison reversible. `live` is the stack
    // that will actually be drawn, in order, so the fused pass sees the same
    // sequence the per-effect passes would.
    let live: Vec<(usize, &EffectReference)> = effects
        .iter()
        .enumerate()
        .filter(|(index, _)| *index >= u32::BITS as usize || bypassed & (1 << index) == 0)
        .collect();
    // Which effects a fused run has already drawn. A pointwise effect alone in the
    // stack is left to its own pass — fusing one effect costs a second traversal and
    // saves nothing — but two or more are read and written once between them.
    let mut fused = vec![false; effects.len()];
    let mut cursor = 0;
    while cursor < live.len() {
        if !is_pointwise(live[cursor].1) {
            cursor += 1;
            continue;
        }
        let mut end = cursor;
        while end < live.len() && is_pointwise(live[end].1) {
            end += 1;
        }
        if end - cursor > 1 {
            let mut run = Vec::with_capacity(end - cursor);
            for (index, effect) in &live[cursor..end] {
                // One place decides whether an effect can be drawn: the effect's own
                // parameter schema.
                if !effect.is_valid() {
                    return Err(RenderError::InvalidVideoSettings);
                }
                fused[*index] = true;
                // A neutral value draws the frame it was given, so it is not part of
                // the run at all: fusing it would rewrite every pixel to the same
                // byte.
                if effect.changes_the_picture() {
                    run.push(*effect);
                }
            }
            apply_pointwise_run(&mut output, width as usize, &run);
        }
        cursor = end;
    }
    for (index, effect) in effects.iter().enumerate() {
        // A bypassed entry keeps its slot and its parameters and is simply not
        // drawn, which is what makes a before/after comparison reversible. It is
        // absent from `live`, so it was never part of a fused run either.
        if index < u32::BITS as usize && bypassed & (1 << index) != 0 {
            continue;
        }
        if fused[index] {
            continue;
        }
        // VALIDATE BEFORE DECIDING SOMETHING IS A NO-OP. An out-of-range value is
        // refused whether or not it would have drawn anything: silently skipping it
        // would report a frame as drawn that the project's own rules reject, and a
        // caller could no longer tell "the value was ignored" from "the value was
        // wrong".
        let valid = effect.is_valid();
        if !valid {
            return Err(RenderError::InvalidVideoSettings);
        }
        // An effect whose value IS the identity draws the frame it was given. The
        // rule lives on the effect, so the catalogue and the renderer cannot
        // disagree about which values mean "do nothing" — and a neutral grade must
        // not cost a rewrite of every pixel, which measured 13.2 ms a frame for a
        // stack of eight untouched sliders against 0.15 ms for no stack at all.
        if !effect.changes_the_picture() {
            continue;
        }
        // A pointwise effect is drawn by `pointwise_pixel`, whether it is alone in
        // the stack or was fused with peers: one implementation of a grade is what
        // stops "alone" and "beside a peer" from being different pictures.
        if is_pointwise(effect) {
            // One effect alone takes the same banded run a fused stack takes: the
            // run bands across rows, and two call sites would be two chances for
            // "alone" and "beside a peer" to be different pictures. Measured at
            // 1920x1080, one brightness alone went 14.54 ms serial to 3.59 banded.
            apply_pointwise_run(&mut output, width as usize, &[effect]);
            continue;
        }
        match *effect {
            // Drawn above, before this match, by the one implementation of a
            // pointwise grade.
            EffectReference::Brightness { .. }
            | EffectReference::Contrast { .. }
            | EffectReference::Saturation { .. }
            | EffectReference::Exposure { .. }
            | EffectReference::Temperature { .. }
            | EffectReference::Tint { .. }
            | EffectReference::Vibrance { .. }
            | EffectReference::HueRotate { .. }
            | EffectReference::Posterize { .. } => {}
            EffectReference::MotionBlur {
                distance_milli,
                angle_milli_degrees,
            } => {
                // The streak is authored against the composition, so it is scaled
                // into this surface's pixels exactly like a blur radius.
                let streak = scale
                    .scale_milli(distance_milli)
                    .div_ceil(1_000)
                    .min(MAX_STREAK_PIXELS);
                if streak != 0 {
                    if scratch.is_none() {
                        scratch = Some(allocate_rgba(length)?);
                    }
                    let scratch = scratch.as_mut().expect("streak scratch was initialized");
                    // The same argument as the blur, for the same reason: an
                    // average taken over straight-alpha colour drags every
                    // transparent neighbour in, so the streak would darken the
                    // picture it is supposed to smear.
                    premultiply_banded(&mut output, width as usize, height as usize);
                    streak_line(
                        &output,
                        scratch,
                        width as usize,
                        height as usize,
                        streak,
                        angle_milli_degrees,
                    )?;
                    std::mem::swap(&mut output, scratch);
                    un_premultiply_banded(&mut output, width as usize, height as usize);
                }
            }
            EffectReference::SpinBlur {
                sweep_milli_degrees,
            } => {
                if sweep_milli_degrees != 0 {
                    if scratch.is_none() {
                        scratch = Some(allocate_rgba(length)?);
                    }
                    let scratch = scratch.as_mut().expect("spin scratch was initialized");
                    // Premultiplied for the same reason the streak is: an average
                    // over straight-alpha colour pulls every transparent neighbour
                    // in and darkens the smear.
                    premultiply_banded(&mut output, width as usize, height as usize);
                    spin_line(
                        &output,
                        scratch,
                        width as usize,
                        height as usize,
                        sweep_milli_degrees,
                    )?;
                    std::mem::swap(&mut output, scratch);
                    un_premultiply_banded(&mut output, width as usize, height as usize);
                }
            }
            EffectReference::ZoomBlur {
                amount_basis_points,
            } => {
                if amount_basis_points != 0 {
                    if scratch.is_none() {
                        scratch = Some(allocate_rgba(length)?);
                    }
                    let scratch = scratch.as_mut().expect("zoom scratch was initialized");
                    premultiply_banded(&mut output, width as usize, height as usize);
                    zoom_line(
                        &output,
                        scratch,
                        width as usize,
                        height as usize,
                        amount_basis_points,
                    )?;
                    std::mem::swap(&mut output, scratch);
                    un_premultiply_banded(&mut output, width as usize, height as usize);
                }
            }
            EffectReference::ShadowHighlight {
                lift_basis_points,
                recover_basis_points,
            } => {
                if lift_basis_points != 0 || recover_basis_points != 0 {
                    shadow_highlight_pixels(
                        &mut output,
                        width as usize,
                        height as usize,
                        lift_basis_points,
                        recover_basis_points,
                    );
                }
            }
            // Local contrast, which is what "clarity" means and what no other control
            // here does: global contrast pivots the whole picture around mid grey,
            // sharpening works at one pixel and produces halos, and shadow/highlight
            // moves a value by where it SITS rather than by what surrounds it.
            //
            // The local average is taken at a large radius — structure, not edges — and
            // only the difference between the pixel and that average is amplified. A
            // soft gradient therefore stays put while a texture gains separation, which
            // is the behaviour the name promises.
            EffectReference::Clarity {
                amount_basis_points,
                radius_milli,
            } => {
                let radius = usize::try_from(scale.scale_milli(radius_milli).div_ceil(1_000))
                    .map_err(|_| RenderError::InvalidVideoSettings)?;
                if radius != 0 && amount_basis_points != 0 {
                    clarity_pixels(
                        &mut output,
                        &mut scratch,
                        width,
                        height,
                        radius,
                        amount_basis_points,
                    )?;
                }
            }
            EffectReference::Glow {
                radius_milli,
                amount_basis_points,
            } => {
                let radius = usize::try_from(scale.scale_milli(radius_milli).div_ceil(1_000))
                    .map_err(|_| RenderError::InvalidVideoSettings)?;
                if radius != 0 && amount_basis_points != 0 {
                    if glow_scratch.len() < length {
                        glow_scratch.resize(length, 0);
                    }
                    glow_pixels(
                        &mut output,
                        width as usize,
                        height as usize,
                        radius,
                        amount_basis_points,
                        &mut glow_scratch,
                    )?;
                }
            }
            EffectReference::Grain {
                amount_basis_points,
                size_hundredths,
            } => {
                grain_pixels(
                    &mut output,
                    width as usize,
                    height as usize,
                    amount_basis_points,
                    size_hundredths,
                );
            }
            EffectReference::GaussianBlur { radius_milli } => {
                // The radius is authored against the composition, so it is scaled
                // into this surface's pixels before it becomes a kernel size.
                let radius = usize::try_from(scale.scale_milli(radius_milli).div_ceil(1_000))
                    .map_err(|_| RenderError::InvalidVideoSettings)?;
                if radius != 0 {
                    if scratch.is_none() {
                        scratch = Some(allocate_rgba(length)?);
                    }
                    let scratch = scratch.as_mut().expect("blur scratch was initialized");
                    // A blur is an average, and averaging straight-alpha colour is
                    // the wrong average: a transparent pixel carries RGB 0, so every
                    // empty pixel inside the kernel drags the result toward black. A
                    // white glyph blurred by 8 px kept only 56 % of its luminance over
                    // black and its peak fell from 255 to 190, which is a dimming, not
                    // a blur. Compositing defines the correct average as the one taken
                    // over premultiplied colour and alpha, so the two separable passes
                    // run on premultiplied pixels and the result is divided back out
                    // once. Averaging straight RBG and then scaling by the averaged
                    // alpha is not the same thing: an opaque red next to transparent
                    // black would read as (128, 0, 0) instead of red at half alpha.
                    premultiply_banded(&mut output, width as usize, height as usize);
                    box_blur_axis(
                        &output,
                        scratch,
                        width as usize,
                        height as usize,
                        radius,
                        true,
                    )?;
                    box_blur_axis(
                        scratch,
                        &mut output,
                        width as usize,
                        height as usize,
                        radius,
                        false,
                    )?;
                    un_premultiply_banded(&mut output, width as usize, height as usize);
                }
            }
            // A photographic stop is a multiplier, not an offset: doubling the
            // light and then re-encoding is what +1 EV means, and it treats
            // shadows and highlights the same way a camera does.
            // White balance in two axes, which is how every camera and grader
            // presents it: temperature trades blue for amber, tint trades green
            // for magenta. Positive temperature warms, positive tint goes
            // magenta — the directions a slider is labelled with.
            // Vibrance weights the saturation change by how saturated a pixel
            // already is, so muted colours move more than an already-vivid one.
            // Saturation scaled every colour equally, which is why a shirt could
            // saturate while skin went orange.
            // Hue rotation around the luma axis: the same picture rotated in the
            // colour wheel, so a colour cast can be moved without changing how
            // bright anything is.
            // Quantisation to a fixed number of levels per channel. The step is
            // chosen so the lowest and highest levels land on 0 and 255: a naive
            // `value / step * step` never reaches 255 and crushes the top level.
            // Pixelation: every block of the picture becomes one flat colour, the
            // average of what it covered. The average rather than a corner sample
            // because a corner sample makes a block's colour depend on the grid's
            // phase, so a subject moving one pixel to the left repaints every
            // block; the average moves continuously. Alpha is averaged with the
            // colour because a matte pass has to pixelate its matte too.
            EffectReference::Pixelate { size_milli } => {
                let block = (f64::from(size_milli) / 1_000.0).round().max(1.0) as usize;
                if block > 1 && (block <= width as usize || block <= height as usize) {
                    let width_usize = width as usize;
                    for block_y in (0..height as usize).step_by(block) {
                        let rows = block.min(height as usize - block_y);
                        for block_x in (0..width_usize).step_by(block) {
                            let columns = block.min(width_usize - block_x);
                            let count = (rows * columns) as u32;
                            let mut total = [0u32; 4];
                            for row in block_y..block_y + rows {
                                let start = (row * width_usize + block_x) * 4;
                                for pixel in output[start..start + columns * 4].as_chunks::<4>().0 {
                                    for (channel, sum) in pixel.iter().zip(total.iter_mut()) {
                                        *sum += u32::from(*channel);
                                    }
                                }
                            }
                            let flat = [
                                (total[0] / count) as u8,
                                (total[1] / count) as u8,
                                (total[2] / count) as u8,
                                (total[3] / count) as u8,
                            ];
                            for row in block_y..block_y + rows {
                                let start = (row * width_usize + block_x) * 4;
                                for pixel in
                                    output[start..start + columns * 4].as_chunks_mut::<4>().0
                                {
                                    pixel.copy_from_slice(&flat);
                                }
                            }
                        }
                    }
                }
            }
            // A row-displacement glitch: horizontal bands of the picture are
            // pushed sideways, each band by its own amount. The displacement is a
            // function of the band's INDEX and nothing else — not of the clock, not
            // of the frame number. A glitch that moved with time would be a second
            // input the project file does not record, so a preview and an export of
            // the same moment would disagree, and a still export would freeze a
            // look the timeline claimed was moving.
            EffectReference::Glitch {
                distance_milli,
                band_milli,
            } => {
                let distance = usize::try_from(scale.scale_milli(distance_milli).div_ceil(1_000))
                    .map_err(|_| RenderError::InvalidVideoSettings)?;
                // The band is authored as a fraction of the picture height, so a
                // band is the same share of the frame at any resolution.
                let band = ((f64::from(band_milli) / 1_000.0) * f64::from(height))
                    .round()
                    .max(1.0) as usize;
                if distance != 0 && band != 0 && width != 0 && height != 0 {
                    let mut source = allocate_rgba(length)?;
                    source.copy_from_slice(&output);
                    glitch_rows(
                        &mut output,
                        &source,
                        width as usize,
                        height as usize,
                        distance,
                        band,
                    );
                }
            }
            // Edges by Sobel gradient: the magnitude of the two-axis derivative,
            // drawn as brightness over black. A pair of axis differences would draw
            // a vertical edge twice as hard as a diagonal one, which is the visible
            // defect of the cheaper gradient.
            EffectReference::EdgeDetect {
                amount_basis_points,
            } => {
                if amount_basis_points != 0 && width != 0 && height != 0 {
                    let mut source = allocate_rgba(length)?;
                    source.copy_from_slice(&output);
                    edge_pixels(
                        &mut output,
                        &source,
                        width as usize,
                        height as usize,
                        amount_basis_points,
                        false,
                    );
                }
            }
            // A sketch is the same gradient read the other way round: the edges
            // become dark lines on light paper instead of light lines on black, and
            // a faint wash of the picture stays underneath so the drawing reads as
            // this subject rather than as its outline.
            EffectReference::Sketch {
                amount_basis_points,
            } => {
                if amount_basis_points != 0 && width != 0 && height != 0 {
                    let mut source = allocate_rgba(length)?;
                    source.copy_from_slice(&output);
                    edge_pixels(
                        &mut output,
                        &source,
                        width as usize,
                        height as usize,
                        amount_basis_points,
                        true,
                    );
                }
            }
            // Two faults that belong to one look. The chroma error is a horizontal
            // offset between the colour channels and the green they sit on, which is
            // what a tape's narrower colour bandwidth does to every vertical edge;
            // the scanlines are the alternating darkening of the field structure. A
            // picture with the chroma error but no scanlines reads as a compositing
            // mistake, and scanlines without the chroma error read as a filter, so
            // they travel as one effect with two amounts rather than as two effects
            // a user is expected to stack in the right order.
            EffectReference::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => {
                let chroma = usize::try_from(scale.scale_milli(chroma_shift_milli).div_ceil(1_000))
                    .map_err(|_| RenderError::InvalidVideoSettings)?;
                if (chroma != 0 || scanline_basis_points != 0) && width != 0 && height != 0 {
                    let mut source = allocate_rgba(length)?;
                    source.copy_from_slice(&output);
                    vhs_pixels(
                        &mut output,
                        &source,
                        width as usize,
                        height as usize,
                        chroma,
                        scanline_basis_points,
                    );
                }
            }
            // Vignette darkens by normalised distance from the centre, squared so
            // the middle of the frame stays untouched and only the corners fall
            // away. Distances are measured against the half-diagonal, so a corner
            // is exactly 1.0 whatever the aspect ratio is.
            EffectReference::Vignette { amount_milli } => {
                if amount_milli > 0 {
                    let amount = f32::from(amount_milli) / 4_000.0;
                    let centre_x = (width as f32 - 1.0) / 2.0;
                    let centre_y = (height as f32 - 1.0) / 2.0;
                    let half_diagonal = (centre_x * centre_x + centre_y * centre_y).sqrt();
                    for row in 0..height as usize {
                        for column in 0..width as usize {
                            let dx = column as f32 - centre_x;
                            let dy = row as f32 - centre_y;
                            let distance = (dx * dx + dy * dy).sqrt() / half_diagonal;
                            let darkening = 1.0 - amount * distance * distance;
                            let offset = (row * width as usize + column) * 4;
                            for channel in &mut output[offset..offset + 3] {
                                *channel =
                                    (f32::from(*channel) * darkening).round().clamp(0.0, 255.0)
                                        as u8;
                            }
                        }
                    }
                }
            }
            // Unsharp mask: the picture plus `amount` times what a blur removed.
            // It runs on premultiplied pixels for the same reason the blur does —
            // otherwise transparent pixels drag the high-pass toward black and
            // every glyph edge gets a dark halo.
            EffectReference::Sharpen {
                amount_milli,
                radius_milli,
            } => {
                let radius = usize::try_from(scale.scale_milli(radius_milli).div_ceil(1_000))
                    .map_err(|_| RenderError::InvalidVideoSettings)?;
                if radius != 0 && amount_milli > 0 {
                    let amount = f32::from(amount_milli) / 1_000.0;
                    // The mask needs the original and the blurred picture at the
                    // same time, so the original is kept aside and the blur is
                    // built in the working buffer.
                    let mut original = allocate_rgba(length)?;
                    original.copy_from_slice(&output);
                    premultiply_banded(&mut original, width as usize, height as usize);
                    if scratch.is_none() {
                        scratch = Some(allocate_rgba(length)?);
                    }
                    let scratch = scratch.as_mut().expect("sharpen scratch was initialized");
                    output.copy_from_slice(&original);
                    box_blur_axis(
                        &output,
                        scratch,
                        width as usize,
                        height as usize,
                        radius,
                        true,
                    )?;
                    box_blur_axis(
                        scratch,
                        &mut output,
                        width as usize,
                        height as usize,
                        radius,
                        false,
                    )?;
                    for (pixel, sharp) in output
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(original.as_chunks::<4>().0)
                    {
                        for channel in 0..4 {
                            // `mul_add`, so the device's `fma` is the SAME operation.
                            let value = amount.mul_add(
                                f32::from(sharp[channel]) - f32::from(pixel[channel]),
                                f32::from(sharp[channel]),
                            );
                            pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                        }
                        // The mask may push a pixel's colour above its alpha,
                        // which premultiplied colour cannot represent.
                        let alpha = f32::from(pixel[3]);
                        for channel in &mut pixel[..3] {
                            *channel = f32::from(*channel).min(alpha) as u8;
                        }
                    }
                    un_premultiply_banded(&mut output, width as usize, height as usize);
                }
            }
        }
    }
    // Curves sit between the stack and the transitions: the stack's exposure and
    // temperature are grades too, and a curve is the last word on the shape; a
    // transition blends two finished pictures, so a curve applied to the blend
    // would be a curve on the join rather than on either side of it.
    if let Some(wheels) = grade.wheels
        && !wheels.is_neutral()
    {
        apply_colour_wheels(&mut output, wheels);
    }
    if let Some(curves) = grade.curves
        && !curves.is_identity()
    {
        apply_tone_curves(&mut output, curves);
    }
    if let Some((lut, amount)) = grade.lut
        && amount > 0
    {
        apply_lut(&mut output, lut, amount);
    }
    let width = width as usize;
    let height = height as usize;
    for transition in transitions {
        if transition.visibility_basis_points > 10_000 {
            return Err(RenderError::InvalidVideoSettings);
        }
        let progress = f32::from(transition.visibility_basis_points) / 10_000.0;
        match transition.kind {
            TransitionKind::CrossDissolve => {
                let alpha_scale = progress;
                for pixel in output.as_chunks_mut::<4>().0.iter_mut() {
                    pixel[3] = (f32::from(pixel[3]) * alpha_scale).round() as u8;
                }
            }
            // Both fade kinds scale colour and leave alpha alone; the only
            // difference is which colour the picture is dragged toward, so the
            // two share their arithmetic and differ in one channel value.
            TransitionKind::FadeThroughBlack | TransitionKind::FadeThroughWhite => {
                let target = if matches!(transition.kind, TransitionKind::FadeThroughWhite) {
                    255.0
                } else {
                    0.0
                };
                // `visibility` is how much of the picture remains, so the target
                // colour is what the frame reads when visibility is zero. Mixing
                // the other way round would make a fade-to-black clip start black
                // and end normal, which is a fade in.
                //
                // `target * (1 - progress)` is one number per FRAME, not per pixel;
                // it used to be evaluated inside the pixel loop, three times per
                // pixel. Measured at 1920x1080 on the Debian host: 12.643 -> 12.341 ms
                // (2.4 %), because the loop was already auto-vectorised and the hoist
                // only removed three scalar multiplies per pixel.
                //
                // The multiply-and-add stays an ordinary expression on purpose.
                // `mul_add` was measured at 21.78 ms here — it disables the
                // auto-vectorisation of this loop, so a fused rounding that is worth a
                // lane when the device must match the host costs 76 % more when the
                // loop is the whole cost.
                let floor = target * (1.0 - progress);
                for pixel in output.as_chunks_mut::<4>().0.iter_mut() {
                    for channel in &mut pixel[..3] {
                        *channel = (f32::from(*channel) * progress + floor)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            }
            // A linear wipe reveals columns in order, entering from the left and
            // leaving from the left. `visible` is a count of columns, and the
            // whole frame must be visible at progress 1 rather than one column
            // short of it.
            TransitionKind::Wipe => {
                let visible = (progress * width as f32).round() as usize;
                let (start, end) = if transition.entering {
                    (0, visible)
                } else {
                    (width.saturating_sub(visible), width)
                };
                clear_outside_columns(&mut output, width, height, start, end);
            }
            // A diagonal wipe orders the frame by `column + row`, which is the
            // distance along a single diagonal axis: the top-left corner arrives
            // first on an entering wipe and the bottom-right last, so no corner
            // can be revealed by a band of the picture that is not adjacent to it.
            TransitionKind::WipeDiagonal => {
                let span = (width as f32) + (height as f32);
                let cut = progress * span;
                for row in 0..height {
                    for column in 0..width {
                        let along = (column as f32) + (row as f32);
                        // Strict at both ends: at progress 0 nothing is
                        // revealed, and at progress 1 every pixel is, because
                        // `span` covers the furthest corner exactly.
                        let keep = if transition.entering {
                            along < cut
                        } else {
                            along > span - cut
                        };
                        if !keep {
                            output[(row * width + column) * 4 + 3] = 0;
                        }
                    }
                }
            }
            // The iris grows a circle whose radius reaches the corner exactly at
            // progress 1: at that point the whole frame is visible, not a disc
            // inside it. Normalising by the corner distance is what makes the
            // last frame of the transition a complete picture.
            TransitionKind::IrisCircle => {
                let centre_x = (width as f32 - 1.0) / 2.0;
                let centre_y = (height as f32 - 1.0) / 2.0;
                let radius = progress * (centre_x * centre_x + centre_y * centre_y).sqrt();
                let entering = transition.entering;
                for row in 0..height {
                    for column in 0..width {
                        let dx = column as f32 - centre_x;
                        let dy = row as f32 - centre_y;
                        let distance = (dx * dx + dy * dy).sqrt();
                        let inside = distance <= radius;
                        if inside != entering {
                            output[(row * width + column) * 4 + 3] = 0;
                        }
                    }
                }
            }
            // Two doors opening from the centre outward, so `progress` is the
            // half-width of the gap that has opened and the frame is whole at 1.
            TransitionKind::BarnDoor => {
                let half = (progress * width as f32 / 2.0).round() as usize;
                let centre = width / 2;
                let start = centre.saturating_sub(half);
                let end = (centre + half).min(width);
                clear_outside_columns(&mut output, width, height, start, end);
            }
            // A sweep around the centre, measured as an angle. `atan2` is
            // undefined at the exact centre pixel, so it is counted as inside the
            // sweep: one pixel of the frame must never vanish because of where the
            // coordinate origin happens to fall.
            TransitionKind::WipeRadial => {
                let centre_x = (width as f32 - 1.0) / 2.0;
                let centre_y = (height as f32 - 1.0) / 2.0;
                let swept = progress * std::f32::consts::TAU;
                // A sweep is a per-pixel angle, and the two million `atan2` calls it
                // needs are the whole of its cost: measured at 1920x1080, 20.08 ms in
                // one thread against 3.96 ms with sixteen bands. The expression is
                // UNCHANGED on purpose — a precomputed-sine sector test would have
                // been faster still and disagrees with `atan2` at the pixels where the
                // ray passes exactly through a pixel centre, which is a different
                // picture, not a faster one.
                let entering = transition.entering;
                for_each_transition_band(&mut output, width, |band, first| {
                    for local in 0..band.len() / (width * 4) {
                        let row = first + local;
                        let dy = row as f32 - centre_y;
                        for column in 0..width {
                            let dx = column as f32 - centre_x;
                            let mut angle = dy.atan2(dx);
                            if angle < 0.0 {
                                angle += std::f32::consts::TAU;
                            }
                            let keep = if entering {
                                angle < swept
                            } else {
                                angle > std::f32::consts::TAU - swept
                            };
                            if !keep {
                                band[(local * width + column) * 4 + 3] = 0;
                            }
                        }
                    }
                });
            }
            // A push carries the picture in from the right instead of revealing
            // it, so the columns beyond the travelling edge are transparent and
            // the picture itself is offset rather than clipped.
            TransitionKind::PushLeft => {
                let shift = ((1.0 - progress) * width as f32).round() as usize;
                let mut moved = vec![0_u8; output.len()];
                for row in 0..height {
                    for column in 0..width {
                        let source = row * width + column;
                        let target = row * width + column + shift;
                        if target < (row + 1) * width {
                            let from = source * 4;
                            let to = target * 4;
                            moved[to..to + 4].copy_from_slice(&output[from..from + 4]);
                        }
                    }
                }
                output = moved;
            }
            // A deterministic glitch: whole rows slide by an amount derived from
            // the row index and the progress, so the same progress always draws
            // the same frame. A random offset would make preview and export
            // disagree on every render.
            TransitionKind::Glitch => {
                // A row is displaced as a whole and the rows never interact, so the
                // displacement AND the fade that follows it are per band: measured at
                // 1920x1080, 5.77 ms in one thread against 1.31 ms with sixteen.
                let mut moved = vec![0_u8; output.len()];
                let source_frame: &[u8] = &output;
                for_each_transition_band(&mut moved, width, |band, first| {
                    for local in 0..band.len() / (width * 4) {
                        let row = first + local;
                        let wobble =
                            ((row as f32 * 12.9898 + progress * 78.233).sin() * 4_371.0).fract();
                        let shift = (wobble * 6.0 * (1.0 - progress) * width as f32) as isize;
                        for column in 0..width {
                            let target = column as isize + shift;
                            if target >= 0 && (target as usize) < width {
                                let from = (row * width + column) * 4;
                                let to = (local * width + target as usize) * 4;
                                band[to..to + 4].copy_from_slice(&source_frame[from..from + 4]);
                            }
                        }
                        // A glitch displaces rows, which alone would show a full
                        // picture at progress 0. It arrives by fading in over the
                        // displacement, so the transition still starts from nothing.
                        for column in 0..width {
                            let at = (local * width + column) * 4 + 3;
                            band[at] = (f32::from(band[at]) * progress).round() as u8;
                        }
                    }
                });
                output = moved;
            }
            // A whip pan smears the picture along the travel direction instead of
            // translating it. The layer's own pixels are copied with a decaying
            // trail behind the leading edge: at progress 0 nothing has arrived, at
            // progress 1 the picture is whole and the trail has run off the frame.
            //
            // The trail is exponential rather than linear because a linear average
            // reads as a motion blur of a slow pan; a whip is fast, so the near
            // samples dominate and the far ones fade hard. The distance is a
            // fraction of the width, so the look does not change with resolution.
            TransitionKind::WhipPan => {
                let travel = (1.0 - progress) * width as f32;
                // The trail shrinks with the progress as well as the travel, so at
                // progress 1 every sample lands on the pixel itself and the frame is
                // byte-identical to the source. A constant trail left a permanent
                // smear that the transition contract lane caught.
                let trail = (1.0 - progress) * (width as f32 * 0.18);
                // The eight offsets and eight weights depend on the transition and
                // the frame WIDTH, never on the pixel. Building them once per frame
                // is bit-identical to the shipped arithmetic and removes sixteen
                // million `exp` calls from a 1080p frame: 67.36 ms → 37.19 ms, with
                // the frame untouched down to its last byte.
                let mut weights = [0.0_f32; WHIP_SAMPLES];
                let mut offsets = [0.0_f32; WHIP_SAMPLES];
                for sample in 0..WHIP_SAMPLES {
                    weights[sample] = whip_weight(sample);
                    offsets[sample] = trail * (sample as f32 / (WHIP_SAMPLES - 1) as f32);
                }
                // Every row of a whip pan reads its OWN row and writes the same row of
                // `moved`, so the rows are independent and the pass bands: measured at
                // 1920x1080 from one binary, 41.70 ms in one thread against 6.30 ms
                // with sixteen bands, byte-identical because a band touches only its
                // own rows.
                let mut moved = vec![0_u8; output.len()];
                let source_frame: &[u8] = &output;
                for_each_transition_band(&mut moved, width, |band, first| {
                    for local in 0..band.len() / (width * 4) {
                        let row = first + local;
                        for column in 0..width {
                            let basis = column as f32 + travel;
                            let mut accumulated = [0.0_f32; 4];
                            let mut weight_total = 0.0_f32;
                            // Eight samples across the trail: enough for a smooth
                            // smear at any size, bounded so the cost does not grow
                            // with the frame width.
                            for sample in 0..WHIP_SAMPLES {
                                let source_column = basis + offsets[sample];
                                // `floor` rather than `round`: a rounded `width - 0.4`
                                // indexes one past the row and panicked the lane.
                                if source_column < 0.0 || source_column >= width as f32 {
                                    continue;
                                }
                                // Near samples dominate: this is the whip, not a pan.
                                let weight = weights[sample];
                                let from =
                                    (row * width + (source_column as usize).min(width - 1)) * 4;
                                for channel in 0..4 {
                                    accumulated[channel] +=
                                        f32::from(source_frame[from + channel]) * weight;
                                }
                                weight_total += weight;
                            }
                            if weight_total > 0.0 {
                                let to = (local * width + column) * 4;
                                for channel in 0..4 {
                                    band[to + channel] = (accumulated[channel] / weight_total)
                                        .clamp(0.0, 255.0)
                                        as u8;
                                }
                            }
                        }
                    }
                });
                output = moved;
            }
            // A light leak is warm light arriving across the picture, and it is a
            // *colour mix* rather than an addition: a leak at full strength is the
            // leak, and adding to an already-bright frame would clip to white and
            // lose the shape of the light. Mixing also gives the transition the one
            // absolute duty every kind has — at progress 0 the frame is entirely the
            // leak colour, so the clip arrives out of light rather than out of a
            // half-visible smear.
            //
            // The spatial field decides *where* the light is strongest while it is
            // arriving; the `(1.0 - progress)` scale is what empties the frame of it
            // by the end.
            TransitionKind::LightLeak => {
                let warm = [255.0_f32, 186.0, 122.0];
                // Two off-centre sources, so it reads as light through a gap rather
                // than as a vignette: one low-left, one high-right.
                let sources = [(0.16_f32, 0.68_f32), (0.84, 0.34)];
                // The field is a per-pixel distance and every write lands on the pixel
                // it was computed for, so the rows are independent: measured at
                // 1920x1080 from one binary, 17.21 ms in one thread against 3.1 ms
                // with sixteen bands.
                for_each_transition_band(&mut output, width, |band, first| {
                    for local in 0..band.len() / (width * 4) {
                        let row = first + local;
                        for column in 0..width {
                            let horizontal = column as f32 / width.max(1) as f32;
                            let vertical = row as f32 / height.max(1) as f32;
                            let mut field = 0.0_f32;
                            for (source_x, source_y) in sources {
                                let distance = ((horizontal - source_x).powi(2)
                                    + (vertical - source_y).powi(2))
                                .sqrt();
                                field += (1.0 - distance * 1.9).max(0.0);
                            }
                            // `+ 1.0` is what makes progress 0 uniform: every pixel is
                            // at least fully covered whatever its distance from a
                            // source. At progress 0 the amount must be exactly 1
                            // everywhere, which is what makes the frame entirely the
                            // leak colour rather than a partially-lit picture. The
                            // field only shapes how the light *arrives*, by making the
                            // sources give way a little later than the rest of the
                            // frame.
                            let amount = ((1.0 - progress) * (1.0 + field * 0.85))
                                .clamp(0.0, 1.0)
                                .max(if progress <= 0.0 { 1.0 } else { 0.0 });
                            if amount <= 0.0 {
                                continue;
                            }
                            let offset = (local * width + column) * 4;
                            for channel in 0..3 {
                                let existing = f32::from(band[offset + channel]);
                                band[offset + channel] = (existing * (1.0 - amount)
                                    + warm[channel] * amount)
                                    .clamp(0.0, 255.0)
                                    as u8;
                            }
                        }
                    }
                });
            }
            // A film burn eats the frame from one side with a hot advancing edge and
            // leaves scorched, darkened film behind it. Unlike a wipe it keeps alpha
            // opaque: the burned film is still there, it is just burned.
            TransitionKind::FilmBurn => {
                // The front travels left to right as the clip arrives: at progress 0
                // the whole frame is already burned (the clip is not there yet), and
                // by progress 1 the front has passed the right edge and nothing is.
                // Writing it the other way round burned the picture as the clip
                // *arrived*, which the contract lane rejected.
                let edge = (width as f32 * 0.06).max(2.0);
                let front = progress * (width as f32 + edge * 2.0) - edge * 1.5;
                // The burn is a per-pixel function of the column and the row's own
                // wobble, and every write lands on the pixel it was computed for, so
                // the rows are independent.
                for_each_transition_band(&mut output, width, |band, first| {
                    for local in 0..band.len() / (width * 4) {
                        let row = first + local;
                        // A slightly ragged burn line: a perfectly straight scorch
                        // reads as a wipe with a colour, not as film catching.
                        let wobble = ((row as f32 * 0.7).sin() * 0.5 + 0.5) * edge * 0.8;
                        for column in 0..width {
                            let offset = (local * width + column) * 4;
                            let behind = column as f32 - (front - wobble);
                            if behind <= 0.0 {
                                continue;
                            }
                            if behind >= edge {
                                // Fully burned: the emulsion is gone, leaving the dark
                                // warm-neutral base `TransitionArrival` declares for
                                // this kind. Reading the numbers from one place is what
                                // keeps the renderer and the contract lane in step.
                                let base = film_burn_base();
                                for channel in 0..3 {
                                    band[offset + channel] = base[channel] as u8;
                                }
                            } else {
                                // The advancing edge itself is hot and blows out to
                                // white before it carbonises, which is what makes a
                                // burn read as a burn.
                                let heat = 1.0 - behind / edge;
                                let base = film_burn_base();
                                for channel in 0..3 {
                                    let cold = f32::from(band[offset + channel]);
                                    let mixed =
                                        base[channel] + (255.0 - base[channel]) * heat * heat;
                                    // Keep a little of the picture in the edge so the
                                    // burn looks like it is consuming something.
                                    band[offset + channel] =
                                        (mixed * 0.82 + cold * 0.18).clamp(0.0, 255.0) as u8;
                                }
                            }
                        }
                    }
                });
            }
            // A morph displaces the outgoing picture toward the incoming one while
            // both dissolve, so edges travel instead of cross-fading in place.
            //
            // This compositor is handed one composited picture at a time, so it has
            // no motion field to warp either side with. What it can do honestly is a
            // travelling displacement of the whole layer plus the alpha dissolve: the
            // picture is pulled inward and shrunk slightly toward the frame centre as
            // it leaves, which reads as a morph at the scale a transition is seen.
            TransitionKind::Morph => {
                let centre_x = (width as f32 - 1.0) / 2.0;
                let centre_y = (height as f32 - 1.0) / 2.0;
                // At progress 0 the layer has not arrived: it is pulled back and
                // small. At progress 1 it is exactly the source frame.
                let scale = 0.72 + 0.28 * progress;
                // A morph reads anywhere in the source and writes only its own pixel,
                // so the rows are independent: measured at 1920x1080, 9.83 ms in one
                // thread against 2.6 ms with sixteen bands.
                let mut moved = vec![0_u8; output.len()];
                let source_frame: &[u8] = &output;
                for_each_transition_band(&mut moved, width, |band, first| {
                    for local in 0..band.len() / (width * 4) {
                        let row = first + local;
                        for column in 0..width {
                            let source_x = centre_x + (column as f32 - centre_x) / scale;
                            let source_y = centre_y + (row as f32 - centre_y) / scale;
                            if source_x < 0.0
                                || source_y < 0.0
                                || source_x >= width as f32
                                || source_y >= height as f32
                            {
                                continue;
                            }
                            // Round then clamp: `round()` on a value just under the
                            // edge rounds UP to `width`, which is one past the row and
                            // panicked the distinction lane. The bounds test above is
                            // on the float, so it cannot catch that.
                            let source_column = (source_x.round() as usize).min(width - 1);
                            let source_row = (source_y.round() as usize).min(height - 1);
                            let from = (source_row * width + source_column) * 4;
                            let to = (local * width + column) * 4;
                            band[to..to + 4].copy_from_slice(&source_frame[from..from + 4]);
                        }
                    }
                    // The dissolve half: the displacement alone would show a full-sized
                    // picture at progress 0, so alpha carries the arrival. It covers the
                    // band's own pixels and nothing else, so it bands with them.
                    for pixel in band.as_chunks_mut::<4>().0.iter_mut() {
                        pixel[3] = (f32::from(pixel[3]) * progress).round() as u8;
                    }
                });
                output = moved;
            }
        }
    }
    Ok(output)
}

/// Makes every column outside `[start, end)` transparent, leaving the rest.
///
/// The four reveal transitions differ only in what they measure to decide which
/// columns survive, so they share one clearing pass rather than four loops that
/// could drift apart on an off-by-one at the frame edge.
/// The scorched film base a burn leaves behind, as floats for the edge maths.
///
/// Taken from [`TransitionKind::arrival`] rather than written again here: the lane
/// asserts the frame reaches exactly that colour, and two literals would let the
/// renderer and the contract drift apart the way the transition list once did.
fn film_burn_base() -> [f32; 3] {
    match TransitionKind::FilmBurn.arrival() {
        TransitionArrival::TargetColour(red, green, blue) => {
            [f32::from(red), f32::from(green), f32::from(blue)]
        }
        TransitionArrival::AlphaCut => [0.0, 0.0, 0.0],
    }
}

fn clear_outside_columns(output: &mut [u8], width: usize, height: usize, start: usize, end: usize) {
    for row in 0..height {
        for column in 0..width {
            if column < start || column >= end {
                output[(row * width + column) * 4 + 3] = 0;
            }
        }
    }
}

fn rgba_length(width: u32, height: u32) -> Result<usize, RenderError> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|length| width != 0 && height != 0 && *length <= 256 * 1024 * 1024)
        .ok_or(RenderError::InvalidSourceFrame)
}

/// The longest streak the renderer will draw, in pixels.
///
/// The kernel is a line, so its cost grows with the distance rather than with
/// its area. 256 px is four times the authored maximum at 4K, which leaves room
/// for a proxy at half size without letting a malformed value ask for a kernel
/// the size of the frame.
const MAX_STREAK_PIXELS: u32 = 256;

/// Streaks the picture along one line, in place through `destination`.
///
/// Every sample along the line contributes equally, which is what a shutter open
/// for a fixed time does. The pass is a gather rather than a scatter: each output
/// pixel asks its neighbours for their contribution, so a pixel is written once
/// and the result does not depend on the order the kernel is walked. The line is
/// sampled at unit steps along its direction rather than at every pixel its width
/// crosses, because a nearly-horizontal streak would otherwise sample the same
/// pixel many times and a nearly-vertical one would skip rows.
fn streak_line(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    length: u32,
    angle_milli_degrees: i32,
) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Ok(());
    }
    // Normalised direction. The angle is in milli-degrees with the screen's
    // convention: zero points right and positive turns clockwise, so the y term
    // is negated to match the renderer's y-down surface.
    let radians = (angle_milli_degrees as f32) * std::f32::consts::PI / 180_000.0;
    let step_x = radians.cos();
    let step_y = -radians.sin();
    let half = (length as f32) * 0.5;
    let samples = i32::try_from(length.max(1)).map_err(|_| RenderError::InvalidVideoSettings)?;
    for row in 0..height {
        for column in 0..width {
            let mut red = 0_u32;
            let mut green = 0_u32;
            let mut blue = 0_u32;
            let mut alpha = 0_u32;
            let mut taken = 0_u32;
            for index in 0..=samples {
                let offset = (index as f32) / (samples as f32) * length as f32 - half;
                let x = column as f32 + step_x * offset;
                let y = row as f32 + step_y * offset;
                // Nearest neighbour: a streak is a blur, so the extra softness of
                // a bilinear tap would only blur it twice and cost four reads.
                let Some(x) = clamp_coordinate(x, width) else {
                    continue;
                };
                let Some(y) = clamp_coordinate(y, height) else {
                    continue;
                };
                let at = (y * width + x) * 4;
                red += u32::from(source[at]);
                green += u32::from(source[at + 1]);
                blue += u32::from(source[at + 2]);
                alpha += u32::from(source[at + 3]);
                taken += 1;
            }
            let at = (row * width + column) * 4;
            if taken == 0 {
                destination[at..at + 4].copy_from_slice(&source[at..at + 4]);
                continue;
            }
            destination[at] = (red / taken) as u8;
            destination[at + 1] = (green / taken) as u8;
            destination[at + 2] = (blue / taken) as u8;
            destination[at + 3] = (alpha / taken) as u8;
        }
    }
    Ok(())
}

/// Averages each pixel along an arc around the frame centre.
///
/// The kernel a spin leaves, and the reason a spin cannot be a directional
/// streak: the smear direction at a pixel is tangent to that pixel's own radius,
/// so no single angle describes the frame. Samples are taken at equal angles
/// rather than equal arc lengths, which makes the inner samples denser — that is
/// what the geometry does, not an artefact to correct.
fn spin_line(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    sweep_milli_degrees: i32,
) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Ok(());
    }
    let centre_x = (width as f32 - 1.0) * 0.5;
    let centre_y = (height as f32 - 1.0) * 0.5;
    let sweep = (sweep_milli_degrees as f32) * std::f32::consts::PI / 180_000.0;
    // One sample per degree of sweep, bounded so a half turn stays a bounded
    // amount of work rather than 180 individual taps per pixel.
    let samples = (sweep.abs() * 180.0 / std::f32::consts::PI)
        .ceil()
        .clamp(1.0, 64.0);
    let samples = samples as usize;
    for row in 0..height {
        for column in 0..width {
            let dx = column as f32 - centre_x;
            let dy = row as f32 - centre_y;
            let mut red = 0_u32;
            let mut green = 0_u32;
            let mut blue = 0_u32;
            let mut alpha = 0_u32;
            let mut taken = 0_u32;
            for index in 0..samples {
                let fraction = if samples == 1 {
                    0.0
                } else {
                    index as f32 / (samples - 1) as f32
                };
                // Centred: the arc reaches equally both ways from the pixel, the
                // same argument the directional streak uses.
                let angle = (fraction - 0.5) * sweep;
                let (sin, cos) = angle.sin_cos();
                // A plain rotation about the centre. The surface is y-down, so a
                // positive angle turns clockwise on screen, which is the same
                // convention the streak's angle follows.
                let x = centre_x + dx * cos - dy * sin;
                let y = centre_y + dx * sin + dy * cos;
                let Some(x) = clamp_coordinate(x, width) else {
                    continue;
                };
                let Some(y) = clamp_coordinate(y, height) else {
                    continue;
                };
                let at = (y * width + x) * 4;
                red += u32::from(source[at]);
                green += u32::from(source[at + 1]);
                blue += u32::from(source[at + 2]);
                alpha += u32::from(source[at + 3]);
                taken += 1;
            }
            let at = (row * width + column) * 4;
            if taken == 0 {
                destination[at..at + 4].copy_from_slice(&source[at..at + 4]);
                continue;
            }
            destination[at] = (red / taken) as u8;
            destination[at + 1] = (green / taken) as u8;
            destination[at + 2] = (blue / taken) as u8;
            destination[at + 3] = (alpha / taken) as u8;
        }
    }
    Ok(())
}

/// Averages each pixel along the radius it sits on, toward the frame centre.
///
/// The kernel a dolly leaves. Zoom in and zoom out smear the same radii, which is
/// why one amount describes both.
fn zoom_line(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    amount_basis_points: u16,
) -> Result<(), RenderError> {
    if width == 0 || height == 0 || amount_basis_points == 0 {
        return Ok(());
    }
    let centre_x = (width as f32 - 1.0) * 0.5;
    let centre_y = (height as f32 - 1.0) * 0.5;
    let reach = f32::from(amount_basis_points) / 10_000.0;
    // Enough samples that a long radius does not band, and few enough that the
    // cost stays proportional to the effect rather than to the frame size.
    let samples = 16_usize;
    for row in 0..height {
        for column in 0..width {
            let dx = column as f32 - centre_x;
            let dy = row as f32 - centre_y;
            let mut red = 0_u32;
            let mut green = 0_u32;
            let mut blue = 0_u32;
            let mut alpha = 0_u32;
            let mut taken = 0_u32;
            for index in 0..samples {
                let fraction = index as f32 / (samples - 1) as f32;
                // Centred on the pixel, reaching `reach` of the way toward the
                // centre and the same distance outward: a dolly blurs both sides of
                // the plane of focus, not one.
                let scale = 1.0 - reach * (fraction - 0.5);
                let x = centre_x + dx * scale;
                let y = centre_y + dy * scale;
                let Some(x) = clamp_coordinate(x, width) else {
                    continue;
                };
                let Some(y) = clamp_coordinate(y, height) else {
                    continue;
                };
                let at = (y * width + x) * 4;
                red += u32::from(source[at]);
                green += u32::from(source[at + 1]);
                blue += u32::from(source[at + 2]);
                alpha += u32::from(source[at + 3]);
                taken += 1;
            }
            let at = (row * width + column) * 4;
            if taken == 0 {
                destination[at..at + 4].copy_from_slice(&source[at..at + 4]);
                continue;
            }
            destination[at] = (red / taken) as u8;
            destination[at + 1] = (green / taken) as u8;
            destination[at + 2] = (blue / taken) as u8;
            destination[at + 3] = (alpha / taken) as u8;
        }
    }
    Ok(())
}

/// Brightens the frame toward white by a spread copy of its bright parts.
///
/// Two passes over the picture, not one: a single pass cannot add a blurred copy
/// of itself to itself, because the copy has to be complete before the addition
/// starts. The first pass isolates the bright part into a scratch, blurs it, and
/// the second adds it back.
///
/// The threshold is half way from the frame's own midtone to white rather than a
/// fixed luminance: a frame that is already bright should glow at its own
/// highlights, not at everything.
fn glow_pixels(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    amount_basis_points: u16,
    scratch: &mut [u8],
) -> Result<(), RenderError> {
    if width == 0 || height == 0 || radius == 0 || amount_basis_points == 0 {
        return Ok(());
    }
    let length = width * height * 4;
    if scratch.len() < length {
        return Err(RenderError::InvalidVideoSettings);
    }
    let threshold = f32::from(or_core::GLOW_THRESHOLD_BASIS_POINTS) / 10_000.0;
    // Isolate the part of the picture that is bright enough to contribute, in
    // premultiplied colour so the spread does not pull the frame's edges inward.
    //
    // This pass and the combine at the end of the function are per-pixel and read
    // only the pixel in front of them, so both band across rows exactly as the blur
    // between them does. Measured at 1920x1080 on the Debian host: the threshold
    // walk 20.94 → 3.16 ms and the combine 12.10 → 3.08 ms, so 33 of the glow's
    // 41 ms had gone to the two serial walks while the banded blurs in the middle
    // were never the expensive part.
    let bands = band_override(blur_band_count(width, height, true));
    for_each_row_band_pair(
        &mut scratch[..length],
        pixels,
        width,
        bands,
        |band, source| {
            glow_threshold_band(band, source, threshold);
        },
    );
    // Spread it with the same two-pass box the gaussian uses, so a glow's radius
    // means the same thing a blur's does.
    let mut spread = allocate_rgba(length)?;
    box_blur_axis(&scratch[..length], &mut spread, width, height, radius, true)?;
    let mut vertical = allocate_rgba(length)?;
    box_blur_axis(&spread, &mut vertical, width, height, radius, false)?;
    let amount = f32::from(amount_basis_points) / 10_000.0;
    let bands = band_override(blur_band_count(width, height, true));
    for_each_row_band_pair(pixels, &vertical, width, bands, |band, added| {
        glow_combine_band(band, added, amount);
    });
    Ok(())
}

/// One band of the glow's threshold pass: the bright part, premultiplied.
fn glow_threshold_band(band: &mut [u8], source: &[u8], threshold: f32) {
    for (target, pixel) in band
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source.as_chunks::<4>().0)
    {
        let alpha = f32::from(pixel[3]) / 255.0;
        let red = f32::from(pixel[0]) * alpha;
        let green = f32::from(pixel[1]) * alpha;
        let blue = f32::from(pixel[2]) * alpha;
        let luma = (red * 0.2126 + green * 0.7152 + blue * 0.0722) / 255.0;
        // The bright part, as a fraction of the way from the threshold to white.
        let weight = ((luma - threshold) / (1.0 - threshold)).clamp(0.0, 1.0);
        target[0] = (red * weight).round().clamp(0.0, 255.0) as u8;
        target[1] = (green * weight).round().clamp(0.0, 255.0) as u8;
        target[2] = (blue * weight).round().clamp(0.0, 255.0) as u8;
        target[3] = 255;
    }
}

/// One band of the glow's combine pass: add the spread picture back.
fn glow_combine_band(band: &mut [u8], added: &[u8], amount: f32) {
    for (pixel, extra) in band
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(added.as_chunks::<4>().0)
    {
        for (channel, value) in pixel[..3].iter_mut().zip(extra) {
            let mixed = f32::from(*channel) + f32::from(*value) * amount;
            *channel = mixed.round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Adds a deterministic grain to every pixel.
///
/// Lifts the shadows and rolls the highlights, one channel at a time.
///
/// The two halves are separate maps and they are applied in a fixed order,
/// shadows first. That order is not arbitrary: a highlight roll changes the top
/// of the range, and lifting the shadows first means the lift cannot push a
/// nearly-clipped value over the edge and then measure it as clipped.
///
/// **Shadows: a gamma, not an offset.** The exponent goes from 1.0 at 0 basis
/// points toward 0.5 at 10 000, so `v^gamma` raises the low end while leaving 0
/// at 0 and 255 at 255. An offset would raise the black point instead, which
/// turns a dark picture grey and leaves every shadow equally flat — the detail
/// would still be invisible, just brighter.
///
/// **Highlights: a soft knee.** Values below the knee pass untouched; above it
/// the range is compressed toward 255 without crossing it. `recover = 10 000`
/// Local contrast: amplify each pixel's difference from its own neighbourhood.
///
/// The neighbourhood is a box average at a LARGE radius — tens of pixels, not one or
/// two — because that is the whole difference between clarity and sharpening. A small
/// kernel is an edge detector: it raises the difference between a pixel and its
/// immediate neighbours, which is what a halo is. A large kernel is a local average:
/// subtracting it leaves the structure of the picture (a face, a wall, a texture) and
/// discards the fine edges that a halo lives on.
///
/// Like every blur in this file the average is taken over PREMULTIPLIED colour, so a
/// transparent pixel inside the kernel does not drag the result toward black. The
/// difference is then scaled by `amount / 1 000` and added back to the ORIGINAL, which
/// means the operation is a gain on the local difference rather than a replacement of
/// the picture: `amount = 0` is the exact identity, and the pixel never leaves
/// `[0, 255]` because the result is clamped per channel.
///
/// Colour is touched but not hue: the same signed difference is added to R, G and B.
/// That is what keeps a clarity pass from shifting a face's colour — an unsharp mask
/// applied to channels independently does shift it, because the channels' differences
/// have different signs at a coloured edge.
fn clarity_pixels(
    pixels: &mut [u8],
    scratch: &mut Option<Vec<u8>>,
    width: u32,
    height: u32,
    radius: usize,
    amount_basis_points: u16,
) -> Result<(), RenderError> {
    let length = pixels.len();
    if scratch.as_ref().is_none_or(|buffer| buffer.len() < length) {
        *scratch = Some(allocate_rgba(length)?);
    }
    let blurred = scratch.as_mut().expect("clarity scratch was initialized");
    blurred[..length].copy_from_slice(pixels);
    // Premultiplying is a frame-wide pass over 8 MB at 1080p, and it was serial
    // while the two blur passes beside it were banded. Measured at 1920x1080 on
    // a partial-alpha frame: 3.26 ms for the premultiply and 6.05 for the
    // un-premultiply that closes this function, against 8.8 for the two banded
    // blurs TOGETHER — the prep and the tail cost more than the work they wrap.
    // Both are per-pixel and independent of their neighbours, so they band
    // exactly as the blur does; the result is byte-identical because each pixel
    // is computed the same way whatever band holds it.
    let bands = blur_band_count(width as usize, height as usize, true);
    for_each_row_band(blurred, width as usize, bands, premultiply_in_place);
    // Two separable passes, the same primitive every other blur here uses.
    let mut intermediate = allocate_rgba(length)?;
    box_blur_axis(
        &blurred[..length],
        &mut intermediate,
        width as usize,
        height as usize,
        radius,
        true,
    )?;
    box_blur_axis(
        &intermediate,
        &mut blurred[..length],
        width as usize,
        height as usize,
        radius,
        false,
    )?;
    // The un-premultiply is NOT a pass of its own. Every pixel of the blurred
    // copy is read exactly once, by the local-contrast band that owns it, so the
    // division happens there instead of over the whole frame first: one traversal
    // fewer, and the same arithmetic on the same value.
    // Basis points: 10 000 is 1.0, so 5 000 is half strength. Dividing by 1 000 here
    // was a real defect the lanes caught: amount 5 000 became 5.0, five times the
    // local difference, which clamped every pixel to an extreme and made a one-pixel
    // and a sixty-five-pixel kernel produce identical output (`4320 vs 4320`).
    let amount = f32::from(amount_basis_points) / 10_000.0;
    // The local-contrast pass is per-pixel and independent of its neighbours, so
    // it bands the same way the blur passes do. Measured as part of the whole
    // effect: at 1080p on the M5 this took clarity from 10.0 ms to 7.0 ms with
    // the two blur passes already banded. `blur_band_count(false)` would size the
    // bands by columns; rows are what the loop walks, so the row count decides.
    let bands = band_override(blur_band_count(width as usize, height as usize, true));
    let rows_per_band = (height as usize).div_ceil(bands.max(1));
    let stride = width as usize * 4;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        let mut average = &mut blurred[..length];
        for band in pixels.chunks_mut(rows_per_band * stride) {
            let rows = band.len() / stride;
            let (head, tail) = average.split_at_mut(rows * stride);
            average = tail;
            handles.push(scope.spawn(move || clarity_band(band, head, amount)));
        }
        for handle in handles {
            let _ = handle.join();
        }
    });
    Ok(())
}

/// One band of the local-contrast pass: a luminance difference per pixel.
fn clarity_band(pixels: &mut [u8], averages: &mut [u8], amount: f32) {
    // Undo the premultiply the blur needed, here rather than in a pass of its own.
    // The blur averages premultiplied colour, which is the only way a transparent
    // neighbour does not drag an opaque one's colour towards black; the contrast
    // below compares real luminance, so each average has to be divided back out
    // first. `averages` is this band's own disjoint slice, so no pixel is divided
    // twice and no pixel is skipped.
    un_premultiply_in_place(averages);
    for (pixel, average) in pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(averages.as_chunks::<4>().0)
    {
        // A luminance difference rather than a per-channel one, so an edge keeps its
        // hue: three separate per-channel gains would push a coloured edge in three
        // different directions.
        let luma = |p: &[u8]| {
            0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
        };
        let difference = luma(pixel) - luma(average);
        if difference.abs() < f32::EPSILON {
            continue;
        }
        let shift = amount * difference;
        for channel in &mut pixel[..3] {
            *channel = (f32::from(*channel) + shift).round().clamp(0.0, 255.0) as u8;
        }
        // Alpha is never touched: clarity changes how the picture reads, not what of
        // it is there.
    }
}

/// compresses the whole top half so nothing clips at all; `recover = 0` leaves
/// the image exactly as it was. A hard clamp would flatten a highlight into one
/// colour, which is what this exists to avoid.
/// A lane's way to force a pass to ONE band, so it can compare the banded answer
/// with the serial answer of the SAME function.
///
/// Without this a lane has to reimplement the pass to get a serial answer, and a
/// lane that reimplements the code it is checking agrees with its own copy of any
/// defect — the mistake recorded in
/// `docs/evidence/2026-11-28/a-card-that-lands-where-it-was-dropped.md`.
fn band_override(bands: usize) -> usize {
    #[cfg(test)]
    {
        let forced = SHADOW_BAND_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
        if forced != 0 {
            return forced;
        }
    }
    bands
}

#[cfg(test)]
static SHADOW_BAND_OVERRIDE: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn shadow_highlight_pixels(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    lift: u16,
    recover: u16,
) {
    // Alpha is not tone-mapped: a picture's transparency is not part of its
    // exposure, and lifting it would make a composited layer leak.
    let lift = f32::from(lift.min(10_000)) / 10_000.0;
    let recover = f32::from(recover.min(10_000)) / 10_000.0;
    let table = shadow_highlight_table(lift, recover);
    let bands = band_override(blur_band_count(width, height, true));
    for_each_row_band(pixels, width, bands, |band| {
        for pixel in band.as_chunks_mut::<4>().0 {
            for channel in &mut pixel[..3] {
                *channel = table[usize::from(*channel)];
            }
        }
    });
}

/// The shadow/highlight curve, evaluated once per code value instead of per pixel.
///
/// The curve is a pure function of a channel code: 256 inputs, and a 1080p frame
/// asks it 6.2 million times. Measured at 1920x1080 that was 52.96 ms for the
/// per-pixel `powf` and 1.14 ms for a table it fills from the identical
/// expression — a 46x difference whose output is byte-identical because the
/// expression is the same one, evaluated 256 times instead of millions.
fn shadow_highlight_table(lift: f32, recover: f32) -> [u8; 256] {
    let gamma = 1.0 - 0.5 * lift;
    // A soft knee starting at 0.6 of the range leaves the midtones alone and
    // confines the roll to the top, where a highlight actually lives. At
    // `recover = 0` the knee collapses to the identity below.
    let knee = 0.6_f32;
    let mut table = [0_u8; 256];
    for (code, slot) in table.iter_mut().enumerate() {
        let mut value = code as f32 / 255.0;
        if lift > 0.0 {
            value = value.powf(gamma);
        }
        if recover > 0.0 && value > knee {
            // The span from the knee to 1.0 is mapped onto a span that is
            // `1 - recover * (1 - knee)` wide, and then shifted back to
            // start at the knee. At recover = 1 the span becomes zero and
            // everything above the knee lands on 1.0 — a roll-off, not a
            // clamp, because the values below keep their ordering up to
            // float rounding rather than merging.
            let span = (1.0 - knee) * (1.0 - 0.9 * recover);
            value = knee + (value - knee) * span / (1.0 - knee);
        }
        *slot = (value * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    table
}

/// Pushes horizontal bands of the picture sideways, each band by its own amount.
///
/// The amount comes from the band's index through the same integer mixer
/// `grain_pixels` uses, so the look is a property of the frame rather than of the
/// moment it was drawn. A sample that leaves the row is clamped to the edge it
/// left from: repeating the last column reads as a tape smear, while black bars
/// would read as a renderer that forgot to fill the frame.
fn glitch_rows(
    output: &mut [u8],
    source: &[u8],
    width: usize,
    height: usize,
    distance: usize,
    band: usize,
) {
    for band_start in (0..height).step_by(band) {
        let index = (band_start / band) as u32;
        let mut value = index.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
        value ^= value >> 13;
        value = value.wrapping_mul(0xC2B2_AE35);
        value ^= value >> 16;
        // Mapped to -1..1, then to a whole number of pixels. Rounding to whole
        // pixels keeps an integer displacement exact, so the same band lands on the
        // same column in the preview and in the export.
        let signed = ((value as f32 / u32::MAX as f32) * 2.0 - 1.0) * distance as f32;
        let shift = signed.round() as i64;
        let rows = band.min(height - band_start);
        for row in band_start..band_start + rows {
            let start = row * width * 4;
            for column in 0..width {
                let sample = (column as i64 - shift).clamp(0, width as i64 - 1) as usize;
                let from = start + sample * 4;
                let to = start + column * 4;
                output[to..to + 4].copy_from_slice(&source[from..from + 4]);
            }
        }
    }
}

/// Sobel gradient magnitude, drawn either as light lines on black or — with
/// `sketch` — as dark lines on paper over a faint wash of the picture.
///
/// The two look like one function because they are one measurement read two ways.
/// Splitting them into two Sobel implementations would let the two answers drift
/// apart, and a Sketch that found different edges than EdgeDetect would be a
/// defect nobody could name.
fn edge_pixels(
    output: &mut [u8],
    source: &[u8],
    width: usize,
    height: usize,
    amount_basis_points: u16,
    sketch: bool,
) {
    let strength = f32::from(amount_basis_points) / 10_000.0;
    let luma_at = |column: usize, row: usize| -> f32 {
        let at = (row * width + column) * 4;
        (0.299 * f32::from(source[at])
            + 0.587 * f32::from(source[at + 1])
            + 0.114 * f32::from(source[at + 2]))
        .clamp(0.0, 255.0)
    };
    for row in 0..height {
        // The border rows and columns have no neighbours on one side, so they are
        // sampled from the edge rather than left black: a black frame around a
        // sketch reads as a crop, not as a border.
        let above = row.saturating_sub(1);
        let below = (row + 1).min(height - 1);
        for column in 0..width {
            let left = column.saturating_sub(1);
            let right = (column + 1).min(width - 1);
            let gx = (luma_at(right, above) + 2.0 * luma_at(right, row) + luma_at(right, below))
                - (luma_at(left, above) + 2.0 * luma_at(left, row) + luma_at(left, below));
            let gy = (luma_at(left, below) + 2.0 * luma_at(column, below) + luma_at(right, below))
                - (luma_at(left, above) + 2.0 * luma_at(column, above) + luma_at(right, above));
            // The normalising divisor makes a full-scale black/white edge measure
            // 255 rather than 1020, so the amount is read as a fraction of the
            // strongest edge a picture can hold.
            let magnitude = ((gx * gx + gy * gy).sqrt() / 4.0).clamp(0.0, 255.0) * strength;
            let value = if sketch {
                let tone = 255.0 - (255.0 - luma_at(column, row)) * 0.22;
                (tone - magnitude).clamp(0.0, 255.0)
            } else {
                magnitude
            };
            let at = (row * width + column) * 4;
            let byte = value.round() as u8;
            output[at] = byte;
            output[at + 1] = byte;
            output[at + 2] = byte;
        }
    }
}

/// The two faults of a tape picture: a horizontal colour error and the field
/// structure.
///
/// The colour error is the one a narrower chroma bandwidth produces: red and blue
/// are displaced in opposite directions while green — which carries most of the
/// luma — stays put, so a vertical edge grows a coloured fringe on both sides
/// instead of the whole picture sliding. The scanlines darken alternate rows.
fn vhs_pixels(
    output: &mut [u8],
    source: &[u8],
    width: usize,
    height: usize,
    chroma: usize,
    scanline_basis_points: u16,
) {
    let darkening = f32::from(scanline_basis_points) / 10_000.0 * 0.6;
    // The displacement is horizontal and the scanline pattern alternates by ROW
    // PARITY, so a band that knows its own first row draws exactly what the serial
    // walk drew. Measured at 1920x1080 on the Debian host: 17.47 → 3.08 ms.
    let bands = band_override(blur_band_count(width, height, true));
    let stride = width * 4;
    let rows = height;
    let rows_per_band = rows.div_ceil(bands.max(1)).max(1);
    std::thread::scope(|scope| {
        let mut first = 0;
        let mut rest_output: &mut [u8] = output;
        let mut rest_source: &[u8] = source;
        while first < rows {
            let take = rows_per_band.min(rows - first);
            let (band, tail) = rest_output.split_at_mut(take * stride);
            rest_output = tail;
            let (band_source, source_tail) = rest_source.split_at(take * stride);
            rest_source = source_tail;
            let first_row = first;
            scope.spawn(move || {
                vhs_band(band, band_source, width, first_row, chroma, darkening);
            });
            first += take;
        }
    });
}

/// One band of the VHS pass, told the index of its own first row.
fn vhs_band(
    output: &mut [u8],
    source: &[u8],
    width: usize,
    first_row: usize,
    chroma: usize,
    darkening: f32,
) {
    let rows = output.len() / (width * 4);
    for row in 0..rows {
        // Alternate rows, not every third: a field is two lines interleaved, and a
        // gap of three lines stops reading as a field and starts reading as
        // stripes.
        let line = if (first_row + row).is_multiple_of(2) {
            1.0
        } else {
            1.0 - darkening
        };
        let start = row * width * 4;
        for column in 0..width {
            let to = start + column * 4;
            let red = (column + chroma).min(width - 1);
            let blue = column.saturating_sub(chroma);
            let red_at = start + red * 4;
            let blue_at = start + blue * 4;
            output[to] = (f32::from(source[red_at]) * line).round().clamp(0.0, 255.0) as u8;
            output[to + 1] = (f32::from(source[to + 1]) * line).round().clamp(0.0, 255.0) as u8;
            output[to + 2] = (f32::from(source[blue_at + 2]) * line)
                .round()
                .clamp(0.0, 255.0) as u8;
            output[to + 3] = source[to + 3];
        }
    }
}

/// Deterministic in the frame's own pixels and the pixel position, never in the
/// clock: a preview and an export of the same moment must agree, and a golden
/// frame must be comparable. A hash of the position is not "random enough" to be
/// indistinguishable from noise, but it is indistinguishable from *grain*, which
/// is what the effect claims.
fn grain_pixels(pixels: &mut [u8], width: usize, height: usize, amount: u16, size: u8) {
    if width == 0 || height == 0 || amount == 0 || size == 0 {
        return;
    }
    let step = usize::from(size);
    let strength = f32::from(amount) / 10_000.0 * 64.0;
    // One value per grain cell, shared by the cell's pixels, so a coarse grain
    // looks like film rather than like per-pixel noise.
    //
    // The value is a pure function of the cell, so it is COMPUTED rather than
    // remembered. It used to be a `HashMap` keyed by the cell, looked up once per
    // pixel: at 1920x1080 that was 59.20 ms at step 2 against 21.12 ms for the
    // same hash evaluated where it is used, and the map was the whole difference.
    // A memoised pure function over a million distinct keys is a hash table
    // standing where an arithmetic expression belongs.
    let bands = band_override(blur_band_count(width, height, true));
    let rows_per_band = height.div_ceil(bands.max(1)).max(1);
    std::thread::scope(|scope| {
        for (band_index, band) in pixels.chunks_mut(rows_per_band * width * 4).enumerate() {
            let first_row = band_index * rows_per_band;
            scope.spawn(move || {
                for (offset_row, line) in band.chunks_mut(width * 4).enumerate() {
                    let row = first_row + offset_row;
                    for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let grain = cell_grain(row / step, column / step);
                        for channel in &mut pixel[..3] {
                            // `mul_add`, so the device's `fma` is the SAME operation.
                            // A driver left free to contract this expression while the
                            // host computed it unfused is one code value apart wherever
                            // the result lands on .5 — see the contrast curve in
                            // `pointwise_pass` for the measurement.
                            let value = grain.mul_add(strength, f32::from(*channel));
                            *channel = value.round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            });
        }
    });
}

/// The grain one cell contributes, in -1..1.
///
/// A small integer hash of the cell. The multiplication constants are the ones a
/// 32-bit mixer uses; the point is that neighbouring cells decorrelate, so a
/// coarse grain looks like film rather than like per-pixel noise.
fn cell_grain(row: usize, column: usize) -> f32 {
    let mut value =
        (row as u32).wrapping_mul(0x9E37_79B9) ^ (column as u32).wrapping_mul(0x85EB_CA6B);
    value ^= value >> 13;
    value = value.wrapping_mul(0xC2B2_AE35);
    value ^= value >> 16;
    (value as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Rounds a fractional coordinate to a pixel, or `None` when it leaves the frame.
fn clamp_coordinate(value: f32, limit: usize) -> Option<usize> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let rounded = value.round() as usize;
    (rounded < limit).then_some(rounded)
}

fn allocate_rgba(length: usize) -> Result<Vec<u8>, RenderError> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| RenderError::AllocationFailed)?;
    bytes.resize(length, 0);
    Ok(bytes)
}

/// Runs `pass` over each row band of `pixels`, one thread per band.
///
/// The bands are disjoint row ranges of one frame, so a pass that touches only
/// the pixel it is looking at produces the same bytes as a serial walk whatever
/// the band count — the property the blur passes rely on, applied to the
/// per-pixel passes that wrap them.
fn for_each_row_band<F>(pixels: &mut [u8], width: usize, bands: usize, pass: F)
where
    F: Fn(&mut [u8]) + Sync + Send,
{
    let stride = width * 4;
    if bands <= 1 || stride == 0 {
        pass(pixels);
        return;
    }
    let rows = pixels.len() / stride;
    let rows_per_band = rows.div_ceil(bands).max(1);
    std::thread::scope(|scope| {
        for band in pixels.chunks_mut(rows_per_band * stride) {
            let pass = &pass;
            scope.spawn(move || pass(band));
        }
    });
}

/// Runs a pass over disjoint ROW bands of two frames that are walked together.
///
/// The glow's threshold and combine passes each read one frame and write another at
/// the same pixel, so a band needs both halves of the same rows. `for_each_row_band`
/// hands over one slice; this hands over the pair, split at identical row boundaries,
/// which is why it exists rather than a second cast of the first.
fn for_each_row_band_pair<F>(
    destination: &mut [u8],
    source: &[u8],
    width: usize,
    bands: usize,
    pass: F,
) where
    F: Fn(&mut [u8], &[u8]) + Sync + Send,
{
    let stride = width * 4;
    if stride == 0 {
        return;
    }
    let rows = destination.len() / stride;
    if bands <= 1 || rows <= 1 {
        pass(destination, source);
        return;
    }
    let rows_per_band = rows.div_ceil(bands).max(1);
    std::thread::scope(|scope| {
        let mut first = 0;
        let mut rest_destination: &mut [u8] = destination;
        while first < rows {
            let take = rows_per_band.min(rows - first);
            let (band, tail) = rest_destination.split_at_mut(take * stride);
            rest_destination = tail;
            let source_rows = &source[first * stride..(first + take) * stride];
            let pass = &pass;
            scope.spawn(move || pass(band, source_rows));
            first += take;
        }
    });
}

thread_local! {
    /// True on a thread whose command buffer is recording into pooled targets.
    ///
    /// Per THREAD, not global: two threads compositing at once must not blame each
    /// other's returns, and the defect this exists to catch is one thread publishing a
    /// texture it still writes into.
    static TARGET_WRITE_IN_FLIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How many times a pooled target was published while its own thread was still
/// recording into it.
///
/// A diagnostic, not a test hook: reading it after compositing a blended stack is
/// zero on a correct compositor and at least one on a compositor that returns a target
/// before the submit that writes it. The counter is exact, which is what makes it a
/// proof where winning the actual race would only be evidence.
static PREMATURE_TARGET_RETURNS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

thread_local! {
    /// The device-grade accounting, per THREAD.
    ///
    /// A diagnostic and a test hook at once. The byte-identity lanes prove the device
    /// path draws the same picture as the host one; the counts prove it is a path at
    /// all, because a compositor that quietly always took the host route would satisfy
    /// every identity lane and ship no optimisation.
    ///
    /// Deliberately not a process-wide counter: the renderer is a shared device and the
    /// test suite draws from several threads at once, so a global count would be
    /// incremented by lanes that are not asking the question. A thread-local count
    /// answers "how many passes did the stack I just composed take", which is the only
    /// question asked.
    static GRADED_ADJUSTMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many device grade PASSES were drawn, as opposed to boundaries folded into
    /// them: the two differ exactly when a run of adjacent boundaries is fused.
    static GRADE_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many boundaries a blur drew on the device. A separate count from the grade
    /// one because the two are different passes: a lane that asks "did the blur reach
    /// the device" would otherwise read a grade's answer.
    static BLURRED_ADJUSTMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Marks the current thread as recording into pooled targets, clearing on DROP.
///
/// A guard rather than a `store(true)` / `store(false)` pair because the reset has to
/// survive every way a recording can end, and only one of those ways is the normal
/// submit. A thread left marked would make every later return on it count as premature,
/// which turns a proof into a false alarm.
///
/// Today no error path is reachable between `begin` and the submit — the layer
/// validation and the size checks all happen before a recording starts — so this is
/// correctness by construction rather than a lane. Written as a guard because the
/// alternative is a rule that the next person to add a `?` inside the recording would
/// have to remember, and the counter a lane reads would then be wrong in the direction
/// of accusing correct code.
struct TargetRecording;

impl TargetRecording {
    fn begin() -> Self {
        TARGET_WRITE_IN_FLIGHT.with(|recording| recording.set(true));
        Self
    }
}

impl Drop for TargetRecording {
    fn drop(&mut self) {
        TARGET_WRITE_IN_FLIGHT.with(|recording| recording.set(false));
    }
}

/// How many row bands a transition may be split into.
///
/// Measured at 1920x1080 on a 20-core host by interleaving binaries built with
/// different caps, on the whip pan (the most expensive kind): eight bands 9.82 ms,
/// twelve 7.78, sixteen 6.30, twenty 6.62, twenty-four 6.79. Sixteen is the
/// saturation point and the same number the blur passes landed on for the same
/// reason — past it the bands contend for memory bandwidth, and the frame's pixels
/// are read by the band to either side.
const MAX_TRANSITION_WORKERS: usize = 16;

/// Test-only override of the transition band count.
///
/// Never set by production code: `for_each_transition_band` reads it under
/// `cfg(test)` alone, so a release build does not even contain the load.
#[cfg(test)]
static TRANSITION_BAND_OVERRIDE: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Runs `pass` over disjoint ROW bands of a frame, one thread per band.
///
/// The closure receives its own rows as a slice and the index of the band's first
/// row, so a pass that reads the ORIGINAL frame (a displacement, a smear) can index
/// it absolutely while writing locally. A transition walks rows and reads nothing
/// outside them, so the bands are independent by construction; the band count is
/// `ceil(rows / bands)` rather than a fixed chunk so a height that does not divide
/// evenly still covers every row exactly once, which is what the lane asserts.
fn for_each_transition_band(
    frame: &mut [u8],
    width: usize,
    pass: impl Fn(&mut [u8], usize) + Sync,
) {
    let stride = width * 4;
    if stride == 0 {
        return;
    }
    let rows = frame.len() / stride;
    let bands = transition_band_count(width, rows);
    if bands <= 1 {
        pass(frame, 0);
        return;
    }
    let per_band = rows.div_ceil(bands).max(1);
    std::thread::scope(|scope| {
        let mut first = 0;
        let mut rest: &mut [u8] = frame;
        while first < rows {
            let take = per_band.min(rows - first);
            let (band, tail) = rest.split_at_mut(take * stride);
            rest = tail;
            let pass = &pass;
            scope.spawn(move || pass(band, first));
            first += take;
        }
    });
}

/// How many bands a transition of this size may use.
///
/// Below the threshold one band, for the same reason the blur has one: the cost of
/// starting threads and splitting a frame is not free, and a picker's swatch is
/// twenty-four pixels wide.
fn transition_band_count(width: usize, rows: usize) -> usize {
    const MIN_BANDED_PIXELS: usize = 262_144;
    // A lane can force the serial form to compare against; production never sets it.
    // An atomic rather than a parameter because the alternative is threading a test
    // switch through every transition arm, which is a worse shape for the shipped
    // signature than one file-private cell is for the test.
    #[cfg(test)]
    {
        // Zero means "no override"; a lane sets a positive count.
        let forced = TRANSITION_BAND_OVERRIDE.load(std::sync::atomic::Ordering::SeqCst);
        if forced > 0 {
            return forced;
        }
    }
    if width.saturating_mul(rows) < MIN_BANDED_PIXELS {
        return 1;
    }
    let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
    cores.clamp(1, MAX_TRANSITION_WORKERS).min(rows).max(1)
}

/// Multiplies each pixel's colour by its own alpha, in place.
///
/// The rest of the renderer keeps layers in straight alpha because that is what
/// the rasterisers produce and what the compositor's blend state expects. A blur
/// is the one operation that has to average across a neighbourhood, and only the
/// premultiplied form averages correctly when neighbours differ in coverage.
/// Premultiplies a frame over ROW bands.
///
/// A blur is an average, and averaging straight-alpha colour is the wrong
/// average, so every blur-class effect wraps its passes in a premultiply pair.
/// Both halves of that pair are per-pixel and independent of their neighbours,
/// which means they band exactly as the passes they wrap do — and they must, or
/// the wrapper costs more than the work: on a partial-alpha 1080p frame the pair
/// was 3.26 ms + 6.05 ms against 8.8 ms for the two banded blurs together.
///
/// `clarity_pixels` has banded its pair since the day that measurement was taken;
/// the five other effects that carry a pair were still calling the serial
/// versions, so the same frame cost the same milliseconds for nothing. Measured
/// at 1920x1080 with a real partial-alpha ramp: a gaussian went 15.07 ms serial
/// to 9.47 ms banded, which is within 0.5 ms of the same blur on an OPAQUE frame
/// — the wrapper ceased to be visible at all.
fn premultiply_banded(pixels: &mut [u8], width: usize, height: usize) {
    let bands = blur_band_count(width, height, true);
    for_each_row_band(pixels, width, bands, premultiply_in_place);
}

/// Divides the premultiplied colour back out, over the same row bands.
///
/// The pair is always symmetric: whatever banding the premultiply took, the
/// un-premultiply must take, or a frame would be prepared in one band layout and
/// finished in another. That is why both are here, next to each other, rather
/// than each beside its own serial original.
fn un_premultiply_banded(pixels: &mut [u8], width: usize, height: usize) {
    let bands = blur_band_count(width, height, true);
    for_each_row_band(pixels, width, bands, un_premultiply_in_place);
}

fn premultiply_in_place(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == u8::MAX as u32 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

/// Divides the premultiplied colour back out by alpha, in place.
///
/// A fully transparent pixel keeps RGB 0, which composites as nothing whatever
/// its colour was. Clamping at 255 keeps the rounding of the blur from producing
/// a colour above full coverage.
/// Grades one composited picture the way an adjustment layer says to.
///
/// This is deliberately the same call a clip's own grade takes, with the same
/// order (stack, then wheels, then curves, then table), so an adjustment layer
/// cannot become a second definition of what a grade is. What differs is only
/// where the pixels came from: a composite of everything below instead of a
/// decoded frame.
///
/// The graded picture replaces the ungraded one by `opacity`. A partial opacity
/// is the one thing this cannot borrow from the layer shader — the shader mixes a
/// source over a backdrop during the draw, and there is no draw here — so the mix
/// happens on the pixels, and the premultiplied clamp that follows keeps a
/// partially transparent result legal.
fn grade_adjustment(
    composed: &[u8],
    size: RenderSize,
    adjustment: &AdjustmentLayer<'_>,
) -> Result<Vec<u8>, RenderError> {
    let graded = process_visual_rgba_fully_graded(
        size.width(),
        size.height(),
        composed,
        adjustment.effects,
        adjustment.bypassed,
        &[],
        adjustment.scale,
        adjustment.grade,
    )?;
    let amount = u32::from(adjustment.opacity.basis_points);
    let mut mixed = composed.to_vec();
    let mut masked = false;
    for (index, (target, source)) in mixed
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(graded.as_chunks::<4>().0)
        .enumerate()
    {
        // A mask confines the grade to part of the frame. Without this, an
        // adjustment layer with a mask graded the WHOLE picture and the mask only
        // decided where the graded pixels were drawn — which for an adjustment
        // layer is everywhere, because it has no source of its own.
        let coverage = match adjustment.mask.filter(|mask| !mask.is_identity()) {
            Some(mask) => {
                masked = true;
                let width = usize::try_from(size.width()).unwrap_or(0).max(1);
                let x = u32::try_from(index % width).unwrap_or(0);
                let y = u32::try_from(index / width).unwrap_or(0);
                // The pixel's centre, so a shape edge lands between pixels the way
                // it does on the GPU rather than on their corners.
                let uv_x = (x as f32 + 0.5) / width as f32;
                let uv_y = (y as f32 + 0.5) / size.height().max(1) as f32;
                mask_coverage_cpu(&mask, uv_x, uv_y)
            }
            None => 10_000,
        };
        let effective = amount * coverage / 10_000;
        if effective == 0 {
            continue;
        }
        for channel in 0..4 {
            let base = u32::from(target[channel]);
            let top = u32::from(source[channel]);
            target[channel] = ((base * (10_000 - effective) + top * effective) / 10_000) as u8;
        }
    }
    let _ = masked;
    Ok(mixed)
}

/// How much of one pixel a mask lets through, in basis points.
///
/// A CPU mirror of the shader's `mask_coverage`, and it has to stay one: an
/// adjustment layer grades host-side pixels while a clip's mask is evaluated on the
/// GPU, so the same authored shape reaches two different implementations. The
/// arithmetic is deliberately the same shape as the shader's — rotate into the
/// shape's own axes, normalise by the half size so one ramp serves a rectangle and
/// an ellipse, then feather inward from the edge — so a person drawing a shape gets
/// the same window on a grade and on a clip.
///
/// `uv` runs 0..1 across the whole frame, which for an adjustment layer is what
/// "where the grade applies" means.
fn mask_coverage_cpu(mask: &Mask, uv_x: f32, uv_y: f32) -> u32 {
    let centre = (
        f32::from(mask.centre_x_basis_points) / 10_000.0,
        f32::from(mask.centre_y_basis_points) / 10_000.0,
    );
    let half = (
        (f32::from(mask.width_basis_points) / 10_000.0 * 0.5).max(0.000_001),
        (f32::from(mask.height_basis_points) / 10_000.0 * 0.5).max(0.000_001),
    );
    let (mut dx, mut dy) = (uv_x - centre.0, uv_y - centre.1);
    if mask.rotation_milli_degrees != 0 {
        let angle = (mask.rotation_milli_degrees as f32 / 1_000.0).to_radians();
        let (sin, cos) = angle.sin_cos();
        let rotated_x = cos * dx + sin * dy;
        let rotated_y = -sin * dx + cos * dy;
        dx = rotated_x;
        dy = rotated_y;
    }
    let inside = match mask.shape {
        or_core::MaskShape::Ellipse => ((dx / half.0).powi(2) + (dy / half.1).powi(2)).sqrt(),
        or_core::MaskShape::Rectangle => (dx / half.0).abs().max((dy / half.1).abs()),
    };
    let feather = (f32::from(mask.feather_basis_points) / 10_000.0).clamp(0.0, 0.999);
    // `smoothstep(1 - feather, 1, inside)` inverted, as the shader writes it.
    let t = ((inside - (1.0 - feather)) / feather.max(f32::EPSILON)).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    let mut coverage = 1.0 - smooth;
    if mask.inverted {
        coverage = 1.0 - coverage;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let basis = (coverage.clamp(0.0, 1.0) * 10_000.0) as u32;
    basis
}

fn un_premultiply_in_place(pixels: &mut [u8]) {
    static DIVISIONS: [ExactDivision; 256] = exact_divisions_table();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
            continue;
        }
        if alpha == u8::MAX as u32 {
            continue;
        }
        // The divisor here is the alpha, so it is a runtime value and the hardware
        // would divide three times a pixel. Measured on a frame with real partial
        // alpha at 1920x1080: 9.39 ms before, 7.13 with the reciprocal. A frame
        // that is fully opaque never reaches this loop, which is why every
        // blur-heavy export of ordinary footage was cheaper than a matte one.
        let division = DIVISIONS[alpha as usize];
        for channel in &mut pixel[..3] {
            *channel = division
                .divide(u32::from(*channel) * 255 + alpha / 2)
                .min(255) as u8;
        }
    }
}

impl<'a> RgbaVideoLayer<'a> {
    pub fn new(width: u32, height: u32, pixels: &'a [u8]) -> Result<Self, RenderError> {
        let layer = Self {
            width,
            height,
            pixels,
            transform: Transform::IDENTITY,
            crop: Crop::NONE,
            opacity: Opacity::OPAQUE,
            blend: BlendMode::Normal,
            mask: None,
            chroma_key: None,
            corner_pin: None,
            cache_key: None,
            scissor: None,
        };
        layer.validate()?;
        Ok(layer)
    }

    /// Restricts painting to `x, y, width, height` in target pixels.
    ///
    /// Only meaningful when the layer keeps the identity transform, because a
    /// moved or scaled layer paints outside the rectangle its canvas covers.
    #[must_use]
    pub const fn with_scissor(mut self, x: u32, y: u32, width: u32, height: u32) -> Self {
        self.scissor = Some((x, y, width, height));
        self
    }

    /// Hides everything outside `mask`, in the layer's own space.
    #[must_use]
    pub const fn with_mask(mut self, mask: Option<Mask>) -> Self {
        self.mask = mask;
        self
    }

    /// Makes `key`'s colour transparent in this layer.
    #[must_use]
    pub const fn with_chroma_key(mut self, key: Option<ChromaKey>) -> Self {
        self.chroma_key = key;
        self
    }

    /// Warps this layer's four corners, so a flat source can sit on a surface
    /// that is not parallel to the camera.
    #[must_use]
    pub const fn with_corner_pin(mut self, pin: Option<CornerPin>) -> Self {
        self.corner_pin = pin;
        self
    }

    /// Marks these pixels as reusable while `key` stays unchanged.
    #[must_use]
    pub const fn with_cache_key(mut self, key: u64) -> Self {
        self.cache_key = Some(key);
        self
    }

    /// Combines this layer with the picture under it using `blend`.
    #[must_use]
    pub const fn with_blend(mut self, blend: BlendMode) -> Self {
        self.blend = blend;
        self
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub fn with_visual_settings(
        mut self,
        transform: Transform,
        crop: Crop,
        opacity: Opacity,
    ) -> Result<Self, RenderError> {
        if !transform.is_valid() || !crop.is_valid() || !opacity.is_valid() {
            return Err(RenderError::InvalidVideoSettings);
        }
        self.transform = transform;
        self.crop = crop;
        self.opacity = opacity;
        Ok(self)
    }

    fn validate(&self) -> Result<(), RenderError> {
        if self.pixels.len() != rgba_length(self.width, self.height)? {
            return Err(RenderError::InvalidSourceFrame);
        }
        Ok(())
    }
}

/// One separable box-blur pass, as a sliding window over clamped edges.
///
/// The previous form built a prefix-sum array per line and then indexed it, which
/// is three passes over a line and — for the vertical pass — walks memory with a
/// row-sized stride, so every read and write misses cache. This keeps one running
/// sum per line and advances it by one sample between output pixels, which is two
/// sequential reads and one sequential write per pixel. Measured on the local M5
/// at 1080p with a real title as the source: 43.3 ms → 19.4 ms for the pair of
/// passes (horizontal 8.4 ms, vertical 11.0 ms) with byte-identical output.
///
/// The window is `[position - radius, position + radius]` clamped to the line, the
/// same window the prefix form used, so the edges of the picture blur toward the
/// border sample rather than toward transparent black.
fn box_blur_axis(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) -> Result<(), RenderError> {
    if horizontal {
        box_blur_rows(source, destination, width, height, radius);
        Ok(())
    } else {
        box_blur_columns(source, destination, width, height, radius)
    }
}

/// How many bands a blur pass splits into.
///
/// A blur is the largest single cost in a realistic stack (`docs/evidence/
/// 2026-11-22/blur-passes-fused.md`: 9.99 ms for a 1080p gaussian after the
/// second traversal was fused away) and every line of both passes is
/// independent of every other line, so the work bands without changing an
/// arithmetic step. The threshold and the cap exist for two reasons a plain
/// `available_parallelism()` would miss: a small frame is faster inline than
/// handed to threads, and the motion raster already runs one worker per core,
/// so an unbounded fan-out here would oversubscribe the machine it is drawing
/// for.
fn blur_band_count(width: usize, height: usize, horizontal: bool) -> usize {
    const MIN_BANDED_PIXELS: usize = 262_144;
    // Saturation, not a guess: measured at 1920x1080 on a 20-core host by
    // interleaving binaries built with different caps. Eight workers left a
    // gaussian at a median 12.80 ms and clarity at 22.11; twelve and sixteen
    // were equal-best (8.78 / 14.06 and 8.31 / 13.64) and twenty was WORSE
    // (9.40 / 14.83), because past this point the passes contend for memory
    // bandwidth and the extra threads cost more than they fetch. The cap stays
    // below the core count on purpose, so an export that also rasters one
    // worker per core does not oversubscribe the machine.
    const MAX_BLUR_WORKERS: usize = 16;
    let pixels = width.saturating_mul(height);
    if pixels < MIN_BANDED_PIXELS {
        return 1;
    }
    let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
    let lines = if horizontal { height } else { width };
    cores.clamp(1, MAX_BLUR_WORKERS).min(lines).max(1)
}

/// The same table for the one caller whose divisor is an ALPHA: `ExactDivision`
/// for every 8-bit alpha, built at compile time so an un-premultiply does not pay
/// for 255 divisions on a frame.
const fn exact_divisions_table() -> [ExactDivision; 256] {
    let mut table = [ExactDivision {
        divisor: 1,
        reciprocal: 1 << 32,
    }; 256];
    let mut alpha = 1usize;
    while alpha < 256 {
        table[alpha] = ExactDivision::new(alpha as u32);
        alpha += 1;
    }
    table
}

/// An `ExactDivision` for every window width a pass can produce, indexed by the
/// width.
///
/// A blur's window width runs from `1` to `2 * radius + 1`, and a vertical pass
/// carries a DIFFERENT width per column, so the divisor cannot be hoisted. The
/// table costs about two hundred small divisions once per pass and saves eight
/// million of them.
fn exact_divisions(maximum_count: u32) -> Vec<ExactDivision> {
    let maximum = usize::try_from(maximum_count.max(1)).unwrap_or(usize::MAX);
    (0..=maximum)
        .map(|count| ExactDivision::new(u32::try_from(count.max(1)).unwrap_or(1)))
        .collect()
}

/// The per-band widths of a pass split into `bands` bands, summing to `width`.
///
/// Even distribution rather than a fixed size, so the last band is not a
/// remainder too small to pay for its own thread: the extra column per band
/// goes to the first `remainder` bands.
fn band_widths(length: usize, bands: usize) -> Vec<(usize, usize)> {
    let bands = bands.clamp(1, length.max(1));
    let base = length / bands;
    let remainder = length % bands;
    let mut spans = Vec::with_capacity(bands);
    let mut column = 0usize;
    for index in 0..bands {
        let width = base + usize::from(index < remainder);
        spans.push((column, width));
        column += width;
    }
    spans
}

/// Horizontal pass: one row at a time, both reads and writes sequential.
///
/// A line is walked in three stretches, because the running window is not the
/// same shape along it: it grows while clipping at the left edge, is exactly
/// `2 * radius + 1` wide in the middle, then shrinks while clipping at the right
/// edge. The middle stretch therefore needs no edge branch and no variable
/// divisor. Measured on the local M5 at 1080p radius 8: the pair of passes went
/// 11.49 ms → 8.20 ms with byte-identical output.
///
/// Lines too short for a genuine middle (`width < 2 * radius + 2`) take the
/// plain sliding loop, which is the same arithmetic without the split — that
/// keeps a small title glyph correct instead of special-casing its edges.
fn box_blur_rows(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
) {
    let bands = blur_band_count(width, height, true);
    box_blur_rows_with_bands(source, destination, width, height, radius, bands);
}

/// The horizontal pass over `bands` threads, each owning whole rows.
///
/// Rows are independent, so the split is `chunks_mut` over the destination:
/// each worker writes only the rows it owns and reads only those rows of the
/// source, which is what makes the borrow checker able to prove the split at
/// compile time instead of a caller promising it.
fn box_blur_rows_with_bands(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    bands: usize,
) {
    if width == 0 || height == 0 {
        return;
    }
    let bands = bands.clamp(1, height);
    let divisions = exact_divisions(2 * u32::try_from(radius).unwrap_or(u32::MAX) + 1);
    if bands <= 1 {
        box_blur_rows_band(source, destination, width, 0, height, radius, &divisions);
        return;
    }
    let stride = width * 4;
    let rows_per_band = height.div_ceil(bands);
    let divisions = &divisions;
    std::thread::scope(|scope| {
        for (index, chunk) in destination.chunks_mut(rows_per_band * stride).enumerate() {
            let first_row = index * rows_per_band;
            let rows = chunk.len() / stride;
            scope.spawn(move || {
                box_blur_rows_band(source, chunk, width, first_row, rows, radius, divisions);
            });
        }
    });
}

fn box_blur_rows_band(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    first_row: usize,
    rows: usize,
    radius: usize,
    divisions: &[ExactDivision],
) {
    for row in 0..rows {
        let base = (first_row + row) * width;
        let out = row * width;
        let mut sum = [0u32; 4];
        let mut count = 0u32;
        // Seed the window the first output position covers, which is the clamped
        // range `[0, min(radius, width - 1)]`.
        for position in 0..=radius.min(width - 1) {
            add_pixel(source, (base + position) * 4, &mut sum);
            count += 1;
        }
        if width < 2 * radius + 2 {
            for position in 0..width {
                write_average(
                    destination,
                    (out + position) * 4,
                    sum,
                    divisions[count as usize],
                );
                if position >= radius {
                    subtract_pixel(source, (base + position - radius) * 4, &mut sum);
                    count -= 1;
                }
                let entering = position + radius + 1;
                if entering < width {
                    add_pixel(source, (base + entering) * 4, &mut sum);
                    count += 1;
                }
            }
            continue;
        }
        let full = (2 * radius + 1) as u32;
        // The interior is one constant divisor, so it is hoisted out of the loop
        // the frame walks: a table lookup per pixel in the hottest stretch would
        // undo what the division bought.
        let interior_division = divisions[full as usize];
        // Ramp in: the window still grows by one at each step.
        for position in 0..radius {
            write_average(
                destination,
                (out + position) * 4,
                sum,
                divisions[count as usize],
            );
            add_pixel(source, (base + position + radius + 1) * 4, &mut sum);
            count += 1;
        }
        // Interior: the window is `[position - radius, position + radius]`, so it
        // is `full` wide and both edges are inside the line. The last interior
        // position is left out here because the pixel entering it would be the
        // first one of the next row; it is written just after.
        let interior_end = width - radius - 1;
        for position in radius..interior_end {
            write_average(destination, (out + position) * 4, sum, interior_division);
            subtract_pixel(source, (base + position - radius) * 4, &mut sum);
            add_pixel(source, (base + position + radius + 1) * 4, &mut sum);
        }
        write_average(
            destination,
            (out + interior_end) * 4,
            sum,
            interior_division,
        );
        subtract_pixel(source, (base + interior_end - radius) * 4, &mut sum);
        count = full - 1;
        // Ramp out: nothing enters any more, so the window only shrinks.
        for position in interior_end + 1..width {
            write_average(
                destination,
                (out + position) * 4,
                sum,
                divisions[count as usize],
            );
            subtract_pixel(source, (base + position - radius) * 4, &mut sum);
            count -= 1;
        }
    }
}

/// Vertical pass: a running sum per column, advancing one row at a time.
///
/// The accumulators are one `[u32; 4]` per column, so the loop still touches
/// memory in row order. That is the whole point: the prefix form read and wrote
/// one column at a time, which at 1080p strides 7680 bytes between consecutive
/// samples.
///
/// The three stretches are the same as the horizontal pass, for the same reason,
/// and the short-frame case falls back the same way. Measured with them: the
/// vertical pass at 1080p radius 8 went 7.52 ms → 4.67 ms.
fn box_blur_columns(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
) -> Result<(), RenderError> {
    let bands = blur_band_count(width, height, false);
    box_blur_columns_with_bands(source, destination, width, height, radius, bands)
}

/// The vertical pass over `bands` threads, each owning a run of columns.
///
/// A run of columns is not contiguous in memory, so the destination cannot be
/// handed out with `chunks_mut`. It is split row by row instead: each row is
/// cut into the same run boundaries with `split_at_mut`, and a band collects
/// one slice from every row. The borrow checker sees each of those slices as
/// disjoint because they came from one `split_at_mut` chain, so the threads get
/// a split it can prove rather than one they promise.
fn box_blur_columns_with_bands(
    source: &[u8],
    destination: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    bands: usize,
) -> Result<(), RenderError> {
    if height == 0 || width == 0 {
        return Ok(());
    }
    let spans = band_widths(width, bands);
    let stride = width * 4;
    let mut banded: Vec<Vec<&mut [u8]>> = Vec::new();
    banded
        .try_reserve_exact(spans.len())
        .map_err(|_| RenderError::AllocationFailed)?;
    for _ in 0..spans.len() {
        let mut rows: Vec<&mut [u8]> = Vec::new();
        rows.try_reserve_exact(height)
            .map_err(|_| RenderError::AllocationFailed)?;
        banded.push(rows);
    }
    for line in destination.chunks_mut(stride) {
        let mut rest: &mut [u8] = line;
        for (index, band) in banded.iter_mut().enumerate() {
            let (_, columns) = spans[index];
            let (head, tail) = rest.split_at_mut(columns * 4);
            band.push(head);
            rest = tail;
        }
    }
    let divisions = exact_divisions(2 * u32::try_from(radius).unwrap_or(u32::MAX) + 1);
    if spans.len() <= 1 {
        let mut rows = banded.into_iter().next().unwrap_or_default();
        return box_blur_columns_band(
            source, &mut rows, width, 0, width, height, radius, &divisions,
        );
    }
    let divisions = &divisions;
    std::thread::scope(|scope| -> Result<(), RenderError> {
        let mut handles = Vec::with_capacity(spans.len());
        for (index, rows) in banded.into_iter().enumerate() {
            let (first_column, columns) = spans[index];
            handles.push(scope.spawn(move || {
                let mut rows = rows;
                box_blur_columns_band(
                    source,
                    &mut rows,
                    width,
                    first_column,
                    columns,
                    height,
                    radius,
                    divisions,
                )
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(result) => result?,
                Err(_) => {
                    return Err(RenderError::AllocationFailed);
                }
            }
        }
        Ok(())
    })
}

#[allow(clippy::too_many_arguments)]
fn box_blur_columns_band(
    source: &[u8],
    destination: &mut [&mut [u8]],
    width: usize,
    first_column: usize,
    columns: usize,
    height: usize,
    radius: usize,
    divisions: &[ExactDivision],
) -> Result<(), RenderError> {
    let mut sums = Vec::<[u32; 4]>::new();
    sums.try_reserve_exact(columns)
        .map_err(|_| RenderError::AllocationFailed)?;
    sums.resize(columns, [0; 4]);
    let mut counts = Vec::<u32>::new();
    counts
        .try_reserve_exact(columns)
        .map_err(|_| RenderError::AllocationFailed)?;
    counts.resize(columns, 0);

    for row in 0..=radius.min(height - 1) {
        for column in 0..columns {
            add_pixel(
                source,
                (row * width + first_column + column) * 4,
                &mut sums[column],
            );
            counts[column] += 1;
        }
    }
    let full = (2 * radius + 1) as u32;
    // Interior rows: the window spans `[row - radius, row + radius]` exactly, so
    // the divisor is one constant. Written before any sliding so the stretched
    // loops below can assume the sums already cover the first window.
    if height < 2 * radius + 2 {
        for (row, line) in destination.iter_mut().enumerate() {
            let line: &mut [u8] = line;
            for column in 0..columns {
                write_average(
                    line,
                    column * 4,
                    sums[column],
                    divisions[counts[column] as usize],
                );
            }
            if row >= radius {
                for column in 0..columns {
                    subtract_pixel(
                        source,
                        ((row - radius) * width + first_column + column) * 4,
                        &mut sums[column],
                    );
                    counts[column] -= 1;
                }
            }
            let entering = row + radius + 1;
            if entering < height {
                for column in 0..columns {
                    add_pixel(
                        source,
                        (entering * width + first_column + column) * 4,
                        &mut sums[column],
                    );
                    counts[column] += 1;
                }
            }
        }
        return Ok(());
    }
    // Each stretch writes its row and slides the window in the SAME traversal of
    // the columns. Splitting the write from the slide reads and writes the same
    // row slice twice, which measured 6.62 ms at 1080p radius 8 against 1.72 ms
    // when fused — the passes are cheap, the second traversal is not.
    for (row, line) in destination.iter_mut().take(radius).enumerate() {
        let line: &mut [u8] = line;
        let entering = (row + radius + 1) * width + first_column;
        for (column, (sum, count)) in sums.iter_mut().zip(counts.iter_mut()).enumerate() {
            write_average(line, column * 4, *sum, divisions[*count as usize]);
            add_pixel(source, (entering + column) * 4, sum);
            *count += 1;
        }
    }
    let interior_end = height - radius - 1;
    // One divisor for every interior pixel, hoisted out of both loops.
    let interior_division = divisions[full as usize];
    {
        let interior = &mut destination[radius..interior_end];
        for (index, line) in interior.iter_mut().enumerate() {
            let row = radius + index;
            let line: &mut [u8] = line;
            let leaving = (row - radius) * width + first_column;
            let entering = (row + radius + 1) * width + first_column;
            for (column, sum) in sums.iter_mut().enumerate() {
                write_average(line, column * 4, *sum, interior_division);
                subtract_pixel(source, (leaving + column) * 4, sum);
                add_pixel(source, (entering + column) * 4, sum);
            }
        }
    }
    {
        let line: &mut [u8] = &mut *destination[interior_end];
        let leaving = (interior_end - radius) * width + first_column;
        for (column, sum) in sums.iter_mut().enumerate() {
            write_average(line, column * 4, *sum, interior_division);
            subtract_pixel(source, (leaving + column) * 4, sum);
        }
    }
    for (index, line) in destination[interior_end + 1..].iter_mut().enumerate() {
        let row = interior_end + 1 + index;
        let line: &mut [u8] = line;
        let leaving = (row - radius) * width + first_column;
        for (column, (sum, count)) in sums.iter_mut().zip(counts.iter_mut()).enumerate() {
            *count -= 1;
            write_average(line, column * 4, *sum, divisions[*count as usize]);
            subtract_pixel(source, (leaving + column) * 4, sum);
        }
    }
    Ok(())
}

#[inline]
fn add_pixel(source: &[u8], offset: usize, sum: &mut [u32; 4]) {
    for channel in 0..4 {
        sum[channel] += u32::from(source[offset + channel]);
    }
}

#[inline]
fn subtract_pixel(source: &[u8], offset: usize, sum: &mut [u32; 4]) {
    for channel in 0..4 {
        sum[channel] -= u32::from(source[offset + channel]);
    }
}

#[inline]
fn write_average(destination: &mut [u8], offset: usize, sum: [u32; 4], division: ExactDivision) {
    let rounded = sum.map(|channel| channel + division.half());
    destination[offset..offset + 4].copy_from_slice(&[
        division.divide(rounded[0]) as u8,
        division.divide(rounded[1]) as u8,
        division.divide(rounded[2]) as u8,
        division.divide(rounded[3]) as u8,
    ]);
}

/// An integer division that the compiler cannot turn into a multiply, because the
/// divisor is a runtime value.
///
/// Both blur passes divide four sums by a window width on every output pixel. A
/// horizontal line's interior has one constant width, but the edges ramp, and a
/// vertical pass carries one width PER COLUMN — so the divisor is genuinely a
/// variable and the hardware divides 8.3 million times per pass. Measured on the
/// Debian host at 1920x1080 radius 8, replacing that division with a reciprocal
/// multiply plus two corrections took the vertical pass from 14.8 ms to about
/// 9.9 ms and the whole 8 px gaussian from 12.29 to 9.9 ms.
///
/// The reciprocal is rounded UP, so the estimate is never low, and the two
/// conditionals move it by at most one step each way. That makes the result EXACT
/// rather than approximately right, which matters because a blur that rounds one
/// pixel differently on one host is a picture that changed for no reason. The
/// corrections are cheap because they almost never fire: the first quotient is
/// already exact for every divisor that does not divide the shift evenly.
#[derive(Clone, Copy, Debug)]
struct ExactDivision {
    divisor: u32,
    /// `ceil(2^32 / divisor)`, so `(value * reciprocal) >> 32` is never below the
    /// true quotient.
    reciprocal: u64,
}

impl ExactDivision {
    /// The division by `divisor`, which must not be zero.
    ///
    /// `divisor = 1` gives a reciprocal of exactly `2^32`, which is why this is a
    /// 64-bit field rather than a `u32` with a shift.
    const fn new(divisor: u32) -> Self {
        debug_assert!(divisor != 0);
        Self {
            divisor,
            reciprocal: ((1u128 << 32).div_ceil(divisor as u128)) as u64,
        }
    }

    const fn half(self) -> u32 {
        self.divisor / 2
    }

    /// `value / divisor`, exactly.
    #[inline]
    fn divide(self, value: u32) -> u32 {
        let mut quotient = ((u64::from(value) * self.reciprocal) >> 32) as u32;
        if u64::from(quotient) * u64::from(self.divisor) > u64::from(value) {
            quotient -= 1;
        }
        if u64::from(quotient + 1) * u64::from(self.divisor) <= u64::from(value) {
            quotient += 1;
        }
        quotient
    }
}

/// The per-layer uniform: six `vec4`s, 96 bytes.
///
/// `mask` is `None` for a layer with no mask, which is stored as shape code 0 so
/// the shader returns full coverage instead of branching around a bind group it
/// does not have.
/// Bytes in one layer's settings uniform: eight vec4s of transform, crop,
/// opacity, mask, key and pin data.
///
/// It grew from 128 to 160 when the corner pin landed. The alternative was a
/// second bind group, which would have meant a second buffer, a second layout
/// and a second bind-group constructor on both the packed and the NV12 path for
/// eight floats — and the layouts here already say `min_binding_size: None`, so a
/// larger buffer needs no descriptor change at all.
const LAYER_SETTINGS_BYTES: usize = 160;

/// Eight layer properties, packed. A parameter struct would move this list
/// rather than shorten it: every caller has the values in hand, and two of the
/// three call sites pass `None` for four of them.
#[allow(clippy::too_many_arguments)]
fn layer_settings_uniform(
    transform: Transform,
    crop: Crop,
    opacity: Opacity,
    blend: BlendMode,
    mask: Option<Mask>,
    key: Option<ChromaKey>,
    pin: Option<CornerPin>,
    size: RenderSize,
) -> [u8; LAYER_SETTINGS_BYTES] {
    let angle = (transform.rotation_milli_degrees as f32 / 1_000.0).to_radians();
    let mask = mask.filter(|mask| !mask.is_identity());
    let mask_rect = mask.map_or([0.0, 0.0, 1.0, 1.0], |mask| {
        [
            mask.centre_x_basis_points as f32 / 10_000.0,
            mask.centre_y_basis_points as f32 / 10_000.0,
            mask.width_basis_points as f32 / 10_000.0,
            mask.height_basis_points as f32 / 10_000.0,
        ]
    });
    let mask_params = mask.map_or([0.0, 0.0, 0.0, 0.0], |mask| {
        [
            mask.shape.shader_code() as f32,
            (mask.rotation_milli_degrees as f32 / 1_000.0).to_radians(),
            mask.feather_basis_points as f32 / 10_000.0,
            if mask.inverted { 1.0 } else { 0.0 },
        ]
    });
    // The key's own chroma, in the same CbCr space the shader computes a
    // pixel's chroma in, so the two numbers are directly comparable.
    let key = key.filter(|key| !key.removes_nothing());
    let key_chroma = key.map_or([0.0, 0.0, 0.0, 0.0], |key| {
        let (red, green, blue) = (
            f32::from(key.red) / 255.0,
            f32::from(key.green) / 255.0,
            f32::from(key.blue) / 255.0,
        );
        [
            -0.168_736 * red - 0.331_264 * green + 0.5 * blue,
            0.5 * red - 0.418_688 * green - 0.081_312 * blue,
            key.similarity_basis_points as f32 / 10_000.0,
            key.smoothness_basis_points as f32 / 10_000.0,
        ]
    });
    let key_params = [
        key.map_or(0.0, |key| key.spill_basis_points as f32 / 10_000.0),
        0.0,
        0.0,
        0.0,
    ];
    // The pin is an identity transform when absent, not a flag: the identity
    // homography divides by one and leaves the point where it was, so the
    // shader has one path and an unpinned layer costs it a few multiplies
    // rather than a branch.
    let pin = pin.filter(|pin| !pin.is_identity());
    let homography = pin
        .and_then(|pin| pin.homography())
        .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    let pin_rows = [homography[0], homography[1], homography[2], homography[6]];
    let values = [
        transform.x_milli_canvas as f32 / 500.0,
        -(transform.y_milli_canvas as f32) / 500.0,
        transform.scale_x_milli as f32 / 1_000.0,
        transform.scale_y_milli as f32 / 1_000.0,
        angle,
        transform.anchor_x_basis_points as f32 / 10_000.0,
        transform.anchor_y_basis_points as f32 / 10_000.0,
        size.width() as f32 / size.height() as f32,
        crop.left_basis_points as f32 / 10_000.0,
        crop.top_basis_points as f32 / 10_000.0,
        crop.right_basis_points as f32 / 10_000.0,
        crop.bottom_basis_points as f32 / 10_000.0,
        opacity.basis_points as f32 / 10_000.0,
        blend.shader_code() as f32,
        0.0,
        0.0,
        mask_rect[0],
        mask_rect[1],
        mask_rect[2],
        mask_rect[3],
        mask_params[0],
        mask_params[1],
        mask_params[2],
        mask_params[3],
        key_chroma[0],
        key_chroma[1],
        key_chroma[2],
        key_chroma[3],
        key_params[0],
        key_params[1],
        key_params[2],
        key_params[3],
        pin_rows[0],
        pin_rows[1],
        pin_rows[2],
        pin_rows[3],
        homography[3],
        homography[4],
        homography[5],
        homography[7],
    ];
    let mut bytes = [0; LAYER_SETTINGS_BYTES];
    for (index, value) in values.into_iter().enumerate() {
        let offset = index * 4;
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// An owned GPU render target and its immutable runtime metadata.
///
/// Dropping this value releases the wgpu texture through normal RAII. No
/// native backend handle is exposed or serialized.
pub struct RenderedFrame {
    snapshot: RenderSnapshot,
    surface: PreviewSurface,
    descriptor: FrameDescriptor,
    target: RenderTarget,
}

impl RenderedFrame {
    pub const fn snapshot(&self) -> RenderSnapshot {
        self.snapshot
    }

    pub const fn surface(&self) -> PreviewSurface {
        self.surface
    }

    pub const fn descriptor(&self) -> &FrameDescriptor {
        &self.descriptor
    }
}

impl fmt::Debug for RenderedFrame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderedFrame")
            .field("snapshot", &self.snapshot)
            .field("surface", &self.surface)
            .field("descriptor", &self.descriptor)
            .finish_non_exhaustive()
    }
}

struct RenderTarget {
    texture: wgpu::Texture,
}

/// Tightly-packed CPU pixels produced only by an explicit offscreen readback.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OffscreenReadback {
    surface: PreviewSurface,
    pixels: Vec<u8>,
}

impl OffscreenReadback {
    pub const fn surface(&self) -> PreviewSurface {
        self.surface
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Takes the pixels out of the readback.
    ///
    /// An export hands this frame straight to the writer, so copying it once
    /// more would move 8.3 MB of a 1080p frame for nothing.
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }
}

fn align_to_copy_row(bytes_per_row: u32) -> Result<u32, RenderError> {
    const ALIGNMENT: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let aligned = bytes_per_row
        .checked_add(ALIGNMENT - 1)
        .ok_or(RenderError::ReadbackSizeOverflow)?
        / ALIGNMENT
        * ALIGNMENT;
    Ok(aligned)
}

#[derive(Debug)]
pub enum RenderError {
    NoCompiledBackend,
    AdapterUnavailable {
        message: String,
    },
    DeviceUnavailable {
        message: String,
    },
    ViewerSurfaceNotImplemented,
    InvalidSourceFrame,
    InvalidVideoSettings,
    /// An adjustment layer was asked for through an NV12 readback, which the
    /// segmented path cannot deliver yet.
    ///
    /// An explicit error rather than an ungraded frame: an export that silently
    /// dropped a grade would be a wrong picture with nothing to notice.
    AdjustmentLayerNv12Unsupported,
    AllocationFailed,
    SourceSizeExceedsDeviceLimit {
        width: u32,
        height: u32,
        limit: u32,
    },
    SizeExceedsDeviceLimit {
        size: RenderSize,
        limit: u32,
    },
    ReadbackSizeOverflow,
    OddSizeForNv12 {
        size: RenderSize,
    },
    DevicePoll {
        message: String,
    },
    ReadbackMap {
        message: String,
    },
    FrameDescriptor {
        message: String,
    },
    /// A shader a person wrote could not be drawn: its own refusal, with the code the
    /// checker or the device gave it, so a caller names the shader rather than a stage.
    UserShader {
        message: String,
        code: &'static str,
    },
}

impl RenderError {
    /// A stable code for a caller that has to report the failure.
    ///
    /// The user-shader variant carries the SHADER's own code rather than a generic one,
    /// so a caller can say which of the six contract refusals it was without parsing a
    /// sentence.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UserShader { code, .. } => code,
            Self::NoCompiledBackend => "RENDER_NO_BACKEND",
            Self::AdapterUnavailable { .. } => "RENDER_NO_ADAPTER",
            Self::DeviceUnavailable { .. } => "RENDER_NO_DEVICE",
            Self::ViewerSurfaceNotImplemented => "RENDER_VIEWER_SURFACE",
            Self::InvalidSourceFrame => "RENDER_INVALID_SOURCE",
            Self::InvalidVideoSettings => "RENDER_INVALID_SETTINGS",
            Self::AdjustmentLayerNv12Unsupported => "RENDER_ADJUSTMENT_NV12",
            Self::AllocationFailed => "RENDER_ALLOCATION_FAILED",
            Self::SourceSizeExceedsDeviceLimit { .. } => "RENDER_SOURCE_TOO_LARGE",
            Self::SizeExceedsDeviceLimit { .. } => "RENDER_SIZE_TOO_LARGE",
            Self::ReadbackSizeOverflow => "RENDER_READBACK_OVERFLOW",
            Self::OddSizeForNv12 { .. } => "RENDER_ODD_SIZE_NV12",
            Self::DevicePoll { .. } => "RENDER_DEVICE_POLL",
            Self::ReadbackMap { .. } => "RENDER_READBACK_MAP",
            Self::FrameDescriptor { .. } => "RENDER_FRAME_DESCRIPTOR",
        }
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCompiledBackend => {
                formatter.write_str("no wgpu backend is compiled for this target")
            }
            Self::AdapterUnavailable { message } => {
                write!(formatter, "no usable wgpu adapter: {message}")
            }
            Self::DeviceUnavailable { message } => {
                write!(formatter, "could not create wgpu device: {message}")
            }
            Self::ViewerSurfaceNotImplemented => formatter
                .write_str("viewer surface rendering is reserved for the viewer checkpoint"),
            Self::AdjustmentLayerNv12Unsupported => formatter
                .write_str("an adjustment layer cannot be read back as NV12 yet; render it packed"),
            Self::InvalidSourceFrame => {
                formatter.write_str("viewer source frame has an invalid size or pixel buffer")
            }
            Self::InvalidVideoSettings => {
                formatter.write_str("video settings are outside their supported range")
            }
            Self::AllocationFailed => {
                formatter.write_str("could not allocate bounded RGBA processing memory")
            }
            Self::SourceSizeExceedsDeviceLimit {
                width,
                height,
                limit,
            } => write!(
                formatter,
                "viewer source size {width}x{height} exceeds the device texture limit {limit}"
            ),
            Self::SizeExceedsDeviceLimit { size, limit } => write!(
                formatter,
                "render size {}x{} exceeds the device texture limit {limit}",
                size.width(),
                size.height()
            ),
            Self::ReadbackSizeOverflow => formatter.write_str("render readback size overflowed"),
            Self::OddSizeForNv12 { size } => write!(
                formatter,
                "NV12 needs even dimensions, got {}x{}",
                size.width(),
                size.height()
            ),
            Self::DevicePoll { message } => write!(formatter, "wgpu device poll failed: {message}"),
            Self::ReadbackMap { message } => {
                write!(formatter, "wgpu readback mapping failed: {message}")
            }
            Self::UserShader { message, .. } => formatter.write_str(message),
            Self::FrameDescriptor { message } => {
                write!(formatter, "could not describe rendered frame: {message}")
            }
        }
    }
}

impl Error for RenderError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device the whole binary shares, and the lock the application renders under.
    ///
    /// Twelve lanes in this module used to call `RenderDevice::new()` themselves, so a
    /// `cargo test -p or_render --lib` run put a dozen threads on one adapter at once —
    /// a shape the product never has, because `PreviewRuntime` renders under a `Mutex`.
    /// On this Debian host that intermittently CRASHES the binary: the full workspace
    /// run exited 101 with `SIGSEGV: invalid memory reference`, ZERO failed assertions
    /// and 33 binaries already green, while `cargo test -p or_render --lib` alone passed.
    ///
    /// The integration tests' `support::device()` solved exactly this in `e84e8ef0` and
    /// the lib lanes were left behind. The guard is returned WITH the device and must be
    /// bound to a name that lives as long as the lane: binding it to `_` drops it at once
    /// and restores the race silently.
    fn shared_device() -> Option<(&'static RenderDevice, std::sync::MutexGuard<'static, ()>)> {
        static DEVICE: std::sync::OnceLock<Result<RenderDevice, String>> =
            std::sync::OnceLock::new();
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let device = DEVICE
            .get_or_init(|| block_on(RenderDevice::new()).map_err(|error| error.to_string()))
            .as_ref()
            .map_err(String::as_str)
            .ok()?;
        // A poisoned lock means an earlier lane panicked while holding it; the device is
        // still usable, and failing every later lane for one panic would hide them.
        let guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        Some((device, guard))
    }
    fn layer_test_picture(width: u32, height: u32) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let alpha = if (x + y) % 37 == 0 {
                    ((x * 255) / width) as u8
                } else {
                    255
                };
                pixels.push(((x * 7 + y * 3) % 256) as u8);
                pixels.push(((x * 5 + y * 11) % 256) as u8);
                pixels.push(((x * 13 + y * 2) % 256) as u8);
                pixels.push(alpha);
            }
        }
        pixels
    }

    fn layer_grade_fixture() -> (
        Vec<EffectReference>,
        or_core::ColourWheels,
        or_core::ToneCurves,
        or_core::Lut,
    ) {
        use or_core::{ColourWheel, ColourWheels, CurvePoint, ToneCurve, ToneCurves};
        let effects = vec![
            EffectReference::Brightness { amount_milli: 100 },
            EffectReference::Contrast {
                amount_milli: 1_150,
            },
            EffectReference::Saturation {
                amount_milli: 1_300,
            },
            EffectReference::Vignette {
                amount_milli: 3_200,
            },
        ];
        let wheels = ColourWheels {
            shadows: ColourWheel {
                blue_amber: -2_000,
                green_magenta: 1_000,
                luma_codes: -4,
            },
            midtones: ColourWheel::NEUTRAL,
            highlights: ColourWheel {
                blue_amber: 3_000,
                green_magenta: -1_000,
                luma_codes: 5,
            },
        };
        let curve = ToneCurve::new(vec![
            CurvePoint::new(0, 0),
            CurvePoint::new(64, 52),
            CurvePoint::new(128, 140),
            CurvePoint::new(192, 210),
            CurvePoint::new(255, 255),
        ])
        .expect("valid curve");
        let curves = ToneCurves {
            master: curve.clone(),
            red: curve,
            ..ToneCurves::default()
        };
        let lut = or_core::Lut::parse_cube(
            "TITLE \"swap\"\nLUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n",
        )
        .expect("valid cube");
        (effects, wheels, curves, lut)
    }

    #[test]
    fn gpu_layer_grade_matches_cpu_stack_when_adapter_is_available() {
        let Some((device, _guard)) = shared_device() else {
            return;
        };
        let (width, height) = (96_u32, 64_u32);
        let pixels = layer_test_picture(width, height);
        let (effects, wheels, curves, lut) = layer_grade_fixture();
        let grade = GradeControls {
            wheels: Some(&wheels),
            curves: Some(&curves),
            lut: Some((&lut, 7_500)),
        };
        let transitions = [VisualTransition {
            kind: TransitionKind::CrossDissolve,
            visibility_basis_points: 6_000,
            entering: true,
        }];
        let cpu = process_visual_rgba_fully_graded(
            width,
            height,
            &pixels,
            &effects,
            0,
            &transitions,
            RenderScale::UNITY,
            grade,
        )
        .expect("cpu stack draws");
        let request = LayerRequest {
            effects: &effects,
            bypassed: 0,
            transitions: &transitions,
            scale: RenderScale::UNITY,
            grade,
            track_effects: &[],
            track_bypassed: 0,
        };
        let prepared = device
            .prepare_layer(
                LayerImage::Pixels {
                    width,
                    height,
                    pixels: &pixels,
                },
                &request,
            )
            .expect("gpu prepare succeeds")
            .expect("the stack is drawable on the device");
        let size = RenderSize::new(width, height).unwrap();
        let gpu = device
            .readback_texture(prepared.texture(), size)
            .expect("readback");
        let mut max_diff = 0_i32;
        let mut differing = 0_usize;
        let mut squared = 0.0_f64;
        for (left, right) in cpu.iter().zip(&gpu) {
            let diff = (i32::from(*left) - i32::from(*right)).abs();
            if diff != 0 {
                differing += 1;
                max_diff = max_diff.max(diff);
            }
            squared += f64::from(diff).powi(2);
        }
        let mse = squared / (cpu.len() as f64 * 255.0 * 255.0);
        let psnr = if mse == 0.0 {
            f64::INFINITY
        } else {
            -10.0 * mse.log10()
        };
        assert!(
            max_diff <= 2 && psnr >= 48.0,
            "gpu layer grade differed: max_diff={max_diff} differing={differing} psnr={psnr:.2} dB"
        );
    }

    #[test]
    fn gpu_layer_blur_and_clarity_match_cpu_when_adapter_is_available() {
        let Some((device, _guard)) = shared_device() else {
            return;
        };
        let (width, height) = (160_u32, 96_u32);
        let pixels = layer_test_picture(width, height);
        let effects = vec![
            EffectReference::GaussianBlur {
                radius_milli: 3_000,
            },
            EffectReference::Saturation {
                amount_milli: 1_300,
            },
            EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 8_000,
            },
            EffectReference::GaussianBlur {
                radius_milli: 5_000,
            },
        ];
        let grade = GradeControls::default();
        let cpu = process_visual_rgba_fully_graded(
            width,
            height,
            &pixels,
            &effects,
            0,
            &[],
            RenderScale::UNITY,
            grade,
        )
        .expect("cpu stack draws");
        let request = LayerRequest {
            effects: &effects,
            bypassed: 0,
            transitions: &[],
            scale: RenderScale::UNITY,
            grade,
            track_effects: &[],
            track_bypassed: 0,
        };
        let prepared = device
            .prepare_layer(
                LayerImage::Pixels {
                    width,
                    height,
                    pixels: &pixels,
                },
                &request,
            )
            .expect("gpu prepare succeeds")
            .expect("the neighbourhood stack is drawable on the device");
        let size = RenderSize::new(width, height).unwrap();
        let gpu = device
            .readback_texture(prepared.texture(), size)
            .expect("readback");
        let differing = cpu.iter().zip(&gpu).filter(|(a, b)| a != b).count();
        let max_diff = cpu
            .iter()
            .zip(&gpu)
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max()
            .unwrap_or(0);
        assert_eq!(
            differing, 0,
            "gpu blur/clarity differed: differing={differing} max_diff={max_diff}"
        );
    }

    #[test]
    fn gpu_layer_transitions_match_cpu_when_adapter_is_available() {
        let Some((device, _guard)) = shared_device() else {
            return;
        };
        let (width, height) = (96_u32, 64_u32);
        let pixels = layer_test_picture(width, height);
        let cases = [
            (TransitionKind::CrossDissolve, 6_000, true),
            (TransitionKind::CrossDissolve, 2_500, false),
            (TransitionKind::FadeThroughBlack, 3_000, true),
            (TransitionKind::FadeThroughWhite, 7_500, false),
            (TransitionKind::Wipe, 4_000, true),
            (TransitionKind::WipeDiagonal, 5_000, false),
            (TransitionKind::IrisCircle, 4_500, true),
            (TransitionKind::BarnDoor, 6_000, true),
            (TransitionKind::WipeRadial, 4_000, false),
            (TransitionKind::PushLeft, 3_000, true),
            (TransitionKind::Glitch, 4_000, true),
            (TransitionKind::WhipPan, 4_000, true),
            (TransitionKind::LightLeak, 4_000, true),
            (TransitionKind::FilmBurn, 4_000, true),
            (TransitionKind::Morph, 5_000, true),
        ];
        for (kind, visibility_basis_points, entering) in cases {
            let transitions = [VisualTransition {
                kind,
                visibility_basis_points,
                entering,
            }];
            let grade = GradeControls::default();
            let cpu = process_visual_rgba_fully_graded(
                width,
                height,
                &pixels,
                &[],
                0,
                &transitions,
                RenderScale::UNITY,
                grade,
            )
            .expect("cpu transition draws");
            let request = LayerRequest {
                effects: &[],
                bypassed: 0,
                transitions: &transitions,
                scale: RenderScale::UNITY,
                grade,
                track_effects: &[],
                track_bypassed: 0,
            };
            let prepared = device
                .prepare_layer(
                    LayerImage::Pixels {
                        width,
                        height,
                        pixels: &pixels,
                    },
                    &request,
                )
                .expect("gpu prepare succeeds")
                .expect("the transition is drawable on the device");
            let size = RenderSize::new(width, height).unwrap();
            let gpu = device
                .readback_texture(prepared.texture(), size)
                .expect("readback");
            let mut max_diff = 0_i32;
            let mut differing = 0_usize;
            for (left, right) in cpu.iter().zip(&gpu) {
                let diff = (i32::from(*left) - i32::from(*right)).abs();
                if diff != 0 {
                    differing += 1;
                    max_diff = max_diff.max(diff);
                }
            }
            assert!(
                max_diff <= 2,
                "{kind:?} differed: max_diff={max_diff} differing={differing}"
            );
        }
    }

    #[test]
    fn gpu_yuv10_conversion_writes_both_layouts_when_adapter_is_available() {
        let Some((device, _guard)) = shared_device() else {
            return;
        };
        let (width, height) = (16_u32, 8_u32);
        let pixels = layer_test_picture(width, height);
        let size = RenderSize::new(width, height).unwrap();
        let p010 = device
            .yuv10_from_pixels(size, &pixels, Yuv10Layout::P010Le)
            .expect("p010 conversion");
        let planar = device
            .yuv10_from_pixels(size, &pixels, Yuv10Layout::Yuv420P10Le)
            .expect("planar conversion");
        assert_eq!(p010.plane_count(), 2);
        assert_eq!(planar.plane_count(), 3);
        let luma_bytes = (width * height * 2) as usize;
        assert_eq!(p010.plane(0).unwrap().len(), luma_bytes);
        assert_eq!(p010.plane(1).unwrap().len(), luma_bytes / 2);
        assert_eq!(planar.plane(0).unwrap().len(), luma_bytes);
        assert_eq!(planar.plane(1).unwrap().len(), luma_bytes / 4);
        assert_eq!(planar.plane(2).unwrap().len(), luma_bytes / 4);
        let p010_luma = p010.plane(0).unwrap();
        let planar_luma = planar.plane(0).unwrap();
        for sample in 0..(width * height) as usize {
            let p = u16::from_le_bytes([p010_luma[sample * 2], p010_luma[sample * 2 + 1]]);
            let q = u16::from_le_bytes([planar_luma[sample * 2], planar_luma[sample * 2 + 1]]);
            assert!(p <= 1023 << 6, "p010 sample out of range: {p}");
            assert!(
                (64..=940).contains(&q),
                "planar luma outside BT.709 limited: {q}"
            );
            assert_eq!(p, q << 6, "p010 must be the same 10-bit value left-aligned");
        }
    }

    /// The plan's own arithmetic, in the two shapes the compositor lanes prove.
    ///
    /// The lanes read a pass COUNT off the device, which answers "did the device
    /// draw it" but not "was the shape right". These two pin the shape: two stages
    /// with a run on each side is three steps and nine passes, and a stage whose
    /// radius scaled to zero costs nothing at all.
    #[test]
    fn a_plan_counts_the_passes_its_steps_cost() {
        let pointwise = PlanStep::Pointwise(vec![
            EffectReference::Brightness { amount_milli: 100 },
            EffectReference::Contrast {
                amount_milli: 1_100,
            },
        ]);
        let sharpen = PlanStep::Stage(NeighbourhoodStage::Sharpen {
            radius: 3,
            amount: 0.6,
        });
        let clarity = PlanStep::Stage(NeighbourhoodStage::Clarity {
            radius: 8,
            amount: 0.5,
        });
        let two_stages = BoundaryPlan {
            steps: vec![pointwise, sharpen, PlanStep::Pointwise(Vec::new()), clarity],
        };
        assert_eq!(two_stages.steps.len(), 4);
        // One run, four sharpen passes, one empty run, three clarity passes.
        assert_eq!(two_stages.passes(), 9);
        assert_eq!(NeighbourhoodStage::Nothing.passes(), 0);
        assert_eq!(NeighbourhoodStage::Blur(4).passes(), 2);
        assert_eq!(
            NeighbourhoodStage::Grain {
                amount: 1.0,
                cell: 2
            }
            .passes(),
            1
        );
    }

    use or_core::{Crop, Opacity, ProjectDocument, RationalTime, TimeRange, Transform};
    use std::{
        future::Future,
        pin::Pin,
        sync::Arc,
        task::{Context, Poll, Wake, Waker},
        thread,
        time::Duration,
    };

    fn time(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    fn snapshot() -> RenderSnapshot {
        let project = ProjectDocument::new("synthetic");
        RenderSnapshot::new(
            project.id(),
            project.revision(),
            TimeRange::new(time(1, 24), time(1, 24)).unwrap(),
        )
    }

    fn render_size(width: u32, height: u32) -> RenderSize {
        RenderSize::new(width, height).unwrap()
    }

    /// The pin travels in the last two vec4s of the layer uniform, so the
    /// packing is checked against the shader's own reading of it rather than
    /// against the writer's intention.
    #[test]
    fn the_pin_travels_in_the_two_trailing_rows_of_the_layer_uniform() {
        let size = render_size(1_920, 1_080);
        let pin = or_core::CornerPin {
            top_left: or_core::Corner::new(1_500, 1_200),
            top_right: or_core::Corner::new(8_500, 1_200),
            ..or_core::CornerPin::IDENTITY
        };
        let homography = pin.homography().expect("the corners form a quad");
        let uniform = layer_settings_uniform(
            Transform::IDENTITY,
            Crop::NONE,
            Opacity::OPAQUE,
            BlendMode::Normal,
            None,
            None,
            Some(pin),
            size,
        );
        let row = |index: usize| {
            let offset = index * 16;
            let mut values = [0.0_f32; 4];
            for (slot, value) in values.iter_mut().enumerate() {
                let at = offset + slot * 4;
                *value = f32::from_le_bytes(uniform[at..at + 4].try_into().expect("four bytes"));
            }
            values
        };
        assert_eq!(uniform.len(), LAYER_SETTINGS_BYTES);
        // `pin_x` is `[a, b, c, g]`, `pin_y` is `[d, e, f, h]`, in that order.
        assert_eq!(
            row(8),
            [homography[0], homography[1], homography[2], homography[6]]
        );
        assert_eq!(
            row(9),
            [homography[3], homography[4], homography[5], homography[7]]
        );
    }

    /// A layer with no pin writes the identity homography, which is the only
    /// thing that lets the shader keep one path for both cases.
    #[test]
    fn a_layer_without_a_pin_carries_the_identity_homography() {
        let size = render_size(640, 360);
        let uniform = layer_settings_uniform(
            Transform::IDENTITY,
            Crop::NONE,
            Opacity::OPAQUE,
            BlendMode::Normal,
            None,
            None,
            Some(or_core::CornerPin::IDENTITY),
            size,
        );
        let row = |index: usize| {
            let offset = index * 16;
            let mut values = [0.0_f32; 4];
            for (slot, value) in values.iter_mut().enumerate() {
                let at = offset + slot * 4;
                *value = f32::from_le_bytes(uniform[at..at + 4].try_into().expect("four bytes"));
            }
            values
        };
        assert_eq!(row(8), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(row(9), [0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn render_graph_inputs_and_viewer_contract_are_handle_only() {
        let size = render_size(3, 2);
        let handle = ViewerSurfaceHandle::new(7);
        let contract = ViewerSurfaceContract::new(handle, size, RenderFormat::Rgba8Unorm);
        assert_eq!(contract.handle().value(), 7);
        assert_eq!(
            contract.surface().target(),
            PreviewSurfaceTarget::Viewer(handle)
        );

        let input = RenderGraphInput::new(
            snapshot(),
            PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
            SyntheticScene::solid(SyntheticColor::GREEN),
        );
        assert_eq!(input.surface().size(), size);
        assert_eq!(input.scene().clear_color(), SyntheticColor::GREEN);
        assert_eq!(input.snapshot().requested_range().start(), time(1, 24));
    }

    /// The fused un-premultiply divides the average EXACTLY ONCE per pixel.
    ///
    /// The contrast pass used to read a frame-wide un-premultiplied average and now
    /// divides its own band's average first. Two things can go wrong and neither is
    /// visible in a picture: a layout that overlapped or skipped rows would divide
    /// twice or not at all, and a band that never divided would work from
    /// premultiplied luminance — which is darker than the picture, so it would
    /// sharpen the wrong edges rather than fail.
    ///
    /// So the lane states both halves directly. Passing the RAW premultiplied bytes
    /// as the average must produce the same frame as computing the contrast by hand
    /// from the DIVIDED bytes; and the real band splits must all agree.
    #[test]
    fn a_fused_un_premultiply_divides_the_average_exactly_once() {
        let (width, height) = (257_u32, 61_u32);
        let mut source = Vec::with_capacity((width * height * 4) as usize);
        let mut state = 0x9e37_79b9_u64;
        for _ in 0..(width * height) {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let alpha = 96 + (state >> 33) as u8 % 160;
            // Premultiplied, as a decoded frame is: colour never exceeds alpha.
            source.extend_from_slice(&[
                (state >> 41) as u8 % alpha,
                (state >> 49) as u8 % alpha,
                (state >> 57) as u8 % alpha,
                alpha,
            ]);
        }
        let divided = {
            let mut averages = source.clone();
            un_premultiply_in_place(&mut averages);
            averages
        };
        // The hand-computed answer: the same contrast the band draws, from the
        // DIVIDED average and the same rounding, written here so the band cannot
        // agree with its own defect.
        let amount = 0.8_f32;
        let expected = {
            let mut frame = source.clone();
            for (pixel, average) in frame
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(divided.as_chunks::<4>().0)
            {
                let luma = |p: &[u8]| {
                    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
                };
                let shift = amount * (luma(pixel) - luma(average));
                for channel in &mut pixel[..3] {
                    *channel = (f32::from(*channel) + shift).round().clamp(0.0, 255.0) as u8;
                }
            }
            frame
        };
        let mut actual = source.clone();
        let mut raw_average = source.clone();
        clarity_band(&mut actual, &mut raw_average, amount);
        let differing = expected
            .iter()
            .zip(&actual)
            .filter(|(left, right)| left != right)
            .count();
        assert_eq!(
            differing, 0,
            "clarity divided its average into {differing} bytes that a single \
             un-premultiply does not explain"
        );
        // And the band splits the real pipeline uses all answer the same frame.
        let mut serial = source.clone();
        SHADOW_BAND_OVERRIDE.store(1, std::sync::atomic::Ordering::Relaxed);
        clarity_pixels(&mut serial, &mut None, width, height, 3, 8_000).expect("one band");
        for bands in [2_usize, 3, 5, 8] {
            let mut banded = source.clone();
            SHADOW_BAND_OVERRIDE.store(bands, std::sync::atomic::Ordering::Relaxed);
            clarity_pixels(&mut banded, &mut None, width, height, 3, 8_000).expect("banded");
            let differing = serial
                .iter()
                .zip(&banded)
                .filter(|(left, right)| left != right)
                .count();
            assert_eq!(differing, 0, "{bands} bands changed {differing} bytes");
        }
        SHADOW_BAND_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn copy_row_alignment_is_deterministic() {
        assert_eq!(align_to_copy_row(4).unwrap(), 256);
        assert_eq!(align_to_copy_row(256).unwrap(), 256);
        assert_eq!(align_to_copy_row(257).unwrap(), 512);
    }

    #[test]
    fn viewer_render_composites_video_pixels_through_wgpu_when_adapter_is_available() {
        let layer_pixels = [255, 16, 8, 255].repeat(4);
        let layer = RgbaVideoLayer::new(2, 2, &layer_pixels).unwrap();
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu viewer test: no usable device on this host");
            return;
        };

        let rendered = renderer
            .render_rgba_layers(snapshot(), render_size(2, 2), &[layer])
            .unwrap();

        assert_eq!(rendered.pixels(), &layer_pixels);
    }

    #[test]
    fn viewer_render_accepts_2560x1440_sources_when_adapter_allows_them() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu large-source test: no usable device on this host");
            return;
        };
        if renderer.limits().max_texture_dimension_2d < 2560 {
            eprintln!("skipping wgpu large-source test: adapter limit is below 2560");
            return;
        }

        let source_pixels = vec![0_u8; 2560 * 1440 * 4];
        let layer = RgbaVideoLayer::new(2560, 1440, &source_pixels).unwrap();
        let rendered = renderer
            .render_rgba_layers(snapshot(), render_size(16, 9), &[layer])
            .unwrap();

        assert_eq!(rendered.pixels().len(), 16 * 9 * 4);
    }

    #[test]
    fn viewer_render_applies_crop_opacity_and_transform_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu visual settings test: no usable device on this host");
            return;
        };

        let split_pixels = [
            255, 0, 0, 255, 0, 255, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255,
        ];
        let cropped_layer = RgbaVideoLayer::new(2, 2, &split_pixels)
            .unwrap()
            .with_visual_settings(
                Transform::IDENTITY,
                Crop {
                    left_basis_points: 5_000,
                    ..Crop::NONE
                },
                Opacity {
                    basis_points: 5_000,
                },
            )
            .unwrap();
        let cropped = renderer
            .render_rgba_layers(snapshot(), render_size(2, 2), &[cropped_layer])
            .unwrap();
        let first = &cropped.pixels()[..4];
        let second = &cropped.pixels()[4..8];
        assert!(first[0].abs_diff(32) <= 2, "first pixel: {first:?}");
        assert!(first[1].abs_diff(96) <= 2, "first pixel: {first:?}");
        assert!(second[0] <= 1, "second pixel: {second:?}");
        assert!(second[1].abs_diff(128) <= 2, "second pixel: {second:?}");
        assert_eq!(first[3], 255);
        assert_eq!(second[3], 255);

        let rotated_layer = RgbaVideoLayer::new(2, 2, &split_pixels)
            .unwrap()
            .with_visual_settings(
                Transform {
                    rotation_milli_degrees: 180_000,
                    ..Transform::IDENTITY
                },
                Crop::NONE,
                Opacity::OPAQUE,
            )
            .unwrap();
        let rotated = renderer
            .render_rgba_layers(snapshot(), render_size(2, 2), &[rotated_layer])
            .unwrap();
        assert_eq!(&rotated.pixels()[..4], &[0, 255, 0, 255]);
        assert_eq!(&rotated.pixels()[4..8], &[255, 0, 0, 255]);

        let solid_pixels = [255, 0, 0, 255].repeat(4);
        let translated_layer = RgbaVideoLayer::new(2, 2, &solid_pixels)
            .unwrap()
            .with_visual_settings(
                Transform {
                    x_milli_canvas: 500,
                    ..Transform::IDENTITY
                },
                Crop::NONE,
                Opacity::OPAQUE,
            )
            .unwrap();
        let translated = renderer
            .render_rgba_layers(snapshot(), render_size(2, 2), &[translated_layer])
            .unwrap();
        assert_eq!(&translated.pixels()[..4], &[0, 0, 0, 255]);
        assert_eq!(&translated.pixels()[4..8], &[255, 0, 0, 255]);

        let scaled_layer = RgbaVideoLayer::new(2, 2, &solid_pixels)
            .unwrap()
            .with_visual_settings(
                Transform {
                    scale_x_milli: 500,
                    ..Transform::IDENTITY
                },
                Crop::NONE,
                Opacity::OPAQUE,
            )
            .unwrap();
        let scaled = renderer
            .render_rgba_layers(snapshot(), render_size(4, 2), &[scaled_layer])
            .unwrap();
        assert_eq!(&scaled.pixels()[..4], &[0, 0, 0, 255]);
        assert_eq!(&scaled.pixels()[4..8], &[255, 0, 0, 255]);

        let anchored_layer = RgbaVideoLayer::new(2, 2, &solid_pixels)
            .unwrap()
            .with_visual_settings(
                Transform {
                    scale_x_milli: 500,
                    anchor_x_basis_points: 0,
                    ..Transform::IDENTITY
                },
                Crop::NONE,
                Opacity::OPAQUE,
            )
            .unwrap();
        let anchored = renderer
            .render_rgba_layers(snapshot(), render_size(4, 2), &[anchored_layer])
            .unwrap();
        assert_eq!(&anchored.pixels()[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn viewer_render_rejects_invalid_rgba_layers_before_gpu_use() {
        assert!(matches!(
            RgbaVideoLayer::new(2, 2, &[0; 15]),
            Err(RenderError::InvalidSourceFrame)
        ));
        let pixels = [0; 16];
        assert!(matches!(
            RgbaVideoLayer::new(2, 2, &pixels)
                .unwrap()
                .with_visual_settings(
                    Transform {
                        scale_x_milli: 0,
                        ..Transform::IDENTITY
                    },
                    Crop::NONE,
                    Opacity::OPAQUE,
                ),
            Err(RenderError::InvalidVideoSettings)
        ));
        assert!(matches!(
            RgbaVideoLayer::new(2, 2, &pixels)
                .unwrap()
                .with_visual_settings(
                    Transform::IDENTITY,
                    Crop {
                        left_basis_points: 5_000,
                        right_basis_points: 5_000,
                        ..Crop::NONE
                    },
                    Opacity::OPAQUE,
                ),
            Err(RenderError::InvalidVideoSettings)
        ));
        assert!(matches!(
            RgbaVideoLayer::new(2, 2, &pixels)
                .unwrap()
                .with_visual_settings(
                    Transform::IDENTITY,
                    Crop::NONE,
                    Opacity {
                        basis_points: 10_001
                    },
                ),
            Err(RenderError::InvalidVideoSettings)
        ));
    }

    #[test]
    fn typed_brightness_contrast_saturation_and_blur_are_deterministic() {
        let pixels = [20, 40, 60, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let bright = process_visual_rgba(
            3,
            1,
            &pixels,
            &[EffectReference::Brightness { amount_milli: 500 }],
            &[],
        )
        .unwrap();
        assert_eq!(&bright[..4], &[148, 168, 188, 255]);

        let contrast = process_visual_rgba(
            1,
            1,
            &[20, 40, 60, 255],
            &[EffectReference::Contrast { amount_milli: 0 }],
            &[],
        )
        .unwrap();
        assert_eq!(contrast, [128, 128, 128, 255]);

        let saturation = process_visual_rgba(
            1,
            1,
            &[255, 0, 0, 255],
            &[EffectReference::Saturation { amount_milli: 0 }],
            &[],
        )
        .unwrap();
        assert_eq!(saturation, [54, 54, 54, 255]);

        let blur = process_visual_rgba(
            3,
            1,
            &[255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255],
            &[EffectReference::GaussianBlur {
                radius_milli: 1_000,
            }],
            &[],
        )
        .unwrap();
        assert_eq!([blur[0], blur[4], blur[8]], [128, 85, 0]);
    }

    /// A deliberately naive separable blur: premultiply, sum each one-dimensional
    /// window from scratch, then un-premultiply.
    ///
    /// Separable and rounded to bytes between passes, because that is the shape the
    /// implementation has: a two-dimensional square sum would blur the corners
    /// differently and could never match byte for byte. What this checks is the
    /// window arithmetic — the clamped edges and the running-sum update — not the
    /// separable decomposition itself.
    fn reference_blur(pixels: &[u8], width: u32, height: u32, radius: usize) -> Vec<u8> {
        let width = width as usize;
        let height = height as usize;
        let premultiply = |pixel: &[u8; 4]| -> [u32; 4] {
            let alpha = u32::from(pixel[3]);
            [
                (u32::from(pixel[0]) * alpha + 127) / 255,
                (u32::from(pixel[1]) * alpha + 127) / 255,
                (u32::from(pixel[2]) * alpha + 127) / 255,
                alpha,
            ]
        };
        let rounded = |sum: [u32; 4], count: u32| -> [u8; 4] {
            let half = count / 2;
            [
                ((sum[0] + half) / count) as u8,
                ((sum[1] + half) / count) as u8,
                ((sum[2] + half) / count) as u8,
                ((sum[3] + half) / count) as u8,
            ]
        };

        let premultiplied: Vec<[u32; 4]> =
            pixels.as_chunks::<4>().0.iter().map(premultiply).collect();
        let mut horizontal = vec![0_u8; pixels.len()];
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0_u32; 4];
                let mut count = 0_u32;
                for dx in x.saturating_sub(radius)..=(x + radius).min(width - 1) {
                    let pixel = premultiplied[y * width + dx];
                    for channel in 0..4 {
                        sum[channel] += pixel[channel];
                    }
                    count += 1;
                }
                let value = rounded(sum, count);
                horizontal[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&value);
            }
        }

        let mut vertical = vec![0_u8; pixels.len()];
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0_u32; 4];
                let mut count = 0_u32;
                for dy in y.saturating_sub(radius)..=(y + radius).min(height - 1) {
                    let offset = (dy * width + x) * 4;
                    for channel in 0..4 {
                        sum[channel] += u32::from(horizontal[offset + channel]);
                    }
                    count += 1;
                }
                let value = rounded(sum, count);
                vertical[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&value);
            }
        }

        let mut output = vec![0_u8; pixels.len()];
        for (index, pixel) in vertical.as_chunks::<4>().0.iter().enumerate() {
            let alpha = u32::from(pixel[3]);
            let offset = index * 4;
            if alpha == 0 {
                continue;
            }
            for channel in 0..3 {
                output[offset + channel] = if alpha == 255 {
                    pixel[channel]
                } else {
                    ((u32::from(pixel[channel]) * 255 + alpha / 2) / alpha).min(255) as u8
                };
            }
            output[offset + 3] = pixel[3];
        }
        output
    }

    /// The blur's reciprocal division must be the division it replaced.
    ///
    /// Every byte of a blurred frame goes through this, so "nearly right" is a
    /// picture that changed for no reason. The lane checks the two things that
    /// could be wrong independently: that the reciprocal really is exact for the
    /// numerators the passes produce, and that it is exact on arbitrary 32-bit
    /// values, which is what a caller outside the blur would hand it.
    #[test]
    fn the_reciprocal_division_is_the_division_it_replaced() {
        // The blur's own domain: a sum of at most `2 * radius + 1` bytes, so the
        // numerator never exceeds 257 * 255 + 128.
        for divisor in 1..=257_u32 {
            let division = ExactDivision::new(divisor);
            let limit = 255 * divisor + divisor / 2;
            for value in 0..=limit {
                assert_eq!(
                    division.divide(value),
                    value / divisor,
                    "{value} / {divisor}"
                );
            }
        }
        // Un-premultiply divides by an alpha and a premultiply divides by 255, so
        // both were covered above; this is the wider claim, over the whole 32-bit
        // range a caller could reach even though the blur never does.
        let mut state = 0x853c_49e6_748f_ea9b_u64;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let value = (state >> 16) as u32;
            for divisor in [1_u32, 3, 7, 17, 24, 255, 1_000, 65_535, 1_000_003] {
                assert_eq!(
                    ExactDivision::new(divisor).divide(value),
                    value / divisor,
                    "{value} / {divisor}"
                );
            }
        }
    }

    /// A frame whose alpha is entirely partial takes the un-premultiply path the
    /// blur pays for, and it must come back byte-identical.
    ///
    /// The premultiply pair is the other half of a blur's cost and the half that
    /// only costs anything when the picture has transparency in it: an ordinary
    /// opaque export skips the correction entirely, which is why a matte lane was
    /// the only one that could have caught a wrong reciprocal there.
    #[test]
    fn a_blur_of_a_partly_transparent_frame_is_unchanged() {
        let (width, height) = (64_u32, 48_u32);
        let mut state = 0x1319_8a2e_0370_7344_u64;
        let mut pixels = vec![0_u8; (width * height * 4) as usize];
        for pixel in pixels.as_chunks_mut::<4>().0 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            pixel.copy_from_slice(&[
                (state >> 33) as u8,
                (state >> 41) as u8,
                (state >> 49) as u8,
                1 + (state >> 57) as u8 % 254,
            ]);
        }
        let blurred = process_visual_rgba(
            width,
            height,
            &pixels,
            &[EffectReference::GaussianBlur {
                radius_milli: 3_000,
            }],
            &[],
        )
        .expect("blur applies");
        let expected = reference_blur(&pixels, width, height, 3);
        assert_eq!(blurred, expected, "a partly transparent blur moved");
        assert!(blurred.as_chunks::<4>().0.iter().all(|pixel| pixel[3] > 0));
    }

    /// The sliding-window blur must agree with the window it claims to compute.
    ///
    /// The rewrite replaced a prefix-sum implementation with a running sum to make
    /// the vertical pass cache-friendly (50.2 ms → 27.6 ms per 1080p frame in the
    /// effect stage row). A sliding sum is easy to get subtly wrong at the clamped
    /// edges, where the window stops growing, so this compares the whole pipeline
    /// against a direct sum over the same window computed from scratch.
    #[test]
    fn the_sliding_window_blur_equals_a_direct_sum_over_the_same_window() {
        // Deterministic pseudo-random pixels with varying alpha, so the test covers
        // partially transparent neighbours instead of only opaque ones.
        let (width, height) = (23_u32, 17_u32);
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut pixels = vec![0_u8; (width * height * 4) as usize];
        for byte in &mut pixels {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            *byte = (state >> 33) as u8;
        }
        for radius in [1_u32, 2, 5, 12] {
            let blurred = process_visual_rgba(
                width,
                height,
                &pixels,
                &[EffectReference::GaussianBlur {
                    radius_milli: radius * 1_000,
                }],
                &[],
            )
            .expect("blur applies");
            let expected = reference_blur(&pixels, width, height, radius as usize);
            assert_eq!(
                blurred, expected,
                "the sliding window disagreed with a direct sum at radius {radius}"
            );
        }
    }

    /// The three-stretch form must agree with a direct sum at every edge case it
    /// has, not only at one comfortable size.
    ///
    /// The pass splits a line into ramp-in / interior / ramp-out, which means the
    /// arithmetic changes at two indices; a picture one pixel either side of those
    /// boundaries is where a rewrite of it goes wrong. The sizes here bracket the
    /// switch to the short-line path (`width < 2 * radius + 2`), and each radius is
    /// checked on a frame wide enough to have a real interior and on one too narrow
    /// to have any.
    #[test]
    fn the_stretched_blur_matches_a_direct_sum_at_every_boundary() {
        for radius in [1_u32, 2, 3, 7, 12] {
            // Exactly at the switch, one either side, and far from it.
            let sides = [
                2 * radius as usize + 1,
                2 * radius as usize + 2,
                2 * radius as usize + 3,
                40,
            ];
            for side in sides {
                let (width, height) = (side as u32, (side + 3) as u32);
                let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ u64::from(width * 31 + height);
                let mut pixels = vec![0_u8; (width * height * 4) as usize];
                for byte in &mut pixels {
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    *byte = (state >> 33) as u8;
                }
                let blurred = process_visual_rgba(
                    width,
                    height,
                    &pixels,
                    &[EffectReference::GaussianBlur {
                        radius_milli: radius * 1_000,
                    }],
                    &[],
                )
                .expect("blur applies");
                let expected = reference_blur(&pixels, width, height, radius as usize);
                assert_eq!(
                    blurred, expected,
                    "radius {radius} on {width}x{height} disagreed with a direct sum"
                );
            }
        }
    }

    /// Splitting a pass across threads must not change one byte.
    ///
    /// The banding is the largest change either pass has taken since the prefix
    /// form was removed — 9.99 ms → 4.00 ms at 1080p on the M5 — and it is the
    /// kind of change that can be right at the middle of a line and wrong at a
    /// band boundary, because a band starts with its own accumulator and its own
    /// window seed. So every band count from one to eight is run over a frame
    /// big enough for the bands to be real, and compared against the single-band
    /// answer byte for byte.
    ///
    /// The width is prime and one more than a multiple of every band count in
    /// play, so no band count divides the columns evenly and a remainder is
    /// always present.
    #[test]
    fn a_banded_blur_pass_is_the_same_picture_as_a_single_band() {
        let (width, height) = (257_usize, 61_usize);
        let mut state = 0x243f_6a88_85a3_08d3_u64;
        let mut source = vec![0_u8; width * height * 4];
        for byte in &mut source {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            *byte = (state >> 33) as u8;
        }
        for radius in [1_usize, 3, 8] {
            let mut expected_rows = vec![0_u8; source.len()];
            box_blur_rows_with_bands(&source, &mut expected_rows, width, height, radius, 1);
            let mut expected_columns = vec![0_u8; source.len()];
            box_blur_columns_with_bands(&source, &mut expected_columns, width, height, radius, 1)
                .expect("one band blurs");
            // Up to the cap the shipped passes can actually choose, not to an
            // arbitrary eight: a band count the renderer never reaches would let
            // a boundary bug at the top of the range ship unseen.
            let cap = std::thread::available_parallelism().map_or(1, |count| count.get());
            for bands in 2..=cap.clamp(2, 16) {
                let mut rows = vec![0_u8; source.len()];
                box_blur_rows_with_bands(&source, &mut rows, width, height, radius, bands);
                assert_eq!(
                    rows, expected_rows,
                    "radius {radius} with {bands} row bands disagreed with one band"
                );
                let mut columns = vec![0_u8; source.len()];
                box_blur_columns_with_bands(&source, &mut columns, width, height, radius, bands)
                    .expect("banded columns blur");
                assert_eq!(
                    columns, expected_columns,
                    "radius {radius} with {bands} column bands disagreed with one band"
                );
            }
        }
    }

    /// A depth-passed frame does not silently skip the premultiply pair.
    ///
    /// This lane exists because of how the defect looked: `premultiply_in_place`
    /// returns immediately for an OPAQUE pixel, so every blur-class effect on the
    /// ordinary footage a fader test carries was already correct and fast, and the
    /// serial pair only cost anything on a frame with real partial alpha. A suite
    /// that blurs opaque fixtures therefore cannot see it at all. The claim is not
    /// "the pair is faster" (that is a measurement) but "the pair is the one the
    /// banded helper takes", asserted through the picture: a frame with a real
    /// alpha ramp must come out byte-identical to the serial reference.
    #[test]
    fn a_blurred_partial_alpha_frame_is_the_picture_the_serial_pair_draws() {
        use crate::{RenderScale, process_visual_rgba};
        let (width, height) = (96_u32, 64_u32);
        let mut source = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let alpha = ((x * 255) / width) as u8;
                source.push(((x + y) % 256) as u8);
                source.push(((x * 2) % 256) as u8);
                source.push(((y * 3) % 256) as u8);
                source.push(alpha);
            }
        }
        let effects = [
            crate::EffectReference::GaussianBlur {
                radius_milli: 2_000,
            },
            crate::EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 2_000,
            },
        ];
        let drawn =
            process_visual_rgba(width, height, &source, &effects, &[]).expect("the stack draws");

        // The reference: the same two effects, each built from the SERIAL pair and
        // the same primitives, in the same order.
        let mut reference = source.clone();
        for effect in &effects {
            reference = match *effect {
                crate::EffectReference::GaussianBlur { radius_milli } => {
                    let radius = usize::try_from(
                        RenderScale::UNITY.scale_milli(radius_milli).div_ceil(1_000),
                    )
                    .expect("a radius");
                    premultiply_in_place(&mut reference);
                    let mut scratch = crate::allocate_rgba(reference.len()).expect("scratch");
                    box_blur_axis(
                        &reference,
                        &mut scratch,
                        width as usize,
                        height as usize,
                        radius,
                        true,
                    )
                    .expect("horizontal pass");
                    box_blur_axis(
                        &scratch,
                        &mut reference,
                        width as usize,
                        height as usize,
                        radius,
                        false,
                    )
                    .expect("vertical pass");
                    un_premultiply_in_place(&mut reference);
                    reference
                }
                crate::EffectReference::Clarity { .. } => {
                    let mut scratch = None;
                    clarity_pixels(&mut reference, &mut scratch, width, height, 2, 3_500)
                        .expect("clarity");
                    reference
                }
                _ => unreachable!("the reference builds only these two"),
            };
        }
        // Compare as a short diagnosis rather than two 24 kB vectors: an
        // `assert_eq!` on the frames dumps every byte and buries the one that
        // differs.
        let differing = drawn
            .iter()
            .zip(&reference)
            .filter(|(left, right)| left != right)
            .count();
        assert_eq!(
            differing, 0,
            "a banded premultiply pair changed {differing} bytes of a partial-alpha blur"
        );
    }

    /// Banding the premultiply pair must change no byte.
    ///
    /// Both passes were serial while the blurs they wrap were banded, so the
    /// prep and the tail cost more than the work between them. They are
    /// per-pixel, so splitting them is safe only if that is demonstrated: this
    /// walks a partial-alpha frame (the case where either pass does anything at
    /// all) through one band and through every band count the renderer can pick,
    /// and compares bytes.
    /// The table the shadow/highlight pass reads is the curve it replaced.
    ///
    /// The pass used to evaluate `powf` once per channel per pixel; it now fills a
    /// 256-entry table from the same expression and reads it. The two must agree on
    /// EVERY code value, at every setting the effect accepts — a table is only
    /// faster if it is also the same answer, and "nearly the same picture" is the
    /// defect this pairing exists to make impossible.
    #[test]
    fn the_shadow_highlight_table_is_the_curve_it_replaced() {
        fn direct(code: u8, lift: f32, recover: f32) -> u8 {
            let gamma = 1.0 - 0.5 * lift;
            let knee = 0.6_f32;
            let mut value = f32::from(code) / 255.0;
            if lift > 0.0 {
                value = value.powf(gamma);
            }
            if recover > 0.0 && value > knee {
                let span = (1.0 - knee) * (1.0 - 0.9 * recover);
                value = knee + (value - knee) * span / (1.0 - knee);
            }
            (value * 255.0).round().clamp(0.0, 255.0) as u8
        }
        let settings = [
            (0_u16, 0_u16),
            (2_000, 0),
            (0, 2_000),
            (2_000, 2_000),
            (10_000, 10_000),
            (5_000, 9_000),
            (10_000, 0),
            (0, 10_000),
        ];
        for (lift, recover) in settings {
            let table =
                shadow_highlight_table(f32::from(lift) / 10_000.0, f32::from(recover) / 10_000.0);
            for code in 0..=255_u8 {
                assert_eq!(
                    table[usize::from(code)],
                    direct(
                        code,
                        f32::from(lift) / 10_000.0,
                        f32::from(recover) / 10_000.0
                    ),
                    "lift {lift} recover {recover} code {code}"
                );
            }
        }
    }

    /// A banded shadow/highlight pass draws the frame the serial pass drew.
    ///
    /// The lane drives the SHIPPED function at two band counts — one band, then many
    /// — rather than reimplementing the pass to get a serial answer. A lane that
    /// copies the loop agrees with its own copy of any defect: an earlier version of
    /// this test passed while the shipped table read was mutated, which is the tell.
    #[test]
    fn a_banded_shadow_highlight_pass_is_the_serial_pass() {
        let (width, height) = (257_usize, 61_usize);
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut source = vec![0_u8; width * height * 4];
        for pixel in source.as_chunks_mut::<4>().0 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            pixel.copy_from_slice(&[
                (state >> 33) as u8,
                (state >> 41) as u8,
                (state >> 49) as u8,
                255,
            ]);
        }
        let mut serial = source.clone();
        SHADOW_BAND_OVERRIDE.store(1, std::sync::atomic::Ordering::Relaxed);
        shadow_highlight_pixels(&mut serial, width, height, 4_000, 6_000);
        for bands in [2_usize, 3, 5, 8] {
            let mut actual = source.clone();
            SHADOW_BAND_OVERRIDE.store(bands, std::sync::atomic::Ordering::Relaxed);
            shadow_highlight_pixels(&mut actual, width, height, 4_000, 6_000);
            assert_eq!(actual, serial, "{bands} bands must draw the same frame");
        }
        SHADOW_BAND_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
        // And the real band count — what a 257x61 frame gets — agrees too.
        let mut real = source.clone();
        shadow_highlight_pixels(&mut real, width, height, 4_000, 6_000);
        assert_eq!(
            real, serial,
            "the shipped band count must draw the same frame"
        );
    }

    /// The pass maps every code value through the table, at its own index.
    ///
    /// Comparing the pass with itself at two band counts proves the SPLIT and
    /// nothing about the arithmetic: both counts run the same read, so a table read
    /// at the wrong index agrees with itself. This lane gives the pass a frame
    /// holding all 256 code values and asks for exactly `table[code]` back — an
    /// oracle over the whole domain rather than a copy of the loop.
    #[test]
    fn the_shadow_highlight_pass_reads_the_table_at_the_code_it_was_given() {
        let (width, height) = (256_usize, 1_usize);
        let (lift, recover) = (4_000_u16, 6_000_u16);
        let table =
            shadow_highlight_table(f32::from(lift) / 10_000.0, f32::from(recover) / 10_000.0);
        let mut pixels = vec![0_u8; width * height * 4];
        for (code, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel.copy_from_slice(&[code as u8, code as u8, code as u8, 255]);
        }
        shadow_highlight_pixels(&mut pixels, width, height, lift, recover);
        for (code, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            for (channel, actual) in pixel[..3].iter().enumerate() {
                assert_eq!(
                    *actual, table[code],
                    "code {code} channel {channel} must read its own table entry"
                );
            }
            assert_eq!(pixel[3], 255, "alpha is not tone-mapped");
        }
    }

    /// A banded VHS pass draws the frame the serial pass drew.
    ///
    /// The scanline pattern alternates by row PARITY, so a band that counted its rows
    /// from zero would darken the wrong lines and leave a seam every band — a picture
    /// that still looked like VHS while being a different picture. The lane drives the
    /// SHIPPED pass at one band and at many, and pins the hash the serial pass produced
    /// before the split existed.
    #[test]
    fn a_banded_vhs_pass_draws_the_frame_the_serial_pass_drew() {
        fn hash(pixels: &[u8]) -> u64 {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in pixels {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
            hash
        }
        let (width, height) = (67_usize, 45_usize);
        let mut source = vec![0_u8; width * height * 4];
        for (index, pixel) in source.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let value = (index % 251) as u8;
            pixel.copy_from_slice(&[value, value.wrapping_mul(3), value.wrapping_add(77), 255]);
        }
        let mut serial = source.clone();
        SHADOW_BAND_OVERRIDE.store(1, std::sync::atomic::Ordering::Relaxed);
        vhs_pixels(&mut serial, &source, width, height, 2, 3_000);
        // Captured from `vhs_pixels` before its serial walk was banded.
        assert_eq!(
            hash(&serial),
            0xC411_973C_86C0_95D8_u64,
            "the banded pass must draw the frame the serial pass drew"
        );
        for bands in [2_usize, 3, 5, 8] {
            let mut actual = vec![0_u8; width * height * 4];
            SHADOW_BAND_OVERRIDE.store(bands, std::sync::atomic::Ordering::Relaxed);
            vhs_pixels(&mut actual, &source, width, height, 2, 3_000);
            assert_eq!(actual, serial, "{bands} bands must draw the same frame");
        }
        SHADOW_BAND_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    /// A banded pointwise run draws the frame the serial run drew.
    ///
    /// The run is fused so a five-effect stack reads and writes the frame once; it
    /// used to do that in one thread, which made the fusion a way to save memory
    /// traffic and nothing else. The lane drives the SHIPPED entry point at one band
    /// and at many, over both the single-effect path and a fused stack, and pins the
    /// hash the serial code produced before the split.
    #[test]
    fn a_banded_pointwise_run_draws_the_frame_the_serial_run_drew() {
        fn hash(pixels: &[u8]) -> u64 {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in pixels {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
            hash
        }
        fn frame(width: usize, height: usize) -> Vec<u8> {
            let mut pixels = vec![0_u8; width * height * 4];
            for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let value = (index % 251) as u8;
                pixel.copy_from_slice(&[value, value.wrapping_mul(3), value.wrapping_add(77), 255]);
            }
            pixels
        }
        let (width, height) = (71_u32, 43_u32);
        let source = frame(width as usize, height as usize);
        let one = [EffectReference::Brightness { amount_milli: 200 }];
        let five = [
            EffectReference::Brightness { amount_milli: 200 },
            EffectReference::Contrast {
                amount_milli: 1_200,
            },
            EffectReference::Saturation {
                amount_milli: 1_100,
            },
            EffectReference::Exposure { stops_milli: 100 },
            EffectReference::Temperature { amount_milli: 150 },
        ];
        // Captured from the shipped pipeline before the run was banded. The two
        // stacks are pinned separately because they take different code paths: one
        // pointwise effect is drawn alone, several are drawn as one fused run.
        //
        // The five-effect pin MOVED on 2026-12-03 when saturation's gain stage became
        // integer (0x341C_3AE5_34E2_689D -> 0xB6EE_43E8_5892_6B35). That is a product
        // change, recorded rather than slipped in: the float form disagreed with itself
        // across drivers, and an integer definition changes 1.0317 % of channels by one
        // code value in exchange for the same bytes everywhere.
        for (stack, expected) in [
            (&one[..], 0x1D36_28C1_31DC_F482_u64),
            (&five[..], 0xB6EE_43E8_5892_6B35_u64),
        ] {
            let mut serial = source.clone();
            SHADOW_BAND_OVERRIDE.store(1, std::sync::atomic::Ordering::Relaxed);
            serial = process_visual_rgba(width, height, &serial, stack, &[]).expect("a frame");
            assert_eq!(
                hash(&serial),
                expected,
                "{} effect(s) must draw the frame the serial pipeline drew",
                stack.len()
            );
            for bands in [2_usize, 3, 5, 8] {
                SHADOW_BAND_OVERRIDE.store(bands, std::sync::atomic::Ordering::Relaxed);
                let actual =
                    process_visual_rgba(width, height, &source, stack, &[]).expect("a frame");
                assert_eq!(actual, serial, "{bands} bands must draw the same frame");
            }
        }
        SHADOW_BAND_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    /// A banded glow draws the frame the serial glow drew.
    ///
    /// The threshold and combine passes are per-pixel, but the frame is 2 MB and the
    /// splits are at row boundaries, so the only way the two can differ is a band
    /// reading the wrong rows of the frame it does not own. The lane drives the
    /// SHIPPED `glow_pixels` at one band and at many, and pins the hash a serial glow
    /// produced before the split existed: the hashes were captured from the code
    /// before this change, so they are the answer, not a recomputation beside it.
    #[test]
    fn a_banded_glow_draws_the_frame_the_serial_glow_drew() {
        fn frame(width: usize, height: usize) -> Vec<u8> {
            let mut pixels = vec![0_u8; width * height * 4];
            for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let value = (index % 251) as u8;
                pixel.copy_from_slice(&[value, value.wrapping_mul(3), value.wrapping_add(77), 255]);
            }
            pixels
        }
        fn hash(pixels: &[u8]) -> u64 {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in pixels {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
            hash
        }
        let (width, height) = (61_usize, 43_usize);
        let source = frame(width, height);
        // Captured from `glow_pixels` before the two serial walks were banded.
        for (radius, amount, expected) in [
            (2_usize, 3_000_u16, 0xECF4_ED9D_447F_B1C6_u64),
            (5, 8_000, 0x28F6_D81F_FE73_1368),
        ] {
            let mut serial = source.clone();
            let mut scratch = vec![0_u8; width * height * 4];
            SHADOW_BAND_OVERRIDE.store(1, std::sync::atomic::Ordering::Relaxed);
            glow_pixels(&mut serial, width, height, radius, amount, &mut scratch).expect("a glow");
            assert_eq!(
                hash(&serial),
                expected,
                "radius {radius} amount {amount} must draw the frame the serial glow drew"
            );
            for bands in [2_usize, 3, 5, 8] {
                let mut actual = source.clone();
                let mut scratch = vec![0_u8; width * height * 4];
                SHADOW_BAND_OVERRIDE.store(bands, std::sync::atomic::Ordering::Relaxed);
                glow_pixels(&mut actual, width, height, radius, amount, &mut scratch)
                    .expect("a glow");
                assert_eq!(actual, serial, "{bands} bands must draw the same frame");
            }
        }
        SHADOW_BAND_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    /// A grain cell's value is the hash it has always been, and it is a pure
    /// function of the cell.
    ///
    /// The pass used to memoise it in a `HashMap` keyed by the cell; the map was
    /// 59.20 ms against 21.12 ms for the same arithmetic evaluated in place, and a
    /// memoised pure function over a million distinct keys is a hash table standing
    /// where an expression belongs. This lane pins the arithmetic itself, because a
    /// change to a mixer constant is a change to every grained frame ever produced
    /// and the picture would still look like grain.
    #[test]
    fn a_grain_cell_is_the_hash_it_has_always_been() {
        // Values captured from the shipped mixer. Spelled out rather than recomputed
        // here: a lane that recomputed the mixer from the same constants would pass
        // whatever those constants became, which is exactly what a mixer change would
        // break — every grained frame ever produced.
        for (row, column, bits) in [
            (0_usize, 0_usize, 0xBF80_0000_u32),
            (0, 1, 0xBEBA_C75E),
            (3, 0, 0x3EC4_5B78),
            (3, 1, 0x3E00_6380),
            (3, 7, 0x3EF3_AB18),
            (7, 9, 0x3DAA_61D0),
            (1_000, 999, 0xBF63_0789),
        ] {
            assert_eq!(
                cell_grain(row, column).to_bits(),
                bits,
                "the grain at ({row}, {column}) is the value every delivery was made with"
            );
        }
        // Neighbouring cells decorrelate: a coarse grain must not be a gradient.
        let row: Vec<f32> = (0..8).map(|column| cell_grain(3, column)).collect();
        assert!(
            row.windows(2).all(|pair| (pair[0] - pair[1]).abs() > 0.01),
            "neighbouring cells must decorrelate: {row:?}"
        );
        // The same cell is the same value however it is reached.
        assert_eq!(cell_grain(7, 9), cell_grain(7, 9));
    }

    /// A banded grain writes the frame the serial walk wrote.
    ///
    /// The grain is a function of (row, column) and nothing else, so a band sees the
    /// same value the serial walk saw for the same pixel only because the band knows
    /// its FIRST ROW. A band that counted from zero would leave a visible seam every
    /// `rows_per_band` rows while every value stayed in range — the picture would not
    /// look broken, it would look wrong in a way nobody could point at.
    ///
    /// The lane drives the SHIPPED function at one band and then at many, for the same
    /// reason the shadow lane does: a reimplemented walk agrees with its own copy.
    #[test]
    fn a_banded_grain_writes_the_frame_the_serial_walk_wrote() {
        let (width, height) = (67_usize, 41_usize);
        let (amount, size) = (3_000_u16, 2_u8);
        let mut source = vec![0_u8; width * height * 4];
        for (index, pixel) in source.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = (index % 251) as u8;
            pixel.copy_from_slice(&[v, v.wrapping_mul(3), v.wrapping_add(77), 255]);
        }
        let mut serial = source.clone();
        SHADOW_BAND_OVERRIDE.store(1, std::sync::atomic::Ordering::Relaxed);
        grain_pixels(&mut serial, width, height, amount, size);
        for bands in [2_usize, 3, 5, 8] {
            let mut actual = source.clone();
            SHADOW_BAND_OVERRIDE.store(bands, std::sync::atomic::Ordering::Relaxed);
            grain_pixels(&mut actual, width, height, amount, size);
            assert_eq!(actual, serial, "{bands} bands must draw the same frame");
        }
        SHADOW_BAND_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut real = source.clone();
        grain_pixels(&mut real, width, height, amount, size);
        assert_eq!(
            real, serial,
            "the shipped band count must draw the same frame"
        );
    }

    #[test]
    fn a_banded_premultiply_pair_is_the_same_picture_as_a_serial_one() {
        let (width, height) = (257_usize, 61_usize);
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut source = vec![0_u8; width * height * 4];
        for (index, byte) in source.iter_mut().enumerate() {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            // A plausible matte: alpha spread over the whole range, including the
            // two ends each pass short-circuits on.
            *byte = if index % 4 == 3 {
                (state >> 33) as u8
            } else {
                (state >> 41) as u8
            };
        }
        let mut expected = source.clone();
        premultiply_in_place(&mut expected);
        un_premultiply_in_place(&mut expected);
        let cap = std::thread::available_parallelism()
            .map_or(1, |count| count.get())
            .clamp(1, 16);
        for bands in 1..=cap {
            let mut actual = source.clone();
            for_each_row_band(&mut actual, width, bands, premultiply_in_place);
            for_each_row_band(&mut actual, width, bands, un_premultiply_in_place);
            assert_eq!(
                actual, expected,
                "{bands} bands changed the premultiply pair's picture"
            );
        }
    }

    /// An empty band list must not panic, and the guard that prevents it is the
    /// one thing `max(1)` in `for_each_row_band` is for.
    ///
    /// `chunks_mut(0)` panics, and a frame with a stride but no rows asks for
    /// exactly that without the guard — which is why the guard is a lane and not
    /// a comment.
    #[test]
    fn a_frame_with_no_rows_does_not_divide_into_empty_bands() {
        let mut empty: Vec<u8> = Vec::new();
        for_each_row_band(&mut empty, 4, 8, premultiply_in_place);
        assert!(empty.is_empty());
    }

    /// A band count larger than the frame's row count must not lose rows.
    #[test]
    fn more_bands_than_rows_still_covers_every_pixel() {
        let (width, height) = (4_usize, 3_usize);
        let mut pixels = vec![128_u8; width * height * 4];
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 64;
        }
        let mut expected = pixels.clone();
        premultiply_in_place(&mut expected);
        let mut actual = pixels.clone();
        // 40 bands over 3 rows: `div_ceil` gives one row per band and the tail
        // chunks are empty, which must be a no-op rather than a panic or a skip.
        for_each_row_band(&mut actual, width, 40, premultiply_in_place);
        assert_eq!(actual, expected);
    }

    /// The band count has to be one for a small frame, or a title glyph pays for
    /// spawning more than it saves.
    #[test]
    fn a_small_frame_blurs_on_one_band() {
        assert_eq!(blur_band_count(320, 180, true), 1);
        assert_eq!(blur_band_count(320, 180, false), 1);
        // And a frame past the threshold uses more than one on a multi-core host,
        // unless the host genuinely has one core.
        let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
        let expected = cores.clamp(1, 16);
        assert_eq!(blur_band_count(1920, 1080, true), expected);
        assert_eq!(blur_band_count(1920, 1080, false), expected);
    }

    /// A blur must conserve light, not dim the picture.
    ///
    /// Averaging straight-alpha RGBA treats every transparent neighbour as black
    /// and pulls the result toward it, so white ink came back grey: a white glyph
    /// blurred by 8 px kept 55.6 % of its energy over black and its peak dropped
    /// from 255 to 190. Because the compositor blends what this function returns,
    /// the user saw that dim in both preview and export. The average that matches
    /// compositing is over premultiplied colour, so this pins the energy of a white
    /// glyph to within 2 % of its unblurred value and its peak to full white.
    #[test]
    fn a_blur_conserves_a_white_glyphs_energy_instead_of_dimming_it() {
        // A single opaque white pixel in a 9x1 transparent canvas, which is the
        // smallest case that still shows the kernel pulling in empty neighbours.
        let mut pixels = vec![0_u8; 9 * 4];
        pixels[4 * 4..4 * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);

        let blurred = process_visual_rgba(
            9,
            1,
            &pixels,
            &[EffectReference::GaussianBlur {
                radius_milli: 2_000,
            }],
            &[],
        )
        .expect("blur applies");

        // Energy over black is what a viewer actually sees: colour times coverage.
        let energy = |rgba: &[u8]| -> f64 {
            rgba.as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| {
                    let coverage = f64::from(pixel[3]) / 255.0;
                    let colour =
                        (f64::from(pixel[0]) + f64::from(pixel[1]) + f64::from(pixel[2])) / 3.0;
                    colour * coverage
                })
                .sum()
        };
        let before = energy(&pixels);
        let after = energy(&blurred);
        assert!(
            (after / before - 1.0).abs() < 0.02,
            "a blur lost light: {:.1} before against {:.1} after ({:.1} %)",
            before,
            after,
            100.0 * (after / before - 1.0)
        );

        // The centre is the brightest point and must stay fully white. With the
        // kernel reaching two pixels either way the window holds one opaque pixel
        // out of five, so the coverage falls while the colour stays white.
        let centre = &blurred[4 * 4..4 * 4 + 4];
        assert_eq!(
            [centre[0], centre[1], centre[2]],
            [255, 255, 255],
            "the blurred centre kept its colour instead of greying out"
        );
        assert!(centre[3] > 0, "the blurred centre lost all of its coverage");

        // The unpainted edge stays fully transparent, so the effect does not bleed
        // a floor of light across the whole canvas.
        assert_eq!(&blurred[..4], &[0, 0, 0, 0]);
    }

    /// A blur over opaque pixels either side of a transparent hole must not
    /// invent colour inside it.
    ///
    /// This is the case the premultiplied round trip can get wrong in the other
    /// direction: dividing by a near-zero alpha can amplify rounding noise into a
    /// visible halo. A transparent result has to stay exactly transparent.
    /// Length of the ramp a blur leaves on a hard vertical edge, in pixels: the
    /// number of pixels that ended up neither black nor white.
    fn blur_ramp_pixels(width: u32, height: u32, radius_milli: u32, scale: RenderScale) -> usize {
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let offset = ((y * width + x) * 4) as usize;
                let value = if x < width / 2 { 255 } else { 0 };
                pixels[offset] = value;
                pixels[offset + 1] = value;
                pixels[offset + 2] = value;
                pixels[offset + 3] = 255;
            }
        }
        let blurred = process_visual_rgba_scaled(
            width,
            height,
            &pixels,
            &[EffectReference::GaussianBlur { radius_milli }],
            &[],
            scale,
        )
        .expect("blur");
        let row = height / 2;
        (0..width)
            .filter(|x| {
                let offset = ((row * width + x) * 4) as usize;
                blurred[offset] > 10 && blurred[offset] < 245
            })
            .count()
    }

    #[test]
    fn a_blur_covers_the_same_share_of_the_frame_at_two_render_sizes() {
        // A blur radius is a distance, and a distance cannot stay a fixed number
        // of pixels when the canvas changes size. Measured before the scale was
        // honoured: a 4 px radius left an 8 px ramp at 320 wide (2.5 % of the
        // frame) and an 8 px ramp at 160 wide (5.0 %) — half the canvas, twice the
        // softness.
        let full = blur_ramp_pixels(320, 180, 4_000, RenderScale::UNITY);
        let half = blur_ramp_pixels(160, 90, 4_000, RenderScale::for_widths(160, 320));
        let full_share = full as f64 / 320.0;
        let half_share = half as f64 / 160.0;
        assert!(
            (full_share - half_share).abs() < 0.006,
            "the blur covered {full_share:.4} of the frame at 320 against {half_share:.4} at 160"
        );
        assert!(
            half < full,
            "the half-size render must use a smaller kernel: {half} px against {full} px"
        );
    }

    #[test]
    fn a_blur_at_unity_scale_is_the_unscaled_blur() {
        // Every caller that has no composition keeps the old meaning of the
        // radius, so an export at the composition's own size cannot move.
        let width = 64;
        let height = 32;
        let pixels: Vec<u8> = (0..width * height * 4)
            .map(|index| match index % 4 {
                3 => 255,
                channel => ((index * 7 + channel) % 256) as u8,
            })
            .collect();
        let effects = [EffectReference::GaussianBlur {
            radius_milli: 3_000,
        }];
        let plain = process_visual_rgba(width, height, &pixels, &effects, &[]).expect("blur");
        let scaled =
            process_visual_rgba_scaled(width, height, &pixels, &effects, &[], RenderScale::UNITY)
                .expect("blur");
        assert_eq!(plain, scaled);
    }

    #[test]
    fn the_scaled_radius_rounds_up_so_a_blur_never_disappears() {
        // A radius that scales to less than one pixel must still blur, or a small
        // canvas would silently drop the effect the project asked for.
        let scale = RenderScale::for_widths(64, 4_096);
        assert_eq!(scale.factor_permille(), 15);
        assert_eq!(scale.scale_milli(8_000), 120);
        assert!(
            scale.scale_milli(8_000).div_ceil(1_000) == 1,
            "120 milli rounds up to one pixel"
        );
    }

    #[test]
    fn a_blur_leaves_a_transparent_hole_transparent() {
        let pixels = [
            255, 0, 0, 255, // opaque red
            0, 0, 0, 0, // transparent hole
            255, 0, 0, 255, // opaque red
        ];
        let blurred = process_visual_rgba(
            3,
            1,
            &pixels,
            &[EffectReference::GaussianBlur {
                radius_milli: 1_000,
            }],
            &[],
        )
        .expect("blur applies");
        let centre = &blurred[4..8];
        assert!(
            centre[3] > 0,
            "the hole should pick up coverage from its neighbours"
        );
        // The colour that fills it is the neighbours' red, not black and not noise.
        assert!(
            centre[0] > 200 && centre[1] < 60 && centre[2] < 60,
            "the hole took the neighbour's colour: {centre:?}"
        );
    }

    #[test]
    fn transitions_apply_typed_opacity_black_fade_and_left_to_right_wipe() {
        let pixels = [200, 100, 50, 255, 100, 50, 25, 255];
        let dissolve = process_visual_rgba(
            2,
            1,
            &pixels,
            &[],
            &[VisualTransition {
                kind: TransitionKind::CrossDissolve,
                visibility_basis_points: 5_000,
                entering: true,
            }],
        )
        .unwrap();
        assert_eq!([dissolve[3], dissolve[7]], [128, 128]);

        let black = process_visual_rgba(
            1,
            1,
            &pixels[..4],
            &[],
            &[VisualTransition {
                kind: TransitionKind::FadeThroughBlack,
                visibility_basis_points: 5_000,
                entering: false,
            }],
        )
        .unwrap();
        assert_eq!(black, [100, 50, 25, 255]);

        let wipe = process_visual_rgba(
            2,
            1,
            &pixels,
            &[],
            &[VisualTransition {
                kind: TransitionKind::Wipe,
                visibility_basis_points: 5_000,
                entering: true,
            }],
        )
        .unwrap();
        assert_eq!([wipe[3], wipe[7]], [255, 0]);
    }

    #[test]
    fn nv12_readback_converts_bt709_limited_range_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu nv12 test: no usable device on this host");
            return;
        };
        // White is the fixed point of the limited-range mapping: luma 235,
        // chroma 128. A red field then exercises the BT.709 coefficients.
        for (color, luma, u, v) in [
            (
                SyntheticColor::rgba(255, 255, 255, 255),
                235_i32,
                128_i32,
                128_i32,
            ),
            (SyntheticColor::rgba(255, 0, 0, 255), 63, 102, 240),
        ] {
            let size = render_size(4, 4);
            let input = RenderGraphInput::new(
                snapshot(),
                PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
                SyntheticScene::solid(color),
            );
            let frame = renderer.render(input).unwrap();
            let planes = renderer.readback_nv12(&frame).unwrap();
            assert_eq!(planes.width(), 4);
            assert_eq!(planes.height(), 4);
            assert_eq!(planes.luma().len(), 16);
            assert_eq!(planes.chroma().len(), 8);
            for sample in planes.luma() {
                assert!(
                    (*sample as i32 - luma).abs() <= 2,
                    "luma {sample} for {color:?}, expected {luma}"
                );
            }
            for pair in planes.chroma().as_chunks::<2>().0 {
                assert!(
                    (pair[0] as i32 - u).abs() <= 3,
                    "u {} for {color:?}, expected {u}",
                    pair[0]
                );
                assert!(
                    (pair[1] as i32 - v).abs() <= 3,
                    "v {} for {color:?}, expected {v}",
                    pair[1]
                );
            }
        }
    }

    #[test]
    fn nv12_readback_falls_back_when_width_is_not_a_multiple_of_four() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu nv12 test: no usable device on this host");
            return;
        };
        // The compute path needs four-pixel blocks; a two-pixel-wide frame must
        // take the older two-pass conversion and still read as limited-range
        // BT.709 white.
        let size = render_size(2, 4);
        let input = RenderGraphInput::new(
            snapshot(),
            PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
            SyntheticScene::solid(SyntheticColor::rgba(255, 255, 255, 255)),
        );
        let frame = renderer.render(input).unwrap();
        let planes = renderer.readback_nv12(&frame).unwrap();
        assert_eq!(planes.luma().len(), 8);
        assert_eq!(planes.chroma().len(), 4);
        for sample in planes.luma() {
            assert!((*sample as i32 - 235).abs() <= 2, "luma {sample}");
        }
    }

    #[test]
    fn shared_nv12_planes_read_the_same_picture_without_copying_it() {
        let width = 4_u32;
        let height = 4_u32;
        let mut contiguous = vec![0_u8; (width * height) as usize * 3 / 2];
        for (index, sample) in contiguous.iter_mut().enumerate() {
            *sample = u8::try_from(index % 251).unwrap();
        }
        let copied = Nv12Planes::from_contiguous(width, height, &contiguous).unwrap();
        let shared =
            Nv12Planes::from_shared(width, height, std::sync::Arc::new(contiguous.clone()))
                .expect("a contiguous buffer of the right length is NV12");
        assert_eq!(copied.luma(), shared.luma());
        assert_eq!(copied.chroma(), shared.chroma());
        assert_eq!(shared.luma().len(), 16);
        assert_eq!(shared.chroma().len(), 8);
        assert!(
            Nv12Planes::from_shared(width, height, std::sync::Arc::new(contiguous[..1].to_vec()))
                .is_none(),
            "a short buffer is not a picture"
        );
        assert!(
            Nv12Planes::from_shared(3, height, std::sync::Arc::new(contiguous.clone())).is_none(),
            "an odd width has no chroma pairing"
        );
    }

    #[test]
    fn a_second_rasterizer_never_reuses_the_first_ones_cached_upload() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu text identity test: no usable device on this host");
            return;
        };
        let size = render_size(256, 256);
        let formatting = or_core::TextFormatting::DEFAULT;
        let mut first = TextRasterizer::new();
        let mut second = TextRasterizer::new();
        let left = first
            .rasterize_cached("Left", formatting, 256, 256)
            .unwrap();
        let right = second
            .rasterize_cached("Right", formatting, 256, 256)
            .unwrap();
        assert_ne!(
            left.id, right.id,
            "the pool outlives a rasterizer, so ids must be process-wide"
        );
        let drawn = |readback: &OffscreenReadback| -> Vec<u8> {
            readback
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| pixel[0])
                .collect()
        };
        let left_frame = renderer
            .composite_layers(
                size,
                &[CompositorLayer::Rgba(
                    RgbaVideoLayer::new(256, 256, &left.pixels)
                        .unwrap()
                        .with_cache_key(left.id),
                )],
            )
            .unwrap();
        let right_frame = renderer
            .composite_layers(
                size,
                &[CompositorLayer::Rgba(
                    RgbaVideoLayer::new(256, 256, &right.pixels)
                        .unwrap()
                        .with_cache_key(right.id),
                )],
            )
            .unwrap();
        assert_ne!(
            drawn(&left_frame),
            drawn(&right_frame),
            "the second session's title must be uploaded, not read from the first's cache"
        );
    }

    #[test]
    fn a_scissored_layer_paints_only_inside_its_ink_rectangle_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu scissor test: no usable device on this host");
            return;
        };
        let size = render_size(4, 4);
        let pixels = [255_u8, 0, 0, 255].repeat(16);
        let layer = RgbaVideoLayer::new(4, 4, &pixels)
            .expect("layer should validate")
            .with_scissor(0, 0, 2, 2);
        let readback = renderer
            .composite_layers(size, &[CompositorLayer::Rgba(layer)])
            .unwrap();
        for (index, pixel) in readback.pixels().as_chunks::<4>().0.iter().enumerate() {
            let inside = index == 0 || index == 1 || index == 4 || index == 5;
            let wanted = if inside {
                [255_u8, 0, 0, 255]
            } else {
                [0, 0, 0, 255]
            };
            for (channel, wanted) in pixel.iter().zip(wanted) {
                assert!(
                    (*channel as i32 - wanted as i32).abs() <= 3,
                    "pixel {index} was {pixel:?}, expected {wanted:?}"
                );
            }
        }
    }

    #[test]
    fn nv12_layers_composite_through_the_shared_pipeline_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu nv12 layer test: no usable device on this host");
            return;
        };
        let size = render_size(4, 4);
        // The inverse matrix matches the BT.601 limited-range conversion the
        // software decoder applies by default, so white stays the fixed point
        // (luma 235, chroma 128) and red is (81, 90, 240) in that space.
        for (luma, u, v, expected) in [
            (235_u8, 128_u8, 128_u8, [255_u8, 255, 255, 255]),
            (81, 90, 240, [255, 0, 0, 255]),
        ] {
            let luma_plane = [luma; 16];
            let chroma_plane = [u, v].repeat(4);
            let layer = Nv12VideoLayer::new(4, 4, &luma_plane, &chroma_plane).unwrap();
            let readback = renderer
                .composite_layers(size, &[CompositorLayer::Nv12(layer)])
                .unwrap();
            for pixel in readback.pixels().as_chunks::<4>().0 {
                for (channel, wanted) in pixel.iter().zip(expected) {
                    assert!(
                        (*channel as i32 - wanted as i32).abs() <= 3,
                        "pixel {pixel:?} for luma {luma}/u {u}/v {v}, expected {expected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_cached_layer_keeps_its_upload_until_the_key_changes_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu layer cache test: no usable device on this host");
            return;
        };
        let size = render_size(4, 4);
        let white = [235_u8; 16];
        let white_chroma = [128_u8; 8];
        let red = [81_u8; 16];
        let mut red_chroma = [0_u8; 8];
        for pair in red_chroma.as_chunks_mut::<2>().0 {
            pair[0] = 90;
            pair[1] = 240;
        }
        let first = |layer: RgbaVideoLayer<'_>| {
            renderer
                .composite_layers(size, &[CompositorLayer::Rgba(layer)])
                .unwrap()
        };
        let white_rgba = [255_u8, 255, 255, 255].repeat(16);
        let red_rgba = [255_u8, 0, 0, 255].repeat(16);
        let read = |readback: &OffscreenReadback| -> [i32; 4] {
            let pixel = &readback.pixels()[..4];
            [
                i32::from(pixel[0]),
                i32::from(pixel[1]),
                i32::from(pixel[2]),
                i32::from(pixel[3]),
            ]
        };
        let assert_near = |actual: [i32; 4], expected: [i32; 4]| {
            for (channel, wanted) in actual.iter().zip(expected) {
                assert!(
                    (channel - wanted).abs() <= 3,
                    "pixel {actual:?}, expected {expected:?}"
                );
            }
        };

        // A key promises the pixels behind it are unchanged, so the second
        // composite with the same key must not re-upload the new buffer.
        let cached = first(
            RgbaVideoLayer::new(4, 4, &white_rgba)
                .unwrap()
                .with_cache_key(7),
        );
        assert_near(read(&cached), [255, 255, 255, 255]);
        let still_white = first(
            RgbaVideoLayer::new(4, 4, &red_rgba)
                .unwrap()
                .with_cache_key(7),
        );
        assert_near(read(&still_white), [255, 255, 255, 255]);
        // A new key invalidates the upload.
        let redrawn = first(
            RgbaVideoLayer::new(4, 4, &red_rgba)
                .unwrap()
                .with_cache_key(8),
        );
        assert_near(read(&redrawn), [255, 0, 0, 255]);
        // NV12 layers never cache: their planes are rebuilt by the decoder.
        let nv12 = Nv12VideoLayer::new(4, 4, &white, &white_chroma).unwrap();
        let readback = renderer
            .composite_layers(size, &[CompositorLayer::Nv12(nv12)])
            .unwrap();
        assert_near(read(&readback), [255, 255, 255, 255]);
        let nv12_red = Nv12VideoLayer::new(4, 4, &red, &red_chroma).unwrap();
        let readback = renderer
            .composite_layers(size, &[CompositorLayer::Nv12(nv12_red)])
            .unwrap();
        assert_near(read(&readback), [255, 0, 0, 255]);
    }

    #[test]
    fn nv12_readback_refuses_an_odd_size_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu nv12 test: no usable device on this host");
            return;
        };
        let size = render_size(3, 2);
        let input = RenderGraphInput::new(
            snapshot(),
            PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
            SyntheticScene::solid(SyntheticColor::GREEN),
        );
        let frame = renderer.render(input).unwrap();
        assert!(matches!(
            renderer.readback_nv12(&frame),
            Err(RenderError::OddSizeForNv12 { .. })
        ));
    }

    #[test]
    fn offscreen_render_readback_is_deterministic_when_adapter_is_available() {
        let Some((renderer, _paint)) = shared_device() else {
            eprintln!("skipping wgpu readback test: no usable device on this host");
            return;
        };
        let size = render_size(3, 2);
        let input = RenderGraphInput::new(
            snapshot(),
            PreviewSurface::offscreen(size, RenderFormat::Rgba8Unorm),
            SyntheticScene::solid(SyntheticColor::GREEN),
        );
        let first = renderer.render(input).unwrap();
        let first_readback = renderer.readback(&first).unwrap();
        let second = renderer.render(input).unwrap();
        let second_readback = renderer.readback(&second).unwrap();

        assert_eq!(first_readback, second_readback);
        assert_eq!(first_readback.pixels().len(), 3 * 2 * 4);
        for pixel in first_readback.pixels().as_chunks::<4>().0 {
            assert_eq!(*pixel, SyntheticColor::GREEN.channels());
        }
        assert_eq!(
            first.descriptor().memory_domain(),
            FrameMemoryDomain::HardwareSurface
        );
        assert_eq!(first.descriptor().width(), 3);
        assert_eq!(first.descriptor().height(), 2);
    }

    struct ThreadWaker(thread::Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let current = thread::current();
        let waker: Waker = Waker::from(Arc::new(ThreadWaker(current.clone())));
        let mut context = Context::from_waker(&waker);
        loop {
            match Pin::as_mut(&mut future).poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park_timeout(Duration::from_millis(1)),
            }
        }
    }
}
pub mod motion;
mod motion_image;
pub(crate) mod motion_path;
pub mod scopes;
pub mod shader;
mod text;
pub mod trace;
pub use motion::{
    DecodedPng, InkExtent, MAX_MOTION_CANVAS_PIXELS, MAX_MOTION_FRAMES, MotionRasterError,
    MotionSequenceError, RasterizedMotionFrame, decode_png, encode_jpeg, encode_jpeg_rgba,
    encode_png, for_each_motion_frame, for_each_motion_frame_cancellable,
    for_each_motion_frame_on_canvas_cancellable, for_each_motion_frame_with_images,
    motion_frame_count, rasterize_motion_frame, rasterize_motion_frame_with_images,
    rasterize_motion_frame_with_ink, rasterize_motion_frame_with_text,
};
pub use motion_image::{
    MAX_MOTION_IMAGE_BYTES, MAX_MOTION_IMAGE_PIXELS, MAX_MOTION_SEQUENCE_PIXELS, MotionImage,
    MotionImageError, SEQUENCE_KEY_SEPARATOR, decode_motion_image, load_motion_scene_images,
    sequence_frame_key,
};
pub use text::{
    MissingGlyph, RenderScale, TextInkBounds, TextRasterError, TextRasterizer, TextRasterizerStats,
};

#[cfg(test)]
mod readback_probe {
    //! Temporary measurement used during the 2026-11-07 export audit.
    use super::*;

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(std::task::Waker::noop());
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::park_timeout(std::time::Duration::from_millis(1)),
            }
        }
    }

    #[test]
    #[ignore]
    fn readback_cost_by_size() {
        let renderer = block_on(RenderDevice::new()).expect("render device");
        for (width, height) in [(64_u32, 64_u32), (640, 360), (1920, 1080)] {
            let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("or_render.readback_probe"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let bytes_per_row = width * 4;
            let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("or_render.readback_probe"),
                size: u64::from(bytes_per_row) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let runs = 10_u128;
            let mut total = 0_u128;
            for _ in 0..runs {
                let started = std::time::Instant::now();
                let mut encoder =
                    renderer
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("or_render.readback_probe"),
                        });
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(bytes_per_row),
                            rows_per_image: Some(height),
                        },
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
                renderer.queue.submit(Some(encoder.finish()));
                renderer.device.poll(wgpu::PollType::Wait).expect("poll");
                total += started.elapsed().as_micros();
            }
            println!("READBACK_PROBE {width}x{height} avg_us={}", total / runs);
        }
    }
}

/// A preview swatch for one catalogue entry: the reference picture with that one
/// effect (or transition) applied.
///
/// The preview is drawn by the *same* function the renderer uses for a real
/// frame, which is the only way a swatch cannot promise something the export will
/// not do. The reference picture is generated here rather than shipped as an
/// asset: a small picture with a vertical luma ramp, a horizontal colour ramp and
/// a grid is enough to show a colour change, a blur, a poster step and a hue
/// rotation, and it costs no bytes in the bundle.
pub fn effect_preview(
    entry: &or_core::EffectCatalogEntry,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, RenderError> {
    let reference = reference_picture(width, height)?;
    match (entry.effect, entry.transition) {
        (Some(effect), _) => process_visual_rgba_bypassed(
            width,
            height,
            &reference,
            &[effect],
            0,
            &[],
            RenderScale::UNITY,
        ),
        // A transition is drawn at its midpoint, entering, because a swatch at 0 %
        // or 100 % is the picture itself and shows nothing about the join.
        (None, Some(kind)) => process_visual_rgba(
            width,
            height,
            &reference,
            &[],
            &[VisualTransition {
                kind,
                visibility_basis_points: 5_000,
                entering: true,
            }],
        ),
        (None, None) => Ok(reference),
    }
}

/// One frame of a transition, drawn by the same pass an export uses.
///
/// The picker needs a join it can watch rather than a name it must imagine, and
/// the only honest way to draw one is to run the renderer's own transition at a
/// stated progress. A swatch drawn any other way — a hand-authored animation in
/// the UI, a CSS-like mock — is a promise about a picture nobody rendered.
///
/// What this is NOT: a join between two different clips. OR's transitions are a
/// per-layer visibility pass, not a two-input blend, so the frame returned here
/// is the **incoming** picture going through the transition. A picker has no
/// outgoing clip to hand it, and inventing one here would show a behaviour the
/// export cannot reproduce — which is precisely what this module exists to
/// avoid.
///
/// `progress_basis_points` is the visibility the transition is drawn at, 0
/// through 10_000, matching [`VisualTransition::visibility_basis_points`].
pub fn transition_preview(
    kind: or_core::TransitionKind,
    progress_basis_points: u16,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, RenderError> {
    if progress_basis_points > 10_000 {
        return Err(RenderError::InvalidVideoSettings);
    }
    let reference = reference_picture(width, height)?;
    process_visual_rgba(
        width,
        height,
        &reference,
        &[],
        &[VisualTransition {
            kind,
            visibility_basis_points: progress_basis_points,
            entering: true,
        }],
    )
}

/// One frame of a join over a picture the caller supplies.
///
/// [`transition_preview`] draws its own reference picture, which is right for a
/// catalogue and wrong for a picker: a person choosing how a cut arrives is
/// asking about their footage, and a checkerboard answers a different question.
/// The pixels are the caller's, so the clip's own frame can be handed in.
pub fn transition_preview_from(
    width: u32,
    height: u32,
    pixels: &[u8],
    kind: or_core::TransitionKind,
    progress_basis_points: u16,
) -> Result<Vec<u8>, RenderError> {
    if progress_basis_points > 10_000 || pixels.len() != rgba_length(width, height)? {
        return Err(RenderError::InvalidSourceFrame);
    }
    process_visual_rgba(
        width,
        height,
        pixels,
        &[],
        &[VisualTransition {
            kind,
            visibility_basis_points: progress_basis_points,
            entering: true,
        }],
    )
}

/// BT.709 limited-range NV12, as one buffer of luma then interleaved chroma,
/// converted to packed RGBA.
///
/// The decoder produces this layout for every frame it is asked for at a size,
/// and the renderer's transition pass consumes RGBA, so the conversion has to
/// live somewhere shared rather than in each caller. The coefficients are the
/// documented BT.709 ones the export path's readback inverts; a lane pins them
/// against a grey ramp so a change here cannot pass unnoticed.
pub fn nv12_to_rgba(width: u32, height: u32, bytes: &[u8]) -> Result<Vec<u8>, RenderError> {
    let luma_len = (width as usize)
        .checked_mul(height as usize)
        .ok_or(RenderError::ReadbackSizeOverflow)?;
    if bytes.len() < luma_len + luma_len / 2 {
        return Err(RenderError::InvalidSourceFrame);
    }
    let mut output = allocate_rgba(rgba_length(width, height)?)?;
    let (luma, chroma) = bytes.split_at(luma_len);
    let width = width as usize;
    for row in 0..height as usize {
        for column in 0..width {
            let luma_index = row * width + column;
            // Chroma is shared by a 2x2 block, so the sample is the block's own
            // first byte pair rather than this pixel's.
            let chroma_index = (row / 2) * width + (column / 2) * 2;
            let l = f32::from(luma[luma_index]) - 16.0;
            let u = f32::from(chroma[chroma_index]) - 128.0;
            let v = f32::from(chroma[chroma_index + 1]) - 128.0;
            let index = luma_index * 4;
            output[index] = (1.164 * l + 1.793 * v).round().clamp(0.0, 255.0) as u8;
            output[index + 1] = (1.164 * l - 0.213 * u - 0.533 * v)
                .round()
                .clamp(0.0, 255.0) as u8;
            output[index + 2] = (1.164 * l + 2.112 * u).round().clamp(0.0, 255.0) as u8;
            output[index + 3] = 255;
        }
    }
    Ok(output)
}

/// Box-averages a packed RGBA picture down (or up) to another size.
///
/// Used where a decoder hands back a picture at its own resolution: rotated
/// media cannot be scaled by the decoder's own scaler, so the frame arrives
/// full-size and something has to fit it to a swatch. Averaging rather than
/// nearest-neighbour because a swatch is 192 px wide, and picking single pixels
/// out of a 1080p frame makes a fine grid vanish into an accidental sample.
pub fn resample_rgba(
    source_width: u32,
    source_height: u32,
    pixels: &[u8],
    target_width: u32,
    target_height: u32,
) -> Result<Vec<u8>, RenderError> {
    if pixels.len() != rgba_length(source_width, source_height)?
        || target_width == 0
        || target_height == 0
    {
        return Err(RenderError::InvalidSourceFrame);
    }
    let mut output = allocate_rgba(rgba_length(target_width, target_height)?)?;
    let (source_width, source_height) = (source_width as usize, source_height as usize);
    let (target_width, target_height) = (target_width as usize, target_height as usize);
    for row in 0..target_height {
        // The source rows this target row covers, at least one.
        let top = row * source_height / target_height;
        let bottom = (((row + 1) * source_height).div_ceil(target_height)).max(top + 1);
        for column in 0..target_width {
            let left = column * source_width / target_width;
            let right = (((column + 1) * source_width).div_ceil(target_width)).max(left + 1);
            let mut sums = [0u32; 4];
            let mut count = 0u32;
            for y in top..bottom.min(source_height) {
                for x in left..right.min(source_width) {
                    let index = (y * source_width + x) * 4;
                    for channel in 0..4 {
                        sums[channel] += u32::from(pixels[index + channel]);
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            let index = (row * target_width + column) * 4;
            for channel in 0..4 {
                output[index + channel] = ((sums[channel] + count / 2) / count) as u8;
            }
        }
    }
    Ok(output)
}

/// The picture every preview starts from.
///
/// Deliberately not flat: a flat colour hides a blur, a poster step and a hue
/// rotation equally well, so a person would judge the swatch on nothing. The top
/// half carries a luma ramp with a saturated colour ramp beside it; the bottom
/// half carries a grid, which is what makes a sharpen or a blur visible.
pub fn reference_picture(width: u32, height: u32) -> Result<Vec<u8>, RenderError> {
    let length = rgba_length(width, height)?;
    let mut pixels = allocate_rgba(length)?;
    let half = height.max(1) / 2;
    for y in 0..height {
        for x in 0..width {
            let index = ((y * width + x) * 4) as usize;
            if y < half {
                // A six-stop hue sweep across, and a luma ramp down.
                let hue = (x as f32 / width.max(1) as f32) * 6.0;
                let luma = 0.25 + 0.7 * (y as f32 / half.max(1) as f32);
                let (red, green, blue) = hue_to_rgb(hue, luma);
                // Halfway to luma rather than fully saturated: vibrance only acts
                // on colours that are not already at full chroma, so a fully
                // saturated ramp would make its swatch identical to the reference
                // and look like a broken button.
                let grey =
                    0.2126 * f32::from(red) + 0.7152 * f32::from(green) + 0.0722 * f32::from(blue);
                let mix = |channel: u8| {
                    (grey + (f32::from(channel) - grey) * 0.45)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                pixels[index] = mix(red);
                pixels[index + 1] = mix(green);
                pixels[index + 2] = mix(blue);
            } else {
                // A grid on mid grey: 8 px lines on a 24 px pitch, scaled to the
                // requested size so a small swatch still shows an edge.
                let pitch = (width / 8).max(4);
                let line =
                    (x % pitch) < (pitch / 8).max(1) || ((y - half) % pitch) < (pitch / 8).max(1);
                let value = if line { 235 } else { 118 };
                pixels[index] = value;
                pixels[index + 1] = value;
                pixels[index + 2] = value;
            }
            pixels[index + 3] = 255;
        }
    }
    Ok(pixels)
}

/// Fully saturated HSV at the given hue (0..6) and value, converted to 8-bit RGB.
fn hue_to_rgb(hue: f32, value: f32) -> (u8, u8, u8) {
    let sector = hue.rem_euclid(6.0);
    let offset = sector.fract();
    let (rising, falling) = (offset, 1.0 - offset);
    let (red, green, blue) = match sector.floor() as u32 {
        0 => (1.0, rising, 0.0),
        1 => (falling, 1.0, 0.0),
        2 => (0.0, 1.0, rising),
        3 => (0.0, falling, 1.0),
        4 => (rising, 0.0, 1.0),
        _ => (1.0, 0.0, falling),
    };
    let scale = |channel: f32| (channel * value * 255.0).round().clamp(0.0, 255.0) as u8;
    (scale(red), scale(green), scale(blue))
}

#[cfg(test)]
mod effect_preview_tests {
    use super::*;
    use or_core::EffectTarget;

    fn mean(pixels: &[u8]) -> f32 {
        let sum: u64 = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| u64::from(px[0]) + u64::from(px[1]) + u64::from(px[2]))
            .sum();
        sum as f32 / (pixels.len() as f32 * 0.75)
    }

    /// The reference picture has to be varied enough that an effect has something
    /// to change: a flat fill would make every swatch look identical and a person
    /// would judge the catalogue on nothing.
    #[test]
    fn the_reference_picture_is_not_flat() {
        let pixels = reference_picture(96, 64).expect("reference");
        let unique: std::collections::HashSet<(u8, u8, u8)> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| (px[0], px[1], px[2]))
            .collect();
        assert!(unique.len() > 100, "only {} distinct colours", unique.len());
        let left = {
            let px = &pixels[4 * 4..4 * 4 + 3];
            (px[0], px[1], px[2])
        };
        let right = {
            let px = &pixels[90 * 4..90 * 4 + 3];
            (px[0], px[1], px[2])
        };
        assert_ne!(left, right, "the colour ramp must actually ramp");
    }

    /// A swatch is drawn by the renderer's own effect path, so what it shows is
    /// what an exported frame would do. An entry that changed nothing would be a
    /// button that applies and looks broken.
    #[test]
    fn every_catalog_entry_changes_its_own_preview() {
        let reference = reference_picture(96, 64).expect("reference");
        for entry in or_core::catalog() {
            if entry.target != EffectTarget::Clip {
                continue;
            }
            let preview = effect_preview(&entry, 96, 64).expect("preview");
            assert_eq!(preview.len(), reference.len());
            assert!(
                preview != reference,
                "catalogue entry `{}` produced a preview identical to the reference picture, so applying it would look like a broken button",
                entry.id
            );
        }
    }

    /// A brightness of +10 % has to be visibly brighter, not merely different:
    /// a swatch that changes by one code value is a swatch that lies.
    #[test]
    fn a_brightness_swatch_is_measurably_brighter() {
        let reference = reference_picture(96, 64).expect("reference");
        let entry = or_core::catalog_entry("brightness").expect("brightness is catalogued");
        let preview = effect_preview(&entry, 96, 64).expect("preview");
        assert!(
            mean(&preview) > mean(&reference) + 8.0,
            "brightness moved the mean by only {:.2}",
            mean(&preview) - mean(&reference)
        );
    }

    /// The whip pan's eight weights are a property of the transition, not of the
    /// pixel it is drawing.
    ///
    /// The shipped loop called `exp` for every sample of every pixel — sixteen
    /// million transcendentals for one 1080p frame, 65.00 ms against 25.73 ms with
    /// the weights built once — and the arithmetic is bit-identical, because
    /// `whip_weight` is memoised, not changed. This lane pins the sequence the
    /// renderer actually multiplies by, so a later edit to the falloff fails here
    /// rather than quietly changing how every whip pan looks.
    /// A banded transition is the serial transition.
    ///
    /// Every kind the renderer bands reads only its own rows and writes only its own
    /// pixels, which is what makes the split legal at all. "Legal in principle" is how
    /// a rewrite quietly changes a pixel, so this compares the shipped renderer — which
    /// picks the band count from the machine — against the same transitions drawn with
    /// ONE band, at a size above the banding threshold so the split is real.
    ///
    /// The sizes are odd on purpose: 853x541 has a height that no band count divides
    /// evenly, so an off-by-one in the row split shows up here rather than at 1080p
    /// where it would too, but only after somebody looked.
    #[test]
    fn a_banded_transition_is_the_serial_transition() {
        let width = 853_u32;
        let height = 541_u32;
        let frame: Vec<u8> = (0..(width as usize * height as usize))
            .flat_map(|index| {
                let x = (index % width as usize) as u8;
                let y = (index / width as usize) as u8;
                [x.wrapping_mul(5), y.wrapping_mul(11), x ^ y, 255]
            })
            .collect();
        // Above MIN_BANDED_PIXELS (262 144), so the shipped path really splits.
        assert!(
            (width as usize) * (height as usize) > 262_144,
            "the frame must be large enough that the renderer bands it"
        );
        for kind in [
            TransitionKind::WhipPan,
            TransitionKind::WipeRadial,
            TransitionKind::Glitch,
            TransitionKind::Morph,
            TransitionKind::LightLeak,
            TransitionKind::FilmBurn,
        ] {
            for progress_basis_points in [2_500_u16, 5_000, 7_500] {
                let banded = process_visual_rgba(
                    width,
                    height,
                    &frame,
                    &[],
                    &[VisualTransition {
                        kind,
                        visibility_basis_points: progress_basis_points,
                        entering: true,
                    }],
                )
                .expect("a banded transition");
                let serial = with_one_band(|| {
                    process_visual_rgba(
                        width,
                        height,
                        &frame,
                        &[],
                        &[VisualTransition {
                            kind,
                            visibility_basis_points: progress_basis_points,
                            entering: true,
                        }],
                    )
                    .expect("a serial transition")
                });
                assert_eq!(
                    banded,
                    serial,
                    "{} at {progress_basis_points} basis points drew a different frame banded than serial",
                    kind.wire_name()
                );
            }
        }
    }

    /// Runs `draw` with the transition band count forced to one, then restores it.
    ///
    /// The renderer chooses its band count from the machine, so a lane cannot ask it
    /// for the serial form through the public entry point. Rather than ship a test
    /// switch in the renderer, the band count is read from one process-wide atomic
    /// that only this module writes; production code never sets it.
    fn with_one_band<T>(draw: impl FnOnce() -> T) -> T {
        let previous = TRANSITION_BAND_OVERRIDE.swap(1, std::sync::atomic::Ordering::SeqCst);
        let drawn = draw();
        TRANSITION_BAND_OVERRIDE.store(previous, std::sync::atomic::Ordering::SeqCst);
        drawn
    }

    /// A reference whip pan: the SHIPPED arithmetic, with `exp` back inside the
    /// per-pixel loop and no hoisting at all.
    ///
    /// Written out rather than shared with the renderer on purpose. A lane that
    /// called the renderer to check the renderer would agree with any change to it;
    /// this is the loop as it stood before the hoist, so "the frames are identical"
    /// means the hoist changed the SPEED and nothing else.
    fn reference_whip_pan(width: usize, height: usize, frame: &[u8], progress: f32) -> Vec<u8> {
        let travel = (1.0 - progress) * width as f32;
        let trail = (1.0 - progress) * (width as f32 * 0.18);
        let mut moved = vec![0_u8; frame.len()];
        for row in 0..height {
            for column in 0..width {
                let basis = column as f32 + travel;
                let mut accumulated = [0.0_f32; 4];
                let mut weight_total = 0.0_f32;
                for sample in 0..8 {
                    let offset = trail * (sample as f32 / 7.0);
                    let source = basis + offset;
                    if source < 0.0 || source >= width as f32 {
                        continue;
                    }
                    let weight = (-(sample as f32) / 2.0).exp();
                    let from = (row * width + (source as usize).min(width - 1)) * 4;
                    for channel in 0..4 {
                        accumulated[channel] += f32::from(frame[from + channel]) * weight;
                    }
                    weight_total += weight;
                }
                if weight_total > 0.0 {
                    let to = (row * width + column) * 4;
                    for channel in 0..4 {
                        moved[to + channel] =
                            (accumulated[channel] / weight_total).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        moved
    }

    /// Hoisting the weights may not move one bit of the picture.
    ///
    /// The shipped form called `exp` for every sample of every pixel. The weights
    /// depend on the transition and the frame width and on nothing else, so
    /// computing them once is the same arithmetic — but "obviously the same" is how
    /// a faster renderer quietly renders something else. This compares against the
    /// loop as it stood, at three progresses and on a gradient wide enough for the
    /// trail to reach past both edges.
    #[test]
    fn a_hoisted_whip_pan_draws_the_frame_the_per_pixel_exp_drew() {
        let width = 37;
        let height = 11;
        let frame: Vec<u8> = (0..(width * height))
            .flat_map(|index| {
                let x = (index % width) as u8;
                let y = (index / width) as u8;
                [
                    x.wrapping_mul(7),
                    y.wrapping_mul(23),
                    x.wrapping_add(y),
                    255,
                ]
            })
            .collect();
        for progress_basis_points in [1_000_u16, 5_000, 9_000] {
            let drawn = process_visual_rgba(
                width as u32,
                height as u32,
                &frame,
                &[],
                &[VisualTransition {
                    kind: TransitionKind::WhipPan,
                    visibility_basis_points: progress_basis_points,
                    entering: true,
                }],
            )
            .expect("a whip pan");
            let expected = reference_whip_pan(
                width,
                height,
                &frame,
                f32::from(progress_basis_points) / 10_000.0,
            );
            assert_eq!(
                drawn, expected,
                "at {progress_basis_points} basis points the hoisted whip pan drew a different frame"
            );
        }
    }

    #[test]
    fn a_whip_pans_weights_fall_off_and_sum_to_a_usable_divisor() {
        let weights: Vec<f32> = (0..WHIP_SAMPLES).map(whip_weight).collect();
        assert_eq!(
            weights.len(),
            8,
            "the smeared frame is built from eight samples"
        );
        assert!(
            weights[0] > 0.99,
            "the sample on the leading edge carries nearly all the weight: {}",
            weights[0]
        );
        for pair in weights.windows(2) {
            assert!(
                pair[1] < pair[0],
                "each sample must weigh less than the one before it: {weights:?}"
            );
        }
        let total: f32 = weights.iter().sum();
        assert!(
            total.is_finite() && total > 1.0,
            "the divisor every pixel is divided by must be a finite number above one, saw {total}"
        );
        assert!(
            weights[WHIP_SAMPLES - 1] > 0.0,
            "the last sample still contributes, or the trail would end in a cliff"
        );
    }

    /// A transition swatch is drawn mid-way through the join. At 0 % or 100 % it
    /// would be the picture itself, which teaches a person nothing about it.
    #[test]
    fn a_transition_swatch_is_the_picture_partway_through_the_join() {
        let reference = reference_picture(96, 64).expect("reference");
        let entry = or_core::catalog_entry("iris_circle_transition").expect("iris is catalogued");
        let preview = effect_preview(&entry, 96, 64).expect("preview");
        assert_ne!(preview, reference, "an iris preview must show the reveal");
        // The centre is inside the circle and the corner is not.
        let centre = &preview[(32 * 96 + 48) * 4..(32 * 96 + 48) * 4 + 3];
        let corner = &preview[(2 * 96 + 2) * 4..(2 * 96 + 2) * 4 + 3];
        assert_ne!(centre, corner, "the reveal must not be uniform");
    }
    #[test]
    fn a_scratch_pool_keeps_no_more_entries_than_its_rgba_sibling() {
        // The rule is a pure function so it can be proved on a host with no GPU: building real
        // scratch entries needs a device, and a lane that needs one is a lane that gets skipped.
        assert_eq!(CompositorPool::MAX_TARGETS, 2);
        assert!(holds_another(0), "an empty pool keeps what it is handed");
        assert!(
            holds_another(CompositorPool::MAX_TARGETS - 1),
            "the last slot is still available"
        );
        assert!(
            !holds_another(CompositorPool::MAX_TARGETS),
            "a full pool must drop the entry, as the RGBA pool does"
        );
        assert!(!holds_another(CompositorPool::MAX_TARGETS + 7));
    }

    #[test]
    fn every_scratch_pool_asks_the_rule_before_it_keeps_an_entry() {
        // The lane above proves the RULE and would stay green if `give_back` stopped calling it:
        // a sabotage that deleted the call passed every lane in this file. So the call site is
        // checked in the SOURCE, which is a property of the file and cannot be faked by a device
        // that is not there. It reads the two pools' `give_back` bodies and requires an
        // entry-limit test in both.
        let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
            .expect("the crate's own source");
        for pool in ["RgbaReadbackPool", "Nv12ScratchPool"] {
            let start = source
                .find(&format!("impl {pool} {{"))
                .unwrap_or_else(|| panic!("{pool} has an impl block"));
            let body = &source[start..];
            let give_back = body
                .find("fn give_back")
                .unwrap_or_else(|| panic!("{pool} hands entries back"));
            let tail = &body[give_back..];
            let ends = tail.find("\n    }\n").expect("give_back has an end");
            let text = &tail[..ends];
            // Either spelling counts: the RGBA pool compares against `MAX_TARGETS` inline, and the
            // NV12 pool asks `holds_another`, which IS that comparison. A lane that demanded one
            // spelling would fail a pool that is correct.
            assert!(
                text.contains("MAX_TARGETS") || text.contains("holds_another"),
                "{pool}::give_back must bound the entries it keeps, or a caller holding several \
                 pending planes of one size grows it without limit"
            );
        }
    }
}
