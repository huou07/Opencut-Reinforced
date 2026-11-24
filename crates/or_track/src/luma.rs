//! A luma plane, and the patch taken out of it.
//!
//! The tracker reads luma and nothing else. Colour carries no more information
//! about where a thing went than its brightness does, and a plane is a third of
//! the bytes of the frame it came from.
//!
//! Two encodings arrive from a decoder and both are handled here rather than by
//! the caller: a plane of one byte per pixel (the luma plane of NV12, and every
//! frame this project exports), and packed RGBA. The difference is a stride, so
//! it is kept in one place: `sample` is the only reader of `bytes`, and `at` is
//! the flat-plane shortcut that asserts the encoding it needs.

/// The rec.601 luma of an 8-bit RGB triple.
///
/// The same integer weights `crates/or_render/src/scopes.rs:113 luma_of` uses,
/// restated rather than imported, because importing them would pull `wgpu` into a
/// crate that must build without a GPU. A tracker and a scope that disagreed
/// about what "brightness" means would disagree about a shot's texture too, and
/// the numbers are the contract: 0.299/0.587/0.114 over 1024, rounded, summing to
/// exactly 1024 so white stays 255.
#[inline]
pub fn luma_of(red: u8, green: u8, blue: u8) -> u8 {
    let value = 306 * u32::from(red) + 601 * u32::from(green) + 117 * u32::from(blue);
    ((value + 512) / 1024).min(255) as u8
}

/// One frame's luma.
///
/// Borrowed rather than owned: a decode session hands out a frame's bytes for
/// the length of one call, and copying a 1080p plane per frame would cost more
/// than the tracking does.
#[derive(Clone, Copy, Debug)]
pub struct LumaPlane<'a> {
    width: u32,
    height: u32,
    bytes: &'a [u8],
    stride: usize,
}

impl<'a> LumaPlane<'a> {
    /// Borrows `bytes` as a plane of `width` by `height`, one byte per pixel.
    ///
    /// Returns `None` when the slice is not exactly one byte per pixel, because
    /// a short plane would otherwise panic mid-search rather than at the call
    /// that lied about its size.
    pub fn new(width: u32, height: u32, bytes: &'a [u8]) -> Option<Self> {
        Self::with_stride(width, height, bytes, 1)
    }

    /// Borrows packed RGBA, which is what a decoder hands back for media whose
    /// frames cannot be read as NV12.
    ///
    /// The alpha byte is ignored rather than premultiplied: a tracker follows
    /// what is visible, and a fully transparent pixel's colour is not visible —
    /// but this crate has no compositor and cannot know what lies behind it, so
    /// treating it as its own luma is the only answer that does not invent a
    /// background. Nothing in this project's decode path hands this function
    /// premultiplied alpha.
    pub fn from_rgba(rgba: &'a [u8], width: u32, height: u32) -> Option<Self> {
        Self::with_stride(width, height, rgba, 4)
    }

