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
    parent_accepts_a_folder(destination)
}

/// Whether the folder HOLDING a sequence destination accepts a new entry.
///
/// The writer stages beside the destination, so it is the parent that has to
/// accept a new directory — the same requirement, one level up. Shared so the
/// first-write check and the refresh check cannot disagree about it.
fn parent_accepts_a_folder(destination: &Path) -> Result<(), ExportEncodeError> {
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

/// Whether a sequence could be REFRESHED at [destination] right now.
///
/// The sibling of [`check_sequence_destination`] for the one case where a
/// non-empty folder is the whole point: re-exporting a sequence over itself,
/// where every frame the plan did not change is copied from the delivery that is
/// already there instead of being rendered again.
///
/// The destination may hold frame files. It may not hold anything ELSE: a
/// refresh replaces the folder, so a `notes.txt` or a `poster.jpg` somebody put
/// beside the frames would be deleted by an action that promised to replace
/// frames. Refusing by name is the only way the owner finds out before it
/// happens.
pub fn check_sequence_refresh_destination(destination: &Path) -> Result<(), ExportEncodeError> {
    if destination.is_file() {
        return Err(ExportEncodeError::from_message(
            "an image sequence writes a folder, and that path is a file",
        ));
    }
    if destination.is_dir() {
        let entries = fs::read_dir(destination).map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not read the image sequence folder: {error}"
            ))
        })?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_frame_name(&name) {
                return Err(ExportEncodeError::from_message(format!(
                    "the image sequence folder holds {name}, which refreshing it in place would \
                     replace; choose a new folder, or move that out of the way first"
                )));
            }
        }
    }
    parent_accepts_a_folder(destination)
}

/// Whether an export is refreshing the very folder it copies frames from.
///
/// The one case where a non-empty destination is not a mistake: the previous
/// delivery IS the source, so the frames that did not change are already exactly
/// where they need to be, and every other frame is about to replace one of them.
///
/// Both sides are canonicalised when they exist, because `/a/seq` and `/a/seq/`
/// and `/a/./seq` name one folder and a string comparison would send a refresh
/// down the first-write path, where it would be refused for being non-empty.
pub fn sequence_refreshes_in_place(destination: &Path, reuse_from: Option<&Path>) -> bool {
    let Some(reuse_from) = reuse_from else {
        return false;
    };
    if destination == reuse_from {
        return true;
    }
    match (fs::canonicalize(destination), fs::canonicalize(reuse_from)) {
        (Ok(destination), Ok(reuse_from)) => destination == reuse_from,
        _ => false,
    }
}

/// Whether a name is one this module writes as a frame.
///
/// Shared by the refresh check and the reader, so "what counts as a frame" is
/// one rule: two rules would let a folder pass the check and then be inspected
/// as if those files were not there.
fn is_frame_name(name: &str) -> bool {
    if !name.starts_with(FRAME_PREFIX) || !name.ends_with(".png") {
        return false;
    }
    name.trim_start_matches(FRAME_PREFIX)
        .trim_end_matches(".png")
        .parse::<u64>()
        .is_ok_and(|number| number > 0)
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

/// Encodes one 8-bit RGBA frame to `path` as a PNG (Compression::Fast).
///
/// The same bytes `PngSequenceExportWriter::write_video_frame` writes, exposed
/// so the export's frame workers can compress and write different frames in
/// parallel instead of doing it one after another on the render thread.
pub fn write_png_frame_file(
    path: &Path,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<(), ExportEncodeError> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| ExportEncodeError::from_message("the frame size overflowed"))?;
    if rgba.len() != expected {
        return Err(ExportEncodeError::from_message(format!(
            "a frame is {}x{} RGBA ({expected} bytes) but {} bytes were given",
            width,
            height,
            rgba.len()
        )));
    }
    let file = fs::File::create(path).map_err(|error| {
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
            ExportEncodeError::from_message(format!("could not write {}: {error}", path.display()))
        })?;
        writer.finish().map_err(|error| {
            ExportEncodeError::from_message(format!("could not finish {}: {error}", path.display()))
        })?;
    }
    buffered.flush().map_err(|error| {
        ExportEncodeError::from_message(format!("could not flush {}: {error}", path.display()))
    })?;
    Ok(())
}

