//! A 3D scene bound as a texture layer must composite to the same pixels as the
//! same scene read back to RGBA and uploaded as an RGBA layer.
//!
//! `RenderDevice::render_scene3d_texture` resolves the MSAA target into an
//! owned `Rgba8Unorm` texture on the same device; the compositor binds it as a
//! `CompositorLayer::Texture`. This lane is the parity claim: the two routes
//! (GPU texture vs readback + upload) produce identical bytes through the
//! compositor, including over a nontrivial background.

mod support;

use or_core::{Crop, Opacity, Transform};
use or_render::{CompositorLayer, RenderSize, RgbaVideoLayer, TextureVideoLayer};
use serde_json::json;

fn scene() -> String {
    json!({
        "format": "or.scene3d/1",
        "name": "texture-parity",
        "width": 64,
        "height": 64,
        "fps": 30,
        "duration_ms": 1000,
        "environment": {
            "sky_top": [0.05, 0.1, 0.25],
            "sky_horizon": [0.9, 0.45, 0.2],
            "ground_color": [0.08, 0.06, 0.05],
            "sun_direction": [0.4, 0.7, 0.6],
            "sun_color": [1.0, 0.9, 0.8],
            "sun_intensity": 4.0,
            "ambient_intensity": 0.5,
            "fog_color": [0.2, 0.15, 0.15],
            "fog_density": 0.001,
            "exposure": 1.0
        },
        "camera": {
            "fov_degrees": 45.0,
            "near": 0.1,
            "far": 500.0,
            "keyframes": [{"at_ms": 0, "position": [0.0, 1.5, 6.0], "target": [0.0, 0.5, 0.0], "fov_degrees": 45.0}]
        },
        "objects": [
            {
                "id": "cube",
                "kind": "box",
                "geometry": {"type": "box", "size": [1.0, 1.0, 1.0]},
                "transform": {"position": [0.0, 0.5, 0.0], "rotation": [0.0, 25.0, 0.0]},
                "material": {"base_color": [0.8, 0.3, 0.2], "metallic": 0.2, "roughness": 0.5}
            }
        ]
    })
    .to_string()
}

const W: u32 = 96;
const H: u32 = 64;

fn background() -> Vec<u8> {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = index as u32 % W;
        let y = index as u32 / W;
        pixel[0] = (x * 2) as u8;
        pixel[1] = (y * 4) as u8;
        pixel[2] = ((x + y) * 2) as u8;
        pixel[3] = 255;
    }
    pixels
}

#[test]
fn a_scene_texture_layer_composites_like_the_readback_layer() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let scene = scene();
    for samples in [1_u32, 4] {
        let pixels = device
            .render_scene3d_with_samples(&scene, 0.0, W, H, None, samples)
            .expect("scene renders to pixels");
        let texture = device
            .render_scene3d_texture(&scene, 0.0, W, H, None, samples)
            .expect("scene renders to a texture");
        let size = RenderSize::new(W, H).expect("size");
        let bg = background();
        let layer = RgbaVideoLayer::new(W, H, &bg)
            .expect("background layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings");

        let from_pixels = device
            .composite_layers(
                size,
                &[
                    CompositorLayer::Rgba(layer),
                    CompositorLayer::Rgba(
                        RgbaVideoLayer::new(W, H, &pixels)
                            .expect("scene layer")
                            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
                            .expect("settings"),
                    ),
                ],
            )
            .expect("pixel composite")
            .into_pixels();

        let texture_layer = TextureVideoLayer::new(texture.texture(), W, H)
            .expect("texture layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings");
        let from_texture = device
            .composite_layers(
                size,
                &[
                    CompositorLayer::Rgba(layer),
                    CompositorLayer::Texture(texture_layer),
                ],
            )
            .expect("texture composite")
            .into_pixels();

        assert_eq!(
            from_pixels.len(),
            from_texture.len(),
            "samples={samples}: composite sizes differ"
        );
        let differing = from_pixels
            .iter()
            .zip(&from_texture)
            .filter(|(a, b)| a != b)
            .count();
        let max = from_pixels
            .iter()
            .zip(&from_texture)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert_eq!(
            (differing, max),
            (0, 0),
            "samples={samples}: the texture layer must be byte-identical to the readback layer"
        );
    }
}

/// The preview texture sink acquires a target set without the shadow map or the
/// CPU readback buffer, and the pixel sink (export / CPU paths) requires them.
/// Both reuse the one-set pool by size and sample count, so alternating between
/// them at the same size must never hand a texture render a set whose shadow
/// bind group is missing, nor let a pixel render borrow a set without a
/// readback buffer — the pool keys the resource shape in (Round 2 optimisation
/// of the 2026-12-28 audit: preview GEM 170 MB, shadow map 16 MB/set + readback
/// 8 MB/set kept resident for nothing on the texture path).
#[test]
fn alternating_texture_and_pixel_renders_keep_their_own_target_shape() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let scene = scene();
    let pixel_a = device
        .render_scene3d_with_samples(&scene, 0.0, W, H, None, 4)
        .expect("export-shape render (4 samples)");
    assert_eq!(pixel_a.len(), (W * H * 4) as usize);
    for _ in 0..3 {
        // Preview path: texture only, no CPU readback buffer.
        let texture = device
            .render_scene3d_texture(&scene, 0.0, W, H, None, 4)
            .expect("preview texture render after a pixel render");
        assert_eq!((texture.width(), texture.height()), (W, H));
        // Export path again: must come back with its readback buffer.
        let pixel_b = device
            .render_scene3d_with_samples(&scene, 0.0, W, H, None, 4)
            .expect("pixel render after a texture render");
        assert_eq!(
            pixel_b, pixel_a,
            "pixel output must not depend on the pool shape"
        );
    }
}

/// The desktop preview uses 2x MSAA when the render device enabled the
/// adapter's own format features (requested in `RenderDevice::new_with_backends`
/// so the preview's MSAA colour/depth attachments are half the 4x ones). On a
/// host whose adapter lists 2x for Rgba8Unorm (the Intel UHD 770 does), the
/// device must say so and a 2x scene render must validate; an adapter without
/// the feature reports false and the preview stays at 4x.
#[test]
fn two_sample_msaa_is_only_claimed_when_the_device_enabled_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let claimed = device.supports_two_sample_msaa();
    let scene = scene();
    if claimed {
        let texture = device
            .render_scene3d_texture(&scene, 0.0, W, H, None, 2)
            .expect("2x preview target validates when the device claims support");
        assert_eq!((texture.width(), texture.height()), (W, H));
        let pixels = device
            .render_scene3d_with_samples(&scene, 0.0, W, H, None, 2)
            .expect("2x pixel target validates when the device claims support");
        assert_eq!(pixels.len(), (W * H * 4) as usize);
    }
}
