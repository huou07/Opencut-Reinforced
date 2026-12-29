//! Async GPU readback pools and pending frame leases.
//! Ownership: each lease returns its pooled buffer/texture on Drop; a failed
//! mapping discards the entry so the pool is never poisoned.

use std::sync::Mutex;

/// The packed readback buffers this renderer reuses, keyed by size.
///
/// Each entry is one buffer plus its mapping state, so a queued copy holds its
/// own buffer the way a queued NV12 conversion holds its own scratch. Without a
/// pool a 1080p packed export allocated 8.3 MB per frame and dropped it, which is
/// the cost this pool exists to remove.
#[derive(Default)]
pub(crate) struct RgbaReadbackPool {
    entries: Mutex<Vec<RgbaReadbackBuffer>>,
}

/// One reusable packed staging buffer and the row layout it was made for.
pub(crate) struct RgbaReadbackBuffer {
    size: super::RenderSize,
    pub(crate) buffer: wgpu::Buffer,
    /// The picture's own row length, which is what the caller receives.
    unpadded_bytes_per_row: u32,
    /// The row length the copy uses, padded to the backend's alignment.
    pub(crate) padded_bytes_per_row: u32,
}

impl RgbaReadbackPool {
    /// Drops the idle readback buffers, e.g. when a project closes.
    pub(crate) fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    pub(crate) fn lease(
        self: &std::sync::Arc<Self>,
        device: &wgpu::Device,
        size: super::RenderSize,
    ) -> Result<RgbaReadbackLease, super::RenderError> {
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
        if entries.len() < super::CompositorPool::MAX_TARGETS {
            entries.push(entry);
        }
    }
}

