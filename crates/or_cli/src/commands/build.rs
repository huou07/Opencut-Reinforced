//! `or build <deb|mac|windows>` — one command per desktop package.
//!
//! The three desktop targets have deliberately different stacks (a GPL Linux
//! FFmpeg with x264, an LGPL macOS build with VideoToolbox, an LGPL Windows build
//! with Media Foundation and Vulkan Whisper). Before this verb every packaging
//! run glued those commands together by hand, which is exactly how a target
//! ended up with another OS's prefix, a "minimal" FFmpeg with no ProRes, or a
//! package missing `data/web`. So the profile of each target lives HERE once:
//!
//! ```text
//! target    adapter                      packaging      output
//! deb       or_os_adapter_deb_x86        .deb (+.flatpak)  OpenCut-Reinforced-...-linux-x64.deb
//! mac       or_os_adapter_mac_arm        .dmg              Opencut-Reinforced-...-arm64.dmg
//! windows   or_os_adapter_winx86         setup.exe         Opencut-Reinforced-...-windows-x64-setup.exe
//! ```
//!
//! `--plan` prints that profile without running anything; `--dry-run` builds the
//! stage list preflight would run and refuses the same missing tools a real run
//! would refuse, without writing a package. `--json` prints exactly one JSON
//! document on stdout (`target`, `adapter_id`, `commit`, `status`, `duration_ms`,
//! `stages[]`, `artifacts[]`, `error`).
//!
//! The packaging work itself is NOT reimplemented here: each target drives the
//! proven script of its own OS (`scripts/run_local_lane.sh --packaged` for the
//! Linux deb/journey path, `scripts/build_macos_dmg.sh` for macOS,
//! `scripts/run_windows_lane.ps1 -Mode release` for Windows) so the one-command
//! path and the lane/hosted path cannot drift apart.

use super::{CliError, Options};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// Every target `or build` accepts.
pub(super) const BUILD_ACTIONS: [&str; 3] = ["deb", "mac", "windows"];

/// The schema version emitted by `or build --json`.
pub const BUILD_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TargetOs {
    Linux,
    MacOs,
    Windows,
}

impl TargetOs {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "deb" | "linux" => Some(Self::Linux),
            "mac" | "macos" => Some(Self::MacOs),
            "windows" | "win" => Some(Self::Windows),
            _ => None,
        }
    }

    /// The canonical target word, the same spelling `or build <target>` takes.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Linux => "deb",
            Self::MacOs => "mac",
            Self::Windows => "windows",
        }
    }

    /// The adapter crate that owns this OS's rules (`[ADAPTER:*]`).
    pub(super) fn adapter_crate(self) -> &'static str {
        match self {
            Self::Linux => "or_os_adapter_deb_x86",
            Self::MacOs => "or_os_adapter_mac_arm",
            Self::Windows => "or_os_adapter_winx86",
        }
    }

    /// The adapter id `or_platform::PlatformIdentity::adapter_id` reports.
    pub(super) fn adapter_id(self) -> &'static str {
        match self {
            Self::Linux => "deb-x86",
            Self::MacOs => "mac-arm",
            Self::Windows => "win-x86",
        }
    }

    fn host_matches(self) -> bool {
        let family = or_platform::host().identity().os;
        matches!(
            (self, family),
            (Self::Linux, or_platform::OsFamily::Linux)
                | (Self::MacOs, or_platform::OsFamily::MacOs)
                | (Self::Windows, or_platform::OsFamily::Windows)
        )
    }

    /// The single build profile of this target: `[SHARED]` core plus exactly one
    /// adapter, you must not mix the three.
    fn profile(self) -> Profile {
        match self {
            Self::Linux => LINUX_PROFILE,
            Self::MacOs => MACOS_PROFILE,
            Self::Windows => WINDOWS_PROFILE,
        }
    }

    /// The wrapper script that owns this target's packaging, relative to the
    /// repository root. The wrapper calls the same per-OS scripts the lane uses.
    fn wrapper(self) -> &'static str {
        match self {
            Self::Linux => "scripts/run_local_lane.sh",
            Self::MacOs => "scripts/build_macos_dmg.sh",
            Self::Windows => "scripts/run_windows_lane.ps1",
        }
    }

    /// The stage list the wrapper runs, in order, with the role of each.
    fn stages(self) -> Vec<StagePlan> {
        match self {
            Self::Linux => vec![
                stage(
                    "preflight",
                    "check the Linux toolchain, FFmpeg GPL prefix and codec matrix",
                ),
                stage("flutter-build", "flutter build linux --release"),
                stage(
                    "web-stage",
                    "flutter build web --release and stage data/web",
                ),
                stage(
                    "ffmpeg-stage",
                    "copy the pinned FFmpeg libs/helpers beside libor_app_bridge.so",
                ),
                stage(
                    "cli-stage",
                    "cargo build --locked --release -p or_cli and install `or`",
                ),
                stage(
                    "codec-licences",
                    "stage the third-party licence tree and verify it",
                ),
                stage("bundle-verify", "check_app_bundle.py --platform linux"),
                stage(
                    "package",
                    "or local lane deb: package_linux_deb.sh (and flatpak)",
                ),
                stage("artifacts", "write COMMIT.txt and SHA256SUMS.txt"),
            ],
            Self::MacOs => vec![
                stage(
                    "preflight",
                    "check the macOS arm64 toolchain, LGPL FFmpeg prefix and Metal whisper",
                ),
                stage("flutter-build", "flutter build macos --release"),
                stage(
                    "stage",
                    "package_local_macos_app.sh: dylibs, whisper, CLI, @loader_path, codesign",
                ),
                stage("bundle-verify", "check_app_bundle.py --platform macos"),
                stage(
                    "package",
                    "build_macos_dmg.sh: hdiutil create + hdiutil verify",
                ),
                stage("artifacts", "write COMMIT.txt and SHA256SUMS.txt"),
            ],
            Self::Windows => vec![
                stage(
                    "preflight",
                    "check the Windows MSVC tools, LGPL FFmpeg prefix and Vulkan whisper",
                ),
                stage("flutter-build", "flutter build windows --release"),
                stage(
                    "web-stage",
                    "flutter build web --release and stage data/web",
                ),
                stage(
                    "stage",
                    "stage_windows_bundle.ps1: dumpbin imports, VC++ runtime, PE sanitiser",
                ),
                stage("bundle-verify", "check_app_bundle.py --platform windows"),
                stage("package", "Inno Setup per-user setup.exe"),
                stage("artifacts", "write COMMIT.txt and SHA256SUMS.txt"),
            ],
        }
    }

    /// The FFmpeg stack this target requires. Kept here beside the stages so a
    /// "minimal" prefix fails preflight instead of shipping a crippled package.
    fn required_encoders(self) -> Vec<&'static str> {
        match self {
            Self::Linux => vec![
                "h264_vaapi",
                "h264_nvenc",
                "libx264",
                "libsvtav1",
                "libvpx-vp9",
                "prores",
                "ffv1",
            ],
            Self::MacOs => vec![
                "h264_videotoolbox",
                "hevc_videotoolbox",
                "prores_videotoolbox",
                "libvpx-vp9",
                "prores",
                "ffv1",
            ],
            Self::Windows => vec![
                "h264_qsv",
                "h264_nvenc",
                "h264_amf",
                "h264_mf",
                "libsvtav1",
                "libvpx-vp9",
                "prores",
                "ffv1",
            ],
        }
    }

    /// Encoders the profile would use when the prefix carries them but which are
    /// not a hard failure (the Linux x265 profile is delivered by a separate
    /// codec build; the pipeline still exports MP4/WebM/ProRes/FFV1 without it).
    fn optional_encoders(self) -> Vec<&'static str> {
        match self {
            Self::Linux => vec!["libx265"],
            Self::MacOs => Vec::new(),
            Self::Windows => Vec::new(),
        }
    }

    fn required_decoders(self) -> Vec<&'static str> {
        match self {
            Self::Linux => vec![
                "h264", "hevc", "av1", "vp9", "prores", "ffv1", "tiff", "exr",
            ],
            Self::MacOs => vec![
                "h264", "hevc", "av1", "vp9", "prores", "ffv1", "tiff", "exr",
            ],
            Self::Windows => vec![
                "h264", "hevc", "av1", "vp9", "prores", "ffv1", "tiff", "exr",
            ],
        }
    }

    /// The FFmpeg build configuration bits a prefix must not and must have.
    /// A minimal Windows prefix had neither `libsvtav1` nor ProRes.
    fn forbidden_encoders(self) -> Vec<&'static str> {
        match self {
            // macOS and Windows are LGPL: no GPL x264/x265 and no OpenH264.
            Self::MacOs | Self::Windows => vec!["libx264", "libopenh264"],
            Self::Linux => Vec::new(),
        }
    }

    /// The file name the package is written to under `--out-dir`.
    fn package_name(self, version: &str) -> String {
        match self {
            Self::Linux => format!("Opencut-Reinforced-{version}-linux-x64.deb"),
            Self::MacOs => format!("Opencut-Reinforced-{version}-arm64.dmg"),
            Self::Windows => format!("Opencut-Reinforced-{version}-windows-x64-setup.exe"),
        }
    }

    fn packaging_kind(self) -> &'static str {
        match self {
            Self::Linux => "deb+flatpak",
            Self::MacOs => "dmg",
            Self::Windows => "setup.exe",
        }
    }
}

