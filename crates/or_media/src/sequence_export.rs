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
