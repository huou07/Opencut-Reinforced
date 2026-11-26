//! A queued PACKED readback must hand back exactly what a waited one does, and
//! waiting for it must not stop the renderer from starting the next frame.
//!
//! The NV12 export has been pipelined since the pending-conversion round, but the
//! packed path — every FFV1 and VP9 delivery — still blocked the render thread
//! inside `device.poll` for the length of the GPU copy. On the Debian host's UHD
//! 770 at 1920x1080 that wait is 7.9 ms of a 15.3 ms render, and none of the next
//! frame's decode or compositing can overlap it.
//!
//! What it establishes: on this host and these sizes, the queued and waited packed
//! paths return identical pixels, two queued frames do not overwrite each other,
//! and a loop that interleaves CPU work with the queued copy is faster than the
//! same loop that waits inside the call.
//!
//! What it does not: it does not measure a real export. The per-frame CPU work
//! below is a stand-in for what the render thread does between frames; the export
//! benchmark in `or_app_bridge` measures the real thing.

use or_render::{CompositorLayer, PendingRgbaPixels, RenderDevice, RenderSize, RgbaVideoLayer};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

/// A frame size big enough for the copy to cost real milliseconds on an
/// integrated GPU, which is where the readback wait was hurting.
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
/// `width * 4` here is 1272 bytes, which the backend pads to 1280. 1920x1080 is
/// already aligned, so a repack that kept the padding would look correct on it
/// and wrong on this one.
const UNALIGNED_WIDTH: u32 = 318;
const UNALIGNED_HEIGHT: u32 = 180;
const WARMUP: usize = 3;
const FRAMES: usize = 30;

#[test]
fn a_queued_packed_readback_is_the_picture_a_waited_one_returns() {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping queued/waited packed comparison: no usable wgpu adapter: {error}");
            return;
        }
    };
    for (width, height) in [(WIDTH, HEIGHT), (UNALIGNED_WIDTH, UNALIGNED_HEIGHT)] {
        let size = RenderSize::new(width, height).expect("size");
        let first_bytes = rgba_bytes(width, height, 40);
        let first_layers = [rgba_layer(width, height, &first_bytes)];

        let waited = renderer
            .composite_layers(size, &first_layers)
            .expect("the waited readback copies one frame")
            .into_pixels();
        // Two frames queued at once: the export runs a bounded number of frames
        // ahead of the writer, so the second copy is in flight while the first is
        // still unresolved. The buffer each frame owns is what makes that safe.
        let first = renderer
            .composite_layers_pending(size, &first_layers, or_render::SyntheticColor::BLACK)
            .expect("the queued readback starts");
        let second_bytes = rgba_bytes(width, height, 200);
        let second_layers = [rgba_layer(width, height, &second_bytes)];
        let second = renderer
            .composite_layers_pending(size, &second_layers, or_render::SyntheticColor::BLACK)
            .expect("a second queued readback starts");
        let first = first.resolve().expect("the first queued frame resolves");
        let second = second.resolve().expect("the second queued frame resolves");

        assert_eq!(
            first, waited,
            "{width}x{height}: the queued packed readback differs from the waited one"
        );
        assert_ne!(
            first, second,
            "{width}x{height}: two different frames resolved to one picture"
        );
        assert_eq!(
            first.len(),
            (width * height * 4) as usize,
            "{width}x{height}: a packed readback must be one RGBA quadruple per pixel, without row padding"
        );
    }
}