/// Writes a numbered PNG sequence into a directory.
pub struct PngSequenceExportWriter {
    destination: PathBuf,
    staging_directory: PathBuf,
    width: u32,
    height: u32,
    frames_written: u64,
    committed: bool,
    /// The frames it replaced, kept aside until the new ones are in place.
    previous: Option<PathBuf>,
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
            previous: None,
        })
    }

    /// Opens a writer that will REPLACE the frames already in `destination`.
    ///
    /// For re-exporting a sequence over itself: the destination is the folder the
    /// unchanged frames are copied out of, so refusing it for being non-empty
    /// would make a partial re-render impossible to deliver anywhere except a new
    /// folder, which is the opposite of a saving. What it may hold is still
    /// checked — frames only, by name — because the replacement deletes the rest.
    pub fn create_refreshing(
        destination: impl AsRef<Path>,
        width: u32,
        height: u32,
    ) -> Result<Self, ExportEncodeError> {
        let destination = destination.as_ref();
        check_sequence_refresh_destination(destination)?;
        // `create` refuses the non-empty folder this constructor exists to
        // accept, so the folder is moved aside here instead of being told to go.
        let holder = if destination.is_dir() {
            let aside = destination.with_file_name(format!(
                ".{}.or-sequence-held-{}",
                destination
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "sequence".to_owned()),
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&aside);
            fs::rename(destination, &aside).map_err(|error| {
                ExportEncodeError::from_message(format!(
                    "could not move the previous frames aside: {error}"
                ))
            })?;
            Some(aside)
        } else {
            None
        };
        let mut writer = match Self::create(destination, width, height) {
            Ok(writer) => writer,
            Err(error) => {
                // The previous delivery goes back where it was: a refused export
                // must not leave a project's frames in a hidden folder.
                if let Some(aside) = holder {
                    let _ = fs::rename(&aside, destination);
                }
                return Err(error);
            }
        };
        writer.previous = holder;
        Ok(writer)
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
        write_png_frame_file(&path, rgba, width, height)?;
        self.frames_written = self
            .frames_written
            .checked_add(1)
            .ok_or_else(|| ExportEncodeError::from_message("the frame count overflowed"))?;
        Ok(())
    }

    /// Notes frames written by workers that encode outside this writer (the
    /// parallel sequence export writes through [`write_png_frame_file`]).
    ///
    /// `finish` refuses a sequence with zero frames, so the count has to
    /// include the frames the workers wrote.
    pub fn note_frames_written(&mut self, count: u64) {
        self.frames_written = self.frames_written.saturating_add(count);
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
        // A folder rename is a publish like any other, and it meets the same
        // lock: Windows answers a destination folder open in Explorer with
        // ERROR_ACCESS_DENIED, exactly as it answers a held file. The frames
        // behind this rename are the whole render, so the publish outlasts the
        // lock instead of discarding the delivery — or_core owns the budget and
        // the verdict, so a sequence and a single-file export cannot disagree
        // about what "the destination is busy" means.
        // A directory rename IS the publish here, so a held destination folder
        // is temporary even though the same OS code for a FILE destination may
        // mean a directory that no wait can free. That is the one place the two
        // publishes differ, and it is stated here rather than inferred there.
        or_core::outlast_busy_rename(
            || fs::rename(&self.staging_directory, &self.destination),
            |error| {
                if or_core::destination_is_busy(&error) {
                    or_core::ProjectStorageError::DestinationBusy(error)
                } else {
                    or_core::ProjectStorageError::Replace(error)
                }
            },
            or_core::DESTINATION_OUTLAST,
            or_core::DESTINATION_OUTLAST_BACKOFF,
        )
        .map_err(|error| {
            ExportEncodeError::from_message(format!(
                "could not publish the image sequence: {error}"
            ))
        })?;
        self.committed = true;
        // Only now, with the new frames in place, do the old ones go: a failure
        // above leaves them held aside rather than deleted, so the delivery a
        // refresh was improving is never the price of one that failed.
        if let Some(previous) = self.previous.take() {
            let _ = fs::remove_dir_all(&previous);
        }
        Ok(self.frames_written)
    }

    /// Where the frames are before publication, for a caller that has to clean up.
    pub fn staging_path(&self) -> &Path {
        &self.staging_directory
    }

    /// Where the frames this writer replaced can be READ from.
    ///
    /// `None` unless it was opened with [`PngSequenceExportWriter::create_refreshing`].
    /// A refresh has to happen this way because the destination's old contents
    /// are exactly what got moved aside to make room: a caller copying unchanged
    /// frames and still reading them at the destination would find nothing there.
    pub fn replaced_frames(&self) -> Option<&Path> {
        self.previous.as_deref()
    }
}

