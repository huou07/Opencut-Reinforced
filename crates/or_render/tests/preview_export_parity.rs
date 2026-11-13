//! The viewer and the encoder must show the same picture.
//!
//! Preview reads back packed RGBA for the viewer texture. An export that uses a
//! hardware encoder reads back NV12 planes instead, converted on the GPU, so the
//! two paths only share one composition if that conversion is honest. A range or
//! matrix mistake there is exactly what makes a preview look right and the file
//! look washed out, so this lane renders one frame twice and compares the
//! pictures instead of trusting the shared graph by inspection.
//!
//! What it establishes: for the same snapshot, layers and size, the RGBA picture
//! the viewer receives and the NV12 picture the encoder receives decode to the
//! same image within the tolerance 4:2:0 chroma subsampling allows.
//!
//! What it does not: it is not an encode/decode round trip, so it makes no claim
//! about a specific codec's quality. That is measured separately by the export
//! lanes. It also skips itself when no wgpu adapter is available, and says so,
//! rather than passing on a machine that rendered nothing.

use or_core::{
    ClipAnimation, Crop, Keyframe, KeyframeEasing, KeyframeTrack, Opacity, ProjectDocument,
    RationalTime, TextAlignment, TextColor, TextFormatting, TimeRange, Transform,
};
use or_render::{
    Nv12Planes, RenderDevice, RenderScale, RenderSize, RgbaVideoLayer, TextRasterizer,
};
use or_runtime::RenderSnapshot;
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
/// BT.709 limited-range luma bounds, the mapping the NV12 readback documents.
const LUMA_BLACK: f32 = 16.0;

#[test]
fn preview_rgba_and_export_nv12_agree_on_one_composition() {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping preview/export parity: no usable wgpu adapter: {error}");
            return;
        }
    };

    let layer = text_layer();
    let layers = [layer];
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let snapshot = snapshot();

    let rgba = renderer
        .render_rgba_layers(snapshot, size, &layers)
        .expect("rgba readback")
        .pixels()
        .to_vec();
    let planes = renderer
        .render_rgba_layers_nv12(snapshot, size, &layers)
        .expect("nv12 readback");

    assert_eq!(rgba.len(), (WIDTH * HEIGHT * 4) as usize);
    let decoded = nv12_to_rgba(&planes);
    assert_eq!(decoded.len(), rgba.len());

    let psnr = psnr(&rgba, &decoded);
    let adapter = renderer.adapter_info();
    eprintln!(
        "preview/export parity PSNR {psnr:.2} dB on {} ({})",
        adapter.name(),
        adapter.driver()
    );
    assert!(
        psnr >= 30.0,
        "preview and export layouts disagree: PSNR {psnr:.2} dB"
    );

    // Geometry has to match too: a crop or scale difference can keep a high PSNR
    // on a mostly dark frame while moving the words.
    let (rgba_x, rgba_y) = ink_centroid(&rgba);
    let (decoded_x, decoded_y) = ink_centroid(&decoded);
    assert!(
        (rgba_x - decoded_x).abs() <= 0.5 && (rgba_y - decoded_y).abs() <= 0.5,
        "ink moved between layouts: rgba ({rgba_x:.2}, {rgba_y:.2}) vs nv12 ({decoded_x:.2}, {decoded_y:.2})"
    );

    // And the black background must not shift: a limited/full range mix-up moves
    // every black pixel by about 16 levels, which this catches even when the PSNR
    // stays acceptable.
    let background = decoded[..4].to_vec();
    assert_eq!(background[0], 0);
    assert_eq!(background[1], 0);
    assert_eq!(background[2], 0);
}

