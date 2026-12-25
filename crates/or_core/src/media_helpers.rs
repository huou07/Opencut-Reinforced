//! Packaged-first resolution for the FFmpeg media helper executables.
//!
//! The desktop application archives and CLI packages carry their platform's
//! `ffmpeg`/`ffprobe` programs as siblings of the main application binary (see
//! the 9B1 review in `docs/reference/security-licensing.md`). Import probing and
//! disposable artifact generation resolve through this module so a packaged
//! application never depends on a system executable or a developer `PATH`.
//!
//! Resolution order is the explicit `OR_FFPROBE_PATH`/`OR_FFMPEG_PATH`
//! developer override, then the packaged sibling, then a bare program name for
//! `PATH` lookup in unpackaged development runs. This module contains no FFmpeg
//! binding: it only resolves a path that is spawned with direct process
//! arguments and no shell.

use std::{
    env, ffi,
    path::{Path, PathBuf},
};

/// Developer override for the packaged `ffprobe` program.
pub const FFPROBE_PATH_ENVIRONMENT_VARIABLE: &str = "OR_FFPROBE_PATH";
/// Developer override for the packaged `ffmpeg` program.
pub const FFMPEG_PATH_ENVIRONMENT_VARIABLE: &str = "OR_FFMPEG_PATH";

/// Directory that holds the packaged helpers: the main binary's own directory.
pub fn packaged_helper_directory() -> Option<PathBuf> {
    env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// Where a resolved helper came from, which is the difference between "this is
/// the program the product ships" and "this is whatever was on `PATH`".
///
/// A capability report that says "this build can write prores" while having
/// spawned a Homebrew `ffmpeg` describes a program the product does not ship and
/// cannot use: the export writer links its own FFmpeg at build time. The
/// provenance is therefore part of the answer, not diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HelperProvenance {
    /// The `OR_FFMPEG_PATH`/`OR_FFPROBE_PATH` developer override.
    Override,
    /// The sibling of the running binary — the program the package carries.
    Packaged,
    /// A bare name, resolved by the operating system against `PATH` because no
    /// packaged sibling exists (an unpackaged development run).
    Path,
    /// No program was asked at all: the answer came from the FFmpeg this process
    /// links. It is the only provenance that describes the build the product
    /// actually exports with, which is why it is also the only one that needs no
    /// caution beside it.
    Linked,
}

impl HelperProvenance {
    /// The word a report shows.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Override => "override",
            Self::Packaged => "packaged",
            Self::Path => "path",
            Self::Linked => "linked",
        }
    }

    /// Whether this is the program the product actually ships.
    pub const fn is_packaged(self) -> bool {
        // The linked runtime is the build the product ships, more surely than a
        // sibling program is: there is no second copy of the libraries involved.
        matches!(self, Self::Packaged | Self::Linked)
    }
}

/// Where the `ffmpeg` helper would come from, without spawning it.
pub fn ffmpeg_provenance() -> HelperProvenance {
    helper_provenance(
        env::var_os(FFMPEG_PATH_ENVIRONMENT_VARIABLE),
        packaged_helper_directory().as_deref(),
    )
}

/// The provenance rule of [`resolve_helper_executable`], separable so it can be
/// tested without a filesystem or an environment.
pub fn helper_provenance(
    environment_override: Option<ffi::OsString>,
    packaged_directory: Option<&Path>,
) -> HelperProvenance {
    if environment_override.is_some_and(|path| !path.is_empty()) {
        return HelperProvenance::Override;
    }
    if packaged_directory
        .is_some_and(|directory| directory.join(helper_file_name("ffmpeg")).is_file())
    {
        return HelperProvenance::Packaged;
    }
    HelperProvenance::Path
}

/// Resolves one helper executable without touching the environment.
///
/// `environment_override` is the already-read `OR_*_PATH` value. The packaged
/// sibling is used only when it exists, so unpackaged development runs keep
/// their `PATH` lookup instead of shadowing it with a missing file.
pub fn resolve_helper_executable(
    binary_name: &str,
    environment_override: Option<ffi::OsString>,
    packaged_directory: Option<&Path>,
) -> PathBuf {
    if let Some(path) = environment_override.filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    let file_name = helper_file_name(binary_name);
    if let Some(directory) = packaged_directory {
        let packaged = directory.join(&file_name);
        if packaged.is_file() {
            return packaged;
        }
    }
    PathBuf::from(file_name)
}

fn helper_file_name(binary_name: &str) -> String {
    if cfg!(windows) {
        format!("{binary_name}.exe")
    } else {
        binary_name.to_owned()
    }
}

/// Whether the environment names the `ffprobe` program this process must use.
///
/// An explicit override is the operator saying "inspect files with this one",
/// and it has to beat the in-process reader for the same reason it beats the
/// packaged sibling: a caller who named a program gets that program, including
/// the canned answer a test lane installs on a machine with no real media.
pub fn ffprobe_program_named_by_environment() -> bool {
    env::var_os(FFPROBE_PATH_ENVIRONMENT_VARIABLE).is_some_and(|value| !value.is_empty())
}

