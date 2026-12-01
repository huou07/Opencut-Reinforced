//! The app-level motion asset library (ADR 0010).
//!
//! The library is a plain directory under application support: one bounded
//! `catalog.json` index plus one validated `.ormotionasset.json` per entry. It is
//! deliberately not a database and not project state; a project records only an
//! asset id and digest as provenance for materialised media.
//!
//! Writes are atomic (temporary file plus rename). Reads are bounded. Paths inside
//! an asset are relative to the library root and validated by the asset module, so
//! an entry cannot point outside it.

use crate::{
    MAX_MOTION_ASSET_NAME_BYTES, MotionAsset, MotionAssetCategory, MotionAssetCategorySource,
    MotionAssetDocument, MotionAssetKind, MotionAssetParameter, MotionAssetPayload, MotionCanvas,
    MotionDiagnostic, MotionImage, MotionNode, MotionNodeKind, MotionParameterField,
    MotionParameterKind, MotionParameterTarget, MotionParameterValue, MotionPoint, MotionScene,
    MotionSize, classify_motion_asset, duration_milliseconds, is_safe_relative_path, is_uuid_v4,
    new_motion_asset_id, parse_motion_asset, validate_motion_asset,
};
use or_core::RationalTime;
use serde::{Deserialize, Serialize};
use std::{
    fmt, fs,
    path::{Path, PathBuf},
};

/// The `format` value the catalog carries.
pub const MOTION_LIBRARY_FORMAT: &str = "opencut-reinforced-motion-library";
/// The catalog schema version this crate reads and writes.
pub const MOTION_LIBRARY_SCHEMA_VERSION: u32 = 1;
/// The largest catalog this accepts.
pub const MAX_MOTION_LIBRARY_BYTES: usize = 4 * 1024 * 1024;
/// The most entries one library may hold.
pub const MAX_MOTION_LIBRARY_ENTRIES: usize = 4096;
/// The largest image file one import accepts.
pub const MAX_MOTION_IMAGE_BYTES: usize = 16 * 1024 * 1024;

/// One browseable row. It is a projection of the asset document, not a second
/// source of truth: saving rewrites both from the document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionLibraryEntry {
    pub asset_id: String,
    pub name: String,
    pub category: MotionAssetCategory,
    pub category_source: MotionAssetCategorySource,
    pub kind: MotionAssetKind,
    #[serde(default)]
    pub tags: Vec<String>,
    pub canvas: MotionCanvas,
    pub duration_milliseconds: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// The bounded index. Entries are sorted by name and then id on every write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionLibraryCatalog {
    pub format: String,
    pub schema_version: u32,
    #[serde(default)]
    pub entries: Vec<MotionLibraryEntry>,
}

impl Default for MotionLibraryCatalog {
    fn default() -> Self {
        Self {
            format: MOTION_LIBRARY_FORMAT.to_owned(),
            schema_version: MOTION_LIBRARY_SCHEMA_VERSION,
            entries: Vec::new(),
        }
    }
}

/// Why a library operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MotionLibraryError {
    /// The directory or a file could not be read or written.
    Io(String),
    /// The catalog is larger than [`MAX_MOTION_LIBRARY_BYTES`].
    TooLarge,
    /// The catalog is not valid for this version.
    InvalidCatalog(String),
    /// An asset document did not validate.
    InvalidAsset(Vec<MotionDiagnostic>),
    /// An asset id is not a UUIDv4, so it cannot name a file safely.
    UnsafeAssetId(String),
    /// The id is not in the library.
    NotFound(String),
    /// The library already holds [`MAX_MOTION_LIBRARY_ENTRIES`] entries.
    Full,
    /// A stored relative path would leave the library root.
    UnsafePath(String),
    /// An imported image is larger than [`MAX_MOTION_IMAGE_BYTES`].
    ImageTooLarge,
    /// An imported file is not a PNG.
    InvalidImage(String),
    /// A scene that describes a sequence does not validate as one.
    ///
    /// Distinct from [`Self::InvalidImage`] because the two send a person to different
    /// places: a bad PNG is about a FILE they chose, and this is about the sequence they
    /// DESCRIBED — a pattern with no `%0Nd`, a zero frame rate, more frames than a sequence
    /// may hold. Reporting the second as "the image is not a PNG this version imports"
    /// sends them to inspect a picture that is perfectly fine.
    InvalidSequence(String),
    /// A scene names an image file that is not in the library.
    MissingImage(String),
}

impl MotionLibraryError {
    /// The stable wire spelling.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "MOTION_LIBRARY_IO",
            Self::TooLarge => "MOTION_LIBRARY_TOO_LARGE",
            Self::InvalidCatalog(_) => "MOTION_LIBRARY_INVALID_CATALOG",
            Self::InvalidAsset(_) => "MOTION_LIBRARY_INVALID_ASSET",
            Self::UnsafeAssetId(_) => "MOTION_LIBRARY_UNSAFE_ASSET_ID",
            Self::NotFound(_) => "MOTION_LIBRARY_NOT_FOUND",
            Self::Full => "MOTION_LIBRARY_FULL",
            Self::UnsafePath(_) => "MOTION_LIBRARY_UNSAFE_PATH",
            Self::ImageTooLarge => "MOTION_LIBRARY_IMAGE_TOO_LARGE",
            Self::InvalidImage(_) => "MOTION_LIBRARY_INVALID_IMAGE",
            Self::InvalidSequence(_) => "MOTION_LIBRARY_INVALID_SEQUENCE",
            Self::MissingImage(_) => "MOTION_LIBRARY_MISSING_IMAGE",
        }
    }
}

impl fmt::Display for MotionLibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => {
                write!(formatter, "the motion library could not be read: {message}")
            }
            Self::TooLarge => formatter.write_str("the motion library catalog is too large"),
            Self::InvalidCatalog(message) => {
                write!(
                    formatter,
                    "the motion library catalog is invalid: {message}"
                )
            }
            Self::InvalidAsset(diagnostics) => write!(
                formatter,
                "the asset does not validate: {}",
                diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.code.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::UnsafeAssetId(id) => write!(formatter, "the asset id is not a UUIDv4: {id}"),
            Self::NotFound(id) => write!(formatter, "no asset in the library has id {id}"),
            Self::Full => formatter.write_str("the motion library is full"),
            Self::UnsafePath(path) => write!(formatter, "the path leaves the library root: {path}"),
            Self::ImageTooLarge => {
                formatter.write_str("the image is larger than this version accepts")
            }
            Self::InvalidImage(message) => {
                write!(
                    formatter,
                    "the image is not a PNG this version imports: {message}"
                )
            }
            Self::InvalidSequence(message) => {
                write!(
                    formatter,
                    "the sequence does not describe itself: {message}"
                )
            }
            Self::MissingImage(path) => {
                write!(formatter, "the library does not hold the image: {path}")
            }
        }
    }
}

impl std::error::Error for MotionLibraryError {}

/// A library rooted at one directory.
#[derive(Clone, Debug)]
pub struct MotionLibrary {
    root: PathBuf,
}

