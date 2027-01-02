#!/usr/bin/env python3
"""`or build <target>` then `or test <os>` as one command, on all three hosts.

    scripts/or_build_and_test.py <deb|mac|windows> [--out-dir DIR] [--install]
                                 [--ssh HOST] [--dry-run] [--plan] [--help]

What it does, in order:

1. Runs `or build <target> --json` — the single source of truth for the target's
   build stack (adapter, codec profile, verifier, packager). Never a hand-made
   sequence of FFmpeg/Flutter/packager commands.
2. Stages a fresh, clean application directory from the package that build just
   produced, without touching the user's canonical data (`~/OR Projects`,
   `~/backups`, the installed app, `OR_DATA_ROOT`). The staging root is a fresh
   temp directory; the package is unpacked (`.deb` via `dpkg-deb --extract`,
   `.dmg` via `hdiutil attach` + `ditto`, `setup.exe` via Inno Setup's silent
   `/DIR=` into a temp folder) so the test runs the bytes that were just built.
   With `--install` the staged app is installed over the real machine only after
   `or test` passed (Linux `dpkg -i`, macOS `ditto` into /Applications, Windows
   silent setup) — never before a green test, so a bad build cannot replace a
   working install.
3. Runs `or test <linux|macos|windows> --app-dir <fresh_app> --json` against that
   staged directory.
4. Prints ONE JSON document (`build`, `stage`, `test`, `status`) on stdout and
   exits 0 only when both `build` and `test` passed.

Python 3 (standard library only) is on all three machines, so one script serves
bash and cmd.exe/PowerShell without a per-OS shell fork.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

# The build target -> the `or test` target for the same machine, and the name of
# the OS the host must be for the wrapper to run locally.
TARGETS = {
    "deb": {"os": "linux", "test": "linux"},
    "mac": {"os": "macos", "test": "macos"},
    "windows": {"os": "windows", "test": "windows"},
}

# The default application directory an installed build lands in, matching
# `or test`'s own default (the package's install location, not a builder path).
INSTALL_DIRS = {
    "deb": "/opt/opencut-reinforced",
    "mac": "/Applications/Opencut Reinforced.app",
    "windows": "%LOCALAPPDATA%\\Programs\\Opencut Reinforced",
}


class ScriptError(Exception):
    """A step of build-then-test failed; carries the JSON error to report."""

    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code
        self.message = message


def repository_root() -> Path:
    """The checkout this script belongs to, regardless of the caller's cwd."""
    return Path(__file__).resolve().parent.parent


def host_os() -> str:
    if sys.platform.startswith("linux"):
        return "linux"
    if sys.platform == "darwin":
        return "macos"
    if sys.platform == "win32" or os.name == "nt":
        return "windows"
    return "other"


def or_binary(root: Path) -> Path:
    """The `or` CLI of this checkout, verified to carry the `or build` verb.

    OR_CLI overrides the search. Both target/release and target/debug are tried
    and the newest binary that actually answers `or build --help` wins, so a
    stale release binary cannot mask a fresh debug build (and the other way
    round): a binary that predates `or build` is refused with the rebuild hint.
    """
    suffix = "or.exe" if sys.platform == "win32" else "or"
    explicit = os.environ.get("OR_CLI")
    if explicit:
        candidates = [Path(explicit)]
    else:
        candidates = [
            root / "target" / "release" / suffix,
            root / "target" / "debug" / suffix,
        ]
    existing = [candidate for candidate in candidates if candidate.is_file()]
    if not existing:
        raise ScriptError(
            "OR_CLI_NOT_FOUND",
            "no `or` CLI binary under target/release or target/debug; "
            "build it with `cargo build --locked --release -p or_cli`",
        )
    existing.sort(key=lambda path: path.stat().st_mtime, reverse=True)
    for candidate in existing:
        probe = run([str(candidate), "build", "--help"], env=with_env(root))
        if probe.returncode == 0:
            return candidate
    raise ScriptError(
        "OR_CLI_STALE",
        f"{existing[0]} does not carry the `or build` verb; rebuild it with "
        "`cargo build --locked --release -p or_cli`",
    )


def run(command: list[str], *, capture: bool = True, env: dict | None = None) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(
            command,
            capture_output=capture,
            text=True,
            env=env,
            encoding="utf-8",
            errors="replace",
        )
    except OSError as error:
        raise ScriptError("EXEC_FAILED", f"{' '.join(command)}: {error}") from error


