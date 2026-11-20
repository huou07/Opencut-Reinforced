//! An image-sequence export: one PNG per frame, in a directory of their own.
//!
//! The shape is different from every other profile in two ways that matter:
//!
//! - The **destination is a directory**, not a file. There is no single object to
//!   rename into place, so atomic publication is a directory rename: the frames
//!   are written to a staging folder beside the destination and the folder is
//!   moved once at the end. A cancelled or failed export therefore leaves no
//!   half-sequence where a person would find it.
//! - Every frame is a **lossless RGBA** PNG, alpha included. That is the whole
//!   point of the format: an image sequence is what a compositor, a grade or a
//!   background-removal pass takes as input, and none of those survive a lossy
//!   codec or a dropped alpha channel.
//!
//! The PNG encoder is the same one `or_render` already uses for scene stills, so
//! there is one encoder in the tree rather than one per feature.

use crate::ExportEncodeError;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// The stem every numbered frame carries.
///
/// `frame_000001.png` — six digits, one-based, which is what `ffmpeg -i
/// frame_%06d.png` reads without being told a pattern.
const FRAME_PREFIX: &str = "frame_";

/// How many digits a frame number is padded to.
const FRAME_DIGITS: usize = 6;

/// Whether a sequence could be written at [destination] right now.
///
/// Separate from [`crate::check_export_destination`] because the question is
/// different in kind: a file export needs a writable FILE, while a sequence
/// needs a folder that does not exist yet (or is empty) whose PARENT accepts a
/// new entry. Asking the file question about a folder refuses every sequence;
/// asking this one about a file would answer yes and then fail on the first
/// frame.
pub fn check_sequence_destination(destination: &Path) -> Result<(), ExportEncodeError> {
    if destination.is_file() {
        return Err(ExportEncodeError::from_message(
            "an image sequence writes a folder, and that path is a file",
        ));
    }
    if destination.is_dir() {
        let mut entries = fs::read_dir(destination).map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not read the image sequence folder: {error}"
            ))
        })?;
        if entries.next().is_some() {
            return Err(ExportEncodeError::from_message(
                "the image sequence folder is not empty; choose a new folder so the frames are not mixed with an older export",
            ));
        }
    }
    // The writer stages beside the destination, so it is the PARENT that has to
    // accept a new directory — the same requirement, one level up.
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let probe = parent.join(format!(
        ".or-sequence-check-{}-{}",
        std::process::id(),
        SEQUENCE_CHECKS.fetch_add(1, Ordering::Relaxed)
    ));
    match fs::create_dir(&probe) {
        Ok(()) => {
            let _ = fs::remove_dir(&probe);
            Ok(())
        }
        // Someone else's probe in the same folder is not this caller's problem.
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(ExportEncodeError::from_message(format!(
            "the folder {} does not accept a new sequence ({error})",
            parent.display()
        ))),
    }
}

static SEQUENCE_CHECKS: AtomicU64 = AtomicU64::new(0);

/// The frames one sequence folder can hand to a re-render.
///
/// Read once, before anything is written, so a plan can be compared against a
/// delivery without opening eighteen thousand files one at a time and without
/// discovering a missing frame halfway through an export.
///
/// A MISSING frame is reported by name rather than skipped: a plan that reuses
/// 17 683 frames and silently leaves one black hole is a file nobody can send.
pub fn inspect_sequence(folder: &Path) -> SequenceContents {
    let mut present = Vec::new();
    let mut unreadable = Vec::new();
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            return SequenceContents {
                present,
                unreadable: vec![format!("{}: {error}", folder.display())],
                size: None,
            };
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(FRAME_PREFIX) || !name.ends_with(".png") {
            continue;
        }
        let number = name
            .trim_start_matches(FRAME_PREFIX)
            .trim_end_matches(".png");
        match number.parse::<u64>() {
            // The stored number is one-based, because every tool that reads a
            // sequence starts at 1; the index a plan uses is zero-based.
            Ok(number) if number > 0 => present.push(number - 1),
            _ => unreadable.push(name),
        }
    }
    present.sort_unstable();
    let size = present.first().and_then(|index| {
        // The header only: a caller weighing up a reuse needs the SHAPE of the
        // frames, not their pixels, and reading one header beats decoding one
        // frame of every candidate.
        let path = folder.join(format!(
            "{FRAME_PREFIX}{:0FRAME_DIGITS$}.png",
            index.saturating_add(1)
        ));
        let header = fs::read(&path).ok()?;
        png_header_size(&header)
    });
    SequenceContents {
        present,
        unreadable,
        size,
    }
}

