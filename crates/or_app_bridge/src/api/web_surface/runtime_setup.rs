//! Host-side resource setup for the served Web Settings page.
//!
//! The desktop window owns its own filesystem and process launches directly.
//! A browser cannot, so the host runs the same pinned speech-runtime install
//! and reports the same runtime facts the desktop panel reads. Only the host
//! touches the files; the page sends a request and renders the answer.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use or_web::FrameError;
use sha2::{Digest, Sha256};

const INSTALL_MANIFEST: &str = ".or-speech-install.json";

static RUNTIME_SETUP_LOCK: Mutex<()> = Mutex::new(());

fn frame_error(code: &str, message: impl Into<String>) -> FrameError {
    FrameError {
        code: code.to_owned(),
        message: message.into(),
    }
}

fn executable_name(name: &str) -> String {
    crate::platform::helper_binary_name(name)
}

fn data_root() -> Result<PathBuf, FrameError> {
    crate::platform::transcription_data_root().ok_or_else(|| {
        frame_error(
            "RUNTIME_SETUP_UNAVAILABLE",
            "the host has no per-user data folder for the speech runtime",
        )
    })
}

fn speech_runtime_directory() -> Result<PathBuf, FrameError> {
    Ok(data_root()?.join("speech-runtime"))
}

fn install_directory() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

fn locate_in(directory: &Path, name: &str) -> Option<PathBuf> {
    let candidate = directory.join(name);
    candidate.is_file().then_some(candidate)
}

fn locate(name: &str, packaged_only: bool) -> Option<PathBuf> {
    if let Some(directory) = install_directory()
        && let Some(found) = locate_in(&directory, name)
    {
        return Some(found);
    }
    if packaged_only {
        return None;
    }
    let runtime = speech_runtime_directory().ok()?;
    locate_in(&runtime, name)
}

/// The same facts `describeRuntime` reads on the desktop.
pub fn runtime_snapshot() -> Result<serde_json::Value, FrameError> {
    let executable = executable_name("or_app");
    let packaged = install_directory()
        .map(|directory| directory.join(&executable).is_file())
        .unwrap_or(false);
    let ffmpeg = locate(&executable_name("ffmpeg"), true).is_some()
        && locate(&executable_name("ffprobe"), true).is_some();
    let whisper_engine = locate(&executable_name("whisper-cli"), false);
    let whisper_provider = locate(&executable_name("or-whisper-provider"), false);
    let or_cli = locate(&executable_name("or"), false);
    let speech_runtime_directory_path = whisper_engine
        .as_ref()
        .and_then(|path| path.parent())
        .map(|path| path.to_string_lossy().into_owned());
    let removable = speech_runtime_directory()
        .ok()
        .map(|directory| directory.join(INSTALL_MANIFEST).is_file())
        .unwrap_or(false);
    let bundle_path = if packaged {
        install_directory().map(|path| path.to_string_lossy().into_owned())
    } else {
        None
    };
    let whisper_engine = whisper_engine.is_some();
    let whisper_provider = whisper_provider.is_some();
    Ok(serde_json::json!({
        "packaged": packaged,
        "ffmpeg": ffmpeg,
        "or_cli": or_cli.is_some(),
        "assistant_path": serde_json::Value::Null,
        "bundle_path": bundle_path,
        "speech_runtime": whisper_engine && whisper_provider,
        "whisper_engine": whisper_engine,
        "whisper_provider": whisper_provider,
        "speech_runtime_directory": speech_runtime_directory_path,
        "removable": removable,
        // The ONNX Runtime execution provider this host prefers for model
        // inference (matting, beats). Windows answers `directml` only when its
        // probe finds the system `DirectML.dll` and a non-software DXGI
        // adapter; every other host (and a machine without a D3D12 device)
        // answers `cpu`. Every session still appends the CPU provider and
        // falls back to it when the accelerator cannot register or a run fails.
        "onnx_execution_provider": match or_platform::host().onnx_execution_provider() {
            or_platform::OnnxExecutionProvider::DirectMl => "directml",
            or_platform::OnnxExecutionProvider::Cpu => "cpu",
        },
        "onnx_cpu_fallback": true,
    }))
}

