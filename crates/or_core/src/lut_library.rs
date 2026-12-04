//! The tables a project's clips can name.
//!
//! A LUT belongs to the project, not to a clip: a 65-point cube is 3.3 MB of
//! text, so a hundred clip references must share one table rather than each
//! carrying a copy. The library therefore lives beside the project file as a
//! folder of `.cube` files — `<project>.or-luts/` — and a clip stores only the
//! table's name.
//!
//! Beside the project, not inside it, for two reasons. A project file is opened,
//! diffed and backed up as one text document, and megabytes of table in it would
//! make every save expensive for a grade that changes twice. And a `.cube` is a
//! format other tools read, so a person can drop one in, open it in a colour
//! tool, or replace it while the project stays as it is.
//!
//! A project that moves without its folder is a project whose grade is missing,
//! which the loader reports by name rather than by rendering an ungraded frame.

use std::path::{Path, PathBuf};

use crate::lut::{Lut, LutError};

/// The suffix the library folder carries on the project's stem.
pub const LUT_LIBRARY_SUFFIX: &str = "or-luts";

/// The largest `.cube` file this build reads.
///
/// A 65-point cube is about 3.4 MB of text; anything far beyond that is not a
/// table a person meant to apply, and reading it would spend memory on a file
/// that cannot be one.
pub const MAX_LUT_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Why a library operation failed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LutLibraryError {
    /// The name cannot be a file in the folder.
    InvalidName,
    /// No table with that name is stored.
    Missing,
    /// The file is not a `.cube` this build can apply.
    Invalid(LutError),
    /// The file is larger than this build reads.
    TooLarge,
    /// The folder could not be read or written.
    Storage,
}

impl LutLibraryError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidName => "LUT_INVALID_NAME",
            Self::Missing => "LUT_MISSING",
            Self::Invalid(_) => "LUT_INVALID",
            Self::TooLarge => "LUT_TOO_LARGE",
            Self::Storage => "LUT_STORAGE",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::InvalidName => {
                "A LUT needs a name of letters, numbers, spaces, dashes, underscores or dots, up to 60 characters, because it is stored as a file.".to_owned()
            }
            Self::Missing => {
                "That LUT is not in this project's lut folder. Copy the .cube beside the project to use it.".to_owned()
            }
            Self::Invalid(error) => error.message().to_owned(),
            Self::TooLarge => "A .cube file larger than 8 MB is not a table this build reads.".to_owned(),
            Self::Storage => "The project's lut folder could not be read or written.".to_owned(),
        }
    }
}

/// The folder one project's tables live in.
pub fn library_root(project_path: &Path) -> PathBuf {
    let stem = project_path
        .file_stem()
        .map(|stem| stem.to_os_string())
        .unwrap_or_default();
    let mut name = std::ffi::OsString::from(".");
    name.push(stem);
    name.push(format!(".{LUT_LIBRARY_SUFFIX}"));
    project_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(name)
}

/// One stored table, as a browser needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredLut {
    pub name: String,
    pub size: usize,
    pub is_3d: bool,
}

/// The tables one project owns.
#[derive(Clone, Debug)]
pub struct LutLibrary {
    root: PathBuf,
}

impl LutLibrary {
    pub fn beside_project(project_path: &Path) -> Self {
        Self {
            root: library_root(project_path),
        }
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every table in the folder, sorted by name.
    ///
    /// A file that does not parse is skipped rather than failing the listing, for
    /// the same reason a broken preset does not hide the presets beside it.
    pub fn list(&self) -> Vec<StoredLut> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut tables: Vec<StoredLut> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "cube")
            })
            .filter_map(|entry| {
                let path = entry.path();
                let size = std::fs::metadata(&path).ok()?.len();
                if size > MAX_LUT_FILE_BYTES {
                    return None;
                }
                let text = std::fs::read_to_string(&path).ok()?;
                let lut = Lut::parse_cube(&text).ok()?;
                Some(StoredLut {
                    name: path.file_stem()?.to_string_lossy().into_owned(),
                    size: lut.size(),
                    is_3d: lut.is_3d(),
                })
            })
            .collect();
        tables.sort_by_key(|table| table.name.to_lowercase());
        tables
    }

    /// Reads one table by name.
    pub fn load(&self, name: &str) -> Result<Lut, LutLibraryError> {
        validate_name(name)?;
        let path = self.path_for(name);
        let metadata = std::fs::metadata(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                LutLibraryError::Missing
            } else {
                LutLibraryError::Storage
            }
        })?;
        if metadata.len() > MAX_LUT_FILE_BYTES {
            return Err(LutLibraryError::TooLarge);
        }
        let text = std::fs::read_to_string(&path).map_err(|_| LutLibraryError::Storage)?;
        Lut::parse_cube(&text).map_err(LutLibraryError::Invalid)
    }

    /// Stores a table under a name, replacing one of the same name.
    pub fn save(&self, name: &str, lut: &Lut) -> Result<PathBuf, LutLibraryError> {
        validate_name(name)?;
        lut.validate().map_err(LutLibraryError::Invalid)?;
        std::fs::create_dir_all(&self.root).map_err(|_| LutLibraryError::Storage)?;
        let path = self.path_for(name);
        let temporary = path.with_extension("cube.tmp");
        std::fs::write(&temporary, lut.to_cube(name)).map_err(|_| LutLibraryError::Storage)?;
        std::fs::rename(&temporary, &path).map_err(|_| LutLibraryError::Storage)?;
        Ok(path)
    }

    /// Stores the text of a `.cube` file under a name.
    ///
    /// The text is parsed before it is written, so the folder can never hold a
    /// file this build would refuse to apply.
    pub fn import(&self, name: &str, text: &str) -> Result<PathBuf, LutLibraryError> {
        let lut = Lut::parse_cube(text).map_err(LutLibraryError::Invalid)?;
        self.save(name, &lut)
    }

    /// Removes a table. Returns whether one was there.
    pub fn remove(&self, name: &str) -> Result<bool, LutLibraryError> {
        validate_name(name)?;
        match std::fs::remove_file(self.path_for(name)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(LutLibraryError::Storage),
        }
    }

    fn path_for(&self, name: &str) -> PathBuf {
        self.root.join(format!("{name}.cube"))
    }
}

