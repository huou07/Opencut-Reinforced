//! Runtime-plane contracts for Phase 7A.
//!
//! This crate contains immutable snapshot identity, frame metadata and
//! ownership, bounded queue primitives, resource budgets, and centralized
//! capability selection. It deliberately has no platform, GPU, media, IPC, or
//! Flutter dependency. Runtime adapters may build on these contracts later;
//! canonical project state remains owned by `or_core`.

use or_core::{ProjectDocument, ProjectId, ProjectRevision, RationalTime, TimeRange};
use std::{
    collections::VecDeque,
    error::Error,
    fmt,
    sync::atomic::{AtomicBool, Ordering},
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock},
    time::Duration,
};

mod transport;

pub use transport::{
    PlaybackSnapshot, PreviewFrameRequest, PreviewFrameStep, PreviewTransport,
    PreviewTransportError,
};

const QUEUE_CANCELLATION_POLL: Duration = Duration::from_millis(10);
pub const MAX_PROVIDER_ID_BYTES: usize = 128;
pub const SOFTWARE_PROVIDER_ID: &str = "software";

/// An immutable, versioned view of canonical project state for runtime work.
///
/// The snapshot carries only the control-plane identity and exact requested
/// range in 7A. It has no mutable `ProjectDocument`, platform handle, or
/// presentation state. Later evaluators can attach an immutable evaluated
/// payload without changing the revision/time contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderSnapshot {
    project_id: ProjectId,
    project_revision: ProjectRevision,
    requested_range: TimeRange,
}

impl RenderSnapshot {
    /// Creates a snapshot for an exact project revision and time range.
    pub const fn new(
        project_id: ProjectId,
        project_revision: ProjectRevision,
        requested_range: TimeRange,
    ) -> Self {
        Self {
            project_id,
            project_revision,
            requested_range,
        }
    }

    /// Evaluates the current control-plane identity into a runtime snapshot.
    /// No project mutation or revision increment occurs.
    pub fn from_project(document: &ProjectDocument, requested_range: TimeRange) -> Self {
        Self::new(document.id(), document.revision(), requested_range)
    }

    /// Creates a zero-duration snapshot request at one exact rational time.
    pub fn at_time(
        document: &ProjectDocument,
        requested_time: RationalTime,
    ) -> Result<Self, or_core::TimeError> {
        Ok(Self::from_project(
            document,
            TimeRange::new(requested_time, RationalTime::ZERO)?,
        ))
    }

    pub const fn project_id(self) -> ProjectId {
        self.project_id
    }

    pub const fn project_revision(self) -> ProjectRevision {
        self.project_revision
    }

    pub const fn requested_range(self) -> TimeRange {
        self.requested_range
    }

    /// Returns whether this snapshot still names the supplied project version.
    pub fn matches(self, project_id: ProjectId, project_revision: ProjectRevision) -> bool {
        self.project_id == project_id && self.project_revision == project_revision
    }
}

/// Cooperative cancellation shared by runtime producers and consumers.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses a job manager's cancellation state without adding a watcher thread.
    pub fn from_shared_flag(cancelled: Arc<AtomicBool>) -> Self {
        Self { cancelled }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), CancellationError> {
        if self.is_cancelled() {
            Err(CancellationError)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CancellationError;

impl fmt::Display for CancellationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("runtime operation was cancelled")
    }
}

impl Error for CancellationError {}

/// A fixed-capacity queue. It never allocates beyond its configured item
/// capacity and makes pressure observable to the producer.
pub struct BoundedQueue<T> {
    capacity: usize,
    state: Mutex<QueueState<T>>,
    not_empty: Condvar,
    not_full: Condvar,
}

struct QueueState<T> {
    items: VecDeque<T>,
    closed: bool,
}

impl<T> BoundedQueue<T> {
    pub fn new(capacity: usize) -> Result<Self, QueueConfigError> {
        if capacity == 0 {
            return Err(QueueConfigError::ZeroCapacity);
        }
        Ok(Self {
            capacity,
            state: Mutex::new(QueueState {
                items: VecDeque::new(),
                closed: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
        })
    }

    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        lock(&self.state).items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    /// Attempts to enqueue without waiting. `Backpressure` returns ownership
    /// of the item so a caller may drop obsolete preview work deliberately.
    pub fn try_push(&self, item: T) -> Result<(), QueueSendError<T>> {
        let mut state = lock(&self.state);
        if state.closed {
            return Err(QueueSendError::Closed(item));
        }
        if state.items.len() == self.capacity {
            return Err(QueueSendError::Backpressure(item));
        }
        state.items.push_back(item);
        self.not_empty.notify_one();
        Ok(())
    }

    /// Enqueues after waiting for capacity, with cooperative cancellation.
    pub fn push(&self, item: T, cancellation: &CancellationToken) -> Result<(), QueueSendError<T>> {
        let mut state = lock(&self.state);
        let mut item = Some(item);
        loop {
            if cancellation.is_cancelled() {
                return Err(QueueSendError::Cancelled(
                    item.take().expect("queue item present"),
                ));
            }
            if state.closed {
                return Err(QueueSendError::Closed(
                    item.take().expect("queue item present"),
                ));
            }
            if state.items.len() < self.capacity {
                state
                    .items
                    .push_back(item.take().expect("queue item present"));
                self.not_empty.notify_one();
                return Ok(());
            }
            state = wait_timeout(&self.not_full, state);
        }
    }

    pub fn try_pop(&self) -> Result<Option<T>, QueueReceiveError> {
        let mut state = lock(&self.state);
        let item = state.items.pop_front();
        if item.is_some() {
            self.not_full.notify_one();
            return Ok(item);
        }
        if state.closed {
            Err(QueueReceiveError::Closed)
        } else {
            Ok(None)
        }
    }

    /// Receives after waiting for an item, with cooperative cancellation.
    /// Closing drains already queued items before returning `Closed`.
    pub fn pop(&self, cancellation: &CancellationToken) -> Result<T, QueueReceiveError> {
        let mut state = lock(&self.state);
        loop {
            if let Some(item) = state.items.pop_front() {
                self.not_full.notify_one();
                return Ok(item);
            }
            if cancellation.is_cancelled() {
                return Err(QueueReceiveError::Cancelled);
            }
            if state.closed {
                return Err(QueueReceiveError::Closed);
            }
            state = wait_timeout(&self.not_empty, state);
        }
    }

    /// Closes the queue. Producers fail immediately; consumers may drain the
    /// existing bounded contents before observing `Closed`.
    pub fn close(&self) {
        let mut state = lock(&self.state);
        state.closed = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueConfigError {
    ZeroCapacity,
}

impl fmt::Display for QueueConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("bounded queue capacity must be positive")
    }
}

impl Error for QueueConfigError {}

#[derive(Debug, PartialEq, Eq)]
pub enum QueueSendError<T> {
    Backpressure(T),
    Closed(T),
    Cancelled(T),
}

impl<T> QueueSendError<T> {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueReceiveError {
    Closed,
    Cancelled,
}

impl fmt::Display for QueueReceiveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Closed => "bounded queue is closed",
            Self::Cancelled => "bounded queue operation was cancelled",
        })
    }
}

impl Error for QueueReceiveError {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn wait_timeout<'a, T>(condvar: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    condvar
        .wait_timeout(guard, QUEUE_CANCELLATION_POLL)
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .0
}

/// The metadata needed to describe a decoded or rendered frame.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FrameDescriptor {
    memory_domain: FrameMemoryDomain,
    width: u32,
    height: u32,
    pixel_format: FramePixelFormat,
    color: FrameColorInfo,
    timing: FrameTiming,
    access: FrameAccess,
}

impl FrameDescriptor {
    pub fn new(
        memory_domain: FrameMemoryDomain,
        width: u32,
        height: u32,
        pixel_format: FramePixelFormat,
        color: FrameColorInfo,
        timing: FrameTiming,
        access: FrameAccess,
    ) -> Result<Self, FrameDescriptorError> {
        if width == 0 {
            return Err(FrameDescriptorError::ZeroWidth);
        }
        if height == 0 {
            return Err(FrameDescriptorError::ZeroHeight);
        }
        Ok(Self {
            memory_domain,
            width,
            height,
            pixel_format,
            color,
            timing,
            access,
        })
    }

    pub fn software(
        width: u32,
        height: u32,
        pixel_format: FramePixelFormat,
        timestamp: RationalTime,
    ) -> Result<Self, FrameDescriptorError> {
        Self::new(
            FrameMemoryDomain::Software,
            width,
            height,
            pixel_format,
            FrameColorInfo::default(),
            FrameTiming::at(timestamp),
            FrameAccess::ReadOnly,
        )
    }