#[derive(Clone, Debug)]
struct StagePlan {
    name: &'static str,
    detail: &'static str,
}

fn stage(name: &'static str, detail: &'static str) -> StagePlan {
    StagePlan { name, detail }
}

impl StagePlan {
    fn to_value(&self) -> Value {
        json!({ "name": self.name, "detail": self.detail })
    }
}

/// One target's **build profile**: the independent declaration of what `or build
/// <target>` uses and why. The `#[SHARED]` block is identical for all three
/// targets (the neutral core); the adapter/codec/helper/verifier block is unique
/// to one OS and is never shared with another.
struct Profile {
    shared_core_crates: &'static [&'static str],
    graphics_backend: &'static str,
    ffmpeg_license: &'static str,
    whisper_backend: &'static str,
    ffmpeg_stage: &'static str,
    verifier_args: &'static [&'static str],
}

/// The neutral shared core every desktop target links. Identical on all three.
const SHARED_CORE_CRATES: &[&str] = &[
    "or_core",
    "or_platform",
    "or_runtime",
    "or_render",
    "or_media",
    "or_audio",
    "or_motion",
    "or_track",
    "or_ipc",
    "or_web",
    "or_ai",
    "or_tools",
    "or_cli",
    "or_app_bridge",
];

const LINUX_PROFILE: Profile = Profile {
    shared_core_crates: SHARED_CORE_CRATES,
    graphics_backend: "vulkan + gles (Mesa)",
    ffmpeg_license: "GPL-2.0-or-later (libx264/libx265, VAAPI, NVENC)",
    whisper_backend: "CPU (bundled whisper-cli)",
    ffmpeg_stage: "scripts/build_linux_ffmpeg.sh",
    verifier_args: &["scripts/check_app_bundle.py", "--platform", "linux"],
};

const MACOS_PROFILE: Profile = Profile {
    shared_core_crates: SHARED_CORE_CRATES,
    graphics_backend: "metal (wgpu)",
    ffmpeg_license: "LGPL-2.1-or-later (VideoToolbox, SW ProRes/VP9/FFV1, no libx264/AV1)",
    whisper_backend: "Metal (GGML_METAL_EMBED_LIBRARY)",
    ffmpeg_stage: "scripts/stage_macos_ffmpeg.sh",
    verifier_args: &["scripts/check_app_bundle.py", "--platform", "macos"],
};

const WINDOWS_PROFILE: Profile = Profile {
    shared_core_crates: SHARED_CORE_CRATES,
    graphics_backend: "dx12 (wgpu), DirectML + CPU fallback",
    ffmpeg_license: "LGPL-2.1-or-later (QSV/NVENC/AMF/MF, D3D11VA, no libx264/libopenh264)",
    whisper_backend: "Vulkan (GGML_BACKEND_DL + GGML_CPU_ALL_VARIANTS, GGML_NATIVE=OFF)",
    ffmpeg_stage: "scripts/build_windows_ffmpeg.sh",
    verifier_args: &["scripts/check_app_bundle.py", "--platform", "windows"],
};

#[derive(Debug)]
struct BuildOptions {
    target: Option<TargetOs>,
    out_dir: Option<PathBuf>,
    plan: bool,
    dry_run: bool,
    skip_codec_rebuild: bool,
    ssh: Option<String>,
    verbose: bool,
}

fn parse_options(args: &[OsString], json: bool) -> Result<BuildOptions, CliError> {
    // Scan the target word out of the whole argument list, but keep the flag
    // list in its original order: `or build deb --dry-run --json` leaves the
    // caller JSON mode to the dispatcher, which requires `--json` to be final.
    // The target must come first, before any flag, so `or build --dry-run deb`
    // is refused as a usage error instead of silently reordering the verb.
    let mut target = None;
    let mut rest: Vec<OsString> = Vec::new();
    for (index, argument) in args.iter().enumerate() {
        if target.is_none() && index == 0 {
            if let Some(text) = argument.to_str() {
                if let Some(parsed) = TargetOs::parse(text) {
                    target = Some(parsed);
                    continue;
                }
            }
        }
        rest.push(argument.clone());
    }
    let options = Options::parse_with(
        &rest,
        &["--out-dir", "--ssh"],
        &[],
        &["--plan", "--dry-run", "--skip-codec-rebuild", "--verbose"],
        json,
    )?;
    Ok(BuildOptions {
        target,
        out_dir: options.optional_path("--out-dir"),
        plan: options.flag("--plan"),
        dry_run: options.flag("--dry-run"),
        skip_codec_rebuild: options.flag("--skip-codec-rebuild"),
        ssh: options
            .value("--ssh")
            .and_then(|value| value.to_str())
            .map(str::to_owned),
        verbose: options.flag("--verbose"),
    })
}