    fn with_stride(width: u32, height: u32, bytes: &'a [u8], stride: usize) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(stride)?;
        if bytes.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            bytes,
            stride,
        })
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    /// Whether this plane is one byte per pixel, which is the case every caller
    /// that reads `bytes` directly must check first.
    pub const fn is_flat(self) -> bool {
        self.stride == 1
    }

    /// The flat plane's pixels, or `None` when this plane is packed.
    pub const fn bytes(self) -> Option<&'a [u8]> {
        if self.is_flat() {
            Some(self.bytes)
        } else {
            None
        }
    }

    /// The luma at `(x, y)`, counting from the top left.
    #[inline]
    pub fn sample(self, x: u32, y: u32) -> u8 {
        let offset =
            (y as usize) * (self.width as usize) * self.stride + (x as usize) * self.stride;
        if self.stride == 1 {
            self.bytes[offset]
        } else {
            luma_of(
                self.bytes[offset],
                self.bytes[offset + 1],
                self.bytes[offset + 2],
            )
        }
    }

    /// The mean absolute difference between `patch` and the same-sized window of
    /// this plane whose top left is `(origin_x, origin_y)`.
    ///
    /// Returns `None` when that window is not entirely inside this plane. A
    /// comparison that ran off the edge would compare real pixels against
    /// whatever followed them, which is the classic way a tracker reports motion
    /// at the border of the frame.
    #[inline]
    pub fn difference(self, patch: &Patch, origin_x: i32, origin_y: i32) -> Option<f32> {
        let (total, count) = self.abandoned_difference(patch, origin_x, origin_y, f32::MAX)?;
        Some(total as f32 / count as f32)
    }

    /// The summed absolute difference, given up early once it passes `ceiling`.
    ///
    /// A search over every offset in a radius compares thousands of candidate
    /// windows, and the great majority of them are obviously wrong after a
    /// handful of rows: a window showing the sky where the patch shows a face
    /// has already exceeded any plausible best long before its last pixel. The
    /// bound is exact rather than approximate — the sum only grows, so a partial
    /// total past `ceiling` cannot come back under it — which is what lets the
    /// search keep the same exhaustive answer instead of sampling offsets.
    ///
    /// Returns the total and the sample count, or `None` when there is no
    /// overlap or the sum passed `ceiling`.
    pub fn abandoned_difference(
        self,
        patch: &Patch,
        origin_x: i32,
        origin_y: i32,
        ceiling: f32,
    ) -> Option<(u64, u64)> {
        // `ceiling` is a mean; the running total is a sum. Converting once here
        // keeps the inner loop free of the multiplication.
        let limit = if ceiling.is_finite() {
            (f64::from(ceiling) * patch.count() as f64).min(u64::MAX as f64) as u64
        } else {
            u64::MAX
        };
        let patch_width = patch.width as i32;
        let patch_height = patch.height as i32;
        if origin_x < 0 || origin_y < 0 {
            return None;
        }
        if origin_x + patch_width > self.width as i32
            || origin_y + patch_height > self.height as i32
        {
            return None;
        }
        let mut total: u64 = 0;
        let origin_x = origin_x as usize;
        let origin_y = origin_y as usize;
        let patch_width_usize = patch.width as usize;
        for row in 0..(patch.height as usize) {
            let window_start =
                (origin_y + row) * (self.width as usize) * self.stride + origin_x * self.stride;
            let reference = &patch.bytes[row * patch_width_usize..][..patch_width_usize];
            if self.stride == 1 {
                let window = &self.bytes[window_start..][..patch_width_usize];
                for (window_byte, reference_byte) in window.iter().zip(reference) {
                    total += u64::from(window_byte.abs_diff(*reference_byte));
                }
            } else {
                for (column, reference_byte) in reference.iter().enumerate() {
                    let offset = window_start + column * self.stride;
                    let luma = luma_of(
                        self.bytes[offset],
                        self.bytes[offset + 1],
                        self.bytes[offset + 2],
                    );
                    total += u64::from(luma.abs_diff(*reference_byte));
                }
            }
            // Checked per row rather than per pixel: a row is enough granularity
            // to abandon a hopeless candidate, and a per-pixel branch costs more
            // than the rows it would save.
            if total > limit {
                return None;
            }
        }
        Some((total, patch.count()))
    }

    /// Takes a patch out of this plane.
    pub fn patch(self, x: u32, y: u32, width: u32, height: u32) -> Option<Patch> {
        let end_x = x.checked_add(width)?;
        let end_y = y.checked_add(height)?;
        if width == 0 || height == 0 || end_x > self.width || end_y > self.height {
            return None;
        }
        let mut bytes = Vec::with_capacity((width as usize) * (height as usize));
        for row in y..end_y {
            for column in x..end_x {
                bytes.push(self.sample(column, row));
            }
        }
        Some(Patch {
            width,
            height,
            bytes,
        })
    }
}

/// The piece of picture being followed.
///
/// Owned rather than borrowed, because the patch is taken from one frame and
/// compared against the next: the frame it came from has been released by the
/// time the search runs. Always one byte per pixel, whatever the frame was:
/// extracting it is where the encoding stops mattering.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Patch {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes: Vec<u8>,
}