/// The width and height in a PNG's IHDR, without decoding the image.
fn png_header_size(bytes: &[u8]) -> Option<(u32, u32)> {
    // 8 signature bytes, 4 length, 4 type ("IHDR"), then width and height.
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    // A header that will not convert is a file no decoder could open either.
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((width, height))
}

/// What a sequence folder holds, as frame indices.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SequenceContents {
    /// Frame indices found, ascending. Zero-based, whatever the file names say.
    pub present: Vec<u64>,
    /// Entries that look like frames but could not be read as one, by name.
    pub unreadable: Vec<String>,
    /// The pixel size of the frames, when a header could be read.
    ///
    /// Carried because a reuse is only possible between two sequences of the
    /// same shape: asking `write_video_frame` would answer by refusing, but it
    /// would refuse AFTER an export had already rendered its first frame.
    pub size: Option<(u32, u32)>,
}

impl SequenceContents {
    /// Whether these frames can stand in for a render of `size`.
    pub fn same_shape_as(&self, size: (u32, u32)) -> bool {
        self.size == Some(size)
    }

    /// Whether every frame of `count` is present and nothing else is.
    ///
    /// "Nothing else" matters: a folder holding more frames than the render
    /// needs is a folder from a LONGER version of the project, and reusing from
    /// it would deliver frames the plan did not ask for.
    pub fn covers(&self, count: u64) -> bool {
        self.unreadable.is_empty()
            && self.present.len() as u64 == count
            && self.present.last().copied() == count.checked_sub(1)
    }
}

/// Writes a numbered PNG sequence into a directory.
pub struct PngSequenceExportWriter {
    destination: PathBuf,
    staging_directory: PathBuf,
    width: u32,
    height: u32,
    frames_written: u64,
    committed: bool,
}

