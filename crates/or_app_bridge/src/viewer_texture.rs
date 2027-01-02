use or_core::RationalTime;
use or_runtime::{ViewerFrameLease, ViewerTextureAdapter};
use std::{
    ffi::c_void,
    slice,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

static VIEWER_TEXTURE_ADAPTER: OnceLock<ViewerTextureAdapter> = OnceLock::new();
static VIEWER_GENERATION: AtomicU64 = AtomicU64::new(0);

fn adapter() -> &'static ViewerTextureAdapter {
    VIEWER_TEXTURE_ADAPTER.get_or_init(ViewerTextureAdapter::default)
}

pub(crate) fn next_generation() -> Option<u64> {
    VIEWER_GENERATION
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |current| {
            current.checked_add(1)
        })
        .ok()
        .and_then(|previous| previous.checked_add(1))
}

pub(crate) fn advance_generation(generation: u64) -> bool {
    VIEWER_GENERATION.fetch_max(generation, Ordering::SeqCst);
    adapter().advance_generation(generation)
}

/// Drops the retained latest frame when a project closes.
///
/// The adapter is process-global and keeps the last frame (a full-size RGBA
/// buffer) until something publishes over it; a closed project's last picture
/// is not one the next project should hold.
pub(crate) fn clear_latest_frame() {
    adapter().clear_latest();
}

/// The newest published frame, or `None` when the runtime has released none yet.
///
/// The lease counts against the adapter's in-flight budget until it is dropped, so
/// a caller takes one, copies what it needs and lets it go. The web surface's frame
/// relay is such a caller: it must not hold a lease across an encode.
pub(crate) fn acquire_latest() -> Option<ViewerFrameLease> {
    adapter().acquire_latest()
}

pub(crate) fn publish_rgba_frame(
    generation: u64,
    width: u32,
    height: u32,
    timestamp: RationalTime,
    rgba: Vec<u8>,
) -> Result<(), or_runtime::ViewerTextureError> {
    let order = crate::platform::viewer_pixel_order();
    adapter().publish_rgba_ordered(generation, width, height, timestamp, rgba, order)
}

pub(crate) fn publish_rgba_frame_shared(
    generation: u64,
    width: u32,
    height: u32,
    timestamp: RationalTime,
    rgba: std::sync::Arc<Vec<u8>>,
) -> Result<(), or_runtime::ViewerTextureError> {
    let order = crate::platform::viewer_pixel_order();
    adapter().publish_rgba_shared_ordered(generation, width, height, timestamp, rgba, order)
}

/// C ABI pixel data held until the Flutter platform release callback.
#[repr(C)]
pub struct OrViewerPixelBuffer {
    pub pixels: *const u8,
    pub width: usize,
    pub height: usize,
    pub release_context: *mut c_void,
}

/// Starts a newer seek/project generation and discards any older queued frame.
#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_advance_generation(generation: u64) -> bool {
    advance_generation(generation)
}

/// Publishes CPU RGBA pixels from native runtime code; this is not a Dart API.
/// The adapter copies and converts them to premultiplied BGRA before Flutter
/// can request a texture frame.
#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_publish_rgba(
    generation: u64,
    width: u32,
    height: u32,
    pixels: *const u8,
    length: usize,
) -> bool {
    if pixels.is_null() {
        return false;
    }
    let Some(expected_length) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixel_count| pixel_count.checked_mul(4))
        .filter(|byte_count| *byte_count <= 256 * 1024 * 1024)
    else {
        return false;
    };
    if expected_length != length {
        return false;
    }
    // SAFETY: the C side promises `pixels`/`length` describe the pixels of the
    // frame it is lending; `length` was just checked against the descriptor's
    // expected byte count, and the slice is used only for this copy and does
    // not outlive it.
    let rgba = unsafe { slice::from_raw_parts(pixels, length) };
    adapter()
        .publish_rgba_copy(generation, width, height, RationalTime::ZERO, rgba)
        .is_ok()
}

/// Acquires the latest valid frame for a Flutter pixel-buffer callback.
/// `output->pixels` stays valid until `or_viewer_release_frame` is called.
#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_acquire_latest(output: *mut OrViewerPixelBuffer) -> bool {
    if output.is_null() {
        return false;
    }
    let Some(lease) = adapter().acquire_latest() else {
        return false;
    };
    let lease = Box::new(lease);
    let pixels = lease.pixels().as_ptr();
    let descriptor = lease.descriptor();
    let buffer = OrViewerPixelBuffer {
        pixels,
        width: descriptor.width() as usize,
        height: descriptor.height() as usize,
        release_context: Box::into_raw(lease).cast(),
    };
    // SAFETY: `buffer`/`output` were checked for null and for the descriptor's
    // expected length above, and the `ViewerFrameLease` in `release_context`
    // keeps the pixels alive until the C side calls the release entry point, so
    // the read cannot race the frame being recycled.
    unsafe { output.write(buffer) };
    true
}

/// Releases a frame after Flutter has finished consuming its pixel buffer.
#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_release_frame(release_context: *mut c_void) {
    if !release_context.is_null() {
        // SAFETY: `release_context` is the pointer `or_viewer_acquire_frame`
        // produced with `Box::into_raw` for exactly this type, and the C side
        // calls this entry point once per acquired frame, so the `Box` is
        // reconstructed and dropped exactly once.
        drop(unsafe { Box::from_raw(release_context.cast::<ViewerFrameLease>()) });
    }
}

/// The acquired lease retains its own generation after the mailbox advances.
#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_frame_generation(release_context: *const c_void) -> u64 {
    if release_context.is_null() {
        return 0;
    }
    // SAFETY: as in the release entry point, `release_context` is a live
    // `ViewerFrameLease` pointer the acquire call produced and the C side has
    // not released yet; only an immutable borrow is taken.
    unsafe { &*release_context.cast::<ViewerFrameLease>() }.generation()
}

#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_current_generation() -> u64 {
    adapter().resource_snapshot().0
}

#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_in_flight_frames() -> usize {
    adapter().resource_snapshot().1
}

#[unsafe(no_mangle)]
pub extern "C" fn or_viewer_latest_frame_bytes() -> usize {
    adapter().resource_snapshot().2
}
