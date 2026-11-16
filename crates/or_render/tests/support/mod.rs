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

/// The device this test binary shares, or the reason none could be created.
pub fn device() -> Result<&'static RenderDevice, &'static str> {
    static DEVICE: OnceLock<Result<RenderDevice, String>> = OnceLock::new();
    DEVICE
        .get_or_init(|| block_on(RenderDevice::new()).map_err(|error| error.to_string()))
        .as_ref()
        .map_err(String::as_str)
}

/// Holds the binary's render lock for as long as it lives.
///
/// The application renders under a `Mutex` (`PreviewRuntime::render_lock`), so a
/// test that let ten threads submit to one device at once would exercise a shape
/// the product never has — and, on this host, one that intermittently crashes.
/// Serialising also makes each lane's readback wait on its own submission rather
/// than on nine others', which is why the lanes got *slower* when they shared a
/// device without also sharing the lock.
pub fn render_lock() -> std::sync::MutexGuard<'static, ()> {
    static RENDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    RENDER_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}