/// The same question for `ffmpeg`.
pub fn ffmpeg_program_named_by_environment() -> bool {
    env::var_os(FFMPEG_PATH_ENVIRONMENT_VARIABLE).is_some_and(|value| !value.is_empty())
}

/// Resolves the `ffprobe` program: override, packaged sibling, or `PATH`.
pub fn ffprobe_executable() -> PathBuf {
    resolve_helper_executable(
        "ffprobe",
        env::var_os(FFPROBE_PATH_ENVIRONMENT_VARIABLE),
        packaged_helper_directory().as_deref(),
    )
}

/// Resolves the `ffmpeg` program: override, packaged sibling, or `PATH`.
pub fn ffmpeg_executable() -> PathBuf {
    resolve_helper_executable(
        "ffmpeg",
        env::var_os(FFMPEG_PATH_ENVIRONMENT_VARIABLE),
        packaged_helper_directory().as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::{packaged_helper_directory, resolve_helper_executable};
    use std::path::PathBuf;

    fn missing_directory() -> PathBuf {
        std::env::temp_dir().join("or-no-such-helper-directory-9b1")
    }

    /// The bare program name a `PATH` lookup would use on this host: Windows
    /// appends `.exe`, so the expectation has to as well.
    fn path_lookup_name(binary_name: &str) -> PathBuf {
        PathBuf::from(super::helper_file_name(binary_name))
    }

    #[test]
    fn environment_override_wins_over_a_packaged_sibling() {
        let directory =
            std::env::temp_dir().join(format!("or-helper-override-{}", crate::MediaId::generate()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("ffprobe"), b"packaged").unwrap();
        let resolved = resolve_helper_executable(
            "ffprobe",
            Some(std::ffi::OsString::from("/developer/ffprobe")),
            Some(&directory),
        );
        assert_eq!(resolved, PathBuf::from("/developer/ffprobe"));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn packaged_sibling_wins_over_path_lookup() {
        let directory =
            std::env::temp_dir().join(format!("or-helper-packaged-{}", crate::MediaId::generate()));
        std::fs::create_dir_all(&directory).unwrap();
        let packaged = directory.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        std::fs::write(&packaged, b"packaged").unwrap();
        let resolved = resolve_helper_executable("ffmpeg", None, Some(&directory));
        assert_eq!(resolved, packaged);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn missing_packaged_sibling_falls_back_to_path_lookup() {
        let resolved = resolve_helper_executable("ffprobe", None, Some(&missing_directory()));
        assert_eq!(resolved, path_lookup_name("ffprobe"));
        let resolved = resolve_helper_executable("ffprobe", None, None);
        assert_eq!(resolved, path_lookup_name("ffprobe"));
    }

    #[test]
    fn empty_override_is_ignored() {
        let resolved = resolve_helper_executable(
            "ffmpeg",
            Some(std::ffi::OsString::from("")),
            Some(&missing_directory()),
        );
        assert_eq!(resolved, path_lookup_name("ffmpeg"));
    }

    #[test]
    fn packaged_directory_is_the_current_executable_directory() {
        let expected = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        assert_eq!(packaged_helper_directory(), Some(expected));
    }

    /// Provenance is what stops a capability report describing another program.
    ///
    /// The defect this exists for: `or export formats` answered from a Homebrew
    /// `ffmpeg` and printed `prores_ks`, `libx264`, `libsvtav1` and `tiff` as if
    /// this product could export them. The export writer links its own FFmpeg, so
    /// the table described a different program entirely — and the report said
    /// nothing about it.
    #[test]
    fn the_provenance_names_where_the_helper_came_from() {
        use super::{HelperProvenance, helper_provenance};

        assert_eq!(
            helper_provenance(Some("/custom/ffmpeg".into()), None),
            HelperProvenance::Override,
            "an explicit override is the override, whatever sits on disk"
        );
        assert_eq!(
            helper_provenance(None, None),
            HelperProvenance::Path,
            "with no packaged sibling, the operating system answers from PATH"
        );
        assert_eq!(
            helper_provenance(None, Some(&missing_directory())),
            HelperProvenance::Path,
            "a directory with no ffmpeg in it is not a packaged helper"
        );
        assert!(
            HelperProvenance::Packaged.is_packaged(),
            "only the packaged sibling is the program this product ships"
        );
        assert!(
            !HelperProvenance::Path.is_packaged(),
            "a PATH answer must never be reported as packaged"
        );
        assert!(
            !HelperProvenance::Override.is_packaged(),
            "an override is a developer's choice, not proof of packaging"
        );
    }

    /// An EMPTY override is not an override.
    ///
    /// `resolve_helper_executable` already filters an empty value; the provenance
    /// rule has to agree with it or the two answer differently about the same
    /// environment.
    #[test]
    fn an_empty_override_is_not_an_override() {
        use super::{HelperProvenance, helper_provenance};
        assert_eq!(
            helper_provenance(Some("".into()), None),
            HelperProvenance::Path
        );
    }
}