impl Patch {
    /// How many pixels the patch holds, which is the divisor of its mean.
    pub fn count(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::{LumaPlane, Patch, luma_of};

    fn ramp(width: u32, height: u32) -> Vec<u8> {
        (0..(width * height))
            .map(|index| (index % 251) as u8)
            .collect()
    }

    #[test]
    fn a_plane_refuses_a_slice_that_is_not_one_byte_per_pixel() {
        assert!(LumaPlane::new(4, 4, &[0; 15]).is_none());
        assert!(LumaPlane::new(4, 4, &[0; 17]).is_none());
        assert!(LumaPlane::new(0, 4, &[]).is_none());
        assert!(LumaPlane::new(4, 4, &[0; 16]).is_some());
    }

    #[test]
    fn a_window_that_runs_off_the_plane_is_refused_rather_than_compared() {
        let bytes = ramp(8, 8);
        let plane = LumaPlane::new(8, 8, &bytes).unwrap();
        let patch = plane.patch(0, 0, 4, 4).unwrap();
        assert!(plane.difference(&patch, 0, 0).is_some());
        assert!(plane.difference(&patch, 5, 0).is_none());
        assert!(plane.difference(&patch, 0, 5).is_none());
        assert!(plane.difference(&patch, -1, 0).is_none());
    }

    #[test]
    fn an_identical_window_has_no_difference() {
        let bytes = ramp(8, 8);
        let plane = LumaPlane::new(8, 8, &bytes).unwrap();
        let patch = plane.patch(2, 3, 4, 3).unwrap();
        assert_eq!(plane.difference(&patch, 2, 3), Some(0.0));
    }

    #[test]
    fn a_patch_remembers_the_pixels_it_was_taken_from() {
        let bytes: Vec<u8> = (0..16).collect();
        let plane = LumaPlane::new(4, 4, &bytes).unwrap();
        let patch: Patch = plane.patch(1, 1, 2, 2).unwrap();
        assert_eq!(patch.width(), 2);
        assert_eq!(patch.height(), 2);
        assert_eq!(patch.bytes(), &[5, 6, 9, 10]);
        assert!(plane.patch(3, 3, 2, 2).is_none());
    }

    #[test]
    fn luma_is_the_same_weighting_the_scope_uses() {
        assert_eq!(
            luma_of(255, 255, 255),
            255,
            "the weights sum to the ceiling"
        );
        assert_eq!(luma_of(0, 0, 0), 0);
        // Pure green is 0.587, which is what rec.601 says and not what rec.709's
        // 0.715 would give; a scope reading 149 for a green field is the tree's
        // own answer.
        assert_eq!(luma_of(0, 255, 0), 150);
        assert_eq!(luma_of(255, 0, 0), 76);
        assert_eq!(luma_of(0, 0, 255), 29);
    }

    #[test]
    fn packed_rgba_is_read_through_its_stride_and_its_luma() {
        // Two pixels: white then red, as RGBA.
        let rgba = [255u8, 255, 255, 255, 255, 0, 0, 255];
        let plane = LumaPlane::from_rgba(&rgba, 2, 1).unwrap();
        assert!(!plane.is_flat());
        assert!(plane.bytes().is_none(), "a packed plane has no flat view");
        assert_eq!(plane.sample(0, 0), 255);
        assert_eq!(plane.sample(1, 0), 76);
        let patch = plane.patch(0, 0, 2, 1).unwrap();
        assert_eq!(patch.bytes(), &[255, 76], "a patch is always flat");
        assert_eq!(plane.difference(&patch, 0, 0), Some(0.0));
    }

    #[test]
    fn a_packed_plane_refuses_a_slice_of_the_wrong_stride() {
        assert!(LumaPlane::from_rgba(&[0; 15], 2, 2).is_none());
        assert!(LumaPlane::from_rgba(&[0; 16], 2, 2).is_some());
    }
}

/// A luma plane this crate owns, because it was made rather than borrowed.
///
/// A downscale has to allocate: the whole point is to hold fewer samples than
/// the frame it came from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedPlane {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

impl OwnedPlane {
    /// An empty plane, for a builder that fills one in.
    pub const fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            bytes: Vec::new(),
        }
    }

    /// The same plane with these bytes, which must be exactly one per pixel.
    pub fn with_bytes(mut self, width: u32, height: u32, bytes: Vec<u8>) -> Self {
        debug_assert_eq!(bytes.len(), (width as usize) * (height as usize));
        self.width = width;
        self.height = height;
        self.bytes = bytes;
        self
    }

    pub fn view(&self) -> LumaPlane<'_> {
        LumaPlane {
            width: self.width,
            height: self.height,
            bytes: &self.bytes,
            stride: 1,
        }
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl LumaPlane<'_> {
    /// This plane's luma, owned.
    ///
    /// A packed plane is flattened to one byte per pixel here rather than by
    /// every caller: a decoder hands back RGBA for media it cannot give as NV12,
    /// and a walk that kept the stride would have to know about it forever. A
    /// flat plane is copied as it stands.
    pub fn to_owned(self) -> OwnedPlane {
        let bytes = match self.bytes() {
            Some(flat) => flat.to_vec(),
            None => {
                let mut bytes = Vec::with_capacity((self.width as usize) * (self.height as usize));
                for row in 0..self.height {
                    for column in 0..self.width {
                        bytes.push(self.sample(column, row));
                    }
                }
                bytes
            }
        };
        OwnedPlane {
            width: self.width,
            height: self.height,
            bytes,
        }
    }

    /// A box-averaged copy `factor` times smaller on each side.
    ///
    /// A box average rather than a point sample: choosing every `factor`-th
    /// pixel aliases a repeating texture into a still pattern that a search then
    /// matches at the wrong offset, and the whole point of the downscale is to
    /// keep the search honest while making it affordable. `factor` of one copies
    /// the plane unchanged, which keeps the caller's arithmetic free of a
    /// special case.
    pub fn downscale(self, factor: u32) -> Option<OwnedPlane> {
        let factor = factor.max(1);
        let width = self.width / factor;
        let height = self.height / factor;
        if width == 0 || height == 0 {
            return None;
        }
        let mut bytes = Vec::with_capacity((width as usize) * (height as usize));
        // Integer accumulation in `u32`: a box of 16 by 16 at 255 is 65 280, so
        // the sum cannot overflow and dividing by the count is exact enough that
        // a flat patch stays flat instead of drifting by rounding.
        let count = factor * factor;
        for row in 0..height {
            for column in 0..width {
                let mut total = 0u32;
                for inner_row in 0..factor {
                    for inner_column in 0..factor {
                        total += u32::from(
                            self.sample(column * factor + inner_column, row * factor + inner_row),
                        );
                    }
                }
                bytes.push((total / count) as u8);
            }
        }
        Some(OwnedPlane {
            width,
            height,
            bytes,
        })
    }
}