# The `or` binary links the pinned FFmpeg shared libraries at load time, and the
# developer's shell points the loader at the prefix (the documented local-lab
# recipe) — a packaged install carries its own `$ORIGIN/lib`. What this script
# DOES discover is the prefix DIRECTORY, handed to `or build` as
# FFMPEG_INSTALL_PREFIX so its preflight can check the codec matrix. Composing a
# loader path here would be a second, drifting copy of the adapter's loader rule
# (the OS boundary gate refuses that in a shared script).
def _discover_ffmpeg_prefix() -> None:
    if os.environ.get("FFMPEG_INSTALL_PREFIX") or os.environ.get("OR_FFMPEG_PREFIX"):
        return
    candidates: list[Path] = []
    home = os.environ.get("HOME")
    if home:
        candidates += [
            Path(home) / "or-build" / "ffmpeg-8.1.3-install",
            Path(__file__).resolve().parent.parent
            / "apps" / "or_app" / "build" / "local-deb" / "ffmpeg-install",
        ]
    for candidate in candidates:
        if (candidate / "lib" / "libavutil.so.60").is_file():
            os.environ["FFMPEG_INSTALL_PREFIX"] = str(candidate)
            return


def json_document(text: str, *, what: str) -> dict:
    """Parse the one JSON document a verb prints, refusing anything else."""
    try:
        value = json.loads(text)
    except json.JSONDecodeError as error:
        raise ScriptError(
            "INVALID_JSON",
            f"{what} did not print one JSON document: {error}; stdout was: {text[:400]!r}",
        ) from error
    if not isinstance(value, dict):
        raise ScriptError("INVALID_JSON", f"{what} printed JSON that is not an object")
    return value


def run_build(or_path: Path, root: Path, target: str, args: argparse.Namespace) -> dict:
    command = [str(or_path), "build", target, "--json"]
    if args.out_dir:
        command += ["--out-dir", str(args.out_dir)]
    if args.skip_codec_rebuild:
        command.append("--skip-codec-rebuild")
    if args.plan:
        command.append("--plan")
    if args.dry_run:
        command.append("--dry-run")
    if args.ssh:
        command += ["--ssh", args.ssh]
    result = run(command, env=with_env(root))
    document = json_document(result.stdout, what="or build")
    if result.returncode != 0:
        message = document.get("error")
        if not isinstance(message, str):
            message = (message or {}).get("message") if isinstance(message, dict) else result.stderr.strip()
        raise ScriptError(
            "BUILD_FAILED",
            f"or build {target} failed (exit {result.returncode}): {message}",
        )
    if document.get("status") not in ("pass", "plan"):
        raise ScriptError(
            "BUILD_FAILED",
            f"or build {target} answered status {document.get('status')!r}",
        )
    return document


def package_path(build: dict) -> Path:
    """The package artifact the build produced (not COMMIT.txt/SHA256SUMS.txt)."""
    for artifact in build.get("artifacts", []):
        path = Path(artifact.get("path", ""))
        name = path.name
        if name.endswith((".deb", ".dmg")) or name.endswith("setup.exe"):
            return path
    raise ScriptError(
        "NO_PACKAGE",
        "or build reported pass but named no package artifact to stage",
    )


def stage_linux(package: Path, staging: Path) -> Path:
    """Unpack the .deb into a disposable root; return the install directory."""
    root = staging / "install-root"
    root.mkdir(parents=True, exist_ok=True)
    result = run(["dpkg-deb", "--extract", str(package), str(root)])
    if result.returncode != 0:
        raise ScriptError("STAGE_FAILED", f"dpkg-deb --extract {package} failed: {result.stderr.strip()}")
    app = root / "opt" / "opencut-reinforced"
    if not app.is_dir():
        raise ScriptError("STAGE_FAILED", f"the .deb did not contain /opt/opencut-reinforced: {root}")
    return app


def stage_macos(package: Path, staging: Path) -> Path:
    """Mount the .dmg read-only and ditto the .app into a temp folder."""
    mount = staging / "mnt"
    mount.mkdir(parents=True, exist_ok=True)
    attach = run(["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", str(mount), str(package)])
    if attach.returncode != 0:
        raise ScriptError("STAGE_FAILED", f"hdiutil attach {package} failed: {attach.stderr.strip()}")
    try:
        app_name = "Opencut Reinforced.app"
        source = mount / app_name
        if not source.is_dir():
            candidates = list(mount.glob("*.app"))
            if not candidates:
                raise ScriptError("STAGE_FAILED", f"the .dmg has no .app bundle: {mount}")
            source = candidates[0]
        destination = staging / "app" / app_name
        destination.parent.mkdir(parents=True, exist_ok=True)
        copy = run(["ditto", str(source), str(destination)])
        if copy.returncode != 0:
            raise ScriptError("STAGE_FAILED", f"ditto {source} failed: {copy.stderr.strip()}")
        return destination / "Contents" / "MacOS"
    finally:
        run(["hdiutil", "detach", str(mount), "-force"])