pub(super) fn run_build(args: &[OsString], json: bool) -> Result<String, CliError> {
    // On Windows a running executable cannot be overwritten. Every target
    // wrapper rebuilds `target\release\or.exe`; a user invoking `or build` from
    // that very file would make the wrapper's cargo fail with "failed to remove
    // file ... Access is denied". Re-exec a temp copy of ourselves so the
    // workspace binary is free to be replaced. A packaged install lives outside
    // target/, so the guard only fires when the exe is inside the checkout.
    reexec_from_workspace_copy(args, json);

    let options = parse_options(args, json)?;
    let Some(target) = options.target else {
        return Err(CliError::usage(
            json,
            format!("expected build <{}>", BUILD_ACTIONS.join("|")),
        ));
    };

    // Cross-host: run the same command over ssh and echo its JSON unchanged.
    if let Some(host) = &options.ssh {
        return run_over_ssh(target, host, &options, json);
    }

    // `--plan` describes the profile from any host: it builds nothing, so no
    // host check can fire before someone has seen what the target would do.
    // `--dry-run` (and a real build) is the preflight gate that refuses a target
    // which does not match this host.
    let root = repository_root()
        .map_err(|message| CliError::new(5, json, "build", "NO_REPOSITORY_ROOT", message))?;

    if options.plan && options.ssh.is_none() {
        let document = plan_document(target, &root, &options);
        return if json {
            Ok(super::json_string(document))
        } else {
            Ok(render_plan_text(&document))
        };
    }

    // Preflight refuses a target that does not match this host, before any work.
    if !target.host_matches() {
        let host = or_platform::host().identity();
        return Err(CliError::new(
            2,
            json,
            "usage",
            "TARGET_OS_MISMATCH",
            format!(
                "`or build {}` must run on a {} host (this host is {}, adapter {}); \
                 pass --ssh <host> to build it remotely",
                target.name(),
                target.name(),
                host_name(host.os),
                host.adapter_id
            ),
        ));
    }

    // Every real run and `--dry-run` shares the preflight: a missing mandatory
    // tool or an FFmpeg prefix that lacks a codec the profile requires fails
    // BEFORE a package can be produced.
    let started = Instant::now();
    let mut stages: Vec<Value> = Vec::new();
    let preflight = run_preflight(target, &root, &options, json);
    match preflight {
        Ok(evidence) => {
            stages.push(json!({
                "name": "preflight",
                "status": "pass",
                "detail": evidence,
            }));
        }
        Err(error) => {
            stages.push(json!({
                "name": "preflight",
                "status": "fail",
                "detail": error.message,
            }));
            return finish_failure(target, &stages, started, &error.message, json);
        }
    }

    if options.dry_run {
        let planned = target
            .stages()
            .iter()
            .map(StagePlan::to_value)
            .collect::<Vec<_>>();
        stages.push(json!({
            "name": "planned",
            "status": "pass",
            "plans": planned,
        }));
        return finish_plan(target, &stages, started, json);
    }

    // The wrapper does the actual work: the per-OS script is the single source of
    // truth, so this verb does not keep a second copy of the packaging steps.
    let wrapper = target.wrapper();
    let wrapper_result = run_wrapper(target, &root, &options, json);
    match wrapper_result {
        Ok(()) => {
            stages.push(json!({ "name": "package", "status": "pass", "wrapper": wrapper }));
        }
        Err(message) => {
            stages.push(json!({ "name": "package", "status": "fail", "wrapper": wrapper }));
            return finish_failure(target, &stages, started, &message, json);
        }
    }

    // Artifacts: write COMMIT.txt / SHA256SUMS.txt beside the built packages and
    // return their size + SHA-256. This is shared across all three targets.
    let artifact_dir = options.out_dir.clone().unwrap_or_else(|| root.join("dist"));
    let artifacts = match write_artifacts(&artifact_dir, &root, target, json) {
        Ok(artifacts) => artifacts,
        Err(message) => {
            stages.push(json!({ "name": "artifacts", "status": "fail" }));
            return finish_failure(target, &stages, started, &message, json);
        }
    };
    stages.push(json!({ "name": "artifacts", "status": "pass", "count": artifacts.len() }));

    let document = json!({
        "schema_version": BUILD_SCHEMA_VERSION,
        "target": target.name(),
        "adapter_id": target.adapter_id(),
        "commit": commit_short(&root),
        "status": "pass",
        "duration_ms": started.elapsed().as_millis() as u64,
        "stages": stages,
        "artifacts": artifacts,
        "error": null,
    });
    if json {
        Ok(super::json_string(document))
    } else {
        Ok(render_build_text(target, &artifacts, started))
    }
}

/// Re-executes this binary from a temporary copy when it is running out of the
/// checkout's `target/` directory, so a wrapper can rebuild `target/release/or`
/// without the running image locking the file (Windows). Returns `Some(exit
/// code)` when the copy ran (the process must exit with that code); `None` when
/// the guard does not apply (already outside target/, or a non-Windows host).
fn reexec_from_workspace_copy(args: &[OsString], json: bool) -> Option<()> {
    if !cfg_windows_exe() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let exe_text = exe.to_string_lossy().to_lowercase();
    let target_marker = format!(
        "{}target{}",
        std::path::MAIN_SEPARATOR,
        std::path::MAIN_SEPARATOR
    );
    if !exe_text.contains(&target_marker.to_lowercase()) {
        return None;
    }
    let copy_dir = std::env::temp_dir().join(format!("or-build-launcher-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&copy_dir);
    let copy = copy_dir.join(exe.file_name().unwrap_or_default());
    std::fs::copy(&exe, &copy).ok()?;
    let mut command = Command::new(&copy);
    command.arg("build");
    command.args(args);
    if json {
        command.arg("--json");
    }
    // Stream the copy's stdout/stderr straight through and exit with its code:
    // the parent prints nothing of its own (the child owns the one JSON doc).
    let status = command.status().ok()?;
    let _ = std::fs::remove_dir_all(&copy_dir);
    std::process::exit(status.code().unwrap_or(1));
}

fn finish_failure(
    target: TargetOs,
    stages: &[Value],
    started: Instant,
    message: &str,
    json: bool,
) -> Result<String, CliError> {
    if json {
        // `--json` prints ONE JSON document (status fail + the stage that failed),
        // and the process exits non-zero: a consumer must not read exit 0 as pass.
        let document = json!({
            "schema_version": BUILD_SCHEMA_VERSION,
            "target": target.name(),
            "adapter_id": target.adapter_id(),
            "status": "fail",
            "duration_ms": started.elapsed().as_millis() as u64,
            "stages": stages,
            "artifacts": [],
            "error": message,
        });
        Err(
            CliError::new(2, true, "build", "PREFLIGHT_FAILED", message.to_owned())
                .with_report(document),
        )
    } else {
        Err(CliError::new(
            5,
            false,
            "build",
            "BUILD_FAILED",
            message.to_owned(),
        ))
    }
}

fn finish_plan(
    target: TargetOs,
    stages: &[Value],
    started: Instant,
    json: bool,
) -> Result<String, CliError> {
    // `--dry-run` is the preflight gate: when preflight passed this is a clean
    // plan document, when it failed the caller must still get the document AND
    // a non-zero exit — never a silent success.
    let failed = stages.iter().any(|stage| stage["status"] == "fail");
    if failed && json {
        let error = stages
            .first()
            .and_then(|stage| stage["detail"].as_str())
            .unwrap_or("preflight failed");
        let document = json!({
            "schema_version": BUILD_SCHEMA_VERSION,
            "target": target.name(),
            "adapter_id": target.adapter_id(),
            "status": "fail",
            "duration_ms": started.elapsed().as_millis() as u64,
            "stages": stages,
            "artifacts": [],
            "error": error,
        });
        return Err(
            CliError::new(2, true, "build", "PREFLIGHT_FAILED", error.to_owned())
                .with_report(document),
        );
    }
    let document = json!({
        "schema_version": BUILD_SCHEMA_VERSION,
        "target": target.name(),
        "adapter_id": target.adapter_id(),
        "status": if failed { "fail" } else { "pass" },
        "duration_ms": started.elapsed().as_millis() as u64,
        "stages": stages,
        "artifacts": [],
        "error": null,
    });
    if json {
        Ok(super::json_string(document))
    } else {
        Ok(render_plan_text(&document))
    }
}

// ---------------------------------------------------------------------------
// Preflight — fail-fast on a missing mandatory tool or a thin FFmpeg prefix
// ---------------------------------------------------------------------------

/// A preflight failure, shaped like the JSON document's `error`.
struct PreflightError {
    message: String,
}

impl PreflightError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Checks the mandatory tools of one target and the codec matrix of its FFmpeg
/// prefix. Everything checked here is a real gap a package would otherwise carry
/// silently: missing tools are named, and an encoder the profile requires but
/// the prefix does not carry fails with the list, not an empty package.
fn run_preflight(
    target: TargetOs,
    root: &Path,
    options: &BuildOptions,
    json: bool,
) -> Result<Value, PreflightError> {
    let mut missing: Vec<String> = Vec::new();
    for tool in required_tools(target) {
        if !tool_available(tool) {
            missing.push(format!("{tool}: not found on PATH"));
        }
    }
    // The wrapper itself must be present and executable.
    let wrapper = root.join(target.wrapper());
    if !wrapper.is_file() {
        missing.push(format!("{}: wrapper script is missing", target.wrapper()));
    }

    // The FFmpeg prefix: required tools must carry the encoders the profile says
    // the target ships, and must not carry a forbidden (GPL/OpenH264) encoder on
    // an LGPL target.
    let ffmpeg_prefix = ffmpeg_prefix_for(target, root);
    let ffmpeg_result = check_ffmpeg_prefix(target, &ffmpeg_prefix, options.skip_codec_rebuild);
    if let Err(error) = &ffmpeg_result {
        missing.push(error.message.clone());
    }

    // The Whisper engine the profile names (Metal on macOS, Vulkan on Windows,
    // CPU on Linux) is a package requirement, not a nice-to-have: a CPU-only
    // whisper on Windows/Metal-less one on macOS must fail preflight rather
    // than be staged from the CPU archive.
    if let Some(error) = check_whisper_backend(target) {
        missing.push(error.message);
    }

    if !missing.is_empty() {
        return Err(PreflightError::new(format!(
            "preflight failed for `or build {}`:\n  - {}",
            target.name(),
            missing.join("\n  - ")
        )));
    }

    let evidence = json!({
        "wrapper": target.wrapper(),
        "ffmpeg_prefix": ffmpeg_prefix.display().to_string(),
        "ffmpeg_ok": true,
        "skip_codec_rebuild": options.skip_codec_rebuild,
        "verbose": options.verbose || json,
    });
    Ok(evidence)
}

/// The whisper-cli the target will stage: `OR_WHISPER_CLI_PATH` when set, else
/// the installation the previous release wrote (its canonical per-OS app dir),
/// else `None` (the shared stager would download a CPU-only archive).
fn whisper_cli_for(target: TargetOs) -> Option<PathBuf> {
    if let Some(explicit) =
        std::env::var_os("OR_WHISPER_CLI_PATH").filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(explicit));
    }
    let candidate = match target {
        // The canonical per-user install the Windows package writes.
        TargetOs::Windows => std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(|local| {
                PathBuf::from(local)
                    .join("Programs")
                    .join("Opencut Reinforced")
                    .join("whisper-cli.exe")
            }),
        // The .app bundle the macOS DMG installs.
        TargetOs::MacOs => Some(PathBuf::from(
            "/Applications/Opencut Reinforced.app/Contents/MacOS/whisper-cli",
        )),
        TargetOs::Linux => None,
    }?;
    candidate.is_file().then_some(candidate)
}

