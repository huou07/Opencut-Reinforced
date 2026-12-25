use crate::{
    MediaId, MediaItem, MediaMetadataValidationError, MediaProbeError, MediaSourceRef,
    MediaSourceUri, MediaSourceUriError, parse_media_probe_output, probe_media_file,
};
use std::{
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

/// A failure while preparing, but not yet adding, one local media source.
#[derive(Debug)]
pub enum MediaImportError {
    SourceNotFound,
    SourceUnavailable,
    Probe(MediaProbeError),
    InvalidSourceUri(MediaSourceUriError),
    InvalidMetadata(MediaMetadataValidationError),
    /// An authored 3D scene document could not be read or validated.
    InvalidScene(String),
    /// The catalogue asset id named for this import cannot be recorded: this build
    /// ships no such asset, or the entry is a recipe with no file to be the bytes of.
    ///
    /// Separate from `InvalidMetadata` because the probe succeeded — the file is
    /// fine and the *id* is wrong — and "media probe returned invalid media
    /// metadata" would send a person looking at the wrong thing.
    UnusableAsset(MediaMetadataValidationError),
    /// The file passed the import matrix, but this build has no decoder for one
    /// of its streams, so admitting it would create a clip that cannot play.
    DecoderUnavailable {
        codec: String,
    },
    /// The build carries a decoder for the stream, but decoding it failed on
    /// this machine, so admitting the file would create a clip that cannot
    /// play. The reason is kept because it is the only actionable detail.
    DecodeUnavailable {
        codec: String,
        reason: String,
    },
    /// The file is vector artwork and the rasteriser refused it. The reason is
    /// kept because it is the only actionable detail: a malformed document and
    /// one that asks for an impossible canvas fail differently.
    Vector {
        reason: String,
    },
}

impl MediaImportError {
    pub const fn code_str(&self) -> &'static str {
        match self {
            Self::SourceNotFound => "SOURCE_NOT_FOUND",
            Self::SourceUnavailable => "SOURCE_UNAVAILABLE",
            Self::Probe(error) => error.code_str(),
            Self::InvalidSourceUri(
                MediaSourceUriError::Invalid
                | MediaSourceUriError::InvalidSafDocumentUri
                | MediaSourceUriError::NotLocalFile
                | MediaSourceUriError::InvalidScene,
            ) => "INVALID_SOURCE_URI",
            Self::InvalidSourceUri(MediaSourceUriError::TooLong) => "SOURCE_URI_TOO_LONG",
            Self::InvalidMetadata(_) => "INVALID_MEDIA_METADATA",
            Self::InvalidScene(_) => "INVALID_SCENE3D",
            Self::UnusableAsset(_) => "INVALID_ASSET",
            Self::DecoderUnavailable { .. } => "UNSUPPORTED_CODEC",
            Self::DecodeUnavailable { .. } => "DECODE_UNAVAILABLE",
            Self::Vector { .. } => "VECTOR_IMPORT_FAILED",
        }
    }

    pub const fn message(&self) -> &'static str {
        match self {
            Self::SourceNotFound => "media source was not found",
            Self::SourceUnavailable => "media source could not be opened",
            Self::Probe(error) => error.message(),
            Self::InvalidSourceUri(
                MediaSourceUriError::Invalid
                | MediaSourceUriError::InvalidSafDocumentUri
                | MediaSourceUriError::NotLocalFile
                | MediaSourceUriError::InvalidScene,
            ) => "media source could not be represented as a local file URI",
            Self::InvalidSourceUri(MediaSourceUriError::TooLong) => {
                "media source URI exceeds the configured byte limit"
            }
            Self::InvalidMetadata(_) => "media probe returned invalid media metadata",
            Self::InvalidScene(_) => "the 3D scene document is invalid",
            Self::UnusableAsset(error) => error.invalid_asset_message(),
            Self::DecoderUnavailable { .. } => {
                "this build has no decoder for one of the file's media codecs"
            }
            Self::DecodeUnavailable { .. } => {
                "this machine could not decode the file's video stream"
            }
            Self::Vector { .. } => "the vector file could not be rasterised",
        }
    }

    pub fn diagnostic(&self) -> Option<&str> {
        match self {
            Self::Probe(error) => error.diagnostic(),
            Self::DecoderUnavailable { codec } => Some(codec),
            Self::DecodeUnavailable { reason, .. } => Some(reason),
            Self::Vector { reason } => Some(reason),
            Self::UnusableAsset(error) => Some(error.invalid_asset_message()),
            _ => None,
        }
    }
}

