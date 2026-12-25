// The capability report and the writer must answer the same question.
//
// The report used to be read out of a spawned `ffmpeg`, so on a host with a
// distribution build it described containers this program has no writer for. Here
// every container the report claims is checked by opening it with the same call
// an export makes, so a report that drifts from the writer fails a lane rather
// than a person's delivery.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// The environment is process-wide, and these lanes change it. Rust runs the
/// tests in one binary on several threads, so without this a lane that clears
/// `OR_FFMPEG_PATH` can clear it out from under a lane that just set it — which
/// is exactly how one of them failed the first time it ran beside the others.
static ENVIRONMENT: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ENVIRONMENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("or-inventory-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a scratch directory");
    path
}

#[test]
fn the_report_describes_the_runtime_this_process_links() {
    let _alone = alone();
    or_media::install_linked_runtime();
    // A named program wins over the linked runtime, so this lane must not leave
    // one set: it is asking about the libraries in this process.
    // SAFETY: this binary's tests do not read the variable concurrently.
    unsafe {
        std::env::remove_var("OR_FFMPEG_PATH");
    }
    let report = or_core::describe_ffmpeg_build().expect("the linked runtime answers");
    assert_eq!(report.provenance, or_core::HelperProvenance::Linked);
    assert!(report.provenance.is_packaged());
    assert!(
        !report.muxers.is_empty() && !report.encoders.is_empty(),
        "a linked runtime carries writers and encoders"
    );
    let executable = report.executable.display().to_string();
    assert!(
        !executable.ends_with("ffmpeg") && !executable.ends_with("ffmpeg.exe"),
        "a linked report names this process, not an ffmpeg: {executable}"
    );
    assert!(
        !executable.is_empty(),
        "a report that names no program names nothing"
    );
}

#[test]
fn every_container_the_report_offers_can_actually_be_opened() {
    let _alone = alone();
    or_media::install_linked_runtime();
    // SAFETY: as above.
    unsafe {
        std::env::remove_var("OR_FFMPEG_PATH");
    }
    let report = or_core::describe_ffmpeg_build().expect("the linked runtime answers");
    let directory = scratch("containers");
    for container in ["matroska", "mov", "webm", "wav"] {
        let path = directory.join(format!("probe.{container}"));
        let opens = or_media::container_is_writable(&path, container);
        assert_eq!(
            report.has_muxer(container),
            opens,
            "the report and the writer disagree about {container}: reported {}, opened {opens}",
            report.has_muxer(container)
        );
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn an_explicitly_named_program_wins_over_the_linked_runtime() {
    let _alone = alone();
    or_media::install_linked_runtime();
    // SAFETY: as above.
    unsafe {
        std::env::set_var("OR_FFMPEG_PATH", "/nonexistent/ffmpeg-for-this-test");
    }
    let error = or_core::describe_ffmpeg_build()
        .expect_err("a named program that cannot run is an error, not a fallback");
    assert_eq!(error.code().as_str(), "CLEANUP_BACKEND_UNAVAILABLE");
    // SAFETY: as above.
    unsafe {
        std::env::remove_var("OR_FFMPEG_PATH");
    }
}