impl PngSequenceExportWriter {
    /// Opens a staging directory beside `destination`.
    ///
    /// The destination must not already hold files: a sequence export that wrote
    /// into a folder holding a previous export would leave a mixture, and the
    /// extra frames would silently change what the sequence *is*.
    pub fn create(
        destination: impl AsRef<Path>,
        width: u32,
        height: u32,
    ) -> Result<Self, ExportEncodeError> {
        if width == 0 || height == 0 {
            return Err(ExportEncodeError::from_message(
                "an image sequence needs a nonzero frame size",
            ));
        }
        let destination = destination.as_ref().to_path_buf();
        // A folder may legally contain a dot — `episode-01.png` is a perfectly
        // good folder name — so the guard is "not an existing file", not "has no
        // extension". Refusing a dot made a benchmark destination called
        // `bench.png` unopenable while the CLI accepted it, which is exactly the
        // kind of two-rule disagreement the caller cannot see.
        if destination.is_file() {
            return Err(ExportEncodeError::from_message(
                "the image sequence destination is a file; choose a folder",
            ));
        }
        if destination.is_dir() {
            let mut entries = fs::read_dir(&destination).map_err(|error| {
                ExportEncodeError::from_message(format!(
                    "could not read the image sequence folder: {error}"
                ))
            })?;
            if entries.next().is_some() {
                return Err(ExportEncodeError::from_message(
                    "the image sequence folder is not empty; choose a new folder so the frames are not mixed with an older export",
                ));
            }
        }
        let parent = destination
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let name = destination
            .file_name()
            .ok_or_else(|| ExportEncodeError::from_message("the sequence folder has no name"))?;
        fs::create_dir_all(parent).map_err(|error| {
            ExportEncodeError::from_message(format!("could not create the export folder: {error}"))
        })?;
        let staging_directory = parent.join(format!(
            ".{}.or-sequence-{}",
            name.to_string_lossy(),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&staging_directory);
        fs::create_dir_all(&staging_directory).map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not create the sequence staging folder: {error}"
            ))
        })?;
        Ok(Self {
            destination,
            staging_directory,
            width,
            height,
            frames_written: 0,
            committed: false,
        })
    }

    /// How many frames this writer has produced.
    pub const fn frames_written(&self) -> u64 {
        self.frames_written
    }

    /// Writes one frame.
    ///
    /// The frame index comes from the caller rather than a counter here, so a
    /// resumable or region-limited export numbers its frames by timeline
    /// position. A sequence whose numbers restart at 1 in the middle would play
    /// in the wrong order.
    pub fn write_video_frame(
        &mut self,
        rgba: &[u8],
        width: u32,
        height: u32,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        if width != self.width || height != self.height {
            return Err(ExportEncodeError::from_message(format!(
                "frame {frame_index} is {width}x{height} but this sequence is {}x{}",
                self.width, self.height
            )));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| ExportEncodeError::from_message("the frame size overflowed"))?;
        if rgba.len() != expected {
            return Err(ExportEncodeError::from_message(format!(
                "frame {frame_index} has {} bytes but {}x{} RGBA needs {expected}",
                rgba.len(),
                width,
                height
            )));
        }
        let path = self.frame_path(frame_index);
        let file = fs::File::create(&path).map_err(|error| {
            ExportEncodeError::from_message(format!("could not create {}: {error}", path.display()))
        })?;
        let mut buffered = std::io::BufWriter::new(file);
        {
            let mut encoder = png::Encoder::new(&mut buffered, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            // The default compression is the right trade for a sequence that is
            // read once by a compositor: Fast gives up a few percent of size for
            // a large share of the frame time, and an image sequence is already
            // the largest output the product offers.
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder.write_header().map_err(|error| {
                ExportEncodeError::from_message(format!(
                    "could not start the PNG in {}: {error}",
                    path.display()
                ))
            })?;
            writer.write_image_data(rgba).map_err(|error| {
                ExportEncodeError::from_message(format!(
                    "could not write {}: {error}",
                    path.display()
                ))
            })?;
            writer.finish().map_err(|error| {
                ExportEncodeError::from_message(format!(
                    "could not finish {}: {error}",
                    path.display()
                ))
            })?;
        }
        buffered.flush().map_err(|error| {
            ExportEncodeError::from_message(format!("could not flush {}: {error}", path.display()))
        })?;
        self.frames_written = self
            .frames_written
            .checked_add(1)
            .ok_or_else(|| ExportEncodeError::from_message("the frame count overflowed"))?;
        Ok(())
    }

    /// Copies one frame from a previous sequence instead of writing a new one.
    ///
    /// The reason a partial re-render is worth having: a grade on one clip of a
    /// ten-minute project dirties 317 of 18 000 frames, and re-rendering the
    /// other 17 683 produces bytes nobody asked for. A COPY is not a re-render
    /// with a shortcut — the source file already holds exactly the pixels the
    /// previous delivery held, so copying cannot drift from it.
    ///
    /// The frame is read back through the PNG codec rather than copied as bytes,
    /// because a sequence staged here was written by a different writer version
    /// in the general case and the pixel data is what has to be identical.
    pub fn reuse_video_frame(
        &mut self,
        source: &Path,
        frame_index: u64,
    ) -> Result<(), ExportEncodeError> {
        let file = fs::read(source).map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not read the frame to reuse, {}: {error}",
                source.display()
            ))
        })?;
        let decoder = png::Decoder::new(std::io::Cursor::new(file));
        let mut reader = decoder.read_info().map_err(|error| {
            ExportEncodeError::from_message(format!(
                "{} is not a PNG this build can read: {error}",
                source.display()
            ))
        })?;
        let mut buffer = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not decode {}: {error}",
                source.display()
            ))
        })?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Err(ExportEncodeError::from_message(format!(
                "the frame to reuse at {} is not 8-bit RGBA, so it cannot be reused in a \
                 matte sequence",
                source.display()
            )));
        }
        let rgba = &buffer[..info.buffer_size()];
        self.write_video_frame(rgba, info.width, info.height, frame_index)
    }

    /// The path one frame will be written to.
    pub fn frame_path(&self, frame_index: u64) -> PathBuf {
        // Frames are numbered from one because every tool that reads a sequence
        // starts at 1; a `frame_000000.png` is a frame most of them skip.
        let number = frame_index.saturating_add(1);
        self.staging_directory
            .join(format!("{FRAME_PREFIX}{number:0FRAME_DIGITS$}.png"))
    }

    /// Moves the staging folder into place.
    ///
    /// The rename is the publication: until it happens the destination holds
    /// nothing, and afterwards it holds every frame. A failure leaves the
    /// staging folder behind for inspection rather than a destination a reader
    /// would mistake for a finished export.
    pub fn finish(mut self) -> Result<u64, ExportEncodeError> {
        if self.frames_written == 0 {
            return Err(ExportEncodeError::from_message(
                "an image sequence needs at least one frame",
            ));
        }
        if self.destination.is_dir() {
            // `create` refused a non-empty folder, so an empty one may exist and
            // has to go before the rename.
            fs::remove_dir(&self.destination).map_err(|error| {
                ExportEncodeError::from_message(format!(
                    "could not replace the empty sequence folder: {error}"
                ))
            })?;
        }
        fs::rename(&self.staging_directory, &self.destination).map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not publish the image sequence: {error}"
            ))
        })?;
        self.committed = true;
        Ok(self.frames_written)
    }

    /// Where the frames are before publication, for a caller that has to clean up.
    pub fn staging_path(&self) -> &Path {
        &self.staging_directory
    }
}