impl fmt::Display for MediaImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Probe(error) => fmt::Display::fmt(error, formatter),
            Self::DecoderUnavailable { codec } => {
                write!(formatter, "no decoder for codec {codec} in this build")
            }
            Self::DecodeUnavailable { codec, reason } => write!(
                formatter,
                "This machine cannot decode {codec} video ({reason}). \
                 Import the file as H.264 or VP9 instead."
            ),
            Self::Vector { reason } => write!(
                formatter,
                "This vector file could not be turned into a picture: {reason}. \
                 Open it in the app that made it and export a PNG instead."
            ),
            Self::InvalidScene(reason) => {
                write!(formatter, "This 3D scene could not be imported: {reason}")
            }
            _ => formatter.write_str(self.message()),
        }
    }
}

impl Error for MediaImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Probe(error) => Some(error),
            Self::InvalidSourceUri(error) => Some(error),
            Self::InvalidMetadata(error) | Self::UnusableAsset(error) => Some(error),
            Self::InvalidScene(_) => None,
            Self::SourceNotFound
            | Self::SourceUnavailable
            | Self::DecoderUnavailable { .. }
            | Self::DecodeUnavailable { .. }
            | Self::Vector { .. } => None,
        }
    }
}

/// Copies an audio-only import into the project's own `media/` folder and
/// returns the same item pointing at that copy.
///
/// Audio imported through `media add` (or any API that routes through the
/// project session) becomes project-owned bytes: the saved `.orproj` names a
/// relative `project_file`, the authoring bundle carries the audio source, and
/// moving the project to another folder restores it. Non-audio media keeps its
/// existing external-source behaviour.
pub fn store_audio_in_project(
    item: &MediaItem,
    project_dir: &Path,
) -> Result<MediaItem, MediaImportError> {
    if !item.metadata().is_audio_only() {
        return Ok(item.clone());
    }
    let source_path =
        match item.source() {
            MediaSourceRef::FileUri { .. } => item
                .source()
                .to_file_path()
                .map_err(MediaImportError::InvalidSourceUri)?,
            MediaSourceRef::ProjectFile { .. } => {
                let relative = item.source().project_relative_path().ok_or(
                    MediaImportError::InvalidSourceUri(MediaSourceUriError::Invalid),
                )?;
                if crate::media::is_valid_project_media_path(relative) {
                    return Ok(item.clone());
                }
                return Err(MediaImportError::InvalidSourceUri(
                    MediaSourceUriError::Invalid,
                ));
            }
            _ => return Ok(item.clone()),
        };
    if !source_path.exists() {
        return Err(MediaImportError::SourceNotFound);
    }
    if !source_path.is_file() {
        return Err(MediaImportError::SourceUnavailable);
    }
    if item.project_audio_relative_path(project_dir).is_some() {
        return Ok(item.clone());
    }

    let project_dir = crate::media::absolute_project_dir(project_dir);
    let media_dir = project_dir.join("media");
    fs::create_dir_all(&media_dir).map_err(|_| MediaImportError::SourceUnavailable)?;
    let (target, target_abs) = allocate_audio_target(&media_dir, item.id(), &source_path)?;
    copy_new_file(&source_path, &target)?;
    let source =
        MediaSourceRef::from_file_path(&target_abs).map_err(MediaImportError::InvalidSourceUri)?;
    item.clone()
        .with_source(source)
        .map_err(MediaImportError::InvalidMetadata)
}

fn sanitized_audio_file_name(source: &Path) -> String {
    let stem: String = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("audio")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let extension: String = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    let stem = if stem.trim_matches('_').is_empty() {
        "audio".to_owned()
    } else {
        stem
    };
    if extension.is_empty() {
        stem
    } else {
        format!("{stem}.{extension}")
    }
}