#[test]
fn an_abandoned_queued_readback_does_not_poison_the_next_frame() {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping abandoned readback lane: no usable wgpu adapter: {error}");
            return;
        }
    };
    // A cancelled export drops the frame the writer had already queued. The
    // dropped frame still owns a mapping in flight, and `Drop` waits for exactly
    // its own submission before unmapping: skipping that would leave a buffer
    // mapped forever, and the next frame that copied into a stale buffer would
    // read a picture nobody asked for.
    let size = RenderSize::new(UNALIGNED_WIDTH, UNALIGNED_HEIGHT).expect("size");
    let bytes = rgba_bytes(UNALIGNED_WIDTH, UNALIGNED_HEIGHT, 90);
    let layers = [rgba_layer(UNALIGNED_WIDTH, UNALIGNED_HEIGHT, &bytes)];
    drop(
        renderer
            .composite_layers_pending(size, &layers, or_render::SyntheticColor::BLACK)
            .expect("the abandoned frame starts"),
    );
    let expected = renderer
        .composite_layers(size, &layers)
        .expect("the waited frame copies")
        .into_pixels();
    let resolved = renderer
        .composite_layers_pending(size, &layers, or_render::SyntheticColor::BLACK)
        .expect("the frame after the abandoned one starts")
        .resolve()
        .expect("the frame after the abandoned one resolves");
    assert_eq!(
        resolved, expected,
        "a frame that followed an abandoned queued readback is not the picture it composited"
    );
}

#[test]
#[ignore = "measures the overlap on this host; run with --ignored"]
fn a_queued_packed_readback_overlaps_the_next_frame() {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping pipelined packed probe: no usable wgpu adapter: {error}");
            return;
        }
    };
    let info = renderer.adapter_info();
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let bytes = rgba_bytes(WIDTH, HEIGHT, 42);
    let layers = [rgba_layer(WIDTH, HEIGHT, &bytes)];
    // Stands in for the decode and text rasterisation the export thread does
    // between frames.
    let cpu_work = Duration::from_millis(4);

    for _ in 0..WARMUP {
        let pending = renderer
            .composite_layers_pending(size, &layers, or_render::SyntheticColor::BLACK)
            .expect("warmup starts");
        pending.resolve().expect("warmup resolves");
    }

    let started = Instant::now();
    for _ in 0..FRAMES {
        let pixels = renderer
            .composite_layers(size, &layers)
            .expect("the waited readback copies")
            .into_pixels();
        assert_eq!(pixels.len(), (WIDTH * HEIGHT * 4) as usize);
        thread::sleep(cpu_work);
    }
    let waited = started.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;

    let started = Instant::now();
    let mut queued: Option<PendingRgbaPixels> = None;
    for _ in 0..FRAMES {
        let next = renderer
            .composite_layers_pending(size, &layers, or_render::SyntheticColor::BLACK)
            .expect("the queued readback starts");
        if let Some(previous) = queued.take() {
            let pixels = previous.resolve().expect("the previous frame resolves");
            assert_eq!(pixels.len(), (WIDTH * HEIGHT * 4) as usize);
        }
        thread::sleep(cpu_work);
        queued = Some(next);
    }
    if let Some(last) = queued.take() {
        last.resolve().expect("the last frame resolves");
    }
    let pipelined = started.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;

    println!(
        "PIPELINED_PACKED_READBACK adapter={:?} backend={:?} type={:?} cpu_work_ms={:.1} waited_ms={waited:.3} pipelined_ms={pipelined:.3} ratio={:.2}",
        info.name(),
        info.backend(),
        info.device_type(),
        cpu_work.as_secs_f64() * 1000.0,
        waited / pipelined
    );
    assert!(
        pipelined < waited,
        "a queued packed readback ({pipelined:.3} ms) was not faster than a waited one ({waited:.3} ms)"
    );
}

fn rgba_layer(width: u32, height: u32, bytes: &[u8]) -> CompositorLayer<'_> {
    CompositorLayer::Rgba(
        RgbaVideoLayer::new(width, height, bytes).expect("a full-size RGBA layer"),
    )
}

fn rgba_bytes(width: u32, height: u32, fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; (width * height * 4) as usize];
    for (index, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[0] = (index % 251) as u8;
        pixel[3] = u8::MAX;
    }
    bytes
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

    let mut future = Pin::from(Box::new(future));
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}