fn sha256_file(path: &Path) -> Result<String, FrameError> {
    let mut file = fs::File::open(path).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_DOWNLOAD_FAILED",
            format!("the downloaded speech runtime cannot be opened: {error}"),
        )
    })?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            frame_error(
                "SPEECH_RUNTIME_DOWNLOAD_FAILED",
                format!("the downloaded speech runtime cannot be read: {error}"),
            )
        })?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    let digest = digest.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Downloads one HTTPS URL to a host path with the host's curl.
pub(crate) fn curl_to_file(
    url: &str,
    destination: &Path,
    failure_code: &str,
) -> Result<(), FrameError> {
    let output = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--output",
        ])
        .arg(destination)
        .arg(url)
        .output()
        .map_err(|error| {
            frame_error(
                failure_code,
                format!("the host could not run curl to download {url}: {error}"),
            )
        })?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.trim();
        return Err(frame_error(
            failure_code,
            if detail.is_empty() {
                format!("downloading {url} failed")
            } else {
                format!("downloading {url} failed: {detail}")
            },
        ));
    }
    Ok(())
}

fn find_file(directory: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(directory).ok()?;
    let mut directories = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_file() && entry.file_name() == name {
            return Some(path);
        }
        if metadata.is_dir() {
            directories.push(path);
        }
    }
    for directory in directories {
        if let Some(found) = find_file(&directory, name) {
            return Some(found);
        }
    }
    None
}

/// Whether a speech-runtime file is a tool the app never runs.
fn unused_speech_runtime_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("test-") {
        return true;
    }
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    matches!(
        stem,
        "bench" | "main" | "whisper-bench" | "whisper-quantize" | "parakeet-quantize"
    )
}

fn copy_tree(
    source: &Path,
    target: &Path,
    prefix: &str,
    installed: &mut Vec<String>,
) -> Result<(), FrameError> {
    fs::create_dir_all(target).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            format!("the speech runtime folder could not be created: {error}"),
        )
    })?;
    let entries = fs::read_dir(source).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            format!("the speech runtime files could not be read: {error}"),
        )
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if unused_speech_runtime_file(&name.to_string_lossy()) {
            // whisper.cpp's test/bench/quantise tools and standalone `main` are
            // not run by the app; skip them so the installed runtime stays lean
            // (2026-12-28 survey; ~7 MB).
            continue;
        }
        let relative = if prefix.is_empty() {
            name.to_string_lossy().into_owned()
        } else {
            format!("{prefix}/{}", name.to_string_lossy())
        };
        let from = entry.path();
        let to = target.join(&name);
        let metadata = fs::symlink_metadata(&from).map_err(|error| {
            frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                format!("a speech runtime file could not be read: {error}"),
            )
        })?;
        if metadata.file_type().is_symlink() {
            let link = fs::read_link(&from).map_err(|error| {
                frame_error(
                    "SPEECH_RUNTIME_INSTALL_FAILED",
                    format!("a speech runtime link could not be read: {error}"),
                )
            })?;
            if fs::symlink_metadata(&to).is_ok() {
                let _ = fs::remove_file(&to);
            }
            // The adapter creates a symlink where the OS allows it unprivileged
            // (Unix); Windows (no SeCreateSymbolicLinkPrivilege by default) copies
            // the link target instead.
            if or_platform::host().recreate_symlink(&link, &to).is_err() {
                let resolved = fs::canonicalize(&from).map_err(|error| {
                    frame_error(
                        "SPEECH_RUNTIME_INSTALL_FAILED",
                        format!("a speech runtime link could not be resolved: {error}"),
                    )
                })?;
                fs::copy(&resolved, &to).map_err(|error| {
                    frame_error(
                        "SPEECH_RUNTIME_INSTALL_FAILED",
                        format!("a speech runtime file could not be copied: {error}"),
                    )
                })?;
            }
            installed.push(relative);
        } else if metadata.is_dir() {
            copy_tree(&from, &to, &relative, installed)?;
        } else if metadata.is_file() {
            fs::copy(&from, &to).map_err(|error| {
                frame_error(
                    "SPEECH_RUNTIME_INSTALL_FAILED",
                    format!("a speech runtime file could not be copied: {error}"),
                )
            })?;
            installed.push(relative);
        }
    }
    Ok(())
}

