//! One render device shared by a whole test binary.
//!
//! Each lane used to create its own device. On the Debian host that crashes with
//! `SIGSEGV` roughly one run in ten: ten threads each standing up a Vulkan device
//! on the same integrated GPU is not what the application does — it shares a
//! single device through a `OnceLock` — and a test binary should exercise the
//! application's shape, not a harsher one it invents.
//!
//! Sharing also makes the lanes honest in a second way: a device created once
//! reports the same adapter limits to every lane, so a lane that passed because it
//! happened to get a permissive device can no longer do so.

#![allow(dead_code)]

use or_render::RenderDevice;
use std::future::Future;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

/// Drives a future to completion on the test thread.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park_timeout(std::time::Duration::from_millis(1)),
        }
    }
}

/// The device this test binary shares, with the binary's render lock already taken.
///
/// The guard is bound to `_paint` at every call site on purpose: naming it `_` would
/// drop it immediately and silently restore the race this exists to remove, and a
/// binding called `lock` would shadow the one `composite_background.rs` used to take
/// by hand.
///
/// A lane calls this and holds the guard for as long as it draws. Both halves are
/// returned together because they are one requirement: the application renders under a
/// `Mutex` (`PreviewRuntime::render_lock`), so ten test threads submitting to one device
/// at once exercises a shape the product never has. On this Debian host that shape
/// intermittently CRASHES the binary (a bare `SIGSEGV`, no failing test) and, less
/// visibly, makes two lanes' readbacks disagree: `cargo test -p or_render --test
/// gpu_grade_identity` failed 0 to 3 of its twelve lanes on different runs while
/// `-- --test-threads=1` passed all twelve five times in a row.
///
/// Returning the guard rather than a device is what keeps a new lane from forgetting
/// it, and a lane that drops the guard early is visible at its `let` rather than at the
/// call site of a second function it never knew about.
pub fn device() -> Result<(&'static RenderDevice, std::sync::MutexGuard<'static, ()>), &'static str>
{
    static DEVICE: OnceLock<Result<RenderDevice, String>> = OnceLock::new();
    let device = DEVICE
        .get_or_init(|| block_on(RenderDevice::new()).map_err(|error| error.to_string()))
        .as_ref()
        .map_err(String::as_str)?;
    Ok((device, render_lock()))
}

/// The device WITHOUT the lock, for a caller that must take it itself.
///
/// Exactly one case needs this: a test that has to prove something about a device that
/// could not be created. Everything else uses [`device`].
pub fn device_unlocked() -> Result<&'static RenderDevice, &'static str> {
    static DEVICE: OnceLock<Result<RenderDevice, String>> = OnceLock::new();
    DEVICE
        .get_or_init(|| block_on(RenderDevice::new()).map_err(|error| error.to_string()))
        .as_ref()
        .map_err(String::as_str)
}

/// Holds the binary's render lock for as long as it lives.
pub fn render_lock() -> std::sync::MutexGuard<'static, ()> {
    static RENDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    RENDER_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}