fn allocate_audio_target(
    media_dir: &Path,
    media_id: MediaId,
    source: &Path,
) -> Result<(PathBuf, PathBuf), MediaImportError> {
    let file_name = sanitized_audio_file_name(source);
    let (stem, extension) = match file_name.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_owned(), format!(".{extension}")),
        None => (file_name, String::new()),
    };
    let base = format!("{media_id}_{stem}");
    for attempt in 0..1_000u32 {
        let name = if attempt == 0 {
            format!("{base}{extension}")
        } else {
            format!("{base}-{}{extension}", attempt + 1)
        };
        let candidate = media_dir.join(&name);
        if !candidate.exists() {
            let absolute = fs::canonicalize(media_dir)
                .unwrap_or_else(|_| media_dir.to_path_buf())
                .join(&name);
            return Ok((candidate, absolute));
        }
    }
    Err(MediaImportError::SourceUnavailable)
}

fn copy_new_file(source: &Path, destination: &Path) -> Result<(), MediaImportError> {
    let mut input = fs::File::open(source).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => MediaImportError::SourceNotFound,
        _ => MediaImportError::SourceUnavailable,
    })?;
    let mut output = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(MediaImportError::SourceUnavailable);
        }
        Err(_) => return Err(MediaImportError::SourceUnavailable),
    };
    if io::copy(&mut input, &mut output).is_err() {
        let _ = fs::remove_file(destination);
        return Err(MediaImportError::SourceUnavailable);
    }
    if output.sync_all().is_err() {
        let _ = fs::remove_file(destination);
        return Err(MediaImportError::SourceUnavailable);
    }
    Ok(())
}

/// Probes and validates one local file, returning a candidate library item.
///
/// The file is canonicalized before probing so the persisted URI refers to the
/// exact native file that was inspected. This function does not mutate a
/// project; callers must submit the returned item through `media.add`.
pub fn prepare_media_import(path: &Path) -> Result<MediaItem, MediaImportError> {
    if path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("or3d"))
    {
        let text = fs::read_to_string(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => MediaImportError::SourceNotFound,
            _ => MediaImportError::SourceUnavailable,
        })?;
        return MediaItem::scene3d(MediaId::generate(), text)
            .map_err(|error| MediaImportError::InvalidScene(error.to_string()));
    }
    let canonical_path = fs::canonicalize(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => MediaImportError::SourceNotFound,
        _ => MediaImportError::SourceUnavailable,
    })?;
    let metadata = probe_media_file(&canonical_path).map_err(MediaImportError::Probe)?;
    let source_uri = MediaSourceUri::from_file_path(&canonical_path)
        .map_err(MediaImportError::InvalidSourceUri)?;
    let source = MediaSourceRef::FileUri { uri: source_uri };
    MediaItem::new(MediaId::generate(), source, metadata).map_err(MediaImportError::InvalidMetadata)
}

/// Builds a candidate import from a probe this process produced itself.
///
/// The packaged `ffprobe` helper normally owns probing. When that helper cannot
/// run, the application's linked libavformat can still inspect the file; this
/// entry point applies the same source identity, size and import-matrix rules to
/// that output, so the fallback cannot admit anything the helper would reject.
pub fn prepare_media_import_with_probe(
    path: &Path,
    probe_output: &[u8],
) -> Result<MediaItem, MediaImportError> {
    let canonical_path = fs::canonicalize(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => MediaImportError::SourceNotFound,
        _ => MediaImportError::SourceUnavailable,
    })?;
    let file_size_bytes = fs::metadata(&canonical_path)
        .map_err(|_| MediaImportError::SourceUnavailable)?
        .len();
    let metadata =
        parse_media_probe_output(probe_output, file_size_bytes).map_err(MediaImportError::Probe)?;
    let source_uri = MediaSourceUri::from_file_path(&canonical_path)
        .map_err(MediaImportError::InvalidSourceUri)?;
    MediaItem::new(
        MediaId::generate(),
        MediaSourceRef::FileUri { uri: source_uri },
        metadata,
    )
    .map_err(MediaImportError::InvalidMetadata)
}

/// Builds a candidate library item from a previously probed, already-validated
/// source reference. The caller must submit it through `media.add`.
pub fn prepare_media_import_from_probe(
    source: MediaSourceRef,
    probe_output: &[u8],
    file_size_bytes: u64,
) -> Result<MediaItem, MediaImportError> {
    let metadata = crate::parse_media_probe_output(probe_output, file_size_bytes)
        .map_err(MediaImportError::Probe)?;
    MediaItem::new(MediaId::generate(), source, metadata).map_err(MediaImportError::InvalidMetadata)
}