/// Checks the Whisper backend the target requires. Linux ships the CPU archive
/// (its profile says CPU), so it is only checked on macOS (Metal) and Windows
/// (Vulkan). Returns a preflight message when the backend is missing.
fn check_whisper_backend(target: TargetOs) -> Option<PreflightError> {
    match target {
        TargetOs::Linux => None,
        TargetOs::MacOs => {
            let Some(binary) = whisper_cli_for(target) else {
                return Some(PreflightError::new(
                    "no whisper-cli for the Metal backend; set OR_WHISPER_CLI_PATH or build it with scripts/build_macos_whisper_cli.sh".to_owned(),
                ));
            };
            // A Metal whisper links MetalKit and embeds the Metal shader source
            // (`ggml_metal_kargs_`); the DMG script asserts the same thing.
            let output = Command::new("otool").arg("-L").arg(&binary).output().ok()?;
            let libs = String::from_utf8_lossy(&output.stdout);
            if !libs.contains("MetalKit.framework") {
                return Some(PreflightError::new(format!(
                    "{} has no Metal backend (otool -L shows no MetalKit.framework); rebuild it with scripts/build_macos_whisper_cli.sh",
                    binary.display()
                )));
            }
            None
        }
        TargetOs::Windows => {
            let Some(binary) = whisper_cli_for(target) else {
                return Some(PreflightError::new(
                    "no whisper-cli.exe for the Vulkan backend; set OR_WHISPER_CLI_PATH or build it with scripts/build_windows_whisper_cli.sh (GGML_VULKAN=ON, GGML_BACKEND_DL=ON, GGML_CPU_ALL_VARIANTS=ON, GGML_NATIVE=OFF)".to_owned(),
                ));
            };
            // The Vulkan backend is a runtime-loaded ggml-vulkan.dll beside the
            // exe (GGML_BACKEND_DL); a CPU-only archive ships none.
            let vulkan = binary
                .parent()
                .map(|dir| dir.join("ggml-vulkan.dll"))
                .filter(|path| path.is_file());
            if vulkan.is_none() {
                return Some(PreflightError::new(format!(
                    "{} has no ggml-vulkan.dll beside it; rebuild it with scripts/build_windows_whisper_cli.sh (GGML_VULKAN=ON, GGML_BACKEND_DL=ON)",
                    binary.display()
                )));
            }
            None
        }
    }
}

fn required_tools(target: TargetOs) -> &'static [&'static str] {
    match target {
        TargetOs::Linux => &[
            "flutter",
            "cargo",
            "rustc",
            "python3",
            "dpkg-deb",
            "dpkg-shlibdeps",
            "readelf",
            "patchelf",
        ],
        TargetOs::MacOs => &[
            "flutter",
            "cargo",
            "rustc",
            "python3",
            "otool",
            "install_name_tool",
            "codesign",
            "hdiutil",
            "lipo",
            "ditto",
        ],
        TargetOs::Windows => &["flutter", "cargo", "rustc", "python3", "pwsh", "dumpbin"],
    }
}

fn tool_available(tool: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    let extensions: &[&str] = if cfg_windows_exe() {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    for directory in std::env::split_paths(&path) {
        for extension in extensions {
            if directory.join(format!("{tool}{extension}")).is_file() {
                return true;
            }
        }
    }
    false
}

/// `cfg!(windows)` would be a production `#[cfg]` in a shared crate, which the OS
/// boundary gate refuses outside the adapters. The executable suffix is a
/// property of the host's file system, which this enum answers without `cfg`.
fn cfg_windows_exe() -> bool {
    matches!(
        or_platform::host().identity().os,
        or_platform::OsFamily::Windows
    )
}

/// The FFmpeg prefix this host would build against: the same discovery rule the
/// preflight uses (`FFMPEG_INSTALL_PREFIX`, then `OR_FFMPEG_PREFIX`).
fn discovered_ffmpeg_prefix() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("FFMPEG_INSTALL_PREFIX").filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(value));
    }
    if let Some(value) = std::env::var_os("OR_FFMPEG_PREFIX").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(value));
    }
    if let Some(value) = std::env::var_os("FFMPEG_DIR").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(value));
    }
    cargo_config_ffmpeg_dir()
}