    pub const fn memory_domain(self) -> FrameMemoryDomain {
        self.memory_domain
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub const fn pixel_format(self) -> FramePixelFormat {
        self.pixel_format
    }

    pub const fn color(self) -> FrameColorInfo {
        self.color
    }

    pub const fn timing(self) -> FrameTiming {
        self.timing
    }

    pub const fn access(self) -> FrameAccess {
        self.access
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameDescriptorError {
    ZeroWidth,
    ZeroHeight,
}

impl fmt::Display for FrameDescriptorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ZeroWidth => "frame width must be positive",
            Self::ZeroHeight => "frame height must be positive",
        })
    }
}

impl Error for FrameDescriptorError {}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FrameMemoryDomain {
    Software,
    HardwareSurface,
    ExternalSurface,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FramePixelFormat {
    Rgba8,
    Bgra8,
    Nv12,
    P010,
}

impl FramePixelFormat {
    /// Bytes this format needs for one picture, or `None` when the count
    /// overflows.
    ///
    /// Packed RGB formats are four bytes per pixel. NV12 spends one byte per
    /// pixel of luma and two bytes per pair of pixels of chroma, so a picture
    /// costs `width * height * 3 / 2`; P010 holds each sample in two bytes, so
    /// it costs twice that.
    pub fn packed_len(self, width: u32, height: u32) -> Option<usize> {
        let pixels = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        match self {
            Self::Rgba8 | Self::Bgra8 => pixels.checked_mul(4),
            Self::Nv12 => pixels.checked_mul(3).map(|bytes| bytes / 2),
            Self::P010 => pixels.checked_mul(3),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FrameAccess {
    ReadOnly,
    ReadWrite,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FrameColorInfo {
    color_space: FrameColorSpace,
    range: FrameColorRange,
}

impl FrameColorInfo {
    pub const fn new(color_space: FrameColorSpace, range: FrameColorRange) -> Self {
        Self { color_space, range }
    }

    pub const fn color_space(self) -> FrameColorSpace {
        self.color_space
    }

    pub const fn range(self) -> FrameColorRange {
        self.range
    }
}

impl Default for FrameColorInfo {
    fn default() -> Self {
        Self::new(FrameColorSpace::Unknown, FrameColorRange::Unknown)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FrameColorSpace {
    Unknown,
    Srgb,
    Bt709,
    Bt2020,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FrameColorRange {
    Unknown,
    Full,
    Limited,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FrameTiming {
    timestamp: RationalTime,
    duration: Option<RationalTime>,
}

impl FrameTiming {
    pub fn new(
        timestamp: RationalTime,
        duration: Option<RationalTime>,
    ) -> Result<Self, FrameTimingError> {
        if duration.is_some_and(RationalTime::is_negative) {
            return Err(FrameTimingError::NegativeDuration);
        }
        Ok(Self {
            timestamp,
            duration,
        })
    }

    pub const fn at(timestamp: RationalTime) -> Self {
        Self {
            timestamp,
            duration: None,
        }
    }

    pub const fn timestamp(self) -> RationalTime {
        self.timestamp
    }

    pub const fn duration(self) -> Option<RationalTime> {
        self.duration
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameTimingError {
    NegativeDuration,
}

impl fmt::Display for FrameTimingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("frame duration must be nonnegative")
    }
}

impl Error for FrameTimingError {}

/// Explicit ownership for one runtime frame resource.
///
/// Software leases own their byte buffer. Hardware and external leases carry a
/// runtime-only release callback; no platform handle is represented in this
/// crate or exposed to Dart, IPC, project state, or cache identity.
pub struct FrameLease {
    descriptor: FrameDescriptor,
    storage: Option<FrameLeaseStorage>,
}

enum FrameLeaseStorage {
    Software(Arc<Vec<u8>>),
    Release(Box<dyn FnOnce() + Send + 'static>),
}

impl FrameLease {
    /// Creates an empty lease with a no-op release callback for metadata-only
    /// tests and adapters that own the resource elsewhere.
    pub fn new(descriptor: FrameDescriptor) -> Self {
        Self::with_release(descriptor, || {})
    }

    pub fn from_software(
        descriptor: FrameDescriptor,
        bytes: Vec<u8>,
    ) -> Result<Self, FrameLeaseError> {
        if descriptor.memory_domain() != FrameMemoryDomain::Software {
            return Err(FrameLeaseError::SoftwareStorageRequiresSoftwareDomain);
        }
        // A lease whose length disagrees with its descriptor fails later, in the
        // consumer, as a slice panic or a silently truncated picture. Reject it
        // where the two are still next to each other.
        let expected = descriptor
            .pixel_format()
            .packed_len(descriptor.width(), descriptor.height())
            .ok_or(FrameLeaseError::FrameBytesOverflow)?;
        if bytes.len() < expected {
            return Err(FrameLeaseError::FrameBytesTooShort {
                expected,
                found: bytes.len(),
            });
        }
        Ok(Self {
            descriptor,
            storage: Some(FrameLeaseStorage::Software(Arc::new(bytes))),
        })
    }

    /// Wraps an already shared software buffer without copying it.
    pub fn from_shared_software(
        descriptor: FrameDescriptor,
        bytes: Arc<Vec<u8>>,
    ) -> Result<Self, FrameLeaseError> {
        if descriptor.memory_domain() != FrameMemoryDomain::Software {
            return Err(FrameLeaseError::SoftwareStorageRequiresSoftwareDomain);
        }
        let expected = descriptor
            .pixel_format()
            .packed_len(descriptor.width(), descriptor.height())
            .ok_or(FrameLeaseError::FrameBytesOverflow)?;
        if bytes.len() < expected {
            return Err(FrameLeaseError::FrameBytesTooShort {
                expected,
                found: bytes.len(),
            });
        }
        Ok(Self {
            descriptor,
            storage: Some(FrameLeaseStorage::Software(bytes)),
        })
    }

    pub fn with_release<F>(descriptor: FrameDescriptor, release: F) -> Self
    where
        F: FnOnce() + Send + 'static,
    {
        Self {
            descriptor,
            storage: Some(FrameLeaseStorage::Release(Box::new(release))),
        }
    }

    pub const fn descriptor(&self) -> &FrameDescriptor {
        &self.descriptor
    }

    pub fn software_bytes(&self) -> Option<&[u8]> {
        match self.storage.as_ref() {
            Some(FrameLeaseStorage::Software(bytes)) => Some(bytes.as_slice()),
            Some(FrameLeaseStorage::Release(_)) | None => None,
        }
    }

    /// Shares the lease's software buffer without copying it.
    ///
    /// A software lease already owns its bytes behind an `Arc`, so a consumer
    /// that keeps the pixels after the frame is released can hold this clone
    /// instead of re-copying the picture into its own buffer.
    pub fn software_bytes_shared(&self) -> Option<Arc<Vec<u8>>> {
        match self.storage.as_ref() {
            Some(FrameLeaseStorage::Software(bytes)) => Some(Arc::clone(bytes)),
            Some(FrameLeaseStorage::Release(_)) | None => None,
        }
    }

    /// Shares the descriptor and the buffer of a software lease.
    ///
    /// Use this when a consumer needs to keep the pixels alive after the frame
    /// it was handed is released. The bytes are behind an `Arc` already, so the
    /// share costs a refcount and no copy. The caller that hands out the share
    /// is responsible for the resource budget: this method does not charge one,
    /// because it allocates nothing.
    pub fn shared_software(&self) -> Option<Self> {
        self.shared_software_copy()
    }

    fn shared_software_copy(&self) -> Option<Self> {
        match self.storage.as_ref()? {
            FrameLeaseStorage::Software(bytes) => Some(Self {
                descriptor: self.descriptor,
                storage: Some(FrameLeaseStorage::Software(Arc::clone(bytes))),
            }),
            FrameLeaseStorage::Release(_) => None,
        }
    }

    pub fn is_released(&self) -> bool {
        self.storage.is_none()
    }

    /// Releases the resource exactly once. Dropping an unreleased lease also
    /// releases it, so queue cancellation cannot leak a frame.
    pub fn release(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        match self.storage.take() {
            Some(FrameLeaseStorage::Software(_)) | None => {}
            Some(FrameLeaseStorage::Release(release)) => release(),
        }
    }
}

impl fmt::Debug for FrameLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FrameLease")
            .field("descriptor", &self.descriptor)
            .field("released", &self.is_released())
            .finish()
    }
}

impl Drop for FrameLease {
    fn drop(&mut self) {
        self.release_inner();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameLeaseError {
    SoftwareStorageRequiresSoftwareDomain,
    /// The descriptor's picture needs more bytes than the lease holds.
    FrameBytesTooShort {
        expected: usize,
        found: usize,
    },
    /// The descriptor's picture size does not fit a `usize`.
    FrameBytesOverflow,
}

impl fmt::Display for FrameLeaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SoftwareStorageRequiresSoftwareDomain => {
                formatter.write_str("software frame storage requires a software frame descriptor")
            }
            Self::FrameBytesTooShort { expected, found } => write!(
                formatter,
                "a frame lease holds {found} bytes but its descriptor needs {expected}"
            ),
            Self::FrameBytesOverflow => {
                formatter.write_str("a frame descriptor's picture size overflowed")
            }
        }
    }
}

impl Error for FrameLeaseError {}

const VIEWER_MAX_FRAME_BYTES: usize = 256 * 1024 * 1024;
const VIEWER_MAX_IN_FLIGHT: usize = 3;

struct ViewerFrameState {
    generation: Option<u64>,
    latest: Option<FrameLease>,
    in_flight: usize,
}

/// Byte order of the published software frame handed to a platform adapter.
///
/// Windows and macOS composite BGRA pixel buffers; Linux's
/// FlPixelBufferTexture contract explicitly demands RGBA, so Linux skips the
/// channel swap here instead of having the plugin swap it straight back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewerPixelOrder {
    Bgra,
    Rgba,
}

/// Bounded CPU presentation storage shared by native Flutter texture adapters.
/// It keeps one latest frame and at most three Flutter-owned leases in flight.
pub struct ViewerTextureAdapter {
    state: Arc<Mutex<ViewerFrameState>>,
}

impl Default for ViewerTextureAdapter {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(ViewerFrameState {
                generation: None,
                latest: None,
                in_flight: 0,
            })),
        }
    }
}

/// Premultiplies one 8-bit colour channel for the viewer's BGRA frame.
///
/// The contract is `(value * alpha + 127) / 255` (round to nearest). The caller
/// skips it for opaque frames, which video frames are. The shift form of the
/// division is exact for every input in range and avoids a real division, which
/// an unoptimised build would otherwise run four times per pixel on every
/// published frame.
#[inline]
fn premultiply_channel(value: u8, alpha: u32) -> u8 {
    let scaled = u32::from(value) * alpha + 127;
    ((scaled + (scaled >> 8) + 1) >> 8) as u8
}

impl ViewerTextureAdapter {
    /// Invalidates earlier work when a seek or project revision supersedes it.
    pub fn advance_generation(&self, generation: u64) -> bool {
        let mut state = lock(&self.state);
        if state
            .generation
            .is_some_and(|current| generation <= current)
        {
            return false;
        }
        state.generation = Some(generation);
        state.latest = None;
        true
    }

    /// Lets go of the retained latest frame, keeping the generation counter.
    ///
    /// Called when a project closes: the last picture of the closed project is
    /// not something the next project should be shown, and it is a full-size
    /// RGBA buffer held until something publishes over it. Flutter-owned leases
    /// already handed out stay alive until released.
    pub fn clear_latest(&self) {
        let mut state = lock(&self.state);
        state.latest = None;
    }

    /// Publishes RGBA software pixels as a premultiplied BGRA Flutter frame.
    /// Older generations are rejected; the mailbox retains only the newest
    /// frame, while acquired leases remain alive through Flutter's release.
    ///
    /// The pixels are converted in place. Allocating a second 8.3 MB buffer per
    /// 1080p frame and copying into it cost 12.8 ms on the Windows build, where
    /// the same conversion on Apple silicon costs 1.4 ms; the in-place swap pays
    /// one write pass and no fresh pages.
    pub fn publish_rgba(
        &self,
        generation: u64,
        width: u32,
        height: u32,
        timestamp: RationalTime,
        pixels: Vec<u8>,
    ) -> Result<(), ViewerTextureError> {
        self.publish_rgba_ordered(
            generation,
            width,
            height,
            timestamp,
            pixels,
            ViewerPixelOrder::Bgra,
        )
    }

    /// Publishes RGBA software pixels in the platform adapter's byte order.
    pub fn publish_rgba_ordered(
        &self,
        generation: u64,
        width: u32,
        height: u32,
        timestamp: RationalTime,
        pixels: Vec<u8>,
        order: ViewerPixelOrder,
    ) -> Result<(), ViewerTextureError> {
        let byte_count = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= VIEWER_MAX_FRAME_BYTES)
            .ok_or(ViewerTextureError::InvalidSize)?;
        if width == 0 || height == 0 || pixels.len() != byte_count {
            return Err(ViewerTextureError::InvalidPixels);
        }
        {
            let state = lock(&self.state);
            if state.generation.is_some_and(|current| generation < current) {
                return Err(ViewerTextureError::StaleGeneration);
            }
        }

        let mut pixels = pixels;
        match order {
            ViewerPixelOrder::Bgra => {
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    let alpha = u32::from(pixel[3]);
                    if alpha == 255 {
                        // Premultiplying by 255 is the identity, and video
                        // frames are opaque, so only red and blue swap.
                        pixel.swap(0, 2);
                    } else {
                        let (red, green, blue) = (pixel[0], pixel[1], pixel[2]);
                        pixel[0] = premultiply_channel(blue, alpha);
                        pixel[1] = premultiply_channel(green, alpha);
                        pixel[2] = premultiply_channel(red, alpha);
                    }
                }
            }
            ViewerPixelOrder::Rgba => {
                // Linux asks for RGBA directly. Opaque video frames are the
                // common case and need no write pass at all.
                let has_transparency = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 255);
                if has_transparency {
                    for pixel in pixels.as_chunks_mut::<4>().0 {
                        let alpha = u32::from(pixel[3]);
                        if alpha != 255 {
                            let (red, green, blue) = (pixel[0], pixel[1], pixel[2]);
                            pixel[0] = premultiply_channel(red, alpha);
                            pixel[1] = premultiply_channel(green, alpha);
                            pixel[2] = premultiply_channel(blue, alpha);
                        }
                    }
                }
            }
        }