#[cfg(test)]
mod tests {
    use super::{MediaImportError, prepare_media_import, prepare_media_import_from_probe};
    use crate::{MediaId, MediaSourceRef};
    use std::env;

    #[test]
    fn missing_path_is_rejected_before_probing() {
        let path = env::temp_dir().join(format!("or-missing-{}.mkv", MediaId::generate()));

        let error = prepare_media_import(&path).unwrap_err();

        assert!(matches!(error, MediaImportError::SourceNotFound));
        assert_eq!(error.code_str(), "SOURCE_NOT_FOUND");
    }

    #[test]
    fn non_regular_path_is_rejected_before_spawning_ffprobe() {
        let error = prepare_media_import(&env::temp_dir()).unwrap_err();

        assert!(matches!(
            error,
            MediaImportError::Probe(ref probe) if probe.code_str() == "MEDIA_NOT_REGULAR_FILE"
        ));
    }

    #[test]
    fn an_in_process_probe_is_held_to_the_same_import_matrix() {
        let output = br#"{"format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"1.5"},"streams":[{"index":0,"codec_type":"video","codec_name":"h264","width":32,"height":24,"pix_fmt":"yuv420p","avg_frame_rate":"30/1","duration":"1.5"},{"index":1,"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2,"channel_layout":"stereo","duration":"1.5"}]}"#;
        let path = std::env::temp_dir().join(format!("or-probe-{}.mp4", MediaId::generate()));
        std::fs::write(&path, b"probe fixture").unwrap();
        let item = super::prepare_media_import_with_probe(&path, output).unwrap();
        assert_eq!(item.metadata().file_size_bytes(), 13);
        assert!(item.source().uri().starts_with("file:///"));
        std::fs::remove_file(&path).unwrap();

        let unsupported = br#"{"format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"1.5"},"streams":[{"index":0,"codec_type":"video","codec_name":"hap","width":32,"height":24}]}"#;
        let path = std::env::temp_dir().join(format!("or-probe-{}.mp4", MediaId::generate()));
        std::fs::write(&path, b"probe fixture").unwrap();
        let error = super::prepare_media_import_with_probe(&path, unsupported).unwrap_err();
        assert_eq!(error.code_str(), "UNSUPPORTED_CODEC");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_decoder_that_cannot_run_on_this_machine_is_refused_with_the_reason() {
        let error = MediaImportError::DecodeUnavailable {
            codec: "av1".to_owned(),
            reason: "FFmpeg operation failed: Function not implemented".to_owned(),
        };
        assert_eq!(error.code_str(), "DECODE_UNAVAILABLE");
        assert_eq!(
            error.message(),
            "this machine could not decode the file's video stream"
        );
        assert_eq!(
            error.diagnostic(),
            Some("FFmpeg operation failed: Function not implemented")
        );
        let rendered = error.to_string();
        // The import summary keeps the first 180 characters of a failure, so the
        // advice has to live inside that budget.
        assert!(rendered.len() < 180, "{rendered}");
        assert!(rendered.contains("cannot decode av1 video"));
        assert!(rendered.ends_with("Import the file as H.264 or VP9 instead."));
    }

    #[test]
    fn probed_saf_source_stays_a_document_uri_in_the_candidate_item() {
        let source = MediaSourceRef::android_saf_document_uri(
            "content://com.example.documents/document/video%3A42",
        )
        .unwrap();
        let output = br#"{"format":{"format_name":"matroska,webm","duration":"1.000000"},"streams":[{"index":0,"codec_type":"video","codec_name":"ffv1","width":16,"height":16,"pix_fmt":null,"avg_frame_rate":"24/1","duration":null},{"index":1,"codec_type":"audio","codec_name":"pcm_s16le","sample_rate":48000,"channels":2,"channel_layout":null,"duration":null}]}"#;

        let item = prepare_media_import_from_probe(source, output, 128).unwrap();

        assert!(matches!(
            item.source(),
            MediaSourceRef::AndroidSafDocumentUri { .. }
        ));
        assert!(item.source().to_file_path().is_err());
        assert_eq!(item.metadata().file_size_bytes(), 128);
    }
}