/// The pinned codec prefix the Linux lane links (x264/x265/SVT-AV1/vpx/opus):
/// `OR_LANE_CODEC_PREFIX`, else the conventional sibling of the FFmpeg prefix.
fn discovered_codec_prefix(root: &Path) -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("OR_LANE_CODEC_PREFIX").filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(value));
    }
    let ffmpeg_dir = discovered_ffmpeg_prefix()?
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    for name in ["ffmpeg-codecs-install-gpl", "ffmpeg-codecs-install"] {
        let candidate = ffmpeg_dir.join(name);
        if candidate.join("lib").is_dir() {
            return Some(candidate);
        }
    }
    let local = root.join("apps/or_app/build/local-deb/codecs-install");
    if local.join("lib").is_dir() {
        return Some(local);
    }
    None
}

fn ffmpeg_prefix_for(_target: TargetOs, _root: &Path) -> PathBuf {
    // `FFMPEG_INSTALL_PREFIX` is the variable every OS already uses for its pinned
    // prefix (`docs/operations/local-lab.md`); `OR_FFMPEG_PREFIX` is the documented
    // override of the macOS DMG script. A developer's own cargo config also names
    // it as `FFMPEG_DIR` (the ffmpeg-sys link seam `scripts/check-crate.sh` reads),
    // so the same discovery works without exporting anything by hand. No machine
    // or OS path is spelled here.
    if let Some(value) = std::env::var_os("FFMPEG_INSTALL_PREFIX").filter(|value| !value.is_empty())
    {
        return PathBuf::from(value);
    }
    if let Some(value) = std::env::var_os("OR_FFMPEG_PREFIX").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    if let Some(value) = std::env::var_os("FFMPEG_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    if let Some(from_cargo) = cargo_config_ffmpeg_dir() {
        return from_cargo;
    }
    _root.join("ffmpeg-prefix-not-set")
}

/// `FFMPEG_DIR = { value = "…", force = true }` from the user's cargo config —
/// the same seam the ffmpeg-sys crate links against. Read only to find the
/// inferred prefix when no environment variable named it.
fn cargo_config_ffmpeg_dir() -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))?;
    let config = home.join("config.toml");
    let text = std::fs::read_to_string(&config).ok()?;
    ffmpeg_dir_from_cargo_config(&text)
}

/// The `FFMPEG_DIR` value out of a cargo `config.toml` body, when it carries the
/// `{ value = "…" }` form.
fn ffmpeg_dir_from_cargo_config(text: &str) -> Option<PathBuf> {
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("FFMPEG_DIR") {
            continue;
        }
        let value = trimmed.split("value").nth(1)?.trim();
        let value = value.trim_start_matches(|c| c == '=' || c == ' ' || c == '"');
        let value = value.split('"').next()?.trim();
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }
    None
}