/// A title carries the same share of the frame when the canvas shrinks.
///
/// The parity above proves the two OUTPUT layouts agree; it cannot see a
/// composition whose content was drawn at the wrong size, because both layouts
/// would agree on the same wrong picture. This row covers that: the same
/// composition rendered into a full-size canvas at unity and into a half-size
/// canvas at half scale must put its ink over the same fraction of the frame, and
/// both of those layouts must still agree with each other. A rasteriser that drew
/// type at an absolute pixel size — the defect R11 records — fails the first
/// assertion, because the half canvas would hold the same absolute glyph size.
#[test]
fn a_half_size_canvas_draws_the_same_title_at_the_same_share_of_the_frame() {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping scaled-text parity: no usable wgpu adapter: {error}");
            return;
        }
    };
    let snapshot = snapshot();
    // The composition is the full canvas; the small canvas is a render of it at
    // half the width, exactly what a downscaled preview of a larger project is.
    let full = measure_ink(&renderer, snapshot, WIDTH, HEIGHT, RenderScale::UNITY);
    let half = measure_ink(
        &renderer,
        snapshot,
        WIDTH / 2,
        HEIGHT / 2,
        RenderScale::for_widths(WIDTH / 2, WIDTH),
    );

    let full_share = full.ink_height / f32::from(HEIGHT as u16);
    let half_share = half.ink_height / f32::from((HEIGHT / 2) as u16);
    assert!(
        (full_share - half_share).abs() < 0.02,
        "a title changed its share of the frame with the canvas: {full_share:.4} at \
         {WIDTH}x{HEIGHT} against {half_share:.4} at {}x{}",
        WIDTH / 2,
        HEIGHT / 2
    );
    // The half-size render is genuinely smaller in absolute pixels, so equal
    // shares are a scaled picture and not one raster compared with itself.
    assert!(
        half.ink_height < full.ink_height,
        "the half-size canvas did not shrink the glyphs: {} against {}",
        half.ink_height,
        full.ink_height
    );
    // Both layouts still agree at the scaled size.
    assert!(
        full.psnr >= 30.0 && half.psnr >= 30.0,
        "a layout disagreed: PSNR {:.2} dB at full size, {:.2} dB at half size",
        full.psnr,
        half.psnr
    );
}

struct InkRow {
    psnr: f64,
    ink_height: f32,
}

/// Renders one title into a `width`x`height` canvas at `scale` and reports how
/// well the two layouts agree and how tall the ink is in pixels.
fn measure_ink(
    renderer: &RenderDevice,
    snapshot: RenderSnapshot,
    width: u32,
    height: u32,
    scale: RenderScale,
) -> InkRow {
    let layer = text_layer_scaled(width, height, scale);
    let layers = [layer];
    let size = RenderSize::new(width, height).expect("size");
    let rgba = renderer
        .render_rgba_layers(snapshot, size, &layers)
        .expect("rgba readback")
        .pixels()
        .to_vec();
    let planes = renderer
        .render_rgba_layers_nv12(snapshot, size, &layers)
        .expect("nv12 readback");
    let decoded = nv12_to_rgba(&planes);
    InkRow {
        psnr: psnr(&rgba, &decoded),
        ink_height: ink_height(&rgba, width, height),
    }
}

fn ink_height(pixels: &[u8], width: u32, height: u32) -> f32 {
    let mut top = height as usize;
    let mut bottom = 0usize;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let luma = 0.2126 * f32::from(pixel[0])
            + 0.7152 * f32::from(pixel[1])
            + 0.0722 * f32::from(pixel[2]);
        if luma <= 8.0 {
            continue;
        }
        let row = index / width as usize;
        top = top.min(row);
        bottom = bottom.max(row + 1);
    }
    bottom.saturating_sub(top) as f32
}

fn text_layer_scaled(width: u32, height: u32, scale: RenderScale) -> RgbaVideoLayer<'static> {
    let mut rasterizer = TextRasterizer::new();
    let pixels = rasterizer
        .rasterize_spans_scaled(
            "Preview\n= export",
            &[],
            text_formatting(),
            width,
            height,
            scale,
        )
        .expect("rasterize the parity frame");
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    RgbaVideoLayer::new(width, height, leaked).expect("layer")
}