        let format = match order {
            ViewerPixelOrder::Bgra => FramePixelFormat::Bgra8,
            ViewerPixelOrder::Rgba => FramePixelFormat::Rgba8,
        };
        let descriptor = FrameDescriptor::software(width, height, format, timestamp)
            .map_err(|_| ViewerTextureError::InvalidSize)?;
        let frame = FrameLease::from_software(descriptor, pixels)
            .map_err(|_| ViewerTextureError::InvalidPixels)?;
        let mut state = lock(&self.state);
        if state.generation.is_some_and(|current| generation < current) {
            return Err(ViewerTextureError::StaleGeneration);
        }
        state.generation = Some(generation);
        state.latest = Some(frame);
        Ok(())
    }

    /// Publishes shared RGBA pixels without copying when no channel/pixel
    /// conversion is required (opaque RGBA, as on Linux).
    pub fn publish_rgba_shared_ordered(
        &self,
        generation: u64,
        width: u32,
        height: u32,
        timestamp: RationalTime,
        pixels: Arc<Vec<u8>>,
        order: ViewerPixelOrder,
    ) -> Result<(), ViewerTextureError> {
        let byte_count = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|bytes| *bytes <= VIEWER_MAX_FRAME_BYTES)
            .ok_or(ViewerTextureError::InvalidSize)?;
        if width == 0 || height == 0 || pixels.len() != byte_count {
            return Err(ViewerTextureError::InvalidPixels);
        }
        {
            let state = lock(&self.state);
            if state.generation.is_some_and(|current| generation < current) {
                return Err(ViewerTextureError::StaleGeneration);
            }
        }
        let format = match order {
            ViewerPixelOrder::Bgra => FramePixelFormat::Bgra8,
            ViewerPixelOrder::Rgba => FramePixelFormat::Rgba8,
        };
        let descriptor = FrameDescriptor::software(width, height, format, timestamp)
            .map_err(|_| ViewerTextureError::InvalidSize)?;
        let needs_mutation = match order {
            ViewerPixelOrder::Bgra => true,
            ViewerPixelOrder::Rgba => pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 255),
        };
        let frame = if needs_mutation {
            let mut owned = Arc::try_unwrap(pixels).unwrap_or_else(|shared| (*shared).clone());
            match order {
                ViewerPixelOrder::Bgra => {
                    for pixel in owned.as_chunks_mut::<4>().0 {
                        let alpha = u32::from(pixel[3]);
                        if alpha == 255 {
                            pixel.swap(0, 2);
                        } else {
                            let (red, green, blue) = (pixel[0], pixel[1], pixel[2]);
                            pixel[0] = premultiply_channel(blue, alpha);
                            pixel[1] = premultiply_channel(green, alpha);
                            pixel[2] = premultiply_channel(red, alpha);
                        }
                    }
                }
                ViewerPixelOrder::Rgba => {
                    for pixel in owned.as_chunks_mut::<4>().0 {
                        let alpha = u32::from(pixel[3]);
                        if alpha != 255 {
                            let (red, green, blue) = (pixel[0], pixel[1], pixel[2]);
                            pixel[0] = premultiply_channel(red, alpha);
                            pixel[1] = premultiply_channel(green, alpha);
                            pixel[2] = premultiply_channel(blue, alpha);
                        }
                    }
                }
            }
            FrameLease::from_shared_software(descriptor, Arc::new(owned))
                .map_err(|_| ViewerTextureError::InvalidPixels)?
        } else {
            FrameLease::from_shared_software(descriptor, pixels)
                .map_err(|_| ViewerTextureError::InvalidPixels)?
        };
        let mut state = lock(&self.state);
        if state.generation.is_some_and(|current| generation < current) {
            return Err(ViewerTextureError::StaleGeneration);
        }
        state.generation = Some(generation);
        state.latest = Some(frame);
        Ok(())
    }

    /// Publishes borrowed pixels, copying them because the caller keeps them.
    pub fn publish_rgba_copy(
        &self,
        generation: u64,
        width: u32,
        height: u32,
        timestamp: RationalTime,
        rgba: &[u8],
    ) -> Result<(), ViewerTextureError> {
        self.publish_rgba(generation, width, height, timestamp, rgba.to_vec())
    }

    /// Acquires the newest frame if Flutter still has room to retain it.
    pub fn acquire_latest(&self) -> Option<ViewerFrameLease> {
        let mut state = lock(&self.state);
        if state.in_flight == VIEWER_MAX_IN_FLIGHT {
            return None;
        }
        let frame = state.latest.as_ref()?.shared_software_copy()?;
        state.in_flight += 1;
        Some(ViewerFrameLease {
            frame,
            state: Arc::clone(&self.state),
            generation: state.generation.expect("published frame has a generation"),
        })
    }

    pub fn resource_snapshot(&self) -> (u64, usize, usize) {
        let state = lock(&self.state);
        (
            state.generation.unwrap_or(0),
            state.in_flight,
            state
                .latest
                .as_ref()
                .and_then(FrameLease::software_bytes)
                .map_or(0, <[u8]>::len),
        )
    }
}

