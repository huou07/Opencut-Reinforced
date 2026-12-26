//! Export destination validation and staged output ownership.
//!
//! Owns the private staging directory beside the final destination, its Drop
//! cleanup guard, and the preflight that turns a bad destination into an
//! actionable error before a job is queued.

use crate::encoder::{EXPORT_DESTINATION_IS_A_FOLDER, ExportEncodeError};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static STAGING_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn create_staging_directory(destination: &Path) -> Result<PathBuf, ExportEncodeError> {
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = destination.file_name().ok_or_else(|| {
        ExportEncodeError::from_message("export destination has no file name".to_owned())
    })?;
    for _ in 0..100 {
        let sequence = STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let name = format!(
            ".{}.or-export-{}-{sequence}",
            file_name.to_string_lossy(),
            std::process::id()
        );
        let directory = parent.join(name);
        match create_private_directory(&directory) {
            Ok(()) => return Ok(directory),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(ExportEncodeError::from_message(describe_staging_failure(
                    parent, &error,
                )));
            }
        }
    }
    Err(ExportEncodeError::from_message(
        "could not allocate a unique export staging directory".to_owned(),
    ))
}

pub(crate) struct StagingDirectoryGuard {
    directory: Option<PathBuf>,
}

impl StagingDirectoryGuard {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self {
            directory: Some(directory),
        }
    }

    pub(crate) fn keep(&mut self) {
        self.directory = None;
    }
}

impl Drop for StagingDirectoryGuard {
    fn drop(&mut self) {
        if let Some(directory) = self.directory.take() {
            let _ = fs::remove_dir_all(directory);
        }
    }
}

/// Names the folder that refused the write and says what the owner can do
/// about it, because the bare OS text ("Operation not permitted (os error 1)")
/// leaves someone with no way to tell a full disk from a protected folder.
///
/// A macOS app that is not sandboxed still needs consent before it writes into
/// Desktop, Documents, Downloads, an external volume or a folder another app
/// owns; an ad-hoc signed build cannot rely on an earlier grant surviving the
/// next build, so this is the error a fresh download hits first.
fn describe_staging_failure(parent: &Path, error: &std::io::Error) -> String {
    let folder = parent.display();
    if error.kind() == ErrorKind::PermissionDenied {
        // macOS holds Desktop, Documents, Downloads and external volumes back
        // until the owner allows the app, and an ad-hoc signed build can look
        // like a new app to that decision after an update. The other platforms
        // have no equivalent switch, so the advice stops at picking a folder.
        let remedy = if cfg!(target_os = "macos") {
            "Choose a folder inside your home folder, such as Movies, or allow this app to \
             write there in System Settings, then export again."
        } else {
            "Choose a folder inside your home folder, such as Videos, then export again."
        };
        return format!(
            "the system did not allow this app to write in {folder} ({error}). {remedy}"
        );
    }
    if error.kind() == ErrorKind::NotFound {
        return format!(
            "the folder {folder} does not exist any more ({error}). Choose the destination again."
        );
    }
    format!("could not write in {folder}: {error}")
}