# The per-user Inno Setup install writes an Uninstall registry entry keyed by
# the installer's AppId; a staged test install (/DIR=<temp>) would otherwise
# re-point that entry at the disposable folder and orphan the user's real
# install. Export the key before a staged run and restore it afterwards.
WINDOWS_UNINSTALL_KEY = (
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall"
    r"\{6E2B7C0C-2F6B-4E2E-9A2D-2F1E7B7C1234}_is1"
)


def _reg_export(key: str, path: Path) -> bool:
    result = run(["reg", "export", key, str(path), "/y"])
    return result.returncode == 0 and path.is_file()


def _reg_delete(key: str) -> None:
    run(["reg", "delete", key, "/f"])


def _reg_import(path: Path) -> None:
    run(["reg", "import", str(path)])


def stage_windows(package: Path, staging: Path) -> Path:
    """Stage the setup.exe payload into a temp folder without touching the
    user's real install or its uninstall registry entry.

    Runs the per-user setup.exe silently into `staging/app`, surrounding the run
    with a save/restore of the installer's Uninstall key: the staged copy is
    what `or test` measures, and the canonical `%LOCALAPPDATA%` Programs folder
    install (and its registry link) is left exactly as it was.
    """
    app = staging / "app"
    app.mkdir(parents=True, exist_ok=True)
    saved = staging / "uninstall-key.reg"
    had_previous = _reg_export(WINDOWS_UNINSTALL_KEY, saved)
    try:
        result = run(
            [
                str(package),
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CURRENTUSER",
                f"/DIR={app}",
            ]
        )
        if result.returncode != 0:
            raise ScriptError(
                "STAGE_FAILED",
                f"setup.exe staged install failed (exit {result.returncode}): {result.stderr.strip()}",
            )
        if not (app / "or_app.exe").is_file():
            raise ScriptError("STAGE_FAILED", f"setup.exe did not stage or_app.exe into {app}")
    finally:
        # Put the user's own uninstall entry back (or remove the staged one).
        if had_previous:
            _reg_import(saved)
        else:
            _reg_delete(WINDOWS_UNINSTALL_KEY)
    return app


def stage(target: str, package: Path, staging: Path) -> Path:
    if target == "deb":
        return stage_linux(package, staging)
    if target == "mac":
        return stage_macos(package, staging)
    return stage_windows(package, staging)


def run_test(or_path: Path, root: Path, target: str, app_dir: Path, args: argparse.Namespace) -> dict:
    os_target = TARGETS[target]["os"]
    command = [str(or_path), "test", os_target, "--app-dir", str(app_dir), "--json"]
    if getattr(args, "fast", False):
        command.append("--fast")
    if args.ssh:
        command += ["--ssh", args.ssh]
    result = run(command, env=with_env(root))
    document = json_document(result.stdout, what="or test")
    if result.returncode != 0 and document.get("overall_status") != "pass":
        # A failed `or test` still prints its full checks document: report it as
        # the test result rather than a script error so the summary is complete.
        return document
    return document