impl RgbaReadbackBuffer {
    fn new(device: &wgpu::Device, size: super::RenderSize) -> Result<Self, super::RenderError> {
        let unpadded_bytes_per_row = size
            .width()
            .checked_mul(4)
            .ok_or(super::RenderError::ReadbackSizeOverflow)?;
        let padded_bytes_per_row = super::align_to_copy_row(unpadded_bytes_per_row)?;
        let buffer_size = u64::from(padded_bytes_per_row)
            .checked_mul(u64::from(size.height()))
            .ok_or(super::RenderError::ReadbackSizeOverflow)?;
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
pub(crate) struct RgbaReadbackLease {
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
    pub(crate) fn discard(mut self) {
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
pub(crate) struct Nv12ScratchPool {
    entries: Mutex<Vec<super::Nv12Scratch>>,
}

impl Nv12ScratchPool {
    /// Drops the idle NV12 conversion targets and staging buffers.
    pub(crate) fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    pub(crate) fn lease(
        self: &std::sync::Arc<Self>,
        device: &wgpu::Device,
        size: super::RenderSize,
    ) -> Result<Nv12ScratchLease, super::RenderError> {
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
            None => super::Nv12Scratch::new(device, size)?,
        };
        Ok(Nv12ScratchLease {
            pool: std::sync::Arc::clone(self),
            entry: Some(entry),
        })
    }

    fn give_back(&self, entry: super::Nv12Scratch) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if entries.first().is_some_and(|held| held.size != entry.size) {
            // A new picture size: the targets that served the last one cannot
            // serve this one, and keeping them would only hold GPU memory.
            entries.clear();
        }
        if super::holds_another(entries.len()) {
            entries.push(entry);
        }
    }
}

/// One checked-out entry of the NV12 target pool, returned when it is dropped
/// so an error path cannot leak a staging buffer.
pub(crate) struct Nv12ScratchLease {
    pool: std::sync::Arc<Nv12ScratchPool>,
    entry: Option<super::Nv12Scratch>,
}

impl std::ops::Deref for Nv12ScratchLease {
    type Target = super::Nv12Scratch;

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
    pub(crate) fn discard(mut self) {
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
    size: super::RenderSize,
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
    pub(crate) fn new(
        size: super::RenderSize,
        lease: RgbaReadbackLease,
        submission: wgpu::SubmissionIndex,
        mapping: std::sync::mpsc::Receiver<Result<(), String>>,
        device: wgpu::Device,
    ) -> Self {
        Self {
            size,
            lease: Some(lease),
            submission,
            mapping: Some(mapping),
            device,
            resolved: false,
        }
    }

    /// The picture size these pixels will have.
    pub const fn size(&self) -> super::RenderSize {
        self.size
    }

    /// Waits for this frame's copy and repacks it into a tight RGBA buffer.
    pub fn resolve(mut self) -> Result<Vec<u8>, super::RenderError> {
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
            return Err(super::RenderError::DevicePoll {
                message: error.to_string(),
            });
        }
        mapping
            .recv()
            .map_err(|error| super::RenderError::ReadbackMap {
                message: error.to_string(),
            })?
            .map_err(|message| super::RenderError::ReadbackMap { message })?;
        crate::trace::record_at("rb_gpu_wait", trace_wait);

        let trace_repack = crate::trace::start();
        let height = self.size.height();
        let lease = self
            .lease
            .as_ref()
            .expect("a pending readback holds its lease until it resolves");
        let row_bytes = usize::try_from(lease.unpadded_bytes_per_row)
            .map_err(|_| super::RenderError::ReadbackSizeOverflow)?;
        let padded_row_bytes = usize::try_from(lease.padded_bytes_per_row)
            .map_err(|_| super::RenderError::ReadbackSizeOverflow)?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(
                row_bytes
                    .checked_mul(usize::try_from(height).unwrap_or(usize::MAX))
                    .ok_or(super::RenderError::ReadbackSizeOverflow)?,
            )
            .map_err(|_| super::RenderError::AllocationFailed)?;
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
pub(crate) enum Nv12ReadbackLayout {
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
    size: super::RenderSize,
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
    pub(crate) fn new(
        size: super::RenderSize,
        lease: Nv12ScratchLease,
        layout: Nv12ReadbackLayout,
        submission: wgpu::SubmissionIndex,
        mapping: std::sync::mpsc::Receiver<Result<(), String>>,
        device: wgpu::Device,
    ) -> Self {
        Self {
            size,
            lease: Some(lease),
            layout,
            submission,
            mapping: Some(mapping),
            device,
            resolved: false,
        }
    }

    /// The picture size these planes will have.
    pub fn size(&self) -> super::RenderSize {
        self.size
    }

    /// Waits for this frame's conversion and reads the two planes back.
    pub fn resolve(mut self) -> Result<super::Nv12Planes, super::RenderError> {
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
            return Err(super::RenderError::DevicePoll {
                message: error.to_string(),
            });
        }
        mapping
            .recv()
            .map_err(|error| super::RenderError::ReadbackMap {
                message: error.to_string(),
            })?
            .map_err(|message| super::RenderError::ReadbackMap { message })?;
        crate::trace::record_at("nv12_gpu_wait", trace_wait);

        let trace_copy = crate::trace::start();
        let width = size.width();
        let height = size.height();
        let pixels = usize::try_from(width)
            .ok()
            .and_then(|width| width.checked_mul(usize::try_from(height).ok()?))
            .ok_or(super::RenderError::ReadbackSizeOverflow)?;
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
                    let total = usize::try_from(bytes)
                        .map_err(|_| super::RenderError::ReadbackSizeOverflow)?;
                    if mapped.len() < total || total < pixels + pixels / 2 {
                        return Err(super::RenderError::ReadbackSizeOverflow);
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
                        .map_err(|_| super::RenderError::ReadbackSizeOverflow)?;
                    let luma = super::repack_plane(
                        &mapped,
                        luma_row_bytes,
                        width as usize,
                        height as usize,
                    )?;
                    let chroma = super::repack_plane(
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
        Ok(super::Nv12Planes {
            width,
            height,
            luma: super::PlaneBytes::Owned(luma),
            chroma: super::PlaneBytes::Owned(chroma),
        })
    }
}