fn check_ffmpeg_prefix(
    target: TargetOs,
    prefix: &Path,
    _skip_codec_rebuild: bool,
) -> Result<(), PreflightError> {
    let ffmpeg = prefix.join(if cfg_windows_exe() {
        "bin/ffmpeg.exe"
    } else {
        "bin/ffmpeg"
    });
    let ffprobe = prefix.join(if cfg_windows_exe() {
        "bin/ffprobe.exe"
    } else {
        "bin/ffprobe"
    });
    if !ffmpeg.is_file() {
        return Err(PreflightError::new(format!(
            "no FFmpeg prefix at {} (missing {}); run {} or set FFMPEG_INSTALL_PREFIX",
            prefix.display(),
            ffmpeg.display(),
            target.profile().ffmpeg_stage
        )));
    }
    // ffprobe's absence is reported before the codec scan so a caller sees the
    // first missing piece of the prefix rather than one codec list per run.
    if !ffprobe.is_file() {
        return Err(PreflightError::new(format!(
            "the FFmpeg prefix {} has no ffprobe; set the prefix to a complete build",
            prefix.display()
        )));
    }
    // Read the encoders the prefix actually carries. This is the check that stops
    // a minimal prefix (the 2026-12 Windows FFmpeg incident) from shipping. The
    // prefix `ffmpeg` usually resolves its libs from `<prefix>/lib` only through
    // the loader path, so the host adapter names the loader variables for this
    // child (the loader variable of this host) — no OS rule is spelled here.
    let mut command = Command::new(&ffmpeg);
    command.args(["-hide_banner", "-encoders"]);
    let library_dir = prefix.join("lib");
    if library_dir.is_dir() {
        for (key, value) in or_platform::host().loader_environment(&library_dir) {
            command.env(key, value);
        }
    }
    let output = command.output().map_err(|error| {
        PreflightError::new(format!(
            "the FFmpeg prefix {} could not run: {error}",
            prefix.display()
        ))
    })?;
    if !output.status.success() {
        return Err(PreflightError::new(format!(
            "the FFmpeg prefix {} answered {}: {}",
            prefix.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let encoders = String::from_utf8_lossy(&output.stdout);
    let missing = missing_from_list(&target.required_encoders(), &encoders);
    if !missing.is_empty() {
        return Err(PreflightError::new(format!(
            "the FFmpeg prefix {} lacks the encoders this target requires: {}",
            prefix.display(),
            missing.join(", ")
        )));
    }
    let forbidden = present_in_list(&target.forbidden_encoders(), &encoders);
    if !forbidden.is_empty() {
        return Err(PreflightError::new(format!(
            "the FFmpeg prefix {} carries encoders this LGPL target must not ship: {}",
            prefix.display(),
            forbidden.join(", ")
        )));
    }
    Ok(())
}

/// Whether each required encoder name appears as a standalone word in FFmpeg's
/// `-encoders` listing (so `prores` does not match `prores_aw`).
fn missing_from_list(required: &[&str], listing: &str) -> Vec<String> {
    let words: Vec<&str> = listing.split_whitespace().collect();
    required
        .iter()
        .filter(|name| !words.iter().any(|word| word == &**name))
        .map(|name| (*name).to_owned())
        .collect()
}

fn present_in_list(forbidden: &[&str], listing: &str) -> Vec<String> {
    let words: Vec<&str> = listing.split_whitespace().collect();
    forbidden
        .iter()
        .filter(|name| words.iter().any(|word| word == &**name))
        .map(|name| (*name).to_owned())
        .collect()
}

fn host_name(os: or_platform::OsFamily) -> &'static str {
    match os {
        or_platform::OsFamily::Linux => "linux",
        or_platform::OsFamily::MacOs => "macos",
        or_platform::OsFamily::Windows => "windows",
        or_platform::OsFamily::Android => "android",
        or_platform::OsFamily::Other => "other",
    }
}

// ---------------------------------------------------------------------------
// The plan (side-effect free) — used by `--plan` on every host, and by tests
// ---------------------------------------------------------------------------

fn profile_value(target: TargetOs) -> Value {
    let profile = target.profile();
    json!({
        "adapter": target.adapter_crate(),
        "adapter_id": target.adapter_id(),
        "graphics_backend": profile.graphics_backend,
        "ffmpeg_license": profile.ffmpeg_license,
        "ffmpeg_stage": profile.ffmpeg_stage,
        "required_encoders": target.required_encoders(),
        "optional_encoders": target.optional_encoders(),
        "required_decoders": target.required_decoders(),
        "forbidden_encoders": target.forbidden_encoders(),
        "whisper_backend": profile.whisper_backend,
        "verifier": profile.verifier_args.join(" "),
        "packaging": target.packaging_kind(),
    })
}

fn plan_document(target: TargetOs, root: &Path, options: &BuildOptions) -> Value {
    let version = app_version(root);
    let shared: Vec<&str> = target.profile().shared_core_crates.to_vec();
    let host_identity = or_platform::host().identity();
    json!({
        "schema_version": BUILD_SCHEMA_VERSION,
        "target": target.name(),
        "adapter_id": target.adapter_id(),
        "commit": commit_short(root),
        "status": "plan",
        "duration_ms": 0,
        "shared_core": shared,
        "profile": profile_value(target),
        "host": {
            "os": host_name(host_identity.os),
            "adapter_id": host_identity.adapter_id,
            "host_matches": target.host_matches(),
        },
        "stages": target.stages().iter().map(StagePlan::to_value).collect::<Vec<_>>(),
        "wrapper": target.wrapper(),
        "package_name": target.package_name(&version),
        "out_dir": options.out_dir.clone().map(|path| path.display().to_string()),
        "skip_codec_rebuild": options.skip_codec_rebuild,
        "artifacts": [],
        "error": null,
    })
}

fn render_plan_text(document: &Value) -> String {
    let mut text = String::new();
    text.push_str(&format!(
        "or build {} — plan (adapter {}, commit {})\n",
        document["target"].as_str().unwrap_or(""),
        document["adapter_id"].as_str().unwrap_or(""),
        document["commit"].as_str().unwrap_or(""),
    ));
    text.push_str("shared core [SHARED]:\n  ");
    text.push_str(
        &document["shared_core"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
    );
    text.push_str("\n");
    let profile = &document["profile"];
    text.push_str(&format!(
        "profile: {} | backend {} | ffmpeg {} | whisper {}\n",
        profile["adapter"].as_str().unwrap_or(""),
        profile["graphics_backend"].as_str().unwrap_or(""),
        profile["ffmpeg_license"].as_str().unwrap_or(""),
        profile["whisper_backend"].as_str().unwrap_or(""),
    ));
    text.push_str("stages:\n");
    for (index, stage) in document["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        text.push_str(&format!(
            "  {}. {:<16} {}\n",
            index + 1,
            stage["name"].as_str().unwrap_or(""),
            stage["detail"].as_str().unwrap_or("")
        ));
    }
    text.push_str(&format!(
        "packages: {} -> {}\n",
        document["wrapper"].as_str().unwrap_or(""),
        document["package_name"].as_str().unwrap_or("")
    ));
    text
}

fn render_build_text(target: TargetOs, artifacts: &[Value], started: Instant) -> String {
    let mut text = format!(
        "or build {}: pass ({} ms)\n",
        target.name(),
        started.elapsed().as_millis()
    );
    for artifact in artifacts {
        text.push_str(&format!(
            "  {} ({} bytes) sha256={}\n",
            artifact["path"].as_str().unwrap_or(""),
            artifact["size_bytes"].as_u64().unwrap_or(0),
            artifact["sha256"].as_str().unwrap_or("")
        ));
    }
    text
}

fn app_version(root: &Path) -> String {
    let pubspec = root.join("apps/or_app/pubspec.yaml");
    let Ok(text) = std::fs::read_to_string(&pubspec) else {
        return "0.0.0".to_owned();
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("version:") {
            let value = rest.trim().split('+').next().unwrap_or("").trim();
            if !value.is_empty() {
                return value.to_owned();
            }
        }
    }
    "0.0.0".to_owned()
}

fn commit_short(root: &Path) -> String {
    Command::new("git")
        .args(["-C", &root.display().to_string(), "rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn repository_root() -> Result<PathBuf, String> {
    if let Some(explicit) = std::env::var_os("OR_REPO_ROOT").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(explicit));
    }
    // Walk up from the current directory (the same lookup a user running the
    // verb from a checkout expects), then fall back to the checkout the binary
    // was compiled from.
    let started = std::env::current_dir().map_err(|error| error.to_string())?;
    let mut cursor = started.as_path();
    loop {
        if cursor.join("apps/or_app/pubspec.yaml").is_file() && cursor.join("Cargo.toml").is_file()
        {
            return Ok(cursor.to_path_buf());
        }
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent;
    }
    let compiled = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = compiled.parent().and_then(Path::parent) {
        if root.join("apps/or_app/pubspec.yaml").is_file() {
            return Ok(root.to_path_buf());
        }
    }
    Err(
        "cannot locate the OR repository root; run inside the checkout or set OR_REPO_ROOT"
            .to_owned(),
    )
}

// ---------------------------------------------------------------------------
// Running the wrapper + writing COMMIT.txt / SHA256SUMS.txt
// ---------------------------------------------------------------------------

fn run_wrapper(
    target: TargetOs,
    root: &Path,
    options: &BuildOptions,
    json: bool,
) -> Result<(), String> {
    let mut command = match target {
        TargetOs::Linux => {
            // The lane owns the `.deb` (and Flatpak) path; `--packaged --steps
            // deb` builds, stages, verifies and packages from the one bundle.
            let mut command = Command::new("bash");
            command.arg(root.join(target.wrapper())).args([
                "linux",
                "--packaged",
                "--steps",
                "deb",
            ]);
            // The lane reads its own OR_LANE_FFMPEG_PREFIX / OR_LANE_CODEC_PREFIX
            // (a host without either is BLOCKED, never a featureless package), so
            // the prefixes `or build`'s preflight just checked are handed over.
            if let Some(prefix) = discovered_ffmpeg_prefix() {
                command.env("OR_LANE_FFMPEG_PREFIX", prefix);
            }
            if let Some(whisper) = whisper_cli_for(target) {
                command.env("OR_WHISPER_CLI_PATH", whisper);
            }
            if let Some(codec) = discovered_codec_prefix(root) {
                command.env("OR_LANE_CODEC_PREFIX", codec);
            }
            command.env("OR_LANE_BUILD_MODE", "release");
            command.env("OR_REQUIRE_RELEASE_PAYLOAD", "1");
            // A package must carry the full payload: `OR_REQUIRE_RUNTIME=1` makes
            // the shared stager require + download whisper/provider (the cached
            // pinned archive when present), so a package without transcription
            // cannot be produced.
            command.env("OR_REQUIRE_RUNTIME", "1");
            if options.skip_codec_rebuild {
                command.env("OR_SKIP_CODEC_REBUILD", "1");
            }
            command
        }
        TargetOs::MacOs => {
            let mut command = Command::new("bash");
            command.arg(root.join(target.wrapper()));
            command.env("OR_REQUIRE_RUNTIME", "1");
            if let Some(whisper) = whisper_cli_for(target) {
                command.env("OR_WHISPER_CLI_PATH", whisper);
            }
            if options.skip_codec_rebuild {
                command.env("OR_SKIP_CODEC_REBUILD", "1");
            }
            command
        }
        TargetOs::Windows => {
            let mut command = Command::new("pwsh");
            command
                .arg("-NoProfile")
                .arg("-File")
                .arg(root.join(target.wrapper()))
                .args(["-Mode", "release", "-Steps", "probe,build,stage,installer"]);
            command.env("OR_REQUIRE_RUNTIME", "1");
            if let Some(whisper) = whisper_cli_for(target) {
                command.env("OR_WHISPER_CLI_PATH", whisper);
            }
            if let Some(out_dir) = &options.out_dir {
                command.env("OR_WINDOWS_OUT_DIR", out_dir.clone());
            }
            if options.skip_codec_rebuild {
                command.env("OR_SKIP_CODEC_REBUILD", "1");
            }
            command
        }
    };
    command.current_dir(root);
    if !json && options.verbose {
        // Child output goes to stderr in text mode so stdout stays the summary.
        command.stdout(std::process::Stdio::inherit());
        command.stderr(std::process::Stdio::inherit());
    } else {
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::piped());
    }
    let output = command
        .output()
        .map_err(|error| format!("{} could not start: {error}", target.wrapper()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let tail = stderr
            .lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(format!(
            "{} failed (exit {:?}): {}",
            target.wrapper(),
            output.status.code(),
            if tail.is_empty() {
                "no stderr".to_owned()
            } else {
                tail
            }
        ));
    }
    Ok(())
}

/// The package a target's wrapper produces, located where the wrapper writes it,
/// then normalised into `out_dir` under the target's canonical package name.
/// Each wrapper keeps its own output folder (the lane: `apps/or_app/build/
/// local-lanes/`, macOS: `dist/`, Windows: `apps/or_app/build/windows/`); the
/// one-command verb collects the result in one place so `COMMIT.txt`/`SHA256SUMS.txt`
/// and the JSON artifact list name one file.
fn collect_package(
    target: TargetOs,
    root: &Path,
    out_dir: &Path,
    version: &str,
) -> Result<PathBuf, String> {
    let destination = out_dir.join(target.package_name(version));
    // Collect from EVERY folder the wrapper can write to, including out_dir
    // itself, and pick the NEWEST: a previous dist/ file must not shadow the
    // package the wrapper just built in apps/or_app/build/windows (or macos).
    let mut candidates: Vec<PathBuf> = Vec::new();
    if destination.is_file() {
        candidates.push(destination.clone());
    }
    match target {
        TargetOs::Linux => {
            let bundle = root.join("apps/or_app/build/local-lanes");
            for entry in std::fs::read_dir(&bundle).into_iter().flatten().flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                if name.ends_with(".deb") {
                    candidates.push(path);
                }
            }
            let lane = root.join("dist");
            for entry in std::fs::read_dir(&lane).into_iter().flatten().flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                if name.ends_with(".deb") {
                    candidates.push(path);
                }
            }
        }
        TargetOs::MacOs => {
            let dist = root.join("dist");
            for entry in std::fs::read_dir(&dist).into_iter().flatten().flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                if name.ends_with(".dmg") {
                    candidates.push(path);
                }
            }
        }
        TargetOs::Windows => {
            for folder in ["apps/or_app/build/windows", "dist"] {
                let bundle = root.join(folder);
                for entry in std::fs::read_dir(&bundle).into_iter().flatten().flatten() {
                    let path = entry.path();
                    let name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("");
                    if name.ends_with("setup.exe") {
                        candidates.push(path);
                    }
                }
            }
        }
    }
    let Some(found) = candidates.into_iter().max_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    }) else {
        return Err(format!(
            "{} produced no {} package; the wrapper finished but no artifact was found under {} or dist/",
            target.wrapper(),
            target.packaging_kind(),
            root.display()
        ));
    };
    std::fs::create_dir_all(out_dir).map_err(|error| format!("{}: {error}", out_dir.display()))?;
    if found != destination {
        std::fs::copy(&found, &destination).map_err(|error| {
            format!("{} -> {}: {error}", found.display(), destination.display())
        })?;
    }
    Ok(destination)
}