/// Checks that an export can be written where the owner asked, before a job is
/// queued.
///
/// The writer creates its staging directory beside the destination, so the
/// question is whether that folder accepts a new directory. Asking first turns
/// a slow export that dies at its first frame into an immediate, actionable
/// answer while the dialog the owner just used is still on screen.
pub fn check_export_destination(destination: &Path) -> Result<(), ExportEncodeError> {
    if destination.is_dir() {
        return Err(ExportEncodeError::from_message(
            EXPORT_DESTINATION_IS_A_FOLDER.to_string(),
        ));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    // A file that already exists and belongs to someone else refuses the write
    // even when its folder accepts it, and that failure only shows up once the
    // encoder opens it. Opening without truncating answers the question without
    // touching the bytes.
    if destination.exists() {
        match fs::OpenOptions::new().write(true).open(destination) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                return Err(ExportEncodeError::from_message(format!(
                    "the file {} cannot be replaced ({error}). Choose a different name, or \
                     delete it first if you no longer need it.",
                    destination.display()
                )));
            }
            Err(error) => {
                return Err(ExportEncodeError::from_message(format!(
                    "the file {} cannot be written ({error}). Choose a different name.",
                    destination.display()
                )));
            }
        }
    }
    let probe = parent.join(format!(
        ".or-export-check-{}-{}",
        std::process::id(),
        STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    match create_private_directory(&probe) {
        Ok(()) => {
            let _ = fs::remove_dir(&probe);
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(ExportEncodeError::from_message(describe_staging_failure(
            parent, &error,
        ))),
    }
}

#[cfg(unix)]
fn create_private_directory(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700).create(path)
}

#[cfg(not(unix))]
fn create_private_directory(path: &Path) -> std::io::Result<()> {
    fs::create_dir(path)
}

#[cfg(all(test, unix))]
mod destination_tests {
    use super::check_export_destination;
    use crate::audio_export::WavPcmExportWriter;
    use crate::encoder::{
        EXPORT_DESTINATION_IS_A_FOLDER, ExportWriterOptions, FfmpegExportProfile,
        FfmpegExportWriter, SoftwareExportProfile,
    };
    use std::os::unix::fs::PermissionsExt;

    fn scratch(name: &str) -> std::path::PathBuf {
        let directory =
            std::env::temp_dir().join(format!("or-destination-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch");
        directory
    }

    fn deny_writes(directory: &std::path::Path) {
        let mut permissions = std::fs::metadata(directory)
            .expect("metadata")
            .permissions();
        permissions.set_mode(0o500);
        std::fs::set_permissions(directory, permissions).expect("chmod");
    }

    fn allow_writes(directory: &std::path::Path) {
        let mut permissions = std::fs::metadata(directory)
            .expect("metadata")
            .permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(directory, permissions).expect("chmod");
    }

    #[test]
    fn a_writable_folder_passes_the_preflight_and_leaves_nothing_behind() {
        let directory = scratch("writable");
        let destination = directory.join("cut.mp4");
        check_export_destination(&destination).expect("writable folder");
        let leftovers: Vec<_> = std::fs::read_dir(&directory)
            .expect("read")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        allow_writes(&directory);
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// One sentence, so two exports cannot answer the same mistake differently.
    ///
    /// A destination that is a folder is reachable through three doors: the WAV
    /// writer (`crates/or_media/src/audio_export.rs`), the container writer and
    /// `check_export_destination`, which the app calls before queueing a job so a
    /// person hears about it while the dialog is still open. The sentence lived in
    /// all three; this lane is what keeps it in one after a fourth door is added.
    #[test]
    fn a_destination_that_is_a_folder_answers_with_one_sentence() {
        let directory = scratch("is-a-folder");
        let early = check_export_destination(&directory).expect_err("a folder is not a file");
        assert_eq!(early.to_string(), EXPORT_DESTINATION_IS_A_FOLDER);
        // Both writers, because a container export and an audio-only export are
        // two different files with one answer between them.
        let container = match FfmpegExportWriter::create_with_profile(
            &directory,
            SoftwareExportProfile::WebmVp9Opus,
            64,
            48,
            30,
            1,
        ) {
            Ok(_) => panic!("a folder must not open as a container destination"),
            Err(error) => error,
        };
        assert_eq!(container.to_string(), EXPORT_DESTINATION_IS_A_FOLDER);
        let audio = match WavPcmExportWriter::create(&directory) {
            Ok(_) => panic!("a folder must not open as an audio destination"),
            Err(error) => error,
        };
        assert_eq!(
            audio.to_string(),
            EXPORT_DESTINATION_IS_A_FOLDER,
            "the early answer, the container writer and the audio writer must be one sentence"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_folder_that_refuses_writes_names_itself_and_says_what_to_do() {
        let directory = scratch("readonly");
        deny_writes(&directory);
        let error = check_export_destination(&directory.join("cut.mp4"))
            .expect_err("a read-only folder cannot stage");
        let text = error.to_string();
        assert!(text.contains(&directory.display().to_string()), "{text}");
        assert!(text.contains("did not allow this app to write"), "{text}");
        assert!(
            text.contains("Choose a folder inside your home folder"),
            "{text}"
        );
        allow_writes(&directory);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_read_only_destination_file_is_named_rather_than_swallowed() {
        let directory = scratch("readonly-file");
        let destination = directory.join("cut.mp4");
        std::fs::write(&destination, b"old export").expect("seed");
        let mut permissions = std::fs::metadata(&destination)
            .expect("metadata")
            .permissions();
        permissions.set_mode(0o400);
        std::fs::set_permissions(&destination, permissions).expect("chmod");
        let error = check_export_destination(&destination).expect_err("read-only file");
        let text = error.to_string();
        assert!(text.contains(&destination.display().to_string()), "{text}");
        assert!(text.contains("cannot be replaced"), "{text}");
        allow_writes(&directory);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_writer_reports_the_same_guidance_when_it_is_the_first_to_fail() {
        let directory = scratch("writer");
        deny_writes(&directory);
        let error = FfmpegExportWriter::create_with_options(
            directory.join("cut.mp4"),
            ExportWriterOptions {
                profile: FfmpegExportProfile::MatroskaFfv1PcmS16le,
                quality: or_core::ExportQuality::Quality,
                performance: or_core::PerformanceProfile::Automatic,
                preferred_h264_encoder: None,
                width: 320,
                height: 240,
                frame_rate_numerator: 30,
                frame_rate_denominator: 1,
                settings: or_core::ExportSettings::default(),
            },
        )
        .map(|_| ())
        .expect_err("staging must fail");
        let text = error.to_string();
        assert!(text.contains("did not allow this app to write"), "{text}");
        allow_writes(&directory);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