/// The largest whole factor that keeps a frame under `target_pixels`.
///
/// The estimator's cost is `patches × (2r + 1)² × patch`, which at 1080p and a
/// radius of 24 is over a billion byte comparisons for one frame — far too much
/// to run per frame of a clip. Dividing the frame by a whole factor before the
/// search brings that into a range a person will wait for, and the shift the
/// search returns is then worth `factor` source pixels.
///
/// **The cost of downscaling is resolution, not correctness**: a shift measured
/// on a plane four times smaller is accurate to four source pixels, so a
/// correction smaller than that is invisible. Factors are whole and the plane is
/// never resampled to a fraction, so the mapping back is a multiplication and
/// not a rounding of a rounding.
pub fn working_factor(width: u32, height: u32, target_pixels: u32) -> u32 {
    if width == 0 || height == 0 || target_pixels == 0 {
        return 1;
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels <= u64::from(target_pixels) {
        return 1;
    }
    // The SMALLEST factor that brings the frame under the target, because every
    // step of factor costs precision in source pixels: a factor of two measures
    // a shake to two pixels and a factor of eight to eight, so overshooting the
    // target buys nothing but error.
    for factor in 2u32..=32 {
        let scaled = pixels / (u64::from(factor) * u64::from(factor));
        // Both dimensions must survive the division with room for a grid patch,
        // which needs at least `GRID_ACROSS * 2 * MIN_PATCH_SIDE` across.
        if width / factor < crate::GRID_ACROSS * 2 * crate::MIN_PATCH_SIDE
            || height / factor < crate::GRID_DOWN * 2 * crate::MIN_PATCH_SIDE
        {
            // Past this factor there is no patch left to search, so no larger
            // factor can be the answer either.
            return factor - 1;
        }
        if scaled <= u64::from(target_pixels) {
            return factor;
        }
    }
    // Thirty-two steps still larger than the target is a frame beyond anything
    // this project decodes; the honest answer is the smallest factor rather than
    // an extrapolation past the loop.
    32
}

#[cfg(test)]
mod downscale_tests {
    use super::{LumaPlane, working_factor};

    #[test]
    fn a_downscaled_plane_averages_rather_than_samples() {
        // A checkerboard: point sampling by two would return one colour and
        // alias the pattern into a flat plane.
        let bytes: Vec<u8> = (0..16)
            .map(|index| {
                let (x, y) = (index % 4, index / 4);
                if (x + y) % 2 == 0 { 0 } else { 200 }
            })
            .collect();
        let plane = LumaPlane::new(4, 4, &bytes).unwrap();
        let half = plane.downscale(2).unwrap();
        assert_eq!((half.width(), half.height()), (2, 2));
        for value in half.bytes() {
            assert_eq!(*value, 100, "a checkerboard averages to mid grey");
        }
    }

    #[test]
    fn a_flat_plane_stays_flat_through_a_downscale() {
        let bytes = vec![77u8; 64 * 64];
        let plane = LumaPlane::new(64, 64, &bytes).unwrap();
        let quarter = plane.downscale(4).unwrap();
        assert_eq!((quarter.width(), quarter.height()), (16, 16));
        assert!(quarter.bytes().iter().all(|value| *value == 77));
    }

    #[test]
    fn a_factor_of_one_copies_and_a_factor_past_the_plane_is_refused() {
        let bytes: Vec<u8> = (0..16).collect();
        let plane = LumaPlane::new(4, 4, &bytes).unwrap();
        assert_eq!(plane.downscale(1).unwrap().bytes(), &bytes[..]);
        assert!(
            plane.downscale(8).is_none(),
            "a 4 by 4 cannot lose a factor of 8"
        );
        assert!(plane.downscale(0).is_some(), "zero is read as one");
    }

    #[test]
    fn a_packed_plane_downscales_through_its_luma() {
        let rgba: Vec<u8> = (0..(4 * 4 * 4)).map(|index| (index % 256) as u8).collect();
        let plane = LumaPlane::from_rgba(&rgba, 4, 4).unwrap();
        let half = plane.downscale(2).unwrap();
        assert_eq!((half.width(), half.height()), (2, 2));
    }

    #[test]
    fn the_working_factor_keeps_a_frame_near_the_target_and_never_invents_size() {
        // 1920x1080 is 2 073 600 pixels. A one-megapixel target admits a factor
        // of two, which is what makes a whole-frame search affordable.
        assert_eq!(working_factor(1_920, 1_080, 1_000_000), 2);
        // A frame already under the target is not scaled at all.
        assert_eq!(working_factor(640, 360, 1_000_000), 1);
        // A tiny frame keeps its factor at one however small the target is,
        // because there would be nothing left to search.
        assert_eq!(working_factor(64, 64, 1), 1);
        assert_eq!(working_factor(0, 1080, 1_000_000), 1);
        assert_eq!(working_factor(1_920, 1_080, 0), 1);
    }

    #[test]
    fn the_working_factor_leaves_a_patch_that_can_still_be_measured() {
        for (width, height) in [(1_920, 1_080), (3_840, 2_160), (640, 360), (128, 128)] {
            let factor = working_factor(width, height, 250_000);
            assert!(
                width / factor >= crate::GRID_ACROSS * 2 * crate::MIN_PATCH_SIDE,
                "{width}x{height} at factor {factor} has no room for a patch"
            );
            assert!(height / factor >= crate::GRID_DOWN * 2 * crate::MIN_PATCH_SIDE);
        }
    }
}