/// A frame held until Flutter signals that its pixel buffer can be released.
pub struct ViewerFrameLease {
    frame: FrameLease,
    state: Arc<Mutex<ViewerFrameState>>,
    generation: u64,
}

impl ViewerFrameLease {
    pub const fn generation(&self) -> u64 {
        self.generation
    }
    pub const fn descriptor(&self) -> &FrameDescriptor {
        self.frame.descriptor()
    }

    pub fn pixels(&self) -> &[u8] {
        self.frame
            .software_bytes()
            .expect("viewer texture frames own software pixels")
    }
}

impl Drop for ViewerFrameLease {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        state.in_flight = state.in_flight.saturating_sub(1);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewerTextureError {
    InvalidSize,
    InvalidPixels,
    StaleGeneration,
}

impl fmt::Display for ViewerTextureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidSize => "viewer frame size is invalid or exceeds the limit",
            Self::InvalidPixels => "viewer frame pixels do not match the declared size",
            Self::StaleGeneration => "viewer frame belongs to an obsolete generation",
        })
    }
}

impl Error for ViewerTextureError {}

/// Independent limits for one runtime workload class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BudgetLimits {
    max_in_flight: usize,
    max_bytes: u64,
}

impl BudgetLimits {
    pub const fn new(max_in_flight: usize, max_bytes: u64) -> Result<Self, BudgetConfigError> {
        if max_in_flight == 0 {
            return Err(BudgetConfigError::ZeroInFlight);
        }
        if max_bytes == 0 {
            return Err(BudgetConfigError::ZeroBytes);
        }
        Ok(Self {
            max_in_flight,
            max_bytes,
        })
    }

    pub const fn max_in_flight(self) -> usize {
        self.max_in_flight
    }

    pub const fn max_bytes(self) -> u64 {
        self.max_bytes
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BudgetConfigError {
    ZeroInFlight,
    ZeroBytes,
}

impl fmt::Display for BudgetConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ZeroInFlight => "runtime budget max_in_flight must be positive",
            Self::ZeroBytes => "runtime budget max_bytes must be positive",
        })
    }
}

impl Error for BudgetConfigError {}

#[derive(Clone, Debug)]
pub struct ResourceBudget {
    limits: BudgetLimits,
    state: Arc<Mutex<BudgetState>>,
}

#[derive(Debug, Default)]
struct BudgetState {
    in_flight: usize,
    bytes: u64,
    peak_in_flight: usize,
    peak_bytes: u64,
    successful_acquisitions: u64,
    in_flight_rejections: u64,
    byte_rejections: u64,
}

/// Deterministic current and peak resource usage for one runtime budget.
///
/// Acquisition counters saturate at `u64::MAX`; usage fields describe the
/// current budget lifetime and do not include wall-clock measurements.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ResourceBudgetMetrics {
    /// Number of leases currently acquired from this budget.
    pub in_flight: usize,
    /// Bytes currently accounted to acquired leases.
    pub bytes_in_use: u64,
    /// Highest simultaneous lease count observed during this budget lifetime.
    pub peak_in_flight: usize,
    /// Highest simultaneous byte count observed during this budget lifetime.
    pub peak_bytes: u64,
    /// Number of successful lease acquisitions during this budget lifetime.
    pub successful_acquisitions: u64,
    /// Acquisitions rejected by the in-flight limit during this budget lifetime.
    pub in_flight_rejections: u64,
    /// Acquisitions rejected by the byte limit during this budget lifetime.
    pub byte_rejections: u64,
}

impl ResourceBudget {
    pub fn new(limits: BudgetLimits) -> Self {
        Self {
            limits,
            state: Arc::new(Mutex::new(BudgetState::default())),
        }
    }

    pub const fn limits(&self) -> BudgetLimits {
        self.limits
    }

    pub fn in_flight(&self) -> usize {
        lock(&self.state).in_flight
    }

    pub fn bytes_in_use(&self) -> u64 {
        lock(&self.state).bytes
    }

    /// Returns deterministic usage and budget-pressure measurements.
    pub fn metrics(&self) -> ResourceBudgetMetrics {
        let state = lock(&self.state);
        ResourceBudgetMetrics {
            in_flight: state.in_flight,
            bytes_in_use: state.bytes,
            peak_in_flight: state.peak_in_flight,
            peak_bytes: state.peak_bytes,
            successful_acquisitions: state.successful_acquisitions,
            in_flight_rejections: state.in_flight_rejections,
            byte_rejections: state.byte_rejections,
        }
    }

    pub fn try_acquire(&self, bytes: u64) -> Result<BudgetLease, BudgetAcquireError> {
        let mut state = lock(&self.state);
        if state.in_flight >= self.limits.max_in_flight {
            state.in_flight_rejections = state.in_flight_rejections.saturating_add(1);
            return Err(BudgetAcquireError::InFlightLimit {
                limit: self.limits.max_in_flight,
            });
        }
        if bytes > self.limits.max_bytes.saturating_sub(state.bytes) {
            state.byte_rejections = state.byte_rejections.saturating_add(1);
            return Err(BudgetAcquireError::ByteLimit {
                limit: self.limits.max_bytes,
                requested_bytes: bytes,
                in_use: state.bytes,
            });
        }
        let projected = state.bytes + bytes;
        state.in_flight += 1;
        state.bytes = projected;
        state.peak_in_flight = state.peak_in_flight.max(state.in_flight);
        state.peak_bytes = state.peak_bytes.max(state.bytes);
        state.successful_acquisitions = state.successful_acquisitions.saturating_add(1);
        Ok(BudgetLease {
            budget: Some(self.clone()),
            bytes,
            byte_only: false,
        })
    }

    /// Reserves `bytes` against the byte ceiling without taking an in-flight
    /// slot.
    ///
    /// Used for memory a long-lived decoder keeps allocated outside the frames
    /// a caller acquires one at a time (FFmpeg's pooled frame-thread pictures):
    /// it is charged to the same byte ceiling so the budget is the real memory
    /// bound, but it is not one of the bounded in-flight frame slots — a
    /// budget sized for `N` frames must not lose a slot to a session's own
    /// pool. The lease releases the bytes on drop, and byte-only leases are not
    /// counted in `in_flight` or its peak.
    pub fn try_acquire_bytes(&self, bytes: u64) -> Result<BudgetLease, BudgetAcquireError> {
        let mut state = lock(&self.state);
        if bytes > self.limits.max_bytes.saturating_sub(state.bytes) {
            state.byte_rejections = state.byte_rejections.saturating_add(1);
            return Err(BudgetAcquireError::ByteLimit {
                limit: self.limits.max_bytes,
                requested_bytes: bytes,
                in_use: state.bytes,
            });
        }
        state.bytes += bytes;
        state.peak_bytes = state.peak_bytes.max(state.bytes);
        state.successful_acquisitions = state.successful_acquisitions.saturating_add(1);
        Ok(BudgetLease {
            budget: Some(self.clone()),
            bytes,
            byte_only: true,
        })
    }

    fn release(&self, bytes: u64) {
        let mut state = lock(&self.state);
        state.in_flight = state.in_flight.saturating_sub(1);
        state.bytes = state.bytes.saturating_sub(bytes);
    }