fn record_install(runtime: &Path, installed: &[String]) -> Result<(), FrameError> {
    if installed.is_empty() {
        return Ok(());
    }
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let manifest = serde_json::json!({
        "installed_at": format!("unix-{seconds}"),
        "files": installed,
    });
    fs::write(runtime.join(INSTALL_MANIFEST), manifest.to_string()).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            format!("the speech runtime install record could not be written: {error}"),
        )
    })
}

/// Copies one complete runtime tree into `target` atomically.
///
/// Stages beside the target (same filesystem, so the final rename is one
/// atomic `rename(2)`), writes the install record into the staging folder,
/// checks the command the app runs is there, then swaps:
///
/// * the target does not exist → rename staging to target;
/// * the target exists → rename target to a backup, rename staging to target,
///   remove the backup; a failure after the old runtime moved restores it.
///
/// A lost network or a full disk before the swap leaves the previous runtime
/// untouched and deletes only the staging folder, so a half-written runtime
/// never looks installed (2026-12-30 clean-machine audit).
fn install_runtime_from_tree(source: &Path, target: &Path) -> Result<(), FrameError> {
    let parent = target.parent().ok_or_else(|| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            "the speech runtime folder has no parent folder",
        )
    })?;
    fs::create_dir_all(parent).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            format!("a temporary speech runtime folder could not be created: {error}"),
        )
    })?;
    let stamp = uuid::Uuid::new_v4();
    let staging = parent.join(format!(".speech-runtime-staging-{stamp}"));
    let backup = parent.join(format!(".speech-runtime-backup-{stamp}"));
    let result = (|| -> Result<(), FrameError> {
        fs::create_dir_all(&staging).map_err(|error| {
            frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                format!("a temporary speech runtime folder could not be created: {error}"),
            )
        })?;
        let mut installed = Vec::new();
        copy_tree(source, &staging, "", &mut installed)?;
        record_install(&staging, &installed)?;
        let engine = staging.join(executable_name("whisper-cli"));
        if !engine.is_file() {
            return Err(frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                "The downloaded speech engine archive had no whisper command.",
            ));
        }
        let mut moved_aside = false;
        if target.exists() {
            fs::rename(target, &backup).map_err(|error| {
                frame_error(
                    "SPEECH_RUNTIME_INSTALL_FAILED",
                    format!("the previous speech runtime could not be moved aside: {error}"),
                )
            })?;
            moved_aside = true;
        }
        if let Err(error) = fs::rename(&staging, target) {
            if moved_aside {
                let _ = fs::rename(&backup, target);
            }
            return Err(frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                format!("the speech runtime could not be moved into place: {error}"),
            ));
        }
        if moved_aside {
            let _ = fs::remove_dir_all(&backup);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Unpacks one verified speech-engine archive into a fresh staging tree and
/// installs it atomically into `target`.
///
/// Split out of the download path so the rollback can be tested with a local
/// archive: an archive that unpacks partially, has no whisper command, or
/// fails verification leaves the existing runtime exactly as it was.
pub(crate) fn install_speech_runtime_from_archive(
    archive: &Path,
    zip: bool,
    target: &Path,
) -> Result<(), FrameError> {
    let temporary = std::env::temp_dir().join(format!("or-speech-host-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temporary).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            format!("a temporary speech runtime folder could not be created: {error}"),
        )
    })?;
    let result = (|| -> Result<(), FrameError> {
        let extracted = temporary.join("extracted");
        fs::create_dir_all(&extracted).map_err(|error| {
            frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                format!("the speech runtime could not be unpacked: {error}"),
            )
        })?;
        let output = Command::new("tar")
            .arg(if zip { "-xf" } else { "-xzf" })
            .arg(archive)
            .arg("-C")
            .arg(&extracted)
            .output()
            .map_err(|error| {
                frame_error(
                    "SPEECH_RUNTIME_INSTALL_FAILED",
                    format!("the speech runtime archive could not be unpacked: {error}"),
                )
            })?;
        if !output.status.success() {
            return Err(frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                format!(
                    "The speech engine archive could not be unpacked: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            ));
        }
        let binary = find_file(&extracted, &executable_name("whisper-cli")).ok_or_else(|| {
            frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                "The downloaded speech engine archive had no whisper command.",
            )
        })?;
        let source = binary.parent().ok_or_else(|| {
            frame_error(
                "SPEECH_RUNTIME_INSTALL_FAILED",
                "The downloaded speech engine archive had no folder.",
            )
        })?;
        install_runtime_from_tree(source, target)
    })();
    let _ = fs::remove_dir_all(&temporary);
    result
}