/// Writes `COMMIT.txt` and `SHA256SUMS.txt` beside the built package and returns
/// the artifact list with size + SHA-256. Shared by all three targets.
fn write_artifacts(
    out_dir: &Path,
    root: &Path,
    target: TargetOs,
    _json: bool,
) -> Result<Vec<Value>, String> {
    let version = app_version(root);
    let package = collect_package(target, root, out_dir, &version)?;
    if !package.is_file() {
        return Err(format!(
            "the package was expected at {} but was not produced",
            package.display()
        ));
    }
    let commit = commit_short(root);
    let commit_path = out_dir.join("COMMIT.txt");
    let sums_path = out_dir.join("SHA256SUMS.txt");
    std::fs::create_dir_all(out_dir).map_err(|error| format!("{}: {error}", out_dir.display()))?;
    std::fs::write(
        &commit_path,
        format!(
            "commit {commit}\nversion {version}\ntarget {}\n",
            target.name()
        ),
    )
    .map_err(|error| format!("{}: {error}", commit_path.display()))?;

    let mut artifacts: Vec<Value> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(out_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let is_package = name != "COMMIT.txt" && name != "SHA256SUMS.txt";
            if !is_package {
                continue;
            }
            // Only this target's packages belong to this run.
            let belongs = name.ends_with(".deb")
                || name.ends_with(".flatpak")
                || name.ends_with(".dmg")
                || name.ends_with("setup.exe");
            if !belongs {
                continue;
            }
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            let sha = sha256_file(&path)?;
            artifacts.push(json!({
                "path": path.display().to_string(),
                "size_bytes": size,
                "sha256": sha,
            }));
        }
    }
    // Write SHA256SUMS.txt for the package artifacts BEFORE hashing it, so the
    // receipt can list itself (a packager that hashed SHA256SUMS.txt before it
    // existed failed with `No such file or directory`).
    let mut lines = String::new();
    for artifact in &artifacts {
        let path = artifact["path"].as_str().unwrap_or("");
        let name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        lines.push_str(&format!(
            "{}  {}\n",
            artifact["sha256"].as_str().unwrap_or(""),
            name
        ));
    }
    std::fs::write(&sums_path, lines)
        .map_err(|error| format!("{}: {error}", sums_path.display()))?;

    // COMMIT.txt and SHA256SUMS.txt are artifacts too, named so a caller can
    // verify the receipt of the build.
    for extra in [commit_path.clone(), sums_path.clone()] {
        let size = std::fs::metadata(&extra)
            .map(|meta| meta.len())
            .unwrap_or(0);
        let sha = sha256_file(&extra)?;
        artifacts.push(json!({
            "path": extra.display().to_string(),
            "size_bytes": size,
            "sha256": sha,
        }));
    }
    // Refresh the checksum entry for SHA256SUMS.txt now that it is written.
    for artifact in artifacts.iter_mut() {
        if artifact["path"]
            .as_str()
            .map(|path| path.ends_with("SHA256SUMS.txt"))
            .unwrap_or(false)
        {
            let size = std::fs::metadata(&sums_path)
                .map(|meta| meta.len())
                .unwrap_or(0);
            artifact["size_bytes"] = json!(size);
            artifact["sha256"] = json!(sha256_file(&sums_path)?);
        }
    }
    Ok(artifacts)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(sha256_hex(&bytes))
}