    fn release_bytes_only(&self, bytes: u64) {
        let mut state = lock(&self.state);
        state.bytes = state.bytes.saturating_sub(bytes);
    }
}

#[derive(Debug)]
pub struct BudgetLease {
    budget: Option<ResourceBudget>,
    bytes: u64,
    /// Taken through [`ResourceBudget::try_acquire_bytes`]: releasing it must
    /// not decrement the in-flight count it never incremented.
    byte_only: bool,
}

impl BudgetLease {
    pub fn release(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        let Some(budget) = self.budget.take() else {
            return;
        };
        if self.byte_only {
            budget.release_bytes_only(self.bytes);
        } else {
            budget.release(self.bytes);
        }
    }
}

impl Drop for BudgetLease {
    fn drop(&mut self) {
        self.release_inner();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BudgetAcquireError {
    InFlightLimit {
        limit: usize,
    },
    ByteLimit {
        limit: u64,
        requested_bytes: u64,
        /// What other work already holds, which is the number that explains the
        /// refusal: `requested_bytes` can be well UNDER `limit` and still be rejected
        /// because the rest is in use.
        in_use: u64,
    },
}

impl fmt::Display for BudgetAcquireError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InFlightLimit { limit } => {
                write!(
                    formatter,
                    "runtime in-flight budget exceeded (limit {limit})"
                )
            }
            Self::ByteLimit {
                limit,
                requested_bytes,
                in_use,
            } => write!(
                formatter,
                "runtime byte budget exceeded (limit {limit}, in use {in_use}, request \
                 {requested_bytes}, short by {})",
                (in_use + requested_bytes).saturating_sub(*limit)
            ),
        }
    }
}

impl Error for BudgetAcquireError {}

/// The memory and in-flight ceilings one machine allows across every project.
///
/// The render device is already process-global — [`RenderDevice`] is opened once
/// and shared — but the budgets were not: each [`RuntimeBudgets`] minted its own
/// counters, so three open projects each believed they had the whole allowance.
/// That is the same defect shape the export gate fixed for encoders, and it has
/// the same fix: one process-wide set of counters that every runtime clones.
///
/// The numbers are the ones a single project was allowed before, made explicit:
/// a render may hold four frames of up to 256 MiB in flight, the audio queue is
/// the ring's own capacity, and decode holds sixteen frames of up to 256 MiB.
/// They are ceilings, not reservations — a project using none costs none — so
/// the machine is bounded without an idle project starving an active one.
pub const MACHINE_RENDER_FRAMES: usize = 4;
pub const MACHINE_RENDER_BYTES: u64 = 256 * 1024 * 1024;
/// Decode's in-flight ceiling is shared across every runtime in the process.
/// Each cached video session retains a preceding and a lookahead frame, and a
/// desktop window plus several open web project tabs can each keep sessions for
/// several sources; sixteen was sized for one project and starved the next
/// project or an export as soon as a second project had decoded a few clips.
/// The byte ceiling (256 MiB) still bounds the memory this count can represent.
pub const MACHINE_DECODE_FRAMES: usize = 64;
pub const MACHINE_DECODE_BYTES: u64 = 256 * 1024 * 1024;
pub const MACHINE_AUDIO_BYTES: u64 = 32 * 1024 * 1024;
pub const MACHINE_AUDIO_IN_FLIGHT: usize = 256;

/// The budgets every runtime in this process shares.
///
/// A lane that wants its own counters calls [`RuntimeBudgets::new`] directly, so
/// nothing about the existing contract changes; production asks for this.
pub fn machine_budgets() -> RuntimeBudgets {
    static MACHINE: OnceLock<RuntimeBudgets> = OnceLock::new();
    MACHINE
        .get_or_init(|| {
            RuntimeBudgets::new(
                BudgetLimits::new(MACHINE_RENDER_FRAMES, MACHINE_RENDER_BYTES)
                    .expect("nonzero render budget"),
                BudgetLimits::new(MACHINE_AUDIO_IN_FLIGHT, MACHINE_AUDIO_BYTES)
                    .expect("nonzero audio budget"),
                BudgetLimits::new(MACHINE_DECODE_FRAMES, MACHINE_DECODE_BYTES)
                    .expect("nonzero decode budget"),
            )
        })
        .clone()
}

/// Separate budgets prevent decode, audio, and render work from consuming one
/// another's bounded runtime resources.
#[derive(Clone, Debug)]
pub struct RuntimeBudgets {
    render: ResourceBudget,
    audio: ResourceBudget,
    decode: ResourceBudget,
}

impl RuntimeBudgets {
    /// The one set of counters this process shares.
    ///
    /// A second call returns the SAME counters, not a second allowance: the
    /// proof is that a lease taken through one handle is visible through the
    /// other, which is what a lane asserts.
    pub fn machine() -> Self {
        machine_budgets()
    }

    pub fn new(render: BudgetLimits, audio: BudgetLimits, decode: BudgetLimits) -> Self {
        Self {
            render: ResourceBudget::new(render),
            audio: ResourceBudget::new(audio),
            decode: ResourceBudget::new(decode),
        }
    }

    pub const fn render(&self) -> &ResourceBudget {
        &self.render
    }

    pub const fn audio(&self) -> &ResourceBudget {
        &self.audio
    }

    pub const fn decode(&self) -> &ResourceBudget {
        &self.decode
    }
}

/// A platform-neutral runtime workload. Adapters advertise these capabilities
/// without exposing device handles or scattering platform checks into domain
/// evaluation.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RuntimeOperation {
    VideoDecode,
    AudioDecode,
    Render,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RuntimePath {
    Software,
    Hardware,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct RuntimeProviderId(String);

impl RuntimeProviderId {
    pub fn new(value: impl Into<String>) -> Result<Self, ProviderIdError> {
        let value = value.into();
        if value.is_empty() {
            return Err(ProviderIdError::Empty);
        }
        if value.len() > MAX_PROVIDER_ID_BYTES {
            return Err(ProviderIdError::TooLong);
        }
        if !value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        }) {
            return Err(ProviderIdError::InvalidCharacter);
        }
        Ok(Self(value))
    }

    pub fn software() -> Self {
        Self(SOFTWARE_PROVIDER_ID.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RuntimeProviderId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderIdError {
    Empty,
    TooLong,
    InvalidCharacter,
}

impl fmt::Display for ProviderIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "runtime provider ID must not be empty",
            Self::TooLong => "runtime provider ID exceeds the configured byte limit",
            Self::InvalidCharacter => {
                "runtime provider ID must contain lowercase ASCII, digits, '.', '_' or '-'"
            }
        })
    }
}

impl Error for ProviderIdError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeCapability {
    operation: RuntimeOperation,
    provider: RuntimeProviderId,
    path: RuntimePath,
    available: bool,
    stable: bool,
    priority: u16,
}

impl RuntimeCapability {
    pub fn new(
        operation: RuntimeOperation,
        provider: RuntimeProviderId,
        path: RuntimePath,
        available: bool,
        stable: bool,
        priority: u16,
    ) -> Self {
        Self {
            operation,
            provider,
            path,
            available,
            stable,
            priority,
        }
    }

    pub fn software(operation: RuntimeOperation) -> Self {
        Self::new(
            operation,
            RuntimeProviderId::software(),
            RuntimePath::Software,
            true,
            true,
            0,
        )
    }

    pub fn hardware(
        operation: RuntimeOperation,
        provider: RuntimeProviderId,
        available: bool,
        stable: bool,
        priority: u16,
    ) -> Self {
        Self::new(
            operation,
            provider,
            RuntimePath::Hardware,
            available,
            stable,
            priority,
        )
    }

    pub const fn operation(&self) -> RuntimeOperation {
        self.operation
    }

    pub fn provider(&self) -> &RuntimeProviderId {
        &self.provider
    }

    pub const fn path(&self) -> RuntimePath {
        self.path
    }

    pub const fn available(&self) -> bool {
        self.available
    }

    pub const fn stable(&self) -> bool {
        self.stable
    }

    pub const fn priority(&self) -> u16 {
        self.priority
    }