fn text_formatting() -> TextFormatting {
    TextFormatting {
        size_milli_points: 36_000,
        alignment: TextAlignment::Center,
        color: TextColor {
            red: 245,
            green: 245,
            blue: 245,
            alpha: 255,
        },
        ..TextFormatting::default()
    }
}

fn text_layer() -> RgbaVideoLayer<'static> {
    let mut rasterizer = TextRasterizer::new();
    let formatting = TextFormatting {
        size_milli_points: 36_000,
        alignment: TextAlignment::Center,
        color: TextColor {
            red: 245,
            green: 245,
            blue: 245,
            alpha: 255,
        },
        ..TextFormatting::default()
    };
    let pixels = rasterizer
        .rasterize("Preview\n= export", formatting, WIDTH, HEIGHT)
        .expect("rasterize the parity frame");
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    RgbaVideoLayer::new(WIDTH, HEIGHT, leaked).expect("layer")
}

fn snapshot() -> RenderSnapshot {
    let project = ProjectDocument::new("parity");
    RenderSnapshot::new(
        project.id(),
        project.revision(),
        TimeRange::new(RationalTime::ZERO, RationalTime::new(1, 24).expect("time")).expect("range"),
    )
}

/// BT.709 limited-range NV12 back to RGB, the inverse of the readback the export
/// path uses. Written out here rather than reused so the test fails if the
/// documented mapping and the implementation drift apart.
fn nv12_to_rgba(planes: &Nv12Planes) -> Vec<u8> {
    let width = planes.width() as usize;
    let height = planes.height() as usize;
    let luma = planes.luma();
    let chroma = planes.chroma();
    let mut out = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let luma_index = y * width + x;
            let chroma_index = (y / 2) * width + (x / 2) * 2;
            let l = f32::from(luma[luma_index]) - LUMA_BLACK;
            let u = f32::from(chroma[chroma_index]) - 128.0;
            let v = f32::from(chroma[chroma_index + 1]) - 128.0;
            let r = 1.164 * l + 1.793 * v;
            let g = 1.164 * l - 0.213 * u - 0.533 * v;
            let b = 1.164 * l + 2.112 * u;
            let index = luma_index * 4;
            out[index] = clamp(r);
            out[index + 1] = clamp(g);
            out[index + 2] = clamp(b);
            out[index + 3] = 255;
        }
    }
    out
}

fn clamp(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

fn psnr(left: &[u8], right: &[u8]) -> f64 {
    let mut squared = 0.0f64;
    let mut samples = 0u64;
    for (a, b) in left.iter().zip(right) {
        // Alpha is opaque on both sides; luminance and chroma carry the claim.
        let difference = f64::from(*a) - f64::from(*b);
        squared += difference * difference;
        samples += 1;
    }
    let mse = squared / samples as f64;
    if mse == 0.0 {
        return f64::INFINITY;
    }
    10.0 * (255.0f64 * 255.0 / mse).log10()
}

fn ink_centroid(pixels: &[u8]) -> (f32, f32) {
    let mut weight = 0.0f32;
    let mut x_sum = 0.0f32;
    let mut y_sum = 0.0f32;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let luma = 0.2126 * f32::from(pixel[0])
            + 0.7152 * f32::from(pixel[1])
            + 0.0722 * f32::from(pixel[2]);
        if luma <= 8.0 {
            continue;
        }
        weight += luma;
        x_sum += (index % WIDTH as usize) as f32 * luma;
        y_sum += (index / WIDTH as usize) as f32 * luma;
    }
    assert!(weight > 0.0, "the parity frame has no ink");
    (x_sum / weight, y_sum / weight)
}

fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWaker(thread::Thread);

    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match Pin::as_mut(&mut future).poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

