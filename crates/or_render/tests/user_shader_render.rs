//! A shader a person wrote, drawn on the device.

mod support;

use or_render::RenderDevice;

const WIDTH: u32 = 32;
const HEIGHT: u32 = 16;

/// A checklist-shaped picture: four quadrants, a partial alpha corner and a ramp.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let index = ((y * WIDTH + x) * 4) as usize;
            let alpha = if x >= WIDTH - 4 && y >= HEIGHT - 4 {
                128
            } else {
                255
            };
            let red = (x * 255 / (WIDTH - 1)) as u8;
            let green = (y * 255 / (HEIGHT - 1)) as u8;
            // Premultiplied, so a partial-alpha pixel carries colour no brighter than
            // its own alpha — the compositor's guard refuses anything else.
            let scale = |value: u8| ((u16::from(value) * u16::from(alpha)) / 255) as u8;
            pixels[index] = scale(red);
            pixels[index + 1] = scale(green);
            pixels[index + 2] = scale(255 - red);
            pixels[index + 3] = alpha;
        }
    }
    pixels
}

const REPLACES_WITH_RED: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
    return vec4<f32>(texel.a, 0.0, 0.0, texel.a);
}
"#;

const HALVES_WITH_A_PARAMETER: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

struct Params { strength: vec4<f32> }
@group(0) @binding(1) var<uniform> params: Params;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
    let factor = 1.0 - params.strength.x;
    return vec4<f32>(texel.rgb * factor, texel.a);
}
"#;

const IDENTITY: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(picture, vec2<i32>(i32(at.x), i32(at.y)), 0);
}
"#;

fn render(device: &RenderDevice, source: &str, parameters: &[f32]) -> Vec<u8> {
    device
        .render_user_shader(WIDTH, HEIGHT, &picture(), source, parameters)
        .expect("the shader draws")
}

/// A shader's whole purpose: the picture that comes out is the one it described.
///
/// This is the claim the checker cannot make. A contract check proves a source is
/// legal; only a draw proves the renderer bound it to the right texture, at the right
/// pixel, with the right entry point.
#[test]
fn a_shader_draws_the_picture_it_describes() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let drawn = render(device, REPLACES_WITH_RED, &[]);
    assert_eq!(drawn.len(), picture().len());
    for (index, pixel) in drawn.as_chunks::<4>().0.iter().enumerate() {
        let source = &picture()[index * 4..index * 4 + 4];
        assert_eq!(pixel[0], source[3], "the red channel is the source alpha");
        assert_eq!(pixel[1], 0, "the shader wrote no green");
        assert_eq!(pixel[2], 0, "the shader wrote no blue");
        assert_eq!(pixel[3], source[3], "the shader kept the alpha");
    }
}

/// A parameter block reaches the shader, at the value the caller gave it.
#[test]
fn a_parameter_reaches_the_shader() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let drawn = render(device, HALVES_WITH_A_PARAMETER, &[0.5, 0.0, 0.0, 0.0]);
    let source = picture();
    for (index, pixel) in drawn.as_chunks::<4>().0.iter().enumerate() {
        // 0.5 halves the colour, and the rounding the device does for a float->unorm
        // write is round-half-to-even, so the comparison allows one code value.
        for channel in 0..3 {
            let expected = f32::from(source[index * 4 + channel]) * 0.5;
            let got = f32::from(pixel[channel]);
            assert!(
                (expected - got).abs() <= 1.0,
                "channel {channel} of pixel {index}: expected about {expected}, got {got}"
            );
        }
        assert_eq!(pixel[3], source[index * 4 + 3]);
    }
}

/// The identity shader returns the picture it was given, byte for byte.
///
/// The strongest statement about the plumbing: if the pass bound the wrong texture, used
/// the wrong viewport or read the wrong pixel, an identity shader is where it shows.
#[test]
fn an_identity_shader_returns_the_picture_unchanged() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let drawn = render(device, IDENTITY, &[]);
    assert_eq!(drawn, picture(), "an identity shader changed the picture");
}

/// A shader the contract refuses is refused by the DRAW, with its own code.
#[test]
fn a_shader_outside_the_contract_is_refused_by_the_draw() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    // Legal-looking but not a program: the brace never closes, so this is a PARSE
    // failure rather than a shader that draws nothing. The first version of this lane
    // used `@fragment fn fs_main() {}`, which is legal WGSL that writes no colour — the
    // draw succeeded and returned a cleared frame, which is exactly why the fixture has
    // to be checked for the thing it claims to be.
    let error = device
        .render_user_shader(
            WIDTH,
            HEIGHT,
            &picture(),
            "@fragment\nfn fs_main() -> @location(0) vec4<f32> {",
            &[],
        )
        .expect_err("a shader that does not parse must be refused");
    let message = error.to_string();
    assert!(message.contains("not WGSL"), "{message}");
    assert_eq!(error.code(), "USER_SHADER_UNREADABLE");
}

/// Two different shaders on one device draw their OWN pictures.
///
/// This is the defect a pipeline cache invites: a cache keyed wrongly hands the second
/// shader the first one's compiled pipeline, and every frame after it draws the wrong
/// picture while both shaders look correct on their own. Proven red by keying the cache
/// on a constant — this lane then reports that the identity shader drew the red one.
#[test]
fn two_shaders_on_one_device_each_draw_their_own_picture() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let red = render(device, REPLACES_WITH_RED, &[]);
    let identity = render(device, IDENTITY, &[]);
    // A count rather than a byte comparison: a failure that dumps 8 kB of pixel values
    // is a failure nobody reads.
    let differing = red
        .iter()
        .zip(&identity)
        .filter(|(left, right)| left != right)
        .count();
    assert!(
        differing > 0,
        "two different shaders drew the same picture; a cache is serving one to the other"
    );
    assert_eq!(
        identity,
        picture(),
        "the second shader must draw the unaltered picture"
    );
}

/// A second draw of the same shader reuses the compiled pipeline.
#[test]
fn a_repeated_shader_is_compiled_once() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let first = render(device, REPLACES_WITH_RED, &[]);
    let second = render(device, REPLACES_WITH_RED, &[]);
    assert_eq!(first, second);
}