    fn usable(&self) -> bool {
        self.available && self.stable
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeSelectionPolicy {
    PreferHardware,
    SoftwareOnly,
    HardwareOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionReason {
    HardwarePreferred,
    SoftwareFallback,
    SoftwareOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderSelection {
    operation: RuntimeOperation,
    provider: RuntimeProviderId,
    path: RuntimePath,
    reason: SelectionReason,
}

impl ProviderSelection {
    pub const fn operation(&self) -> RuntimeOperation {
        self.operation
    }

    pub fn provider(&self) -> &RuntimeProviderId {
        &self.provider
    }

    pub const fn path(&self) -> RuntimePath {
        self.path
    }

    pub const fn reason(&self) -> SelectionReason {
        self.reason
    }

    pub fn used_software_fallback(&self) -> bool {
        self.reason == SelectionReason::SoftwareFallback
    }
}

/// The single selection point for runtime capabilities and providers.
#[derive(Clone, Debug)]
pub struct CapabilityRegistry {
    capabilities: Vec<RuntimeCapability>,
}

impl CapabilityRegistry {
    pub fn new() -> Self {
        Self {
            capabilities: vec![
                RuntimeCapability::software(RuntimeOperation::VideoDecode),
                RuntimeCapability::software(RuntimeOperation::AudioDecode),
                RuntimeCapability::software(RuntimeOperation::Render),
            ],
        }
    }

    pub fn empty() -> Self {
        Self {
            capabilities: Vec::new(),
        }
    }

    pub fn register(
        &mut self,
        capability: RuntimeCapability,
    ) -> Result<(), CapabilityRegistryError> {
        if self.capabilities.iter().any(|existing| {
            existing.operation == capability.operation
                && existing.path == capability.path
                && existing.provider == capability.provider
        }) {
            return Err(CapabilityRegistryError::Duplicate);
        }
        self.capabilities.push(capability);
        Ok(())
    }

    pub fn capabilities(&self) -> &[RuntimeCapability] {
        &self.capabilities
    }

    pub fn select(
        &self,
        operation: RuntimeOperation,
        policy: RuntimeSelectionPolicy,
    ) -> Result<ProviderSelection, CapabilitySelectionError> {
        let software = self.best(operation, RuntimePath::Software);
        let hardware = self.best(operation, RuntimePath::Hardware);
        let selection = match policy {
            RuntimeSelectionPolicy::SoftwareOnly => {
                software.map(|capability| (capability, SelectionReason::SoftwareOnly))
            }
            RuntimeSelectionPolicy::PreferHardware => hardware
                .map(|capability| (capability, SelectionReason::HardwarePreferred))
                .or_else(|| {
                    software.map(|capability| (capability, SelectionReason::SoftwareFallback))
                }),
            RuntimeSelectionPolicy::HardwareOnly => {
                hardware.map(|capability| (capability, SelectionReason::HardwarePreferred))
            }
        };

        selection
            .map(|(capability, reason)| ProviderSelection {
                operation,
                provider: capability.provider.clone(),
                path: capability.path,
                reason,
            })
            .ok_or(CapabilitySelectionError { operation, policy })
    }

    fn best(&self, operation: RuntimeOperation, path: RuntimePath) -> Option<&RuntimeCapability> {
        self.capabilities
            .iter()
            .filter(|capability| {
                capability.operation == operation && capability.path == path && capability.usable()
            })
            .min_by_key(|capability| {
                (
                    std::cmp::Reverse(capability.priority),
                    capability.provider.as_str(),
                )
            })
    }
}

impl Default for CapabilityRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityRegistryError {
    Duplicate,
}

impl fmt::Display for CapabilityRegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("runtime capability provider is already registered")
    }
}

impl Error for CapabilityRegistryError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CapabilitySelectionError {
    pub operation: RuntimeOperation,
    pub policy: RuntimeSelectionPolicy,
}

impl fmt::Display for CapabilitySelectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "no usable {:?} provider satisfies {:?}",
            self.operation, self.policy
        )
    }
}

impl Error for CapabilitySelectionError {}

#[cfg(test)]
mod byte_limit_tests {
    use super::{BudgetAcquireError, BudgetLimits, RuntimeBudgets};

    #[test]
    fn a_refusal_names_what_is_already_in_use() {
        // A person saw `runtime byte budget exceeded (limit 268435456, request 56428200)`
        // and could not tell why a 56 MB request was refused against a 256 MiB limit:
        // the number that explains it — what other work already holds — was not in the
        // sentence. It is now, along with how much the request overshoots by.
        let limits = BudgetLimits::new(4, 1_000).expect("a usable limit");
        let budgets = RuntimeBudgets::new(limits, limits, limits);
        let first = budgets.decode().try_acquire(800).expect("the first fits");
        match budgets.decode().try_acquire(300) {
            Err(BudgetAcquireError::ByteLimit {
                limit,
                requested_bytes,
                in_use,
            }) => {
                assert_eq!(limit, 1_000);
                assert_eq!(requested_bytes, 300, "the request was UNDER the limit");
                assert_eq!(
                    in_use, 800,
                    "and the sentence must say what is holding the rest"
                );
                let message = BudgetAcquireError::ByteLimit {
                    limit,
                    requested_bytes,
                    in_use,
                }
                .to_string();
                assert!(message.contains("in use 800"), "{message}");
                assert!(message.contains("short by 100"), "{message}");
            }
            other => panic!("expected a byte-limit refusal, got {other:?}"),
        }
        drop(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            Barrier, Mutex, MutexGuard, PoisonError,
            atomic::{AtomicBool, AtomicUsize},
        },
        thread,
    };

    /// Serialises the lanes that read or charge the PROCESS-GLOBAL budgets.
    ///
    /// `RuntimeBudgets::machine()` is one set of counters for the whole process,
    /// so two lanes that touch it are not independent: one holds a lease while the
    /// other asserts the machine is empty, and which of them wins is the order the
    /// test harness happens to schedule. That is a lane defect rather than a
    /// product one — measured here, `explicit_budgets_are_independent_of_the_machine`
    /// failed with `left: 268435456` in a full workspace run and passed every time
    /// on its own.
    static MACHINE_BUDGET_LOCK: Mutex<()> = Mutex::new(());

    fn lock_machine_budgets() -> MutexGuard<'static, ()> {
        // A lane that panicked while holding this has already failed; taking the
        // lock back from the poison keeps the rest of the suite reporting instead
        // of every later lane failing on a poisoned lock.
        MACHINE_BUDGET_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn time(numerator: i64, denominator: u32) -> RationalTime {
        RationalTime::new(numerator, denominator).unwrap()
    }

    #[test]
    fn viewer_resource_snapshot_tracks_real_leases_across_invalidation() {
        let adapter = ViewerTextureAdapter::default();
        adapter
            .publish_rgba(7, 1, 1, RationalTime::ZERO, vec![255, 0, 0, 255])
            .unwrap();
        let lease = adapter.acquire_latest().unwrap();
        assert_eq!(lease.generation(), 7);
        assert_eq!(adapter.resource_snapshot(), (7, 1, 4));
        assert!(adapter.advance_generation(8));
        assert_eq!(adapter.resource_snapshot(), (8, 1, 0));
        assert_eq!(lease.pixels(), [0, 0, 255, 255]);
        assert_eq!(lease.generation(), 7);
        drop(lease);
        assert_eq!(adapter.resource_snapshot(), (8, 0, 0));
    }

    #[test]
    fn viewer_clear_latest_drops_the_retained_frame_but_keeps_issued_leases() {
        // A closed project's last frame must not stay resident (or be shown for
        // the next project); Flutter-owned leases already handed out still live
        // until they release.
        let adapter = ViewerTextureAdapter::default();
        adapter
            .publish_rgba(7, 1, 1, RationalTime::ZERO, vec![255, 0, 0, 255])
            .unwrap();
        let lease = adapter.acquire_latest().unwrap();
        assert_eq!(adapter.resource_snapshot(), (7, 1, 4));
        adapter.clear_latest();
        assert_eq!(adapter.resource_snapshot(), (7, 1, 0));
        assert!(adapter.acquire_latest().is_none());
        assert_eq!(lease.pixels(), [0, 0, 255, 255]);
        drop(lease);
        assert_eq!(adapter.resource_snapshot(), (7, 0, 0));
    }

    #[test]
    fn viewer_rgba_order_keeps_byte_order_and_premultiplies_transparency() {
        let adapter = ViewerTextureAdapter::default();
        adapter
            .publish_rgba_ordered(
                1,
                1,
                1,
                RationalTime::ZERO,
                vec![200, 100, 50, 255],
                ViewerPixelOrder::Rgba,
            )
            .unwrap();
        let opaque = adapter.acquire_latest().unwrap();
        assert_eq!(opaque.pixels(), &[200, 100, 50, 255]);
        assert_eq!(opaque.descriptor().pixel_format(), FramePixelFormat::Rgba8);
        drop(opaque);

        adapter
            .publish_rgba_ordered(
                2,
                1,
                1,
                time(1, 24),
                vec![200, 100, 50, 128],
                ViewerPixelOrder::Rgba,
            )
            .unwrap();
        let transparent = adapter.acquire_latest().unwrap();
        assert_eq!(transparent.pixels(), &[100, 50, 25, 128]);
        assert_eq!(
            transparent.descriptor().pixel_format(),
            FramePixelFormat::Rgba8
        );
    }