impl Drop for PngSequenceExportWriter {
    fn drop(&mut self) {
        // A writer dropped without `finish` is a cancelled or failed export. The
        // staging folder goes, so a person never finds a folder of frames that
        // looks like a finished sequence but stops halfway.
        if !self.committed {
            let _ = fs::remove_dir_all(&self.staging_directory);
            if let Some(previous) = self.previous.take() {
                // A refresh that failed puts the delivery it was replacing back,
                // because the person still has the folder they came in with.
                if !self.destination.is_dir() {
                    let _ = fs::rename(&previous, &self.destination);
                } else {
                    let _ = fs::remove_dir_all(&previous);
                }
            }
        }
    }
}

#[cfg(test)]
mod sequence_destination_tests {
    use super::check_sequence_destination;
    use std::fs;

    /// A private scratch folder that removes itself, so two lanes cannot see each
    /// other's probes and neither leaves one behind.
    fn scratch(name: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(name)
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

#[cfg(test)]
mod sequence_refresh_tests {
    use super::{
        PngSequenceExportWriter, check_sequence_refresh_destination, sequence_refreshes_in_place,
    };
    use std::fs;

    /// A private scratch folder that removes itself, with the guard returned.
    ///
    /// It used to be a path under `/tmp` that was created and then never removed, so
    /// every run of these lanes left a folder per name — part of how this host's
    /// 7.7 GB `/tmp` tmpfs filled and `cargo expand` began failing with
    /// `No space left on device (os error 28)`.
    fn scratch(name: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(name)
    }

    /// A delivered sequence of `frames` frames at `destination`, one flat colour.
    fn delivery(destination: &std::path::Path, frames: u64, grey: u8) {
        let mut writer =
            PngSequenceExportWriter::create(destination, 2, 2).expect("the delivery opens");
        let pixels = vec![grey; 2 * 2 * 4];
        for index in 0..frames {
            writer
                .write_video_frame(&pixels, 2, 2, index)
                .expect("a frame");
        }
        writer.finish().expect("the delivery publishes");
    }

    /// The first byte of one frame, which is the whole colour in this fixture.
    fn first_byte(destination: &std::path::Path, frame_index: u64) -> u8 {
        let path = destination.join(format!("frame_{:06}.png", frame_index + 1));
        let file = fs::File::open(&path).expect("the frame is there");
        let decoder = png::Decoder::new(file);
        let mut reader = decoder.read_info().expect("the frame is a PNG");
        let mut buffer = vec![0_u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).expect("the frame decodes");
        buffer[..info.buffer_size()][0]
    }

    /// The one case a non-empty sequence folder is not a mistake.
    #[test]
    fn a_folder_of_frames_may_be_refreshed() {
        let root = scratch("accepted");
        let destination = root.join("episode-frames");
        delivery(&destination, 2, 10);
        check_sequence_refresh_destination(&destination)
            .expect("frames already delivered are what a refresh replaces");
    }

    /// Anything that is not a frame would be destroyed by the replacement, so the
    /// refusal names it while the owner can still move it.
    #[test]
    fn a_folder_holding_something_else_is_refused_by_name() {
        let root = scratch("stray");
        let destination = root.join("episode-frames");
        delivery(&destination, 1, 10);
        fs::write(
            destination.join("notes.txt"),
            b"the grade was chosen at 12:04",
        )
        .expect("write");
        let error = check_sequence_refresh_destination(&destination)
            .expect_err("a folder with notes in it is refused");
        assert!(
            error.to_string().contains("notes.txt"),
            "the refusal must name the entry it would destroy: {error}"
        );
    }

    /// A file where a folder belongs is refused here too, so choosing the file
    /// fails the same way whichever export path reached it.
    #[test]
    fn a_file_at_the_destination_is_still_refused() {
        let root = scratch("file");
        let destination = root.join("episode-frames");
        fs::write(&destination, b"not a folder").expect("write");
        let error = check_sequence_refresh_destination(&destination).expect_err("a file");
        assert!(
            error.to_string().contains("writes a folder"),
            "the refusal must say what the destination has to be: {error}"
        );
    }

    /// Two spellings of one folder are one folder: `/a/seq` and `/a/seq/.` must
    /// not send a refresh down the first-write path, where it is refused.
    #[test]
    fn one_folder_has_one_answer_however_it_is_spelled() {
        let root = scratch("spelling");
        let destination = root.join("episode-frames");
        delivery(&destination, 1, 10);
        let spelled = root.join(".").join("episode-frames");
        assert!(
            sequence_refreshes_in_place(&spelled, Some(&destination)),
            "the same folder written two ways is the same folder"
        );
        let elsewhere = root.join("other-frames");
        delivery(&elsewhere, 1, 10);
        assert!(
            !sequence_refreshes_in_place(&elsewhere, Some(&destination)),
            "two deliveries are not one delivery"
        );
        assert!(
            !sequence_refreshes_in_place(&destination, None),
            "nothing named means nothing is being refreshed"
        );
    }

    /// The mechanism: the previous frames are readable while the replacement is
    /// being written, and the destination holds the new ones afterwards.
    #[test]
    fn a_refresh_reads_the_old_frames_until_it_publishes_the_new_ones() {
        let root = scratch("refresh");
        let destination = root.join("episode-frames");
        delivery(&destination, 2, 10);
        let mut writer =
            PngSequenceExportWriter::create_refreshing(&destination, 2, 2).expect("a refresh");
        let previous = writer
            .replaced_frames()
            .expect("a refresh can read the frames it replaced")
            .to_path_buf();
        assert_eq!(
            first_byte(&previous, 0),
            10,
            "the frames being replaced have to stay readable for the copy"
        );
        writer
            .write_video_frame(&[200; 2 * 2 * 4], 2, 2, 0)
            .expect("a frame");
        writer
            .write_video_frame(&[200; 2 * 2 * 4], 2, 2, 1)
            .expect("a frame");
        writer.finish().expect("the refresh publishes");
        assert_eq!(
            first_byte(&destination, 0),
            200,
            "the destination holds the new delivery"
        );
        assert!(
            !previous.is_dir(),
            "the frames that were replaced are gone once the new ones are in place"
        );
    }

    /// A refresh that fails puts back what it replaced, because a person who
    /// tried to improve a delivery still has that delivery.
    #[test]
    fn a_refresh_that_never_publishes_gives_the_old_frames_back() {
        let root = scratch("abandoned");
        let destination = root.join("episode-frames");
        delivery(&destination, 1, 10);
        {
            let mut writer =
                PngSequenceExportWriter::create_refreshing(&destination, 2, 2).expect("a refresh");
            writer
                .write_video_frame(&[200; 2 * 2 * 4], 2, 2, 0)
                .expect("a frame");
            // Dropped without `finish`, which is what a cancelled export does.
        }
        assert_eq!(
            first_byte(&destination, 0),
            10,
            "the delivery the refresh was replacing must be back where it was"
        );
    }

    /// Refreshing a folder that is not there is the ordinary first write.
    #[test]
    fn refreshing_a_new_folder_writes_it() {
        let root = scratch("fresh");
        let destination = root.join("episode-frames");
        let mut writer =
            PngSequenceExportWriter::create_refreshing(&destination, 2, 2).expect("a refresh");
        assert!(
            writer.replaced_frames().is_none(),
            "nothing was there to replace"
        );
        writer
            .write_video_frame(&[200; 2 * 2 * 4], 2, 2, 0)
            .expect("a frame");
        writer.finish().expect("publishes");
        assert_eq!(first_byte(&destination, 0), 200);
    }
}