def install_package(target: str, package: Path) -> None:
    """Install the package over the real machine, after `or test` passed."""
    if target == "deb":
        result = run(["sudo", "dpkg", "-i", str(package)])
        if result.returncode != 0:
            raise ScriptError("INSTALL_FAILED", f"dpkg -i {package} failed: {result.stderr.strip()}")
    elif target == "mac":
        mount = Path(tempfile.mkdtemp(prefix="or-install-mnt-"))
        attach = run(["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", str(mount), str(package)])
        if attach.returncode != 0:
            raise ScriptError("INSTALL_FAILED", f"hdiutil attach {package} failed: {attach.stderr.strip()}")
        try:
            candidates = list(mount.glob("*.app"))
            if not candidates:
                raise ScriptError("INSTALL_FAILED", f"the .dmg has no .app bundle: {mount}")
            destination = Path("/Applications") / candidates[0].name
            copy = run(["ditto", str(candidates[0]), str(destination)])
            if copy.returncode != 0:
                raise ScriptError("INSTALL_FAILED", f"ditto into /Applications failed: {copy.stderr.strip()}")
        finally:
            run(["hdiutil", "detach", str(mount), "-force"])
    else:
        result = run([str(package), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER"])
        if result.returncode != 0:
            raise ScriptError("INSTALL_FAILED", f"setup.exe failed: {result.stderr.strip()}")


def with_env(root: Path) -> dict:
    env = dict(os.environ)
    env.setdefault("OR_REPO_ROOT", str(root))
    return env


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="or_build_and_test.py",
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("target", choices=sorted(TARGETS), help="desktop target: deb, mac or windows")
    parser.add_argument("--out-dir", type=Path, help="directory the package is written to (passed to or build)")
    parser.add_argument("--install", action="store_true", help="after a passing test, install the package over this machine")
    parser.add_argument("--ssh", help="run build and test on a remote host (passed to both verbs)")
    parser.add_argument("--dry-run", action="store_true", help="preflight and plan only; build nothing")
    parser.add_argument("--plan", action="store_true", help="print the build plan only")
    parser.add_argument("--skip-codec-rebuild", action="store_true", help="reuse an already valid codec prefix")
    parser.add_argument("--fast", action="store_true", help="pass --fast to or test (heavy fixed-cost checks become skipped_fast)")
    parser.add_argument("--json", action="store_true", help="print the summary as JSON (default: JSON on stdout)")
    args = parser.parse_args(argv)

    if args.plan and args.ssh:
        print(
            json.dumps(
                {"schema_version": 1, "status": "plan", "error": "or build --plan does not take --ssh"},
                indent=2,
            )
        )
        return 2

    summary: dict = {
        "schema_version": 1,
        "target": args.target,
        "status": "fail",
        "build": None,
        "stage": None,
        "test": None,
        "installed": False,
        "error": None,
    }
    staging_dir: Path | None = None
    launcher_dir: Path | None = None
    try:
        _discover_ffmpeg_prefix()
        root = repository_root()
        or_path = or_binary(root)
        # On Windows a running executable cannot be overwritten: `or build`
        # rebuilds `target\release\or.exe`, so running it from there would make
        # the build fail with "failed to remove file ... Access is denied". Copy
        # it into a disposable dir and run the copy (the same rule the staged
        # app dir follows), so the build can replace the workspace binary.
        if os.name == "nt" or sys.platform == "win32":
            launcher_dir = Path(tempfile.mkdtemp(prefix="or-launcher-"))
            launcher = launcher_dir / or_path.name
            shutil.copy2(or_path, launcher)
            or_path = launcher

        # 1. Build. `--plan` stops here: nothing is built, staged or tested.
        build = run_build(or_path, root, args.target, args)
        summary["build"] = build
        if args.plan or args.dry_run:
            summary["status"] = "plan" if args.plan else "dry_run"
            print(json.dumps(summary, indent=2))
            return 0

        package = package_path(build)

        # 2. Stage a fresh app directory from the package just built.
        staging_dir = Path(tempfile.mkdtemp(prefix="or-build-test-"))
        if args.ssh:
            # The remote build produced the package on the remote machine, so the
            # staged test is done there too by `or test --ssh`; a local temp path
            # cannot hold a remote package path.
            stage_root = None
            summary["stage"] = {"mode": "remote", "package": package.name}
            app_dir = None
        else:
            app_dir = stage(args.target, package, staging_dir)
            summary["stage"] = {
                "mode": "staged",
                "package": str(package),
                "app_dir": str(app_dir),
                "staging": str(staging_dir),
            }

        # 3. Test the staged app.
        if args.ssh:
            os_target = TARGETS[args.target]["os"]
            default = INSTALL_DIRS[args.target]
            test_document = run_test(or_path, root, args.target, Path(default), args)
        else:
            test_document = run_test(or_path, root, args.target, app_dir, args)
        summary["test"] = test_document
        passed = (
            test_document.get("overall_status") == "pass"
            and summary.get("build", {}).get("status") == "pass"
        )

        # 4. Only after a green test, optionally install over the real machine.
        if passed and args.install and not args.ssh:
            install_package(args.target, package)
            summary["installed"] = True

        summary["status"] = "pass" if passed else "fail"
        if not passed:
            summary["error"] = "or test did not pass"
            print(json.dumps(summary, indent=2))
            return 1
        print(json.dumps(summary, indent=2))
        return 0
    except ScriptError as error:
        summary["status"] = "fail"
        summary["error"] = {"code": error.code, "message": error.message}
        print(json.dumps(summary, indent=2))
        return 1
    finally:
        # The staging directory is disposable: the canonical data folders, the
        # installed app and ~/OR Projects / ~/backups are never touched by it.
        if staging_dir is not None and staging_dir.exists():
            shutil.rmtree(staging_dir, ignore_errors=True)
        if launcher_dir is not None and launcher_dir.exists():
            shutil.rmtree(launcher_dir, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