    #[test]
    fn viewer_mailbox_converts_pixels_rejects_stale_frames_and_bounds_leases() {
        let adapter = ViewerTextureAdapter::default();
        assert!(adapter.advance_generation(4));
        assert_eq!(
            adapter.publish_rgba(3, 1, 1, time(1, 24), vec![200, 100, 50, 128]),
            Err(ViewerTextureError::StaleGeneration)
        );
        adapter
            .publish_rgba(4, 1, 1, time(1, 24), vec![200, 100, 50, 128])
            .unwrap();

        let first = adapter.acquire_latest().unwrap();
        assert_eq!(first.pixels(), &[25, 50, 100, 128]);
        assert_eq!(first.descriptor().pixel_format(), FramePixelFormat::Bgra8);
        let second = adapter.acquire_latest().unwrap();
        let third = adapter.acquire_latest().unwrap();
        assert!(adapter.acquire_latest().is_none());

        assert!(adapter.advance_generation(5));
        assert!(adapter.acquire_latest().is_none());
        drop(first);
        adapter
            .publish_rgba(5, 1, 1, time(2, 24), vec![0, 0, 0, 255])
            .unwrap();
        assert!(adapter.acquire_latest().is_some());
        drop((second, third));
    }

    /// Wall-clock cost of the per-frame software publish path: every macOS
    /// viewer frame is RGBA from the renderer and must leave as premultiplied
    /// BGRA. A measurement, not a correctness check, so it stays ignored.
    #[test]
    #[ignore]
    fn viewer_publish_rgba_conversion_cost() {
        let (width, height) = (1920u32, 1080u32);
        for (label, alpha) in [("opaque", 255u8), ("translucent", 128u8)] {
            let rgba: Vec<u8> = (0..(width * height * 4) as usize)
                .map(|index| match index % 4 {
                    3 => alpha,
                    _ => 0x40 + (index % 127) as u8,
                })
                .collect();
            let adapter = ViewerTextureAdapter::default();
            let mut convert = Vec::new();
            for _ in 0..21 {
                let mut buffer = rgba.clone();
                let started = std::time::Instant::now();
                for pixel in buffer.as_chunks_mut::<4>().0 {
                    if pixel[3] == 255 {
                        pixel.swap(0, 2);
                    }
                }
                convert.push(started.elapsed().as_secs_f64() * 1000.0);
                std::hint::black_box(&buffer);
            }
            let mut wrap = Vec::new();
            for _ in 0..21 {
                let buffer = rgba.clone();
                let started = std::time::Instant::now();
                let arc: Arc<[u8]> = Arc::from(buffer.into_boxed_slice());
                wrap.push(started.elapsed().as_secs_f64() * 1000.0);
                std::hint::black_box(&arc);
            }
            let mut samples = Vec::new();
            for _ in 0..21 {
                let started = std::time::Instant::now();
                adapter
                    .publish_rgba(1, width, height, RationalTime::ZERO, rgba.clone())
                    .unwrap();
                samples.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            samples.sort_by(f64::total_cmp);
            convert.sort_by(f64::total_cmp);
            wrap.sort_by(f64::total_cmp);
            println!(
                "viewer publish {label} 1920x1080: min {:.2} ms / p50 {:.2} ms / max {:.2} ms",
                samples[0],
                samples[samples.len() / 2],
                samples[samples.len() - 1],
            );
            println!(
                "viewer convert {label}: p50 {:.2} ms; arc-wrap: p50 {:.2} ms",
                convert[convert.len() / 2],
                wrap[wrap.len() / 2],
            );
        }
    }

    fn provider(value: &str) -> RuntimeProviderId {
        RuntimeProviderId::new(value).unwrap()
    }

    #[test]
    fn snapshots_preserve_exact_range_and_revision_without_project_mutation() {
        let project = ProjectDocument::new("snapshot");
        let before = project.revision();
        let range = TimeRange::new(time(1, 24), time(1001, 24000)).unwrap();
        let snapshot = RenderSnapshot::from_project(&project, range);

        assert_eq!(snapshot.project_id(), project.id());
        assert_eq!(snapshot.project_revision(), before);
        assert_eq!(snapshot.requested_range(), range);
        assert!(snapshot.matches(project.id(), before));
        assert_eq!(project.revision(), before);

        let point = RenderSnapshot::at_time(&project, time(30000, 30000)).unwrap();
        assert_eq!(point.requested_range().start(), time(1, 1));
        assert_eq!(point.requested_range().duration(), RationalTime::ZERO);
    }

    #[test]
    fn frame_descriptor_is_exact_and_lease_releases_once() {
        let timing = FrameTiming::new(time(1001, 24000), Some(time(1, 24))).unwrap();
        let color = FrameColorInfo::new(FrameColorSpace::Bt709, FrameColorRange::Limited);
        let descriptor = FrameDescriptor::new(
            FrameMemoryDomain::HardwareSurface,
            1920,
            1080,
            FramePixelFormat::Nv12,
            color,
            timing,
            FrameAccess::ReadOnly,
        )
        .unwrap();
        let releases = Arc::new(AtomicUsize::new(0));
        let released = Arc::clone(&releases);
        let lease = FrameLease::with_release(descriptor, move || {
            released.fetch_add(1, Ordering::SeqCst);
        });

        assert_eq!(lease.descriptor().timing(), timing);
        assert_eq!(lease.descriptor().color(), color);
        lease.release();
        assert_eq!(releases.load(Ordering::SeqCst), 1);

        let released = Arc::clone(&releases);
        {
            let _lease = FrameLease::with_release(descriptor, move || {
                released.fetch_add(1, Ordering::SeqCst);
            });
        }
        assert_eq!(releases.load(Ordering::SeqCst), 2);

        let software =
            FrameDescriptor::software(2, 2, FramePixelFormat::Rgba8, time(0, 1)).unwrap();
        let pixels = vec![7; 2 * 2 * 4];
        let lease = FrameLease::from_software(software, pixels.clone()).unwrap();
        assert_eq!(lease.software_bytes(), Some(pixels.as_slice()));
        assert!(FrameLease::from_software(descriptor, Vec::new()).is_err());
    }

    #[test]
    fn cancellation_token_observes_shared_job_cancellation_without_a_watcher() {
        let flag = Arc::new(AtomicBool::new(false));
        let token = CancellationToken::from_shared_flag(Arc::clone(&flag));
        assert!(!token.is_cancelled());
        flag.store(true, Ordering::SeqCst);
        assert!(token.is_cancelled());
    }

    #[test]
    fn bounded_queue_reports_backpressure_and_cancellation() {
        let queue = BoundedQueue::new(1).unwrap();
        queue.try_push(1).unwrap();
        assert!(matches!(
            queue.try_push(2),
            Err(QueueSendError::Backpressure(2))
        ));
        assert_eq!(queue.try_pop().unwrap(), Some(1));

        let cancellation = CancellationToken::new();
        cancellation.cancel();
        assert!(matches!(
            queue.push(3, &cancellation),
            Err(QueueSendError::Cancelled(3))
        ));

        let queue = Arc::new(BoundedQueue::<i32>::new(1).unwrap());
        queue.try_push(5).unwrap();
        let started = Arc::new(Barrier::new(2));
        let producer_queue = Arc::clone(&queue);
        let producer_cancellation = CancellationToken::new();
        let producer_token = producer_cancellation.clone();
        let producer_started = Arc::clone(&started);
        let producer = thread::spawn(move || {
            producer_started.wait();
            producer_queue.push(6, &producer_token)
        });
        started.wait();
        producer_cancellation.cancel();
        assert!(matches!(
            producer.join().unwrap(),
            Err(QueueSendError::Cancelled(6))
        ));
        assert_eq!(queue.len(), 1);

        let queue = BoundedQueue::<i32>::new(1).unwrap();
        queue.close();
        assert_eq!(queue.try_pop(), Err(QueueReceiveError::Closed));
        assert!(matches!(queue.try_push(4), Err(QueueSendError::Closed(4))));
    }

    #[test]
    fn queue_waiters_unblock_on_close() {
        let queue = Arc::new(BoundedQueue::<i32>::new(1).unwrap());
        let cancellation = CancellationToken::new();
        let consumer_queue = Arc::clone(&queue);
        let consumer_cancellation = cancellation.clone();
        let consumer = thread::spawn(move || consumer_queue.pop(&consumer_cancellation));
        queue.close();
        assert_eq!(consumer.join().unwrap(), Err(QueueReceiveError::Closed));
    }

    /// Two handles are ONE set of counters, not two allowances.
    ///
    /// The defect this pins: every runtime minted its own budgets, so three open
    /// projects each believed it had the whole memory allowance. "Shares the
    /// allowance" is only meaningful if SPENDING is shared, so the assertion is
    /// that a lease taken through one handle is visible through the other.
    #[test]
    fn the_machine_budgets_are_one_allowance_not_many() {
        let _machine = lock_machine_budgets();
        let first = RuntimeBudgets::machine();
        let second = RuntimeBudgets::machine();
        let lease = first
            .decode()
            .try_acquire(1_024)
            .expect("within the allowance");
        assert_eq!(
            second.decode().bytes_in_use(),
            1_024,
            "a second handle must see the bytes the first one charged"
        );
        lease.release();
        assert_eq!(second.decode().bytes_in_use(), 0);
        // One project may use the whole machine when nothing else is running;
        // the ceiling is the machine's, not a per-project reservation.
        let whole = second
            .decode()
            .try_acquire(MACHINE_DECODE_BYTES)
            .expect("one project may use the whole machine");
        assert!(
            first.decode().try_acquire(1).is_err(),
            "one more byte must be refused once the machine is full"
        );
        whole.release();
        assert_eq!(first.decode().bytes_in_use(), 0);
    }

    /// A lane that wants isolation still gets it, which is why `new` stayed.
    #[test]
    fn explicit_budgets_are_independent_of_the_machine() {
        // The machine counters are process-global, so this lane has to own them
        // while it asserts they were not charged.
        let _machine = lock_machine_budgets();
        let limits = BudgetLimits::new(2, 1_024).expect("valid limits");
        let mine = RuntimeBudgets::new(limits, limits, limits);
        let _held = mine.decode().try_acquire(1_024).expect("within the limit");
        assert_eq!(
            RuntimeBudgets::machine().decode().bytes_in_use(),
            0,
            "a lane's own budget must not charge the machine"
        );
    }

    #[test]
    fn separate_runtime_budgets_enforce_bytes_and_release() {
        let limits = BudgetLimits::new(1, 10).unwrap();
        let budgets = RuntimeBudgets::new(limits, limits, limits);
        let lease = budgets.decode().try_acquire(6).unwrap();
        assert_eq!(budgets.decode().in_flight(), 1);
        assert_eq!(budgets.decode().bytes_in_use(), 6);
        assert!(matches!(
            budgets.decode().try_acquire(1),
            Err(BudgetAcquireError::InFlightLimit { limit: 1 })
        ));
        drop(lease);
        assert_eq!(budgets.decode().in_flight(), 0);
        assert_eq!(budgets.decode().bytes_in_use(), 0);
        let _audio = budgets.audio().try_acquire(10).unwrap();
        assert!(matches!(
            budgets.decode().try_acquire(11),
            Err(BudgetAcquireError::ByteLimit {
                limit: 10,
                requested_bytes: 11,
                in_use: 0,
            })
        ));
    }

    #[test]
    fn a_byte_only_lease_charges_bytes_without_taking_an_in_flight_slot() {
        // A decoder session's pooled frame-thread pictures are charged to the
        // same byte ceiling as the frames it returns, but they must not consume
        // one of the bounded frame slots: a budget of 2 frames still admits 2
        // frames while a session holds its pool.
        let limits = BudgetLimits::new(2, 1_000).unwrap();
        let budgets = RuntimeBudgets::new(limits, limits, limits);
        let pool = budgets.decode().try_acquire_bytes(700).unwrap();
        assert_eq!(budgets.decode().bytes_in_use(), 700);
        assert_eq!(budgets.decode().in_flight(), 0);
        let frame = budgets.decode().try_acquire(200).unwrap();
        let second = budgets.decode().try_acquire(100).unwrap();
        assert_eq!(budgets.decode().in_flight(), 2);
        assert!(matches!(
            budgets.decode().try_acquire(1),
            Err(BudgetAcquireError::InFlightLimit { limit: 2 })
        ));
        assert!(matches!(
            budgets.decode().try_acquire_bytes(1),
            Err(BudgetAcquireError::ByteLimit {
                limit: 1_000,
                requested_bytes: 1,
                in_use: 1_000,
            })
        ));
        drop(frame);
        drop(second);
        drop(pool);
        assert_eq!(budgets.decode().bytes_in_use(), 0);
        assert_eq!(budgets.decode().in_flight(), 0);
        // The byte-only lease never touched the in-flight peak.
        assert_eq!(budgets.decode().metrics().peak_in_flight, 2);
    }

    #[test]
    fn resource_budget_metrics_record_usage_peaks_and_pressure() {
        let budget = ResourceBudget::new(BudgetLimits::new(1, 10).unwrap());
        let lease = budget.try_acquire(6).unwrap();
        assert_eq!(
            budget.metrics(),
            ResourceBudgetMetrics {
                in_flight: 1,
                bytes_in_use: 6,
                peak_in_flight: 1,
                peak_bytes: 6,
                successful_acquisitions: 1,
                in_flight_rejections: 0,
                byte_rejections: 0,
            }
        );
        assert!(matches!(
            budget.try_acquire(1),
            Err(BudgetAcquireError::InFlightLimit { limit: 1 })
        ));
        drop(lease);
        assert!(matches!(
            budget.try_acquire(11),
            Err(BudgetAcquireError::ByteLimit {
                limit: 10,
                requested_bytes: 11,
                in_use: 0,
            })
        ));
        assert_eq!(
            budget.metrics(),
            ResourceBudgetMetrics {
                in_flight: 0,
                bytes_in_use: 0,
                peak_in_flight: 1,
                peak_bytes: 6,
                successful_acquisitions: 1,
                in_flight_rejections: 1,
                byte_rejections: 1,
            }
        );
    }

    #[test]
    fn capability_registry_prefers_stable_hardware_and_has_software_fallback() {
        let mut registry = CapabilityRegistry::new();
        registry
            .register(RuntimeCapability::hardware(
                RuntimeOperation::VideoDecode,
                provider("hardware.fast"),
                true,
                false,
                100,
            ))
            .unwrap();
        registry
            .register(RuntimeCapability::hardware(
                RuntimeOperation::VideoDecode,
                provider("hardware.stable"),
                true,
                true,
                10,
            ))
            .unwrap();

        let selected = registry
            .select(
                RuntimeOperation::VideoDecode,
                RuntimeSelectionPolicy::PreferHardware,
            )
            .unwrap();
        assert_eq!(selected.path(), RuntimePath::Hardware);
        assert_eq!(selected.provider().as_str(), "hardware.stable");
        assert_eq!(selected.reason(), SelectionReason::HardwarePreferred);

        let fallback = CapabilityRegistry::new()
            .select(
                RuntimeOperation::Render,
                RuntimeSelectionPolicy::PreferHardware,
            )
            .unwrap();
        assert_eq!(fallback.path(), RuntimePath::Software);
        assert!(fallback.used_software_fallback());
    }

    #[test]
    fn hardware_only_selection_fails_without_stable_hardware() {
        let registry = CapabilityRegistry::new();
        assert_eq!(
            registry.select(
                RuntimeOperation::AudioDecode,
                RuntimeSelectionPolicy::HardwareOnly,
            ),
            Err(CapabilitySelectionError {
                operation: RuntimeOperation::AudioDecode,
                policy: RuntimeSelectionPolicy::HardwareOnly,
            })
        );
    }
}

#[cfg(test)]
mod frame_lease_length_tests {
    use super::{FrameDescriptor, FrameLease, FrameLeaseError, FramePixelFormat};
    use or_core::RationalTime;

