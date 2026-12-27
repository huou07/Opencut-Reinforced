//! WGSL shader sources owned by the render spine.
//! Extracted verbatim from `lib.rs`; each constant is compiled by `RenderDevice`.

/// The shader that turns a composited RGBA target into NV12.
///
/// BT.709 primaries, limited (MPEG) range, which is what the hardware encoder
/// and the previous swscale path both expect. Luma is written per pixel; chroma
/// is written once per 2x2 block by averaging the four source texels, because
/// NV12 interleaves one chroma pair per block.
pub(super) const NV12_SHADER: &str = r#"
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
pub(super) const NV12_COMPUTE_SHADER: &str = r#"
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
pub(super) const BLEND_LAYER_SHADER: &str = r#"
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
pub(super) const BLUR_SHADER: &str = r#"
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
pub(super) const CLARITY_SHADER: &str = r#"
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
pub(super) const GLOW_SHADER: &str = r#"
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
pub(super) const GRAIN_SHADER: &str = r#"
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
pub(super) const SHARPEN_SHADER: &str = r#"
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
pub(super) const VHS_SHADER: &str = r#"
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

pub(super) const GRADE_SHADER: &str = r#"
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
pub(super) const YUV10_COMPUTE_SHADER: &str = r#"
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
pub(super) const LAYER_GRADE_SHADER: &str = r#"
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
pub(super) const TRANSITION_SHADER: &str = r#"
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

pub(super) const NV12_LAYER_SHADER: &str = r#"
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