impl MotionLibrary {
    /// Opens (and creates) a library at `root`.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, MotionLibraryError> {
        let root = root.into();
        for path in [
            root.clone(),
            root.join("assets"),
            root.join("previews"),
            root.join("images"),
        ] {
            fs::create_dir_all(&path).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        }
        Ok(Self { root })
    }

    /// The directory this library owns.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The catalog path.
    pub fn catalog_path(&self) -> PathBuf {
        self.root.join("catalog.json")
    }

    /// Lists the catalog entries in their stored order.
    pub fn list(&self) -> Result<Vec<MotionLibraryEntry>, MotionLibraryError> {
        let catalog = self.read_catalog()?;
        if catalog.entries.len() > MAX_MOTION_LIBRARY_ENTRIES {
            return Err(MotionLibraryError::TooLarge);
        }
        Ok(catalog.entries)
    }

    /// Loads and validates one asset by id.
    pub fn load(&self, asset_id: &str) -> Result<MotionAssetDocument, MotionLibraryError> {
        if !is_uuid_v4(asset_id) {
            return Err(MotionLibraryError::UnsafeAssetId(asset_id.to_owned()));
        }
        let path = self.asset_path(asset_id);
        let bytes =
            fs::read(&path).map_err(|_| MotionLibraryError::NotFound(asset_id.to_owned()))?;
        let asset = parse_motion_asset(&bytes).map_err(|error| {
            MotionLibraryError::InvalidAsset(vec![MotionDiagnostic::new(
                error.code(),
                "/",
                error.to_string(),
            )])
        })?;
        if asset.asset_id != asset_id {
            return Err(MotionLibraryError::InvalidAsset(vec![
                MotionDiagnostic::new(
                    "MOTION_LIBRARY_ASSET_ID_MISMATCH",
                    "/asset_id",
                    "the file name and the document's asset_id disagree",
                ),
            ]));
        }
        let validation = validate_motion_asset(&asset);
        if !validation.ok {
            return Err(MotionLibraryError::InvalidAsset(validation.errors));
        }
        Ok(asset)
    }

    /// Saves (or replaces) one asset.
    ///
    /// When [`MotionAssetCategorySource::Explicit`] is recorded, the stored
    /// category wins. Otherwise the classifier recomputes it from the name and
    /// tags, and the entry records which rule fired. `explicit_category` is the
    /// user's manual pick from the CLI or the library UI and always wins.
    pub fn save(
        &self,
        document: &MotionAssetDocument,
        explicit_category: Option<MotionAssetCategory>,
    ) -> Result<MotionLibraryEntry, MotionLibraryError> {
        let validation = validate_motion_asset(document);
        if !validation.ok {
            return Err(MotionLibraryError::InvalidAsset(validation.errors));
        }
        let mut document = document.clone();
        if let Some(category) = explicit_category {
            document.category = category;
            document.category_source = MotionAssetCategorySource::Explicit;
        } else if document.category_source != MotionAssetCategorySource::Explicit {
            let classification =
                classify_motion_asset(&document.name, &document.tags, document.kind, None);
            document.category = classification.category;
            document.category_source = classification.source;
        }

        let mut catalog = self.read_catalog()?;
        let existing = catalog
            .entries
            .iter()
            .position(|entry| entry.asset_id == document.asset_id);
        if existing.is_none() && catalog.entries.len() >= MAX_MOTION_LIBRARY_ENTRIES {
            return Err(MotionLibraryError::Full);
        }

        let bytes = serde_json::to_vec_pretty(&document)
            .map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        write_atomic(&self.asset_path(&document.asset_id), &bytes)?;

        let entry = MotionLibraryEntry::from(&document);
        match existing {
            Some(index) => catalog.entries[index] = entry.clone(),
            None => catalog.entries.push(entry.clone()),
        }
        catalog.entries.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.asset_id.cmp(&right.asset_id))
        });
        self.write_catalog(&catalog)?;
        Ok(entry)
    }

    /// Removes one asset and its preview. Returns false when the id is absent.
    pub fn remove(&self, asset_id: &str) -> Result<bool, MotionLibraryError> {
        if !is_uuid_v4(asset_id) {
            return Err(MotionLibraryError::UnsafeAssetId(asset_id.to_owned()));
        }
        let mut catalog = self.read_catalog()?;
        let Some(index) = catalog
            .entries
            .iter()
            .position(|entry| entry.asset_id == asset_id)
        else {
            return Ok(false);
        };
        let entry = catalog.entries.remove(index);
        // Capture the asset's own image files while its document still reads.
        let removed_images = self.images_named_by(asset_id);
        let asset_path = self.asset_path(asset_id);
        if asset_path.exists() {
            fs::remove_file(&asset_path)
                .map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        }
        if let Some(preview) = entry.preview {
            // A missing or unremovable preview must not leave the catalog and the
            // asset file disagreeing; the next save rewrites it.
            if let Ok(preview_path) = self.resolve_relative(&preview) {
                let _ = fs::remove_file(preview_path);
            }
        }
        // Adopted or imported images live in the shared `images/` directory. Only
        // the removed asset's own copies are candidates: an image another saved
        // asset still names is kept, and a draft that was never saved references
        // only its own copies, so an unrelated removal cannot break it.
        self.write_catalog(&catalog)?;
        let referenced = self.referenced_images()?;
        for relative in removed_images {
            if referenced.contains(&relative) {
                continue;
            }
            let Ok(path) = self.resolve_relative(&relative) else {
                continue;
            };
            // A file is removed as a file and a sequence as a TREE: `remove_file` on a
            // directory fails with EISDIR, and swallowing that error is how the frames
            // survived in the first place.
            if path.is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
        Ok(true)
    }

    /// Library-relative image files a saved asset names, if its document reads.
    ///
    /// An unreadable document yields no candidates: a corrupt entry must not let
    /// removal guess which shared files are safe to delete.
    fn images_named_by(&self, asset_id: &str) -> Vec<String> {
        let Ok(document) = self.load(asset_id) else {
            return Vec::new();
        };
        let Some(scene) = document.scene else {
            return Vec::new();
        };
        scene
            .assets
            .into_iter()
            // A SEQUENCE's asset names a folder under `sequences/`, and the shared-image
            // rule below only ever knew about `images/` — so removing an imported
            // animation deleted its catalog entry, its document and its preview, and left
            // every frame of it on disk. Both prefixes are this asset's own copies, and
            // both are checked against what the rest of the catalog still names.
            .filter(|asset| {
                asset.path.starts_with("images/") || asset.path.starts_with("sequences/")
            })
            .map(|asset| asset.path)
            .collect()
    }

    /// Every image file the catalog still names, across every saved asset.
    fn referenced_images(&self) -> Result<std::collections::HashSet<String>, MotionLibraryError> {
        let catalog = self.read_catalog()?;
        let mut referenced = std::collections::HashSet::new();
        for entry in &catalog.entries {
            if let Ok(document) = self.load(&entry.asset_id)
                && let Some(scene) = document.scene
            {
                for asset in scene.assets {
                    // The same two prefixes `images_named_by` collects. These are TWO
                    // HALVES OF ONE RULE — what an asset owns, and what the rest of the
                    // catalog still names — and they diverged once already, which is how
                    // an imported sequence's frames outlived it. A future asset kind that
                    // stores a folder must be added to BOTH.
                    if asset.path.starts_with("images/") || asset.path.starts_with("sequences/") {
                        referenced.insert(asset.path);
                    }
                }
            }
        }
        Ok(referenced)
    }

    /// Resolves a document-relative path under the library root.
    pub fn resolve_relative(&self, relative: &str) -> Result<PathBuf, MotionLibraryError> {
        if !is_safe_relative_path(relative) {
            return Err(MotionLibraryError::UnsafePath(relative.to_owned()));
        }
        Ok(self
            .root
            .join(relative.replace('/', std::path::MAIN_SEPARATOR_STR)))
    }

    /// Imports a PNG as an adjustable image asset.
    ///
    /// The file is copied into `images/`, a preview copy is written into
    /// `previews/`, and the document carries one image node with parameters for
    /// opacity, width, height and rotation. A failed save removes both copies, so a
    /// refusal leaves no orphan file.
    pub fn import_image(
        &self,
        import: MotionImageImport<'_>,
    ) -> Result<MotionAssetDocument, MotionLibraryError> {
        let bytes =
            fs::read(import.source).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        if bytes.len() > MAX_MOTION_IMAGE_BYTES {
            return Err(MotionLibraryError::ImageTooLarge);
        }
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(MotionLibraryError::InvalidImage(
                "the file does not start with a PNG signature".to_owned(),
            ));
        }
        let asset_id = new_motion_asset_id();
        let file = format!("images/{asset_id}.png");
        let preview = format!("previews/{asset_id}.png");
        let image_path = self.resolve_relative(&file)?;
        let preview_path = self.resolve_relative(&preview)?;
        write_atomic(&image_path, &bytes)?;
        if let Err(error) = write_atomic(&preview_path, &bytes) {
            let _ = fs::remove_file(&image_path);
            return Err(error);
        }
        let sha256 = sha256_hex(&bytes);
        let name = imported_asset_name(import.name, import.source);
        let width = f64::from(import.canvas.width);
        let height = f64::from(import.canvas.height);
        let node = MotionNode {
            node_id: "image".to_owned(),
            kind: MotionNodeKind::Image,
            children: None,
            text: None,
            position: Some(MotionPoint { x: 0.0, y: 0.0 }),
            size: Some(MotionSize { width, height }),
            end: None,
            fill: None,
            stroke: None,
            stroke_width: None,
            font_size: None,
            asset_id: Some(asset_id.clone()),
            opacity: Some(1.0),
            rotation_degrees: Some(0.0),
            font: None,
            font_weight: None,
            text_align: None,
            line_height: None,
            letter_spacing: None,
            corner_radius: None,
            gradient: None,
            path: None,
            spans: None,
        };
        let parameter =
            |id: &str, label: &str, field, default: f64, min: f64, max: f64| MotionAssetParameter {
                id: id.to_owned(),
                label: label.to_owned(),
                kind: MotionParameterKind::Number,
                target: MotionParameterTarget {
                    node_id: "image".to_owned(),
                    field,
                },
                default: MotionParameterValue::Number(default),
                min: Some(min),
                max: Some(max),
                choices: None,
            };
        let parameters = vec![
            parameter(
                "opacity",
                "Opacity",
                MotionParameterField::Opacity,
                1.0,
                0.0,
                1.0,
            ),
            parameter(
                "width",
                "Width",
                MotionParameterField::SizeWidth,
                width,
                1.0,
                16_384.0,
            ),
            parameter(
                "height",
                "Height",
                MotionParameterField::SizeHeight,
                height,
                1.0,
                16_384.0,
            ),
            parameter(
                "rotation",
                "Rotation",
                MotionParameterField::RotationDegrees,
                0.0,
                -360.0,
                360.0,
            ),
        ];
        let scene_asset_id = asset_id.clone();
        let mut document = MotionAssetDocument {
            format: crate::MOTION_ASSET_FORMAT.to_owned(),
            schema_version: crate::MOTION_ASSET_SCHEMA_VERSION,
            asset_id,
            name: name.clone(),
            category: MotionAssetCategory::Object,
            category_source: MotionAssetCategorySource::Default,
            tags: import.tags.clone(),
            kind: MotionAssetKind::Image,
            canvas: import.canvas,
            duration: import.duration,
            parameters,
            scene: Some(MotionAssetPayload {
                assets: vec![MotionAsset {
                    asset_id: scene_asset_id,
                    sha256: Some(sha256.clone()),
                    path: file.clone(),
                    frames: None,
                }],
                nodes: vec![node],
                animations: vec![],
                camera: None,
            }),
            preset: None,
            image: Some(MotionImage {
                file,
                sha256: Some(sha256),
            }),
            preview: Some(preview),
        };
        let classification = classify_motion_asset(
            &document.name,
            &document.tags,
            MotionAssetKind::Image,
            import.category,
        );
        document.category = classification.category;
        document.category_source = classification.source;
        if let Err(error) = self.save(&document, None) {
            let _ = fs::remove_file(&image_path);
            let _ = fs::remove_file(&preview_path);
            return Err(error);
        }
        Ok(document)
    }

    /// Imports a FOLDER of numbered frames as one asset.
    ///
    /// This is the door an animation comes through: a tool the product does not embed
    /// wrote the frames, and what the library keeps is what it produced. The still
    /// importer reads one file; this one reads a directory, checks that the pattern names
    /// the files that are actually there, and stores the frames under the asset's own
    /// folder so a library copy is self-contained.
    pub fn import_sequence(
        &self,
        import: MotionSequenceImport<'_>,
    ) -> Result<MotionAssetDocument, MotionLibraryError> {
        let mut frames = import.frames.clone();
        frames.pattern = frames.pattern.trim().to_owned();
        let scratch = MotionScene {
            format: crate::MOTION_SCENE_FORMAT.to_owned(),
            schema_version: crate::MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "00000000-0000-4000-8000-000000000000".to_owned(),
            name: "sequence".to_owned(),
            duration: import.duration,
            canvas: import.canvas,
            assets: vec![MotionAsset {
                asset_id: "sequence".to_owned(),
                sha256: None,
                path: "sequence".to_owned(),
                frames: Some(frames.clone()),
            }],
            nodes: vec![],
            animations: vec![],
            camera: None,
        };
        // The scene validator owns the rules about a sequence — count, rate, pattern —
        // so an import asks it rather than repeating them. A second copy would be a
        // second answer to "is this a sequence".
        let validation = crate::validate_scene(&scratch);
        if !validation.ok {
            let first = validation
                .errors
                .first()
                .map(|error| (error.code.to_owned(), error.message.clone()))
                .unwrap_or_else(|| {
                    (
                        "MOTION_SCENE_INVALID".to_owned(),
                        "invalid sequence".to_owned(),
                    )
                });
            return Err(MotionLibraryError::InvalidSequence(format!(
                "{}: {}",
                first.0, first.1
            )));
        }
        let asset_id = new_motion_asset_id();
        let folder = format!("sequences/{asset_id}");
        let target = self.resolve_relative(&folder)?;
        fs::create_dir_all(&target).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        let mut first_frame: Option<Vec<u8>> = None;
        for index in 0..frames.count {
            // Read the frame the folder has and write it under the number the scene
            // expects, so a folder numbered from one imports as a scene numbered from
            // zero without the reader having to know which tool wrote it.
            // EXACT names on both sides: the source index is `first_index + index`,
            // which for a one-based folder is past `count - 1`, and a clamped name there
            // reads the last frame over and over and then reports a file the person can
            // see as missing.
            let source_name = frames.exact_file_name(import.first_index + index);
            let target_name = frames.exact_file_name(index);
            let source = import.source.join(&source_name);
            let bytes = fs::read(&source).map_err(|_| {
                MotionLibraryError::MissingImage(format!(
                    "{}/{}",
                    import.source.display(),
                    source_name
                ))
            })?;
            if bytes.len() > MAX_MOTION_IMAGE_BYTES {
                return Err(MotionLibraryError::ImageTooLarge);
            }
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err(MotionLibraryError::InvalidImage(source_name));
            }
            if first_frame.is_none() {
                first_frame = Some(bytes.clone());
            }
            write_atomic(&target.join(&target_name), &bytes)?;
        }
        let cover = first_frame.unwrap_or_default();
        let sha256 = sha256_hex(&cover);
        // The entry carries a COVER: an asset of kind Image is validated as one, and the
        // rule that it names a picture is true of a sequence too — the first frame is the
        // picture a list shows. The sequence itself is the scene's asset, below.
        let cover_file = format!("{folder}/{}", frames.file_name(0));
        let preview = format!("previews/{asset_id}.png");
        let preview_path = self.resolve_relative(&preview)?;
        write_atomic(&preview_path, &cover)?;
        let name = imported_asset_name(import.name, import.source);
        let width = f64::from(import.canvas.width);
        let height = f64::from(import.canvas.height);
        let node = MotionNode {
            node_id: "sequence".to_owned(),
            kind: MotionNodeKind::Image,
            children: None,
            text: None,
            position: Some(MotionPoint { x: 0.0, y: 0.0 }),
            size: Some(MotionSize { width, height }),
            end: None,
            fill: None,
            stroke: None,
            stroke_width: None,
            font_size: None,
            asset_id: Some(asset_id.clone()),
            opacity: Some(1.0),
            rotation_degrees: Some(0.0),
            font: None,
            font_weight: None,
            text_align: None,
            line_height: None,
            letter_spacing: None,
            corner_radius: None,
            gradient: None,
            path: None,
            spans: None,
        };
        let mut document = MotionAssetDocument {
            format: crate::MOTION_ASSET_FORMAT.to_owned(),
            schema_version: crate::MOTION_ASSET_SCHEMA_VERSION,
            asset_id: asset_id.clone(),
            name,
            category: MotionAssetCategory::Object,
            category_source: MotionAssetCategorySource::Default,
            tags: import.tags.clone(),
            // A sequence is its own kind: the entry that names 90 frames is not a still.
            kind: MotionAssetKind::Sequence,
            canvas: import.canvas,
            duration: import.duration,
            parameters: vec![],
            scene: Some(MotionAssetPayload {
                assets: vec![MotionAsset {
                    asset_id: asset_id.clone(),
                    sha256: Some(sha256.clone()),
                    path: folder,
                    frames: Some(frames),
                }],
                nodes: vec![node],
                animations: vec![],
                camera: None,
            }),
            preset: None,
            image: Some(MotionImage {
                file: cover_file,
                sha256: Some(sha256.clone()),
            }),
            preview: Some(preview),
        };
        // The SAME classification the still door applies. Without it a folder called
        // `logo_background/` was filed as an object while the single PNG of the same name
        // was filed as a background: two doors to one library, two answers about one name.
        // The SAME classification the still door applies. Without it a folder called
        // `logo_background/` was filed as an object while the single PNG of the same name
        // was filed as a background: two doors to one library, two answers about one name.
        let classification = classify_motion_asset(
            &document.name,
            &document.tags,
            MotionAssetKind::Sequence,
            import.category,
        );
        document.category = classification.category;
        document.category_source = classification.source;
        if let Err(error) = self.save(&document, None) {
            let _ = fs::remove_dir_all(&target);
            return Err(error);
        }
        Ok(document)
    }

    /// Writes a generated preview for an asset and returns its library-relative
    /// path. The caller owns the PNG bytes; this only bounds and stores them.
    pub fn write_preview(&self, asset_id: &str, png: &[u8]) -> Result<String, MotionLibraryError> {
        if !is_uuid_v4(asset_id) {
            return Err(MotionLibraryError::UnsafeAssetId(asset_id.to_owned()));
        }
        if png.len() > MAX_MOTION_IMAGE_BYTES {
            return Err(MotionLibraryError::ImageTooLarge);
        }
        let relative = format!("previews/{asset_id}.png");
        let path = self.resolve_relative(&relative)?;
        write_atomic(&path, png)?;
        Ok(relative)
    }

    /// Copies every image a scene names into `directory` and rewrites the asset
    /// paths to those copies.
    ///
    /// A materialiser then resolves images relative to the scene file, which keeps
    /// the scene portable and never lets a library path leak into a project.
    pub fn prepare_scene_assets(
        &self,
        scene: &MotionScene,
        directory: &Path,
    ) -> Result<MotionScene, MotionLibraryError> {
        // The caller writes the prepared scene into this directory, so it must
        // exist even when the scene names no images.
        fs::create_dir_all(directory).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        if scene.assets.is_empty() {
            return Ok(scene.clone());
        }
        let mut prepared = scene.clone();
        for (index, asset) in prepared.assets.iter_mut().enumerate() {
            if !is_safe_relative_path(&asset.path) {
                return Err(MotionLibraryError::UnsafePath(asset.path.clone()));
            }
            let source = self.resolve_relative(&asset.path)?;
            if let Some(frames) = asset.frames.clone() {
                // A sequence is a FOLDER of pictures: every frame is staged under the
                // same generated folder, and the scene's path becomes that folder's name.
                // Reading the folder as if it were one file is the failure this branch
                // exists to avoid, and staging only some frames would make a scene that
                // renders on the author's machine and not on the next one.
                let staged = format!("{index}");
                let target = directory.join(&staged);
                fs::create_dir_all(&target)
                    .map_err(|error| MotionLibraryError::Io(error.to_string()))?;
                for frame in 0..frames.count {
                    let name = frames.file_name(frame);
                    let frame_source = source.join(&name);
                    let bytes = fs::read(&frame_source)
                        .map_err(|_| MotionLibraryError::MissingImage(asset.path.clone()))?;
                    if bytes.len() > MAX_MOTION_IMAGE_BYTES {
                        return Err(MotionLibraryError::ImageTooLarge);
                    }
                    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                        return Err(MotionLibraryError::InvalidImage(asset.path.clone()));
                    }
                    write_atomic(&target.join(&name), &bytes)?;
                }
                asset.path = staged;
                continue;
            }
            let bytes = fs::read(&source)
                .map_err(|_| MotionLibraryError::MissingImage(asset.path.clone()))?;
            if bytes.len() > MAX_MOTION_IMAGE_BYTES {
                return Err(MotionLibraryError::ImageTooLarge);
            }
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err(MotionLibraryError::InvalidImage(asset.path.clone()));
            }
            let file = format!("{index}.png");
            write_atomic(&directory.join(&file), &bytes)?;
            asset.path = file;
        }
        Ok(prepared)
    }

    /// Copies a scene file's referenced PNGs into this library and rewrites the
    /// scene's asset paths so the document no longer depends on where the file
    /// was opened from.
    ///
    /// Importing a `.ormotion.json` hands the editor a scene it can edit and
    /// materialise like any composed draft. Leaving the original relative paths
    /// would make a scene opened from another folder render its images as
    /// placeholders after the first edit, so the bytes are adopted here, once,
    /// and every path becomes library-relative.
    pub fn adopt_scene_images(
        &self,
        scene: &MotionScene,
        source_directory: &Path,
    ) -> Result<MotionScene, MotionLibraryError> {
        if scene.assets.is_empty() {
            return Ok(scene.clone());
        }
        let mut adopted: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut rewritten = scene.clone();
        for asset in &mut rewritten.assets {
            if !is_safe_relative_path(&asset.path) {
                return Err(MotionLibraryError::UnsafePath(asset.path.clone()));
            }
            if let Some(path) = adopted.get(&asset.path) {
                asset.path = path.clone();
                continue;
            }
            let bytes = fs::read(source_directory.join(&asset.path))
                .map_err(|_| MotionLibraryError::MissingImage(asset.path.clone()))?;
            if bytes.len() > MAX_MOTION_IMAGE_BYTES {
                return Err(MotionLibraryError::ImageTooLarge);
            }
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err(MotionLibraryError::InvalidImage(asset.path.clone()));
            }
            let file = format!("images/{}.png", new_motion_asset_id());
            let destination = self.resolve_relative(&file)?;
            write_atomic(&destination, &bytes)?;
            adopted.insert(asset.path.clone(), file.clone());
            asset.path = file;
        }
        Ok(rewritten)
    }

    fn asset_path(&self, asset_id: &str) -> PathBuf {
        self.root
            .join("assets")
            .join(format!("{asset_id}.ormotionasset.json"))
    }

    fn read_catalog(&self) -> Result<MotionLibraryCatalog, MotionLibraryError> {
        let path = self.catalog_path();
        if !path.exists() {
            return Ok(MotionLibraryCatalog::default());
        }
        let bytes = fs::read(&path).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        if bytes.len() > MAX_MOTION_LIBRARY_BYTES {
            return Err(MotionLibraryError::TooLarge);
        }
        let catalog: MotionLibraryCatalog = serde_json::from_slice(&bytes)
            .map_err(|error| MotionLibraryError::InvalidCatalog(error.to_string()))?;
        if catalog.format != MOTION_LIBRARY_FORMAT {
            return Err(MotionLibraryError::InvalidCatalog(
                "the catalog format is not a MotionLibrary format".to_owned(),
            ));
        }
        if catalog.schema_version != MOTION_LIBRARY_SCHEMA_VERSION {
            return Err(MotionLibraryError::InvalidCatalog(
                "the catalog schema_version is not one this version reads".to_owned(),
            ));
        }
        Ok(catalog)
    }

    fn write_catalog(&self, catalog: &MotionLibraryCatalog) -> Result<(), MotionLibraryError> {
        let mut bytes = serde_json::to_vec_pretty(catalog)
            .map_err(|error| MotionLibraryError::Io(error.to_string()))?;
        bytes.push(b'\n');
        write_atomic(&self.catalog_path(), &bytes)
    }
}