    fn descriptor(format: FramePixelFormat, width: u32, height: u32) -> FrameDescriptor {
        FrameDescriptor::software(width, height, format, RationalTime::ZERO).unwrap()
    }

    #[test]
    fn a_packed_picture_costs_four_bytes_a_pixel_and_a_planar_one_three_halves() {
        assert_eq!(
            FramePixelFormat::Rgba8.packed_len(1920, 1080),
            Some(1920 * 1080 * 4)
        );
        assert_eq!(FramePixelFormat::Bgra8.packed_len(2, 2), Some(16));
        assert_eq!(
            FramePixelFormat::Nv12.packed_len(1920, 1080),
            Some(1920 * 1080 * 3 / 2)
        );
        assert_eq!(FramePixelFormat::P010.packed_len(4, 4), Some(4 * 4 * 3));
    }

    #[test]
    fn a_lease_shorter_than_its_descriptor_is_refused_at_construction() {
        // The picture is 2x2 RGBA, so four bytes cannot be it. Before this
        // check the lease was accepted and the consumer read past the end.
        let short =
            FrameLease::from_software(descriptor(FramePixelFormat::Rgba8, 2, 2), vec![1, 2, 3, 4]);
        assert_eq!(
            short.err(),
            Some(FrameLeaseError::FrameBytesTooShort {
                expected: 16,
                found: 4,
            })
        );
    }

    #[test]
    fn a_lease_that_holds_its_whole_picture_is_accepted() {
        let lease = FrameLease::from_software(
            descriptor(FramePixelFormat::Nv12, 4, 2),
            vec![9; 4 * 2 * 3 / 2],
        )
        .unwrap();
        assert_eq!(lease.software_bytes().map(<[u8]>::len), Some(4 * 2 * 3 / 2));
    }
}