impl Drop for PngSequenceExportWriter {
    fn drop(&mut self) {
        // A writer dropped without `finish` is a cancelled or failed export. The
        // staging folder goes, so a person never finds a folder of frames that
        // looks like a finished sequence but stops halfway.
        if !self.committed {
            let _ = fs::remove_dir_all(&self.staging_directory);
        }
    }
}

#[cfg(test)]
mod sequence_destination_tests {
    use super::check_sequence_destination;
    use std::fs;
    use std::path::PathBuf;

    /// A private scratch folder, so two lanes cannot see each other's probes.
    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "or-sequence-destination-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("scratch");
        root
    }

    /// A folder that does not exist yet is exactly what a sequence wants.
    #[test]
    fn a_new_folder_is_accepted() {
        let root = scratch("new");
        check_sequence_destination(&root.join("episode-frames")).expect("a new folder is fine");
    }

    /// A file at the destination is refused, because frames cannot go in it.
    #[test]
    fn a_file_at_the_destination_is_refused() {
        let root = scratch("file");
        let destination = root.join("episode-frames");
        fs::write(&destination, b"not a folder").expect("write");
        let error = check_sequence_destination(&destination).expect_err("a file is refused");
        assert!(
            error.to_string().contains("writes a folder"),
            "the refusal must say what the destination has to be: {error}"
        );
    }

    /// An existing folder with frames in it is refused rather than mixed into.
    #[test]
    fn a_folder_holding_an_older_export_is_refused() {
        let root = scratch("occupied");
        let destination = root.join("episode-frames");
        fs::create_dir_all(&destination).expect("folder");
        fs::write(destination.join("frame_000001.png"), b"older").expect("write");
        let error = check_sequence_destination(&destination).expect_err("an occupied folder");
        assert!(
            error.to_string().contains("not empty"),
            "the refusal must say why, not only that: {error}"
        );
    }

    /// An EMPTY folder is accepted: choosing one a person already made is a
    /// normal thing to do, and refusing it would send them to make a second one
    /// beside it.
    #[test]
    fn an_empty_folder_is_accepted() {
        let root = scratch("empty");
        let destination = root.join("episode-frames");
        fs::create_dir_all(&destination).expect("folder");
        check_sequence_destination(&destination).expect("an empty folder is fine");
    }

    /// The check leaves nothing behind, so a person who opens the folder before
    /// exporting does not find a stray directory.
    #[test]
    fn the_check_cleans_up_after_itself() {
        let root = scratch("clean");
        check_sequence_destination(&root.join("episode-frames")).expect("accepted");
        let strays: Vec<_> = fs::read_dir(&root)
            .expect("read")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".or-sequence-check"))
            .collect();
        assert!(
            strays.is_empty(),
            "the probe must not survive the check: {strays:?}"
        );
    }
}