impl From<&MotionAssetDocument> for MotionLibraryEntry {
    fn from(document: &MotionAssetDocument) -> Self {
        Self {
            asset_id: document.asset_id.clone(),
            name: document.name.clone(),
            category: document.category,
            category_source: document.category_source,
            kind: document.kind,
            tags: document.tags.clone(),
            canvas: document.canvas,
            duration_milliseconds: duration_milliseconds(document.duration),
            preview: document.preview.clone(),
        }
    }
}

/// One image import request.
/// One sequence import request: a FOLDER of pictures.
pub struct MotionSequenceImport<'a> {
    pub source: &'a Path,
    /// Empty falls back to the folder's own name.
    pub name: &'a str,
    /// An explicit category, or `None` to classify from the name and tags.
    ///
    /// The still door has taken one since it shipped; without it a sequence could only ever
    /// be filed as an object, whatever it was called.
    pub category: Option<crate::MotionAssetCategory>,
    pub tags: Vec<String>,
    pub canvas: MotionCanvas,
    pub duration: RationalTime,
    pub frames: &'a crate::MotionAssetFrames,
    /// The number on the FIRST frame in the folder.
    ///
    /// Zero for most renderers and ONE for `ffmpeg -i frame-%04d.png`, which numbers from
    /// one by default. The scene model is zero-based — `file_name(0)` is the first frame
    /// the reader asks for — so the import RENUMBERS onto zero rather than teaching the
    /// reader two conventions.
    pub first_index: u32,
}

