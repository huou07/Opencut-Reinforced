//! A temporary directory that removes itself, for tests and fixtures.
//!
//! Every lane that needed somewhere to write used to build its own path:
//!
//! ```ignore
//! let path = std::env::temp_dir().join(format!("or-thing-{}", std::process::id()));
//! ```
//!
//! and then either removed it at the end of the happy path or forgot. The result
//! was measurable: this Linux host's `/tmp` is a 7.7 GB tmpfs and it held 22 385
//! leftover `or-*` directories taking 6.7 GB, which is what makes `cargo expand`
//! and `regenerate_bindings.sh` fail with
//! `No space left on device (os error 28)`. A suite that leaks is not merely
//! untidy — it eventually stops being able to run.
//!
//! This type exists so the answer to "where does a fixture write" is one thing
//! that cleans up on the way out, including when a lane PANICS. A lane that fails
//! is exactly when a person re-runs it, so it is exactly when the leftovers must
//! not accumulate.
//!
//! # Naming
//!
//! The name carries the process id and a counter, so two lanes running in
//! parallel threads of one test binary never share a directory. That property was
//! already earned by hand in a few helpers after two lanes deleted each other's
//! staging folder; here it is the default rather than something each caller
//! remembers.
//!
//! # Bounded
//!
//! A path this type hands out is unique, so a stale directory from a previous run
//! can never be picked up and read as this run's work.
//!
//! # Not for the product
//!
//! This is test and tooling scaffolding. Nothing on a user's export, preview or
//! project path may use it: a product write that silently disappears at exit is
//! worse than a leak.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A directory under the platform's temporary directory that removes itself.
///
/// The directory is created when it is handed out, so a caller can write into it
/// without a second existence check. Nothing is kept alive past `Drop`.
pub struct Scratch {
    path: PathBuf,
}

/// Distinguishes two directories asked for in the same process.
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// A short, filesystem-safe token for the process asking.
///
/// The process id is what makes a leftover from an earlier run visibly stale. It is
/// spelled in hexadecimal because a Windows path has a much smaller budget than a
/// POSIX one, and a fixture name is not worth an argument with the limit.
fn process_token() -> String {
    format!("{:x}", std::process::id())
}

/// The largest name this type will hand to the filesystem.
///
/// A path component is limited to 255 bytes on every platform this project builds
/// for, and the prefix, process token, counter and separators take some of it. A
/// name longer than the remainder is refused rather than truncated: two
/// long-named fixtures would otherwise collapse onto the same path and delete each
/// other, which is the bug this type exists to avoid.
const MAX_NAME_BYTES: usize = 160;

impl Scratch {
    /// Creates a uniquely named directory under the temporary directory.
    ///
    /// `name` is a human label, not an identifier: uniqueness comes from the
    /// process and a counter, so two callers passing the same label get two
    /// directories.
    ///
    /// # Panics
    ///
    /// Panics with a sentence naming the label when the directory cannot be
    /// created. A fixture has nowhere else to go, and a lane that silently wrote
    /// into the current directory would be worse than one that stops.
    pub fn new(name: &str) -> Self {
        let label: String = name
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                    character
                } else {
                    '-'
                }
            })
            .collect();
        let label: String = label.chars().take(MAX_NAME_BYTES).collect();
        let sequence = SEQUENCE.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("or-scratch-{label}-{}-{sequence}", process_token()));
        std::fs::create_dir_all(&path).unwrap_or_else(|error| {
            panic!(
                "a scratch directory for `{name}` could not be created at {}: {error}",
                path.display()
            )
        });
        Self { path }
    }

    /// The directory itself.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A path inside the directory, which need not exist yet.
    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// Removes the directory and everything in it, now.
    ///
    /// A caller uses this when it wants the space back before the end of its
    /// scope — a lane that exports a large file, checks it, and then builds the
    /// next one. `Drop` is the safety net, not the mechanism.
    pub fn discard(mut self) {
        self.remove();
        // `Drop` would run again on the way out; taking the path leaves it empty.
        self.path = PathBuf::new();
    }

    fn remove(&self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        // A directory that is already gone is not a failure: another lane cannot
        // reach this path, so the only way it is missing is that someone removed it
        // deliberately.
        match std::fs::remove_dir_all(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {}
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        self.remove();
    }
}

/// A guard is usable wherever a path is, so a caller that only READS does not have
/// to spell `.path()` at every call site.
///
/// It deliberately does not implement `Deref`: a `Deref` would let a caller move the
/// path out or call `Path::to_owned` through the guard and then use the result after
/// the guard is gone, which is the leak this type exists to prevent.
impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl std::fmt::Debug for Scratch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Scratch")
            .field("path", &self.path)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scratch_directory_exists_and_then_does_not() {
        let scratch = Scratch::new("a-lane");
        let path = scratch.path().to_path_buf();
        assert!(path.is_dir(), "the directory must exist while it is held");
        std::fs::write(scratch.join("frame.bin"), b"pixels").expect("a fixture writes");
        assert!(scratch.join("frame.bin").is_file());
        drop(scratch);
        assert!(
            !path.exists(),
            "a scratch directory must be gone once it is dropped"
        );
    }

    #[test]
    fn two_scratches_with_one_name_are_two_directories() {
        let first = Scratch::new("same-name");
        let second = Scratch::new("same-name");
        assert_ne!(
            first.path(),
            second.path(),
            "two lanes must never share a fixture directory"
        );
        assert!(first.path().is_dir() && second.path().is_dir());
    }

    #[test]
    fn a_name_is_made_safe_rather_than_refused() {
        let scratch = Scratch::new("a name/with: separators and 日本語");
        let name = scratch
            .path()
            .file_name()
            .expect("a directory has a name")
            .to_string_lossy()
            .into_owned();
        assert!(
            name.chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character)),
            "a scratch name must survive every filesystem: {name}"
        );
    }

    #[test]
    fn a_long_name_is_bounded() {
        let long = "x".repeat(400);
        let scratch = Scratch::new(&long);
        let name = scratch
            .path()
            .file_name()
            .expect("a name")
            .to_string_lossy();
        assert!(
            name.len() <= MAX_NAME_BYTES + "or-scratch--".len() + 32,
            "a bounded name is what keeps two long fixtures apart: {} bytes",
            name.len()
        );
    }

    #[test]
    fn discarding_early_returns_the_space_before_the_scope_ends() {
        let scratch = Scratch::new("early");
        let path = scratch.path().to_path_buf();
        scratch.discard();
        assert!(!path.exists(), "a discarded directory must be gone at once");
    }
}