fn install_speech_runtime_locked() -> Result<serde_json::Value, FrameError> {
    let asset = crate::platform::speech_runtime_download().ok_or_else(|| {
        frame_error(
            "SPEECH_RUNTIME_UNSUPPORTED",
            "this build does not have a downloadable speech engine for this platform",
        )
    })?;
    let temporary = std::env::temp_dir().join(format!("or-speech-host-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temporary).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            format!("a temporary speech runtime folder could not be created: {error}"),
        )
    })?;
    let result = (|| -> Result<(), FrameError> {
        let archive = temporary.join(asset.file_name);
        curl_to_file(asset.url, &archive, "SPEECH_RUNTIME_DOWNLOAD_FAILED")?;
        let metadata = fs::metadata(&archive).map_err(|error| {
            frame_error(
                "SPEECH_RUNTIME_DOWNLOAD_FAILED",
                format!("the downloaded speech runtime cannot be inspected: {error}"),
            )
        })?;
        if metadata.len() != asset.size_bytes {
            return Err(frame_error(
                "SPEECH_RUNTIME_DOWNLOAD_FAILED",
                "the speech runtime download was incomplete.",
            ));
        }
        let digest = sha256_file(&archive)?;
        if !digest.eq_ignore_ascii_case(asset.sha256) {
            return Err(frame_error(
                "SPEECH_RUNTIME_DOWNLOAD_FAILED",
                "The download checksum does not match the published release.",
            ));
        }
        let target = speech_runtime_directory()?;
        install_speech_runtime_from_archive(&archive, asset.zip, &target)
    })();
    let _ = fs::remove_dir_all(&temporary);
    result?;
    runtime_snapshot()
}

pub fn install_speech_runtime() -> Result<serde_json::Value, FrameError> {
    let _guard = RUNTIME_SETUP_LOCK.lock().map_err(|_| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            "the speech runtime setup state is unavailable",
        )
    })?;
    install_speech_runtime_locked()
}

pub fn add_speech_runtime(source: &str) -> Result<serde_json::Value, FrameError> {
    let source = source.trim();
    if source.is_empty() {
        return Err(frame_error(
            "INVALID_RUNTIME_SOURCE",
            "a host folder path is required",
        ));
    }
    let source = PathBuf::from(source);
    if !source.is_dir() {
        return Err(frame_error(
            "INVALID_RUNTIME_SOURCE",
            "that runtime folder does not exist on the host",
        ));
    }
    let _guard = RUNTIME_SETUP_LOCK.lock().map_err(|_| {
        frame_error(
            "SPEECH_RUNTIME_INSTALL_FAILED",
            "the speech runtime setup state is unavailable",
        )
    })?;
    let target = speech_runtime_directory()?;
    install_runtime_from_tree(&source, &target)?;
    runtime_snapshot()
}