fn validate_name(name: &str) -> Result<(), LutLibraryError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 60 {
        return Err(LutLibraryError::InvalidName);
    }
    if !trimmed
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, ' ' | '-' | '_' | '.'))
    {
        return Err(LutLibraryError::InvalidName);
    }
    // A name that is only dots would produce `..cube` and a name starting with a
    // dot would be hidden, so both are refused rather than silently renamed.
    if trimmed.trim_matches('.').is_empty() || trimmed.starts_with('.') {
        return Err(LutLibraryError::InvalidName);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY_1D: &str = "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n";

    struct Temporary {
        library: LutLibrary,
        path: PathBuf,
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn temporary() -> Temporary {
        let path = std::env::temp_dir().join(format!("or-lut-{}", uuid::Uuid::new_v4()));
        Temporary {
            library: LutLibrary::at(&path),
            path,
        }
    }

    #[test]
    fn the_folder_sits_beside_the_project_and_is_named_after_it() {
        let root = library_root(Path::new("/tmp/shoot/project.orproj"));
        assert_eq!(root, PathBuf::from("/tmp/shoot/.project.or-luts"));
    }

    #[test]
    fn a_stored_table_is_listed_and_read_back() {
        let temporary = temporary();
        temporary
            .library
            .import("Warm Film", IDENTITY_1D)
            .expect("imported");
        let listed = temporary.library.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Warm Film");
        assert!(!listed[0].is_3d);
        assert_eq!(listed[0].size, 2);
        let lut = temporary.library.load("Warm Film").expect("loaded");
        assert_eq!(lut.size(), 2);
    }

    #[test]
    fn a_missing_table_says_so_rather_than_rendering_ungraded() {
        let temporary = temporary();
        assert_eq!(
            temporary.library.load("Nope").err(),
            Some(LutLibraryError::Missing)
        );
    }

    #[test]
    fn a_broken_file_is_never_imported_so_it_can_never_be_loaded() {
        let temporary = temporary();
        let error = temporary
            .library
            .import("Broken", "LUT_3D_SIZE 2\n0 0 0\n")
            .expect_err("refused");
        assert!(matches!(
            error,
            LutLibraryError::Invalid(LutError::CountMismatch)
        ));
        assert!(temporary.library.list().is_empty());
    }

    #[test]
    fn a_broken_file_dropped_in_by_hand_is_skipped_and_the_others_still_list() {
        let temporary = temporary();
        temporary
            .library
            .import("Good", IDENTITY_1D)
            .expect("imported");
        std::fs::create_dir_all(temporary.library.root()).unwrap();
        std::fs::write(temporary.library.root().join("Broken.cube"), "nonsense").unwrap();
        let listed = temporary.library.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Good");
    }

    #[test]
    fn a_name_that_cannot_be_a_file_is_refused_with_a_reason() {
        let temporary = temporary();
        for name in ["", "  ", "a/b", "..", ".hidden"] {
            let error = temporary.library.import(name, IDENTITY_1D).expect_err(name);
            assert_eq!(error, LutLibraryError::InvalidName, "name {name:?}");
            assert!(!error.message().is_empty());
        }
    }

    #[test]
    fn a_second_import_under_one_name_replaces_the_first() {
        let temporary = temporary();
        temporary
            .library
            .import("Look", IDENTITY_1D)
            .expect("first");
        let cube = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        temporary.library.import("Look", cube).expect("second");
        let listed = temporary.library.list();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].is_3d, "the second import is the one stored");
    }

    #[test]
    fn removing_says_whether_something_was_there() {
        let temporary = temporary();
        temporary
            .library
            .import("Gone", IDENTITY_1D)
            .expect("imported");
        assert_eq!(temporary.library.remove("Gone"), Ok(true));
        assert_eq!(temporary.library.remove("Gone"), Ok(false));
    }
}