/// SHA-256 of a byte slice. Small, dependency-free, and pinned by tests against
/// known vectors so the `SHA256SUMS.txt` this writes can be checked by `sha256sum`.
fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = bytes.to_vec();
    let bit_len = (message.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (index, word) in chunk.chunks_exact(4).enumerate() {
            w[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

// ---------------------------------------------------------------------------
// Cross-host: `or build <target> --ssh HOST`
// ---------------------------------------------------------------------------

fn run_over_ssh(
    target: TargetOs,
    host: &str,
    options: &BuildOptions,
    json: bool,
) -> Result<String, CliError> {
    // A remote build runs the same verb on the target machine and echoes its JSON
    // unchanged. The binary is resolved from the default checkout location of
    // the target host, never a name hardcoded to one person's machine.
    let remote_root = remote_checkout(target);
    let mut remote_command = format!(
        "cd {} && ./target/release/or build {} --json",
        remote_root,
        target.name()
    );
    if options.plan {
        remote_command.push_str(" --plan");
    }
    if options.dry_run {
        remote_command.push_str(" --dry-run");
    }
    if options.skip_codec_rebuild {
        remote_command.push_str(" --skip-codec-rebuild");
    }
    let output = Command::new("ssh")
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=20",
            host,
            &remote_command,
        ])
        .output()
        .map_err(|error| {
            CliError::new(
                4,
                json,
                "build",
                "SSH_FAILED",
                format!("ssh {host} could not start: {error}"),
            )
        })?;
    if !output.status.success() {
        return Err(CliError::new(
            4,
            json,
            "build",
            "SSH_REMOTE_FAILED",
            format!(
                "remote `or build {}` failed (exit {:?}): {}",
                target.name(),
                output.status.code(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if json {
        serde_json::from_str::<Value>(&stdout).map_err(|error| {
            CliError::new(
                4,
                json,
                "build",
                "SSH_REMOTE_INVALID_JSON",
                format!("remote output is not one JSON document: {error}"),
            )
        })?;
        Ok(stdout.trim_end().to_owned())
    } else {
        Ok(stdout.trim_end().to_owned())
    }
}

/// The checkout directory the remote `or build` runs from. A host with an
/// explicit `OR_REMOTE_ROOT` name is used when the caller set one; otherwise the
/// conventional per-OS home path is searched for an OR checkout.
fn remote_checkout(target: TargetOs) -> String {
    if let Some(explicit) = std::env::var_os("OR_REMOTE_ROOT").filter(|value| !value.is_empty()) {
        return explicit.to_string_lossy().into_owned();
    }
    match target {
        TargetOs::Linux => "$HOME/or-mission".to_owned(),
        TargetOs::MacOs => "$HOME/Projects/OR".to_owned(),
        TargetOs::Windows => "%USERPROFILE%\\src\\or-mission".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn each_target_has_its_own_adapter_and_no_shared_encoders_drift() {
        let linux = TargetOs::Linux.profile();
        let mac = TargetOs::MacOs.profile();
        let windows = TargetOs::Windows.profile();
        assert_eq!(TargetOs::Linux.adapter_crate(), "or_os_adapter_deb_x86");
        assert_eq!(TargetOs::MacOs.adapter_crate(), "or_os_adapter_mac_arm");
        assert_eq!(TargetOs::Windows.adapter_crate(), "or_os_adapter_winx86");
        assert!(linux.verifier_args.contains(&"linux"));
        assert!(mac.verifier_args.contains(&"macos"));
        assert!(windows.verifier_args.contains(&"windows"));
        assert!(TargetOs::Linux.required_encoders().contains(&"libx264"));
        assert!(!TargetOs::MacOs.required_encoders().contains(&"libx264"));
        assert!(!TargetOs::Windows.required_encoders().contains(&"libx264"));
    }

    #[test]
    fn plan_keeps_the_three_stacks_apart() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let root = root.canonicalize().unwrap_or(root);
        let options = BuildOptions {
            target: Some(TargetOs::Linux),
            out_dir: None,
            plan: true,
            dry_run: false,
            skip_codec_rebuild: false,
            ssh: None,
            verbose: false,
        };
        let linux = plan_document(TargetOs::Linux, &root, &options);
        let mac = plan_document(TargetOs::MacOs, &root, &options);
        let windows = plan_document(TargetOs::Windows, &root, &options);
        assert_eq!(linux["profile"]["adapter"], "or_os_adapter_deb_x86");
        assert_eq!(mac["profile"]["adapter"], "or_os_adapter_mac_arm");
        assert_eq!(windows["profile"]["adapter"], "or_os_adapter_winx86");
        assert_ne!(
            linux["profile"]["ffmpeg_license"],
            mac["profile"]["ffmpeg_license"]
        );
        assert_ne!(
            mac["profile"]["whisper_backend"],
            windows["profile"]["whisper_backend"]
        );
        assert_eq!(linux["shared_core"], mac["shared_core"]);
        assert_eq!(mac["shared_core"], windows["shared_core"]);
    }

    #[test]
    fn collect_package_picks_the_newest_package_not_a_stale_destination() {
        // A stale dist/<package> must not shadow the wrapper's freshly built
        // package in another folder.
        let root = std::env::temp_dir().join(format!("or-collect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let out_dir = root.join("dist");
        let lane = root.join("apps/or_app/build/windows");
        std::fs::create_dir_all(&out_dir).unwrap();
        std::fs::create_dir_all(&lane).unwrap();
        let version = "0.1.33";
        let stale = out_dir.join(TargetOs::Windows.package_name(version));
        let fresh = lane.join(TargetOs::Windows.package_name(version));
        std::fs::write(&stale, b"old").unwrap();
        // Give the fresh file a newer mtime than the stale one.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&fresh, b"fresh-bytes").unwrap();
        let collected = collect_package(TargetOs::Windows, &root, &out_dir, version).unwrap();
        assert_eq!(collected, stale, "the collected package lands in out_dir");
        assert_eq!(
            std::fs::read(&collected).unwrap(),
            b"fresh-bytes",
            "the newest package wins over the stale destination"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cargo_config_ffmpeg_dir_reads_the_value_form_ffmpeg_sys_uses() {
        // `FFMPEG_DIR = { value = "…", force = true }` is the seam cargo &
        // ffmpeg-sys read; the parser takes only the quoted path.
        let text = "[env]\nFFMPEG_DIR = { value = \"/opt/ffmpeg-prefix\", force = true }\n";
        assert_eq!(
            ffmpeg_dir_from_cargo_config(text),
            Some(PathBuf::from("/opt/ffmpeg-prefix"))
        );
        assert_eq!(ffmpeg_dir_from_cargo_config("[build]\n"), None);
    }

    #[test]
    fn write_artifacts_writes_commit_and_sha256sums_and_lists_them() {
        // A package that exists in out_dir must get COMMIT.txt + SHA256SUMS.txt;
        // SHA256SUMS.txt is hashed only after it is written.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let root = root.canonicalize().unwrap_or(root);
        let version = app_version(&root);
        let out = std::env::temp_dir().join(format!("or-artifacts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let package = out.join(TargetOs::Linux.package_name(&version));
        std::fs::write(&package, b"deb-bytes").unwrap();
        let artifacts = write_artifacts(&out, &root, TargetOs::Linux, true).unwrap();
        assert!(out.join("COMMIT.txt").is_file());
        assert!(out.join("SHA256SUMS.txt").is_file());
        let names: Vec<String> = artifacts
            .iter()
            .map(|artifact| {
                Path::new(artifact["path"].as_str().unwrap())
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(names.contains(&"COMMIT.txt".to_owned()), "{names:?}");
        assert!(names.contains(&"SHA256SUMS.txt".to_owned()), "{names:?}");
        let package_row = artifacts
            .iter()
            .find(|artifact| artifact["path"].as_str().unwrap().ends_with(".deb"))
            .expect("the .deb is listed");
        assert_eq!(package_row["size_bytes"], 9);
        assert_eq!(package_row["sha256"], sha256_hex(b"deb-bytes"));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn missing_encoder_is_reported_and_forbidden_encoder_is_refused() {
        let listing = "V..... libvpx-vp9          libvpx VP9 (codec vp9)\nV..... h264_mf\n";
        assert_eq!(
            missing_from_list(&["h264_mf", "libsvtav1"], listing),
            vec!["libsvtav1".to_owned()]
        );
        assert_eq!(present_in_list(&["libx264"], listing), Vec::<String>::new());
    }
}