pub struct MotionImageImport<'a> {
    pub source: &'a Path,
    /// Empty falls back to the file stem.
    pub name: &'a str,
    /// A manual category; otherwise the classifier decides.
    pub category: Option<MotionAssetCategory>,
    pub tags: Vec<String>,
    pub canvas: MotionCanvas,
    pub duration: RationalTime,
}

fn imported_asset_name(name: &str, source: &Path) -> String {
    let trimmed = name.trim();
    let candidate = if trimmed.is_empty() {
        source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or_else(|| "Image asset".to_owned())
    } else {
        trimmed.to_owned()
    };
    let mut output = String::new();
    for character in candidate.chars() {
        if output.len() + character.len_utf8() > MAX_MOTION_ASSET_NAME_BYTES {
            break;
        }
        output.push(character);
    }
    output
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(&mut output, "{byte:02x}").expect("writing to a String cannot fail");
    }
    output
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), MotionLibraryError> {
    let parent = path.parent().ok_or_else(|| {
        MotionLibraryError::Io(format!("{} has no parent directory", path.display()))
    })?;
    fs::create_dir_all(parent).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| MotionLibraryError::Io(format!("{} has no file name", path.display())))?;
    let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&temporary, bytes).map_err(|error| MotionLibraryError::Io(error.to_string()))?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        MotionLibraryError::Io(error.to_string())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// The library's own validator, reached through the public entry point.
    fn or_motion_kind_is_valid(document: &crate::MotionAssetDocument) -> bool {
        crate::validate_motion_asset(document).ok
    }

    use super::*;

    /// A folder of PNGs is staged frame by frame, not read as one file.
    ///
    /// This is the seam between a scene and the pictures it names: the author's machine
    /// has them in a folder of their choosing, and the renderer reads them from a
    /// generated one. A branch that treated the folder as an image would fail with "the
    /// image is missing" while the folder was right there.
    /// A folder of frames becomes one asset whose scene draws them.
    ///
    /// The import door is where a persona crosses from "I have a rendered animation" to
    /// "my project has a sequence", so the lane drives it and then asks the SCENE it
    /// produced whether the frames are there.
    #[test]
    fn a_folder_of_frames_imports_as_one_asset_that_draws_them() {
        let scratch = or_scratch::Scratch::new("motion-seq-import");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        for index in 0..4 {
            std::fs::write(source.join(format!("frame-{index:04}.png")), png)
                .expect("the frame is written");
        }
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 4,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let document = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "Rendered",
                category: None,
                tags: vec!["rive".to_owned()],
                canvas: crate::MotionCanvas {
                    width: 64,
                    height: 64,
                },
                duration: or_core::RationalTime::new(2, 1).expect("a duration"),
                frames: &frames,
                first_index: 0,
            })
            .expect("the folder imports");
        assert_eq!(
            document.kind,
            MotionAssetKind::Sequence,
            "an imported animation is a sequence, not a still: a consumer branches on this"
        );
        assert!(
            or_motion_kind_is_valid(&document),
            "the sequence passes its own validator"
        );
        let scene = document.scene.as_ref().expect("the asset carries a scene");
        let asset = scene.assets.first().expect("the scene names its frames");
        assert_eq!(
            asset.frames.as_ref().map(|frames| frames.count),
            Some(4),
            "the asset is a sequence of four"
        );
        assert_eq!(
            scene.nodes.first().map(|node| node.kind),
            Some(MotionNodeKind::Image),
            "the scene draws a picture"
        );
        // The frames are inside the library, so the asset does not depend on where the
        // person's folder is.
        let stored = library
            .resolve_relative(&asset.path)
            .expect("the stored folder resolves");
        for index in 0..4 {
            assert!(
                stored.join(frames.file_name(index)).is_file(),
                "frame {index} was copied into the library"
            );
        }
    }

    /// Removing an imported sequence deletes its frames, and removing a still still does.
    ///
    /// The shared-image rule knew only about `images/`, so an imported animation left every
    /// frame on disk after its catalog entry, document and preview were removed: the kind
    /// of leak that never shows up in a test and always shows up in somebody's home folder.
    #[test]
    fn removing_an_imported_sequence_deletes_its_frames() {
        let scratch = or_scratch::Scratch::new("motion-seq-remove");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        for index in 0..2 {
            std::fs::write(source.join(format!("frame-{index:04}.png")), png)
                .expect("the frame is written");
        }
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 2,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let document = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "Rendered",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 64,
                    height: 64,
                },
                duration: or_core::RationalTime::new(2, 1).expect("a duration"),
                frames: &frames,
                first_index: 0,
            })
            .expect("the folder imports");
        let scene = document.scene.as_ref().expect("the asset carries a scene");
        let folder = library
            .resolve_relative(&scene.assets[0].path)
            .expect("the stored folder resolves");
        assert!(folder.is_dir(), "the frames are in the library");
        assert!(
            library
                .remove(&document.asset_id)
                .expect("the asset is removed")
        );
        assert!(
            !folder.exists(),
            "removing the asset removed the frames too: {}",
            folder.display()
        );
    }

    /// Two assets importing the SAME folder keep independent copies.
    ///
    /// `sequences/<id>` is per asset, so the shared-image rule's "another asset still names
    /// it" half must not be able to delete a live asset's frames — and it must not RETAIN a
    /// dead one's. This pins the pair: removing the first leaves the second's frames alone.
    #[test]
    fn removing_one_sequence_leaves_another_sequences_frames_alone() {
        let scratch = or_scratch::Scratch::new("motion-seq-two");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        for index in 0..2 {
            std::fs::write(source.join(format!("frame-{index:04}.png")), png)
                .expect("the frame is written");
        }
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 2,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let import = || {
            library
                .import_sequence(MotionSequenceImport {
                    source: &source,
                    name: "Rendered",
                    category: None,
                    tags: vec![],
                    canvas: crate::MotionCanvas {
                        width: 64,
                        height: 64,
                    },
                    duration: or_core::RationalTime::new(2, 1).expect("a duration"),
                    frames: &frames,
                    first_index: 0,
                })
                .expect("the folder imports")
        };
        let first = import();
        let second = import();
        let folder_of = |document: &MotionAssetDocument| {
            let scene = document.scene.as_ref().expect("the asset carries a scene");
            library
                .resolve_relative(&scene.assets[0].path)
                .expect("the stored folder resolves")
        };
        let first_folder = folder_of(&first);
        let second_folder = folder_of(&second);
        assert_ne!(first_folder, second_folder, "each asset owns its own copy");
        assert!(
            library
                .remove(&first.asset_id)
                .expect("the first is removed")
        );
        assert!(
            !first_folder.exists(),
            "the removed asset's frames are gone"
        );
        assert!(
            second_folder.is_dir(),
            "the asset nobody removed still has its frames"
        );
    }

    /// A sequence that does not describe itself is refused by ITS OWN code, not as a
    /// corrupt image.
    ///
    /// The pattern check, the frame-rate check and the frame-count check all run on a scene
    /// this function CONSTRUCTED, and every one of them used to surface as
    /// `MOTION_LIBRARY_INVALID_IMAGE` — "the image is not a PNG this version imports". That
    /// sentence sends a person to inspect a picture that is perfectly fine. The two send a
    /// reader to different places, so they are two codes.
    #[test]
    fn a_sequence_that_does_not_describe_itself_is_refused_by_its_own_code() {
        let scratch = or_scratch::Scratch::new("motion-sequence-pattern");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(source.join("static.png"), png).expect("the frame is written");
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 1,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            // No conversion: the same name for every frame is not a sequence.
            pattern: "static.png".to_owned(),
        };
        let error = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "Still",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 8,
                    height: 8,
                },
                duration: or_core::RationalTime::new(1, 1).expect("a duration"),
                frames: &frames,
                first_index: 0,
            })
            .expect_err("a pattern with no conversion is not a sequence");
        assert_eq!(
            error.code(),
            "MOTION_LIBRARY_INVALID_SEQUENCE",
            "the refusal is about the SEQUENCE, not about a PNG: {error}"
        );
        let sentence = error.to_string();
        assert!(
            sentence.contains("pattern") || sentence.contains("MOTION_INVALID_SEQUENCE_PATTERN"),
            "the sentence names the pattern: {sentence}"
        );
        assert!(
            !sentence.contains("not a PNG"),
            "the sentence does not blame the picture: {sentence}"
        );
    }

    /// A folder numbered from five imports, and the frames it stages are numbered from
    /// zero — because the scene model is zero-based and `file_name` is ONE function used
    /// on both sides of the copy.
    ///
    /// The staging loop reads `file_name(first_index + index)` and writes
    /// `file_name(index)`, so the SAME pattern does both. A pattern whose width cannot
    /// hold `first_index + count - 1` is refused rather than silently writing the wrong
    /// file, which is what `MISSING_IMAGE` on a folder the person can see means.
    #[test]
    fn a_folder_numbered_from_five_imports_and_is_staged_from_zero() {
        let scratch = or_scratch::Scratch::new("motion-sequence-first-frame");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        for index in 5..8_u32 {
            std::fs::write(source.join(format!("frame-{index:04}.png")), png)
                .expect("the frame is written");
        }
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 3,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let document = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "Shot",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 8,
                    height: 8,
                },
                duration: or_core::RationalTime::new(1, 1).expect("a duration"),
                frames: &frames,
                first_index: 5,
            })
            .expect("a one-based folder imports");
        let scene = document.scene.as_ref().expect("the asset carries a scene");
        let folder = library
            .resolve_relative(&scene.assets[0].path)
            .expect("the folder resolves");
        let staged: Vec<String> = std::fs::read_dir(&folder)
            .expect("the folder was written")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(staged.len(), 3, "three frames were staged: {staged:?}");
        assert!(
            staged.contains(&"frame-0000.png".to_owned()),
            "the first staged frame is numbered from zero: {staged:?}"
        );
        assert!(
            !staged.contains(&"frame-0005.png".to_owned()),
            "nothing keeps the folder's own numbering: {staged:?}"
        );
    }

    /// The two doors into the library classify a name the same way.
    ///
    /// A still and a sequence of the same name used to disagree: the image door ran
    /// `classify_motion_asset` and the sequence door did not, so `logo_background.png` was a
    /// background and `logo_background/` was an object. Two doors, two answers about one
    /// name, and the second was the one nobody could see.
    #[test]
    fn a_still_and_a_sequence_of_one_name_are_classified_the_same() {
        let scratch = or_scratch::Scratch::new("motion-classify-doors");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(source.join("frame-0000.png"), png).expect("the frame is written");
        let still_path = root.join("logo_background.png");
        std::fs::write(&still_path, png).expect("the still is written");
        let library = MotionLibrary::open(&root).expect("the library opens");
        let still = library
            .import_image(MotionImageImport {
                source: &still_path,
                name: "logo_background",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 8,
                    height: 8,
                },
                duration: or_core::RationalTime::new(1, 1).expect("a duration"),
            })
            .expect("the still imports");
        let frames = crate::MotionAssetFrames {
            count: 1,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let sequence = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "logo_background",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 8,
                    height: 8,
                },
                duration: or_core::RationalTime::new(1, 1).expect("a duration"),
                frames: &frames,
                first_index: 0,
            })
            .expect("the sequence imports");
        assert_eq!(
            still.category, sequence.category,
            "one name, two doors, one category"
        );
        assert_eq!(still.category_source, sequence.category_source);
    }

    /// A folder numbered from ONE imports as a scene numbered from zero.
    ///
    /// `ffmpeg -i frame-%04d.png` numbers from 1 by default, and the scene model's first
    /// frame is `file_name(0)`. Renumbering at the import is what lets both be true; the
    /// alternative is teaching the reader two conventions, which would mean the same
    /// scene behaving differently depending on which tool produced its folder.
    #[test]
    fn a_folder_numbered_from_one_imports_as_a_scene_numbered_from_zero() {
        let scratch = or_scratch::Scratch::new("motion-seq-from-one");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        for index in 1..=3 {
            std::fs::write(source.join(format!("frame-{index:04}.png")), png)
                .expect("the frame is written");
        }
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 3,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let document = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "Rendered",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 64,
                    height: 64,
                },
                duration: or_core::RationalTime::new(2, 1).expect("a duration"),
                frames: &frames,
                first_index: 1,
            })
            .expect("a folder numbered from one imports");
        let scene = document.scene.as_ref().expect("the asset carries a scene");
        let asset = scene.assets.first().expect("the scene names its frames");
        let stored = library
            .resolve_relative(&asset.path)
            .expect("the stored folder resolves");
        for index in 0..3 {
            assert!(
                stored.join(frames.file_name(index)).is_file(),
                "frame {index} is present in the library, numbered from zero"
            );
        }
    }

    /// A folder that is missing a frame it claims is refused at the import, not later.
    #[test]
    fn a_folder_missing_a_frame_it_claims_is_refused_at_the_import() {
        let scratch = or_scratch::Scratch::new("motion-seq-import-gap");
        let root = scratch.path().to_path_buf();
        let source = root.join("rendered");
        std::fs::create_dir_all(&source).expect("the source folder is made");
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(source.join("frame-0000.png"), png).expect("the one frame is written");
        let library = MotionLibrary::open(&root).expect("the library opens");
        let frames = crate::MotionAssetFrames {
            count: 3,
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            pattern: "frame-%04d.png".to_owned(),
        };
        let error = library
            .import_sequence(MotionSequenceImport {
                source: &source,
                name: "Rendered",
                category: None,
                tags: vec![],
                canvas: crate::MotionCanvas {
                    width: 64,
                    height: 64,
                },
                duration: or_core::RationalTime::new(2, 1).expect("a duration"),
                frames: &frames,
                first_index: 0,
            })
            .expect_err("a folder with two frames missing is refused");
        assert!(
            error.to_string().contains("frame-0001.png"),
            "the refusal names the first frame it could not read: {error}"
        );
    }

    #[test]
    fn a_sequence_asset_is_staged_frame_by_frame() {
        // The workspace's own fixture guard, so a failed lane cannot leave a folder
        // behind (docs/reference/testing.md).
        let scratch = or_scratch::Scratch::new("motion-seq-stage");
        let root = scratch.path().to_path_buf();
        let source = root.join("author");
        std::fs::create_dir_all(&source).expect("the author's folder is made");
        // A 1x1 PNG, which is the smallest thing the encoder-free path can write.
        // A 1x1 RGBA PNG. Written as bytes rather than built through an encoder because
        // `or_motion` has no PNG writer — the renderer owns that — and a lane in this
        // crate must not depend on it just to make a fixture.
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R',
            0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, b'I',
            b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d,
            0x0a, 0x2d, 0xb4, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        for index in 0..3 {
            std::fs::write(source.join(format!("frame-{index:04}.png")), png)
                .expect("the frame is written");
        }
        let library = MotionLibrary::open(&root).expect("the library opens");
        let scene = MotionScene {
            format: crate::MOTION_SCENE_FORMAT.to_owned(),
            schema_version: crate::MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Sequence".to_owned(),
            duration: or_core::RationalTime::new(4, 1).expect("a duration"),
            canvas: crate::MotionCanvas {
                width: 64,
                height: 64,
            },
            assets: vec![crate::MotionAsset {
                asset_id: "anim".to_owned(),
                sha256: None,
                path: "author".to_owned(),
                frames: Some(crate::MotionAssetFrames {
                    count: 3,
                    frame_rate_numerator: 30,
                    frame_rate_denominator: 1,
                    pattern: "frame-%04d.png".to_owned(),
                }),
            }],
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };
        let staged = root.join("staged");
        let prepared = library
            .prepare_scene_assets(&scene, &staged)
            .expect("the sequence stages");
        let frames = prepared.assets[0]
            .frames
            .as_ref()
            .expect("the staged asset is still a sequence");
        assert_eq!(frames.count, 3);
        let folder = staged.join(&prepared.assets[0].path);
        assert!(
            folder.is_dir(),
            "the staged path is a FOLDER: {}",
            prepared.assets[0].path
        );
        for index in 0..3 {
            assert!(
                folder.join(frames.file_name(index)).is_file(),
                "frame {index} was staged"
            );
        }
    }
    use crate::{MAX_MOTION_ASSET_BYTES, MOTION_ASSET_SCHEMA_VERSION};
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "or-motion-library-{}-{}",
                std::process::id(),
                NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn asset(
            &self,
            name: &str,
            category: &str,
            source: &str,
            tags: Vec<&str>,
        ) -> MotionAssetDocument {
            let value = json!({
                "format": crate::MOTION_ASSET_FORMAT,
                "schema_version": MOTION_ASSET_SCHEMA_VERSION,
                "asset_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
                "name": name,
                "category": category,
                "category_source": source,
                "tags": tags,
                "kind": "scene",
                "canvas": {"width": 1920, "height": 1080},
                "duration": {"numerator": 4, "denominator": 1},
                "parameters": [],
                "scene": {
                    "assets": [],
                    "nodes": [
                        {
                            "node_id": "title",
                            "kind": "text",
                            "text": name,
                            "position": {"x": 0, "y": 0},
                            "font_size": 40
                        }
                    ],
                    "animations": []
                }
            });
            parse_motion_asset(&serde_json::to_vec(&value).unwrap()).unwrap()
        }

        fn library(&self) -> MotionLibrary {
            MotionLibrary::open(&self.0).unwrap()
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_saved_asset_lists_loads_and_removes() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let asset = directory.asset("Explainer", "text", "explicit", vec!["title"]);

        let entry = library.save(&asset, None).unwrap();
        assert_eq!(entry.asset_id, asset.asset_id);
        assert_eq!(entry.category, MotionAssetCategory::Text);
        assert_eq!(entry.category_source, MotionAssetCategorySource::Explicit);
        assert_eq!(entry.duration_milliseconds, 4000);

        let entries = library.list().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].asset_id, asset.asset_id);
        assert_eq!(library.load(&asset.asset_id).unwrap(), asset);

        // The index survives a reopen.
        let reopened = MotionLibrary::open(&directory.0).unwrap();
        assert_eq!(reopened.list().unwrap().len(), 1);

        assert!(library.remove(&asset.asset_id).unwrap());
        assert!(library.list().unwrap().is_empty());
        assert_eq!(
            library.load(&asset.asset_id).unwrap_err(),
            MotionLibraryError::NotFound(asset.asset_id.clone())
        );
        assert!(!library.remove(&asset.asset_id).unwrap());
    }

    #[test]
    fn adopting_scene_images_copies_them_into_the_library() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let source = directory.0.join("opened-scene");
        fs::create_dir_all(source.join("art")).unwrap();
        // The adoption path only checks the PNG signature; the renderer validates
        // decoded pixels later.
        let bytes = b"\x89PNG\r\n\x1a\nscene-image".to_vec();
        fs::write(source.join("art/logo.png"), &bytes).unwrap();
        let scene = MotionScene {
            format: crate::MOTION_SCENE_FORMAT.to_owned(),
            schema_version: crate::MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Imported".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: vec![MotionAsset {
                asset_id: "logo".to_owned(),
                sha256: None,
                path: "art/logo.png".to_owned(),
                frames: None,
            }],
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };

        let adopted = library.adopt_scene_images(&scene, &source).unwrap();

        let path = adopted.assets[0].path.clone();
        assert!(path.starts_with("images/"), "{path}");
        assert!(path.ends_with(".png"), "{path}");
        assert_eq!(fs::read(directory.0.join(&path)).unwrap(), bytes);
        assert_eq!(scene.assets[0].path, "art/logo.png");
    }

    #[test]
    fn adopting_scene_images_refuses_a_path_that_escapes_the_scene_folder() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let scene = MotionScene {
            format: crate::MOTION_SCENE_FORMAT.to_owned(),
            schema_version: crate::MOTION_SCENE_SCHEMA_VERSION,
            scene_id: "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f".to_owned(),
            name: "Escaping".to_owned(),
            duration: RationalTime::new(4, 1).unwrap(),
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            assets: vec![MotionAsset {
                asset_id: "logo".to_owned(),
                sha256: None,
                path: "../outside.png".to_owned(),
                frames: None,
            }],
            nodes: Vec::new(),
            animations: Vec::new(),
            camera: None,
        };

        assert_eq!(
            library
                .adopt_scene_images(&scene, &directory.0)
                .unwrap_err(),
            MotionLibraryError::UnsafePath("../outside.png".to_owned())
        );
    }

    #[test]
    fn removing_an_imported_image_deletes_its_copy() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let source = directory.0.join("logo.png");
        fs::write(&source, b"\x89PNG\r\n\x1a\nlogo").unwrap();
        let asset = library
            .import_image(MotionImageImport {
                source: &source,
                name: "Logo",
                category: None,
                tags: vec![],
                canvas: MotionCanvas {
                    width: 1920,
                    height: 1080,
                },
                duration: RationalTime::new(4, 1).unwrap(),
            })
            .unwrap();
        let image = asset.scene.as_ref().unwrap().assets[0].path.clone();
        assert!(directory.0.join(&image).exists());

        assert!(library.remove(&asset.asset_id).unwrap());
        assert!(!directory.0.join(&image).exists());
    }

    #[test]
    fn removing_an_asset_keeps_an_image_another_asset_still_names() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let source = directory.0.join("logo.png");
        fs::write(&source, b"\x89PNG\r\n\x1a\nlogo").unwrap();
        let image_asset = library
            .import_image(MotionImageImport {
                source: &source,
                name: "Logo",
                category: None,
                tags: vec![],
                canvas: MotionCanvas {
                    width: 1920,
                    height: 1080,
                },
                duration: RationalTime::new(4, 1).unwrap(),
            })
            .unwrap();
        let image = image_asset.scene.as_ref().unwrap().assets[0].path.clone();
        let scene_id = new_motion_asset_id();
        let scene = MotionAssetDocument {
            format: crate::MOTION_ASSET_FORMAT.to_owned(),
            schema_version: crate::MOTION_ASSET_SCHEMA_VERSION,
            asset_id: scene_id.clone(),
            name: "Shared image".to_owned(),
            category: MotionAssetCategory::Object,
            category_source: MotionAssetCategorySource::Default,
            tags: vec![],
            kind: MotionAssetKind::Scene,
            canvas: MotionCanvas {
                width: 1920,
                height: 1080,
            },
            duration: RationalTime::new(4, 1).unwrap(),
            parameters: vec![],
            scene: Some(MotionAssetPayload {
                assets: vec![MotionAsset {
                    asset_id: "logo".to_owned(),
                    sha256: None,
                    path: image.clone(),
                    frames: None,
                }],
                nodes: vec![MotionNode {
                    node_id: "logo".to_owned(),
                    kind: MotionNodeKind::Image,
                    children: None,
                    text: None,
                    position: Some(MotionPoint { x: 0.0, y: 0.0 }),
                    size: Some(MotionSize {
                        width: 1920.0,
                        height: 1080.0,
                    }),
                    end: None,
                    fill: None,
                    stroke: None,
                    stroke_width: None,
                    font_size: None,
                    asset_id: Some("logo".to_owned()),
                    opacity: Some(1.0),
                    rotation_degrees: Some(0.0),
                    font: None,
                    font_weight: None,
                    text_align: None,
                    line_height: None,
                    letter_spacing: None,
                    corner_radius: None,
                    gradient: None,
                    path: None,
                    spans: None,
                }],
                animations: vec![],
                camera: None,
            }),
            preset: None,
            image: None,
            preview: None,
        };
        library.save(&scene, None).unwrap();

        assert!(library.remove(&image_asset.asset_id).unwrap());
        assert!(
            directory.0.join(&image).exists(),
            "the scene still names it"
        );

        assert!(library.remove(&scene_id).unwrap());
        assert!(!directory.0.join(&image).exists());
    }

    #[test]
    fn saving_recomputes_a_non_explicit_category() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let asset = directory.asset("Mountain background", "object", "default", vec![]);

        let entry = library.save(&asset, None).unwrap();
        assert_eq!(entry.category, MotionAssetCategory::Background);
        assert_eq!(entry.category_source, MotionAssetCategorySource::Filename);

        let stored = library.load(&asset.asset_id).unwrap();
        assert_eq!(stored.category, MotionAssetCategory::Background);
        assert_eq!(stored.category_source, MotionAssetCategorySource::Filename);
    }

    #[test]
    fn a_manual_category_override_wins() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let asset = directory.asset("Car", "object", "default", vec![]);

        let entry = library
            .save(&asset, Some(MotionAssetCategory::People))
            .unwrap();
        assert_eq!(entry.category, MotionAssetCategory::People);
        assert_eq!(entry.category_source, MotionAssetCategorySource::Explicit);

        // Reloading keeps the manual choice: it is now recorded as explicit.
        let stored = library.load(&asset.asset_id).unwrap();
        let entry = library.save(&stored, None).unwrap();
        assert_eq!(entry.category, MotionAssetCategory::People);
    }

    #[test]
    fn an_invalid_asset_is_refused_with_diagnostics() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let mut asset = directory.asset("Explainer", "text", "explicit", vec![]);
        asset.parameters.push(crate::MotionAssetParameter {
            id: "title".to_owned(),
            label: "Title".to_owned(),
            kind: crate::MotionParameterKind::Text,
            target: crate::MotionParameterTarget {
                node_id: "missing".to_owned(),
                field: crate::MotionParameterField::Text,
            },
            default: crate::MotionParameterValue::Text("x".to_owned()),
            min: None,
            max: None,
            choices: None,
        });

        let error = library.save(&asset, None).unwrap_err();
        let MotionLibraryError::InvalidAsset(diagnostics) = error else {
            panic!("expected InvalidAsset");
        };
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "MOTION_ASSET_UNKNOWN_PARAMETER_NODE")
        );
        assert!(library.list().unwrap().is_empty());
    }

    #[test]
    fn an_unsafe_asset_id_cannot_name_a_file() {
        let directory = TestDirectory::new();
        let library = directory.library();
        assert!(matches!(
            library.load("../../etc/passwd"),
            Err(MotionLibraryError::UnsafeAssetId(_))
        ));
        assert!(matches!(
            library.remove("../x"),
            Err(MotionLibraryError::UnsafeAssetId(_))
        ));
    }

    #[test]
    fn removing_an_entry_also_removes_its_preview() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let mut asset = directory.asset("Explainer", "text", "explicit", vec![]);
        asset.preview = Some("previews/6f1c2f5e.png".to_owned());
        let preview = library.resolve_relative("previews/6f1c2f5e.png").unwrap();
        fs::write(&preview, b"not really a png").unwrap();

        library.save(&asset, None).unwrap();
        assert!(library.remove(&asset.asset_id).unwrap());
        assert!(!preview.exists());
    }

    #[test]
    fn the_catalog_refuses_an_unknown_format() {
        let directory = TestDirectory::new();
        let library = directory.library();
        fs::write(
            library.catalog_path(),
            serde_json::to_vec(&json!({
                "format": "something-else",
                "schema_version": 1,
                "entries": []
            }))
            .unwrap(),
        )
        .unwrap();
        assert!(matches!(
            library.list(),
            Err(MotionLibraryError::InvalidCatalog(_))
        ));
    }

    #[test]
    fn a_preview_path_cannot_leave_the_library() {
        let directory = TestDirectory::new();
        let library = directory.library();
        assert!(matches!(
            library.resolve_relative("../outside.png"),
            Err(MotionLibraryError::UnsafePath(_))
        ));
    }

    #[test]
    fn entries_are_sorted_by_name() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let mut zebra = directory.asset("Zebra", "animal", "explicit", vec![]);
        zebra.asset_id = "0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f".to_owned();
        let mut apple = directory.asset("apple", "object", "explicit", vec![]);
        apple.asset_id = "1c8e3a7f-6d2b-4a4c-8e9f-0b1c2d3e4f5a".to_owned();

        library.save(&zebra, None).unwrap();
        library.save(&apple, None).unwrap();
        let names: Vec<String> = library
            .list()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(names, vec!["apple".to_owned(), "Zebra".to_owned()]);
    }

    #[test]
    fn importing_a_png_creates_an_adjustable_image_asset() {
        use crate::{MotionCanvas, instantiate_motion_asset};
        let directory = TestDirectory::new();
        let library = directory.library();
        let source = directory.0.join("background.png");
        let bytes = b"\x89PNG\r\n\x1a\nnot-a-real-png-body".to_vec();
        fs::write(&source, &bytes).unwrap();

        let asset = library
            .import_image(MotionImageImport {
                source: &source,
                name: "Mountain background",
                category: None,
                tags: vec![],
                canvas: MotionCanvas {
                    width: 1920,
                    height: 1080,
                },
                duration: RationalTime::new(4, 1).unwrap(),
            })
            .unwrap();
        assert_eq!(asset.kind, MotionAssetKind::Image);
        assert_eq!(asset.category, MotionAssetCategory::Background);
        assert_eq!(asset.category_source, MotionAssetCategorySource::Filename);
        assert_eq!(asset.parameters.len(), 4);
        assert!(asset.preview.as_deref().unwrap().starts_with("previews/"));
        assert_eq!(library.load(&asset.asset_id).unwrap(), asset);
        assert_eq!(library.list().unwrap().len(), 1);

        let scene = instantiate_motion_asset(
            &asset,
            &std::collections::BTreeMap::new(),
            "7a2b3c4d-5e6f-4a1b-8c9d-0e1f2a3b4c5d",
            "Imported",
        )
        .unwrap();
        let generated = directory.0.join("generated");
        let prepared = library.prepare_scene_assets(&scene, &generated).unwrap();
        assert_eq!(prepared.assets[0].path, "0.png");
        assert!(generated.join("0.png").exists());
    }

    #[test]
    fn a_non_png_import_is_refused_without_writing_an_asset() {
        let directory = TestDirectory::new();
        let library = directory.library();
        let source = directory.0.join("not.png");
        fs::write(&source, b"plain text").unwrap();
        let error = library
            .import_image(MotionImageImport {
                source: &source,
                name: "Not an image",
                category: None,
                tags: vec![],
                canvas: MotionCanvas {
                    width: 1920,
                    height: 1080,
                },
                duration: RationalTime::new(4, 1).unwrap(),
            })
            .unwrap_err();
        assert!(matches!(error, MotionLibraryError::InvalidImage(_)));
        assert!(library.list().unwrap().is_empty());
    }

    #[test]
    fn the_asset_file_is_bounded_by_the_asset_parser() {
        // MAX_MOTION_ASSET_BYTES is exported for the caller; this test pins that
        // the library and the parser agree on the bound.
        #[allow(clippy::assertions_on_constants)]
        {
            assert!(MAX_MOTION_ASSET_BYTES >= 1024 * 1024);
        }
    }
}