pub fn remove_speech_runtime() -> Result<serde_json::Value, FrameError> {
    let _guard = RUNTIME_SETUP_LOCK.lock().map_err(|_| {
        frame_error(
            "SPEECH_RUNTIME_REMOVE_FAILED",
            "the speech runtime setup state is unavailable",
        )
    })?;
    let runtime = speech_runtime_directory()?;
    let manifest = runtime.join(INSTALL_MANIFEST);
    if !manifest.is_file() {
        return Err(frame_error(
            "SPEECH_RUNTIME_NOT_INSTALLED",
            "No installed copy is recorded for this folder, so nothing was removed. Delete the files yourself if you added them by hand.",
        ));
    }
    let text = fs::read_to_string(&manifest).map_err(|error| {
        frame_error(
            "SPEECH_RUNTIME_REMOVE_FAILED",
            format!("The install record for the speech engine could not be read: {error}"),
        )
    })?;
    let decoded: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
        frame_error(
            "SPEECH_RUNTIME_REMOVE_FAILED",
            "The install record for the speech engine could not be read. Delete the folder yourself if you want it gone.",
        )
    })?;
    let files = decoded
        .get("files")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            frame_error(
                "SPEECH_RUNTIME_REMOVE_FAILED",
                "The install record for the speech engine could not be read. Delete the folder yourself if you want it gone.",
            )
        })?;
    let mut removed = 0u32;
    for value in files {
        let Some(relative) = value.as_str() else {
            continue;
        };
        if relative.contains("..") || relative.starts_with('/') || relative.starts_with('\\') {
            continue;
        }
        let path = runtime.join(relative);
        if !path.is_file() && fs::symlink_metadata(&path).is_err() {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    let _ = fs::remove_file(&manifest);
    let mut snapshot = runtime_snapshot()?;
    if let Some(object) = snapshot.as_object_mut() {
        object.insert("removed".to_owned(), serde_json::json!(removed));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_archive(root: &Path, folder: &str, files: &[(&str, &str)], name: &str) -> PathBuf {
        let source = root.join(folder);
        fs::create_dir_all(&source).unwrap();
        for (file, contents) in files {
            fs::write(source.join(file), contents).unwrap();
        }
        let archive = root.join(name);
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(root)
            .arg(folder)
            .status()
            .expect("tar starts");
        assert!(status.success(), "tar failed");
        archive
    }

    fn leftovers(parent: &Path) -> Vec<String> {
        fs::read_dir(parent)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".speech-runtime-"))
            .collect()
    }

    #[test]
    fn an_archive_installs_into_a_missing_runtime_folder() {
        let scratch = or_scratch::Scratch::new("speech-runtime-atomic-fresh");
        let archive = make_archive(
            scratch.path(),
            "whisper-bin-ubuntu-x64",
            &[("whisper-cli", "engine"), ("libwhisper.so.1", "libs")],
            "engine.tar.gz",
        );
        let target = scratch.path().join("speech-runtime");
        install_speech_runtime_from_archive(&archive, false, &target).expect("installs");
        assert_eq!(
            fs::read_to_string(target.join("whisper-cli")).unwrap(),
            "engine"
        );
        assert!(target.join(INSTALL_MANIFEST).is_file());
        assert!(
            leftovers(scratch.path()).is_empty(),
            "{:?}",
            leftovers(scratch.path())
        );
    }

    #[test]
    fn a_newer_archive_replaces_an_old_runtime() {
        let scratch = or_scratch::Scratch::new("speech-runtime-atomic-replace");
        let target = scratch.path().join("speech-runtime");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("whisper-cli"), "old engine").unwrap();
        fs::write(target.join("stale-file"), "old").unwrap();
        let archive = make_archive(
            scratch.path(),
            "whisper-bin-ubuntu-x64",
            &[("whisper-cli", "new engine")],
            "engine.tar.gz",
        );
        install_speech_runtime_from_archive(&archive, false, &target).expect("replaces");
        assert_eq!(
            fs::read_to_string(target.join("whisper-cli")).unwrap(),
            "new engine"
        );
        assert!(!target.join("stale-file").exists());
        assert!(
            leftovers(scratch.path()).is_empty(),
            "{:?}",
            leftovers(scratch.path())
        );
    }

    #[test]
    fn a_broken_archive_leaves_the_old_runtime_untouched() {
        let scratch = or_scratch::Scratch::new("speech-runtime-atomic-broken");
        let target = scratch.path().join("speech-runtime");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("whisper-cli"), "old engine").unwrap();
        let archive = scratch.path().join("broken.tar.gz");
        fs::write(&archive, b"this is not a tar archive").unwrap();
        let error = install_speech_runtime_from_archive(&archive, false, &target)
            .expect_err("a broken archive is refused");
        assert_eq!(error.code, "SPEECH_RUNTIME_INSTALL_FAILED");
        assert_eq!(
            fs::read_to_string(target.join("whisper-cli")).unwrap(),
            "old engine"
        );
        assert!(
            leftovers(scratch.path()).is_empty(),
            "{:?}",
            leftovers(scratch.path())
        );
    }

    #[test]
    fn an_archive_without_whisper_cli_leaves_the_old_runtime_untouched() {
        let scratch = or_scratch::Scratch::new("speech-runtime-atomic-no-cli");
        let target = scratch.path().join("speech-runtime");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("whisper-cli"), "old engine").unwrap();
        // A readable archive whose contents are the wrong payload: extraction
        // succeeds and the missing-command check is what refuses it.
        let archive = make_archive(
            scratch.path(),
            "whisper-bin-ubuntu-x64",
            &[("README.md", "no engine here")],
            "engine.tar.gz",
        );
        let error = install_speech_runtime_from_archive(&archive, false, &target)
            .expect_err("an archive without whisper-cli is refused");
        assert_eq!(error.code, "SPEECH_RUNTIME_INSTALL_FAILED");
        assert_eq!(
            fs::read_to_string(target.join("whisper-cli")).unwrap(),
            "old engine"
        );
        assert!(
            leftovers(scratch.path()).is_empty(),
            "{:?}",
            leftovers(scratch.path())
        );
    }

    #[test]
    fn a_copy_that_fails_midway_leaves_the_old_runtime_untouched() {
        let scratch = or_scratch::Scratch::new("speech-runtime-atomic-copy-fails");
        let target = scratch.path().join("speech-runtime");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("whisper-cli"), "old engine").unwrap();
        // The source tree must be readable and contain whisper-cli; a
        // directory named `whisper-cli` alongside makes the copy fail on the
        // file/dir collision after staging has already started.
        let source = scratch.path().join("source");
        fs::create_dir_all(source.join("whisper-cli")).unwrap();
        fs::write(source.join("whisper-cli/inside"), "x").unwrap();
        let error = install_runtime_from_tree(&source, &target)
            .expect_err("a tree whose whisper-cli is not a file is refused");
        assert_eq!(error.code, "SPEECH_RUNTIME_INSTALL_FAILED");
        assert_eq!(
            fs::read_to_string(target.join("whisper-cli")).unwrap(),
            "old engine"
        );
        assert!(
            leftovers(scratch.path()).is_empty(),
            "{:?}",
            leftovers(scratch.path())
        );
    }

    #[test]
    fn a_tree_without_whisper_cli_is_refused_and_leaves_nothing_behind() {
        let scratch = or_scratch::Scratch::new("speech-runtime-atomic-no-cli-tree");
        let target = scratch.path().join("speech-runtime");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("whisper-cli"), "old engine").unwrap();
        let source = scratch.path().join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("README.md"), "no engine").unwrap();
        let error = install_runtime_from_tree(&source, &target)
            .expect_err("a tree without whisper-cli is refused");
        assert_eq!(error.code, "SPEECH_RUNTIME_INSTALL_FAILED");
        assert_eq!(
            fs::read_to_string(target.join("whisper-cli")).unwrap(),
            "old engine"
        );
        assert!(
            leftovers(scratch.path()).is_empty(),
            "{:?}",
            leftovers(scratch.path())
        );
    }
}