/// An animated layer's picture must change with time, and both output layouts
/// must agree at every sampled instant.
///
/// This is the gap the 2026-11-13 checkpoint recorded: the parity lanes above
/// compare two layouts of ONE composition, and the golden-frame lane pins
/// effects and transitions, but no lane sampled a keyframed layer at two
/// different times. A preview that ignored the animation entirely and painted
/// the rest pose would have passed every one of them, because both layouts would
/// agree on the same still picture.
///
/// The animation here is the same arithmetic the app uses: `ClipAnimation::sample`
/// offsets the requested time from the clip start, and the opacity that comes out
/// is what the compositor multiplies the layer by. The claim is therefore about a
/// value the renderer reads, not a value this test invents.
#[test]
fn a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it() {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping animation parity: no usable wgpu adapter: {error}");
            return;
        }
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let snapshot = snapshot();
    let start = RationalTime::ZERO;
    // A ramp from 10 % to 100 % over one second, sampled at the two ends and in
    // the middle: the picture must be dimmer, middling and brighter in that order.
    let animation = ClipAnimation {
        opacity_basis_points: KeyframeTrack {
            keyframes: vec![
                Keyframe {
                    at: RationalTime::ZERO,
                    value: 1_000,
                    easing: KeyframeEasing::Linear,
                },
                Keyframe {
                    at: RationalTime::new(1, 1).expect("time"),
                    value: 10_000,
                    easing: KeyframeEasing::Linear,
                },
            ],
        },
        ..ClipAnimation::default()
    };

    let mut samples = Vec::new();
    for ticks in [0_i64, 12, 24] {
        let time = RationalTime::new(ticks, 24).expect("time");
        let elapsed = time.checked_sub(start).unwrap_or(RationalTime::ZERO);
        let (_, opacity) = animation.sample(Transform::IDENTITY, Opacity::OPAQUE, elapsed);
        let layer = text_layer()
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, opacity)
            .expect("layer settings");
        let layers = [layer];
        let rgba = renderer
            .render_rgba_layers(snapshot, size, &layers)
            .expect("rgba readback")
            .pixels()
            .to_vec();
        let planes = renderer
            .render_rgba_layers_nv12(snapshot, size, &layers)
            .expect("nv12 readback");
        let decoded = nv12_to_rgba(&planes);
        let psnr = psnr(&rgba, &decoded);
        assert!(
            psnr >= 30.0,
            "the layouts disagreed at {time:?}: PSNR {psnr:.2} dB"
        );
        samples.push((time, opacity.basis_points, mean_luma(&rgba)));
    }

    let (_, first_opacity, first_luma) = samples[0];
    let (_, mid_opacity, mid_luma) = samples[1];
    let (_, last_opacity, last_luma) = samples[2];
    assert_eq!(
        (first_opacity, mid_opacity, last_opacity),
        (1_000, 5_500, 10_000),
        "the sampled curve is the one the keyframes describe"
    );
    // The ink gets brighter monotonically as opacity rises. A renderer that
    // dropped the animated opacity would report three nearly equal means, and one
    // that applied it in the wrong place would not be monotonic.
    assert!(
        first_luma < mid_luma && mid_luma < last_luma,
        "the picture did not follow the animation: mean luma {first_luma:.2} at \
         10 %, {mid_luma:.2} at 55 %, {last_luma:.2} at 100 %"
    );
    assert!(
        mid_luma - first_luma > 4.0 && last_luma - mid_luma > 4.0,
        "the opacity change barely moved the picture: {first_luma:.2}, {mid_luma:.2}, \
         {last_luma:.2}"
    );
}

/// Mean luma over a frame, the simplest honest measure of "how bright is this".
fn mean_luma(pixels: &[u8]) -> f64 {
    let total: f64 = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| {
            0.2126 * f64::from(pixel[0])
                + 0.7152 * f64::from(pixel[1])
                + 0.0722 * f64::from(pixel[2])
        })
        .sum();
    total / (pixels.len() / 4) as f64
}
