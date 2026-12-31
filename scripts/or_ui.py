#!/usr/bin/env python3
"""The OR agent-facing UI harness: observe and drive the real app by semantics.

One instrument for the interface dimension of OR's acceptance bar. It runs the
real application -- the real Rust host, the real command path -- on this macOS
host, on Linux (under Xvfb) or on the Android emulator, and answers five
questions:

  screens   which screens does the running app expose, and what does each one say?
  tree      what is the semantics tree right now (JSON plus the framework dump)?
  shot      one screenshot at the viewport the caller named, and its path.
  act       perform one action against a control named by key, label, role or text.
  run       execute a scenario file step by step and write the transcript.

Every action is semantic. A scenario names a widget key, a semantics label (exact
or regular expression), visible text, or a role; it never names a screen
coordinate, and this harness has no option that injects canonical project state.
The only host integration it replaces is the OS file picker, which a test cannot
drive: `integration_test/or_ui_scenario_test.dart` supplies a synthetic fixture
picker so an import journey is still a real import through the real command path.

Evidence classes this can establish, and what they are not:

* ``VERIFIED_SEMANTIC`` -- roles, labels, states, actions and keyboard
  reachability read from the Flutter semantics tree.
* ``VERIFIED_BEHAVIORAL`` -- a journey that ran through the real app and left the
  canonical project state the steps reported.
* ``VERIFIED_VISUAL`` -- a screenshot at a named viewport, theme and state.

It never establishes ``VERIFIED_NATIVE``: a Linux debug app under Xvfb is not an
installed package, and an emulator result is not a physical device. Timing
captured here is software-path evidence on this host and is never a GPU or
device performance claim.

Exit codes: 0 the scenario passed; 1 a step failed or a selector matched nothing;
2 the invocation or a scenario file is wrong; 3 the target could not be measured
on this host (no guest, no Xvfb, no built APK) -- BLOCKED, with the reason and the
command that would settle it.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "apps/or_app"
SCENARIO_RUNNER = "integration_test/or_ui_scenario_test.dart"
DRIVER = "test_driver/integration_test.dart"
LANE_DIR = APP / "build/local-lanes"
DEFAULT_REPORT_DIR = APP / "build/ui-harness"
ANDROID_APP_ID = "io.github.huou07.or_app"
ANDROID_SERIAL = os.environ.get("OR_ANDROID_DEVICE_ID", "emulator-5580")
GUEST_SCENARIO = "files/or-ui-scenario.json"
GUEST_ARTIFACTS = "files/or-ui-artifacts"
DEFAULT_VIEWPORT = (1280, 800)
LINUX_BUDGET_SECONDS = 900
# A macOS desktop test builds the app bundle through Xcode on first use, so the
# budget covers a cold build plus the journey itself.
MACOS_BUDGET_SECONDS = 1800
# A Windows desktop test builds the runner through MSBuild on first use.
WINDOWS_BUDGET_SECONDS = 1800
ANDROID_BUDGET_SECONDS = 1800


class Blocked(Exception):
    """The host cannot produce an honest result for this target."""

    def __init__(self, reason: str, settle: str) -> None:
        super().__init__(reason)
        self.reason = reason
        self.settle = settle


class ScenarioError(Exception):
    """The invocation or the scenario file is wrong."""


# -- scenario construction -------------------------------------------------
def scenario(name: str, steps: list[dict], *, screens: bool = False,
             viewport: tuple[int, int] | None = None,
             fixtures: list[str] | None = None,
             continue_on_failure: bool = False) -> dict:
    return {
        "name": name,
        "harness": "or_ui",
        "screens": screens,
        "continue_on_failure": continue_on_failure,
        "viewport": {"width": (viewport or DEFAULT_VIEWPORT)[0],
                     "height": (viewport or DEFAULT_VIEWPORT)[1]},
        "fixtures": fixtures or [],
        "steps": steps,
    }


def load_scenario(path: Path) -> dict:
    if not path.is_file():
        raise ScenarioError(f"no such scenario file: {path}")
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as error:
        raise ScenarioError(f"{path} is not JSON: {error}") from error
    if not isinstance(payload, dict):
        raise ScenarioError(f"{path} must contain a JSON object")
    if not payload.get("name"):
        payload["name"] = path.stem
    if not isinstance(payload.get("steps"), list) or not payload["steps"]:
        raise ScenarioError(f"{path} has no steps")
    hosts = payload.get("hosts")
    if hosts is not None and (
        not isinstance(hosts, list)
        or not hosts
        or any(host not in HARNESS_TARGETS for host in hosts)
    ):
        raise ScenarioError(
            f"{path}: hosts must be a non-empty list drawn from "
            + ", ".join(sorted(HARNESS_TARGETS))
        )
    requires = payload.get("requires")
    if requires is not None:
        if not isinstance(requires, dict):
            raise ScenarioError(f"{path}: requires must be an object")
        companions = requires.get("companion", {})
        if not isinstance(companions, dict) or any(
            state not in COMPANION_STATES for state in companions.values()
        ):
            raise ScenarioError(
                f"{path}: requires.companion maps a tool to "
                + " or ".join(sorted(COMPANION_STATES))
            )
        provider = requires.get("provider")
        if provider is not None and provider != "live":
            raise ScenarioError(f"{path}: requires.provider is \"live\" or absent")
        local_tts = requires.get("local_tts")
        if local_tts is not None and local_tts is not True:
            raise ScenarioError(f"{path}: requires.local_tts is true or absent")
        speech = requires.get("speech", {})
        if (
            not isinstance(speech, dict)
            or any(kind not in SPEECH_KINDS for kind in speech)
            or any(state not in SPEECH_STATES for state in speech.values())
        ):
            raise ScenarioError(
                f"{path}: requires.speech maps "
                + " or ".join(SPEECH_KINDS)
                + " to "
                + " or ".join(sorted(SPEECH_STATES))
            )
    for index, step in enumerate(payload["steps"]):
        if not isinstance(step, dict) or not step.get("op"):
            raise ScenarioError(f"{path}: step {index} has no op")
    return payload


# -- host preparation ------------------------------------------------------
def linux_wayland_display() -> str:
    """The Weston socket this run should attach to, when there is one.

    A headless Weston session renders through Mesa GL on the real GPU, which is
    what the Debian host is measured on; Xvfb with software GL is the fallback
    for a host without one. The runbook in docs/operations/local-lab.md
    starts the compositor and exports this variable.
    """
    return os.environ.get("OR_UI_WAYLAND_DISPLAY", "").strip()


def require_linux_tools() -> None:
    tools = ["flutter"]
    if not linux_wayland_display():
        tools.append("xvfb-run")
    missing = [tool for tool in tools if not shutil.which(tool)]
    if missing:
        raise Blocked(
            "missing required tool(s) on PATH: " + ", ".join(missing),
            "install the missing tool; this harness does not change host privileges",
        )


def require_guest() -> None:
    adb = shutil.which("adb")
    if not adb:
        raise Blocked("adb is not on PATH", "install the Android platform tools")
    completed = subprocess.run([adb, "-s", ANDROID_SERIAL, "get-state"],
                               capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30)
    if completed.stdout.strip() != "device":
        raise Blocked(
            f"the dedicated guest {ANDROID_SERIAL} is not running "
            f"(adb get-state said {completed.stdout.strip() or completed.stderr.strip()!r})",
            "bash scripts/start-android-emulator.sh  # then rerun this harness",
        )


FFMPEG_CACHE_PREFIX = Path.home() / (
    "Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install"
)


def stage_macos_ffmpeg() -> list[str]:
    """Copy the cached FFmpeg dylibs into the debug bundle, and say what was copied.

    A plain `flutter build macos --debug` (and the `flutter test -d macos` this
    harness uses) links `or_app_bridge` against `@rpath/libavutil.60.dylib` and
    stages no libraries, so the app dies at `RustLib.init` with

        Failed to load dynamic library 'or_app_bridge.framework/or_app_bridge':
        Library not loaded: @rpath/libavutil.60.dylib

    and the harness reports `Failed to foreground app; open returned 1`, which
    reads as a window-server problem and is nothing of the kind. Only
    `scripts/package_local_macos_app.sh` copies the dylibs, and it exists for the
    RELEASE bundle, so every GUI journey on a freshly built debug app failed until
    this step existed. `open` does not pass the caller's environment through, so
    `DYLD_FALLBACK_LIBRARY_PATH` cannot be the fix here.

    Copying beside the framework is what the release bundle does, so it needs no
    rpath change: dyld looks in the framework's own directory for a dependency
    named `@rpath/libavutil.60.dylib` when the framework's LC_RPATH includes
    `@loader_path`. Returns one line per copied file, for the run log.
    """
    bundle = APP / "build/macos/Build/Products/Debug/or_app.app"
    frameworks = bundle / "Contents/Frameworks"
    if not frameworks.is_dir():
        return []
    source = FFMPEG_CACHE_PREFIX / "lib"
    if not source.is_dir():
        return []
    copied: list[str] = []
    for library in sorted(source.glob("lib*.dylib")):
        target = frameworks / library.name
        # `shutil.copy2` keeps the ABI-carrying names distinct: libavutil.60.dylib
        # is the name the bridge links against and the other two spellings are
        # what a developer's own FFmpeg may have written into the bundle earlier.
        shutil.copy2(library, target)
        copied.append(library.name)
    return copied


def require_macos_tools() -> None:
    """The macOS lane drives the real desktop app through `flutter test -d macos`.

    It needs the same toolchain the app itself is built with; a missing tool is
    BLOCKED with the command that would settle it, never a scenario failure.
    """
    if sys.platform != "darwin":
        raise Blocked(
            "the macos target only runs on a macOS host",
            "run this harness on the owner-authorized Mac, or use --target linux",
        )
    missing = [tool for tool in ("flutter", "xcodebuild") if not shutil.which(tool)]
    if missing:
        raise Blocked(
            "missing required tool(s) on PATH: " + ", ".join(missing),
            "install Xcode command line tools and Flutter; this harness does not "
            "change host privileges",
        )
    if not (APP / ".dart_tool/package_config.json").is_file():
        raise Blocked(
            "apps/or_app has no resolved package config",
            "cd apps/or_app && flutter pub get  # then rerun this harness",
        )


def adb(*args: str, capture: bool = True) -> subprocess.CompletedProcess[str]:
    command = ["adb", "-s", ANDROID_SERIAL, *args]
    return subprocess.run(command, capture_output=capture, text=True, encoding="utf-8", errors="replace", timeout=300)


def ensure_ui_apk() -> Path:
    """The scenario runner is its own Android entrypoint, so it needs its own APK."""
    apk = LANE_DIR / "android-case-apks/ui.apk"
    if apk.is_file() and apk.stat().st_size > 0:
        return apk
    raise Blocked(
        f"no built UI harness APK at {apk}",
        "bash scripts/build_android_case_apks.sh apps/or_app/build/local-lanes/"
        "android-case-apks  # builds ui.apk with the other cases",
    )


# Every host this harness can drive. A scenario may narrow this with `hosts`.
HARNESS_TARGETS = frozenset({"macos", "linux", "windows", "android"})


def require_supported_host(payload: dict, target: str) -> None:
    """Refuses a scenario on a host its own text says it cannot run on.

    `speech-runtime-install` describes installing the speech engine on the hosts
    whose package does not ship one, and says macOS is excluded because the
    engine is inside the bundle there. Nothing enforced that, so a sweep ran it
    on macOS, where no Install control exists, and it hung for four minutes
    inside a download dialog before failing. A declaration the runner ignores is
    worse than no declaration: it looks like coverage.
    """
    hosts = payload.get("hosts")
    if hosts is None or target in hosts:
        return
    raise Blocked(
        f"this scenario declares hosts={','.join(hosts)} and not {target}",
        f"run it on one of {', '.join(hosts)} instead",
    )


# The two states a companion row can be in as far as a journey cares. A tool that
# answered is `ready`; one whose folder is empty, absent, or holding a failed install
# is `missing` (the CLI collapses `broken` into `missing` for this purpose, because a
# journey cannot tell them apart on screen either -- both offer Setup).
COMPANION_STATES = frozenset({"ready", "missing"})

# The two states a speech row can be in. `installed` is the state the RuntimeSetupPanel
# renders a remove control for; `absent` is the state it renders an install button for.
# They are mutually exclusive IN THE PANEL -- `if (!ready && !_canRemoveSpeech &&
# !engineInstalled)` guards Install, `if (_canRemoveSpeech)` guards Remove -- which is
# why a journey that asserts one is asserting the absence of the other.
SPEECH_STATES = frozenset({"installed", "absent"})

# `speech-runtime` is the whisper engine the build spawns and `speech-model` is a
# downloaded ggml artifact; they live in different folders and are installed by
# different buttons, so a journey names whichever it needs.
SPEECH_KINDS = ("speech-runtime", "speech-model")


def speech_state(kind: str) -> str | None:
    """Whether this machine has an installed speech runtime or a downloaded model.

    Read from the two folders the app itself reads -- `speechRuntimeDirectory` and
    `model_store_root` (`crates/or_app_bridge/src/transcription.rs:964`) -- because
    asking the app would mean launching it before the precondition is known, which is
    the ordering this whole mechanism exists to avoid.

    `speech-runtime` counts as installed only when the app's own record of what it put
    there exists (`.or-speech-install.json`, `_installManifest` in
    `apps/or_app/lib/updates/resource_center.dart:364`), because that record is what the
    Remove control needs: a runtime copied in by hand offers no Remove, and calling that
    "installed" would refuse a journey for the wrong reason.

    None means "this host cannot answer", and no caller refuses on None.
    """
    root = app_data_directory()
    if root is None:
        return None
    if kind == "speech-runtime":
        manifest = root / "speech-runtime" / ".or-speech-install.json"
        return "installed" if manifest.is_file() else "absent"
    models = root / "Models"
    if not models.is_dir():
        return "absent"
    try:
        present = any(models.glob("*.model"))
    except OSError:
        return None
    return "installed" if present else "absent"


def app_data_directory() -> Path | None:
    """The per-user folder the app keeps its stores in, per `HostPlatform`.

    Mirrors `apps/or_app/lib/support/host_platform.dart`'s `appDataDirectory` rule,
    including the one `OR_DATA_ROOT` override, rather than guessing: the
    harness and the app must agree about where a downloaded model lives, or a
    precondition would answer about a folder nobody reads.
    """
    override = os.environ.get("OR_DATA_ROOT")
    if override:
        return Path(override)
    home = Path.home()
    if sys.platform == "darwin":
        return home / "Library" / "Application Support" / "io.github.huou07.orApp"
    if sys.platform.startswith("win"):
        local = os.environ.get("LOCALAPPDATA")
        root = Path(local) if local else home / "AppData" / "Local"
        return root / "io.github.huou07.orApp"
    data = os.environ.get("XDG_DATA_HOME")
    root = Path(data) if data else home / ".local" / "share"
    return root / "opencut-reinforced"


def local_tts_answer(port: int = 8000) -> bool:
    """Whether something is listening and answering `/health` on the named port.

    `voiceover-local` narrates through the local (keyless) speech server and fails at
    step 19 waiting for `Connected` when there is none -- a message that reads as a
    dialog defect and is a missing precondition. The stand-in is committed
    (`scripts/fake_local_tts.py`, documented in `docs/operations/ui-harness.md`), so
    the refusal can name the command instead of describing the symptom.

    A one-second socket probe, not a retry loop: either a server is up or the journey
    cannot start, and waiting would just move the timeout.
    """
    try:
        connection = socket.create_connection(("127.0.0.1", port), timeout=1)
    except OSError:
        return False
    try:
        connection.sendall(
            f"GET /health HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n".encode()
        )
        answer = connection.recv(64)
    except OSError:
        return False
    finally:
        connection.close()
    return b"200" in answer.split(b"\r\n", 1)[0]


def require_local_tts(payload: dict) -> None:
    """Refuses a journey whose local speech server is not answering."""
    wanted = (payload.get("requires") or {}).get("local_tts")
    if not wanted:
        return
    if local_tts_answer():
        return
    raise Blocked(
        f"this scenario needs a local speech server answering on 127.0.0.1:{8000}, "
        "and nothing is listening there",
        "python3 scripts/fake_local_tts.py --port 8000 --log /tmp/fake-tts.log "
        "# then rerun this harness",
    )


def require_live_provider(payload: dict) -> None:
    """Refuses a journey whose answer comes from a live model provider.

    `assistant-edit` and `assistant-motion` ask a real DeepSeek Harness session to
    edit the project over MCP, and their last steps wait for what the MODEL said:
    `no control labelled /.*Hello from AI.*/ appeared within 120000ms`. That is not a
    product verdict and never can be -- `docs/operations/ui-harness.md` already says
    "run it where a model is configured, not as a regression check", and nothing
    enforced it, so a sweep on a host with no provider spent 120 s and reported a
    failure beside the journeys that are verdicts.

    Opt IN by name: `OR_UI_LIVE_PROVIDER=1`. Opting in is a deliberate act with a
    bill attached, which is the right shape for a lane that reaches the network.
    """
    wanted = (payload.get("requires") or {}).get("provider")
    if not wanted:
        return
    if os.environ.get("OR_UI_LIVE_PROVIDER") == "1":
        return
    raise Blocked(
        "this scenario's answer comes from a live model provider, which no sweep can "
        "hold constant",
        "export OR_UI_LIVE_PROVIDER=1 and run it where a model is configured; it is "
        "not a regression check",
    )


def speech_mismatch(wanted: dict[str, str], observed: dict[str, str]) -> str | None:
    """The first speech row whose state is not what the scenario declared, in words."""
    for kind, state in sorted(wanted.items()):
        actual = observed.get(kind, "absent")
        if actual != state:
            return (
                f"this scenario needs {kind} to be {state}, and it is {actual} "
                f"in {app_data_directory()}"
            )
    return None


def require_speech_state(payload: dict) -> None:
    """Refuses a journey whose speech precondition this machine does not meet.

    `speech-model-manager` says so in prose -- "one speech model is already downloaded,
    so the picker offers its remove control" -- and then asserts
    `speech-model-remove-whisper-small-multilingual`. On a host whose downloaded model is
    Base that control does not exist, and the failure reads as a broken picker:
    `no widget matched {key: speech-model-remove-whisper-small-multilingual}`. The panel
    was right; the scenario asserted machine state nothing checked. `speech-runtime-install`
    is the mirror image: it asserts `tools-speech-install` exists, which the panel only
    draws while `!_canRemoveSpeech && !engineInstalled` -- so on this host, which has an
    installed runtime, it fails at step 4 with
    `no widget matched {key: tools-speech-install}`.

    The `precondition` prose these journeys carried was the same unenforced declaration
    as `requires.companion` before it was read, and the same as `hosts` before that.
    """
    wanted = (payload.get("requires") or {}).get("speech") or {}
    if not wanted:
        return
    observed = {}
    for kind in wanted:
        state = speech_state(kind)
        if state is None:
            return
        observed[kind] = state
    mismatch = speech_mismatch(wanted, observed)
    if mismatch is None:
        return
    declared = ", ".join(f"{kind}={wanted[kind]}" for kind in sorted(wanted))
    raise Blocked(
        mismatch,
        "run this scenario on a host set up that way, or point XDG_DATA_HOME (Linux) / "
        f"HOME (macOS) at a speech store in that state (declared: {declared})",
    )


def companion_states() -> dict[str, str] | None:
    """What `or tools list --json` says about this machine, or None without a CLI.

    The harness already names the built CLI to the app for the assistant journeys;
    this reads the same answer for the catalog. It never installs anything: the
    repo's rule is that a verification lane does not change host privileges, and
    `npm i puppeteer-lottie` is 500 MB of host mutation.
    """
    for candidate in ("target/debug/or", "target/release/or"):
        built = ROOT / candidate
        if not built.is_file():
            continue
        completed = subprocess.run(
            [str(built), "tools", "list", "--json"],
            cwd=str(ROOT), capture_output=True, text=True,
            encoding="utf-8", errors="replace", timeout=120,
        )
        if completed.returncode != 0:
            return None
        try:
            listing = json.loads(completed.stdout)
        except json.JSONDecodeError:
            return None
        return {
            str(tool.get("id")): str(tool.get("state"))
            for tool in listing.get("tools", [])
        }
    return None


def companion_mismatch(wanted: dict[str, str], observed: dict[str, str]) -> str | None:
    """The first tool whose state is not what the scenario declared, in words."""
    for tool, state in sorted(wanted.items()):
        actual = observed.get(tool, "missing")
        if actual != state:
            return (
                f"this scenario needs {tool} to be {state}, and it is {actual} "
                f"in {or_companion_root()}"
            )
    return None


def or_companion_root() -> str:
    """Where the CLI keeps companions, so the refusal names a path a person can look at."""
    return os.environ.get("OR_COMPANION_ROOT") or str(Path.home() / ".or" / "companions")


def require_companion_state(payload: dict) -> None:
    """Refuses a journey whose companion precondition this machine does not meet.

    `companion-lottie-run` starts the Lottie renderer's job, `companion-tools-catalog`
    and `companion-install-uninstall` assert that glTF is NOT installed. All three are
    correct on a host set up for them and all three FAIL on a host that is not --
    `expect not_found: no widget matched {key: companion-tool-gltf-setup}` is a true
    statement about a machine where glTF is already there, and reads as a product
    defect in the sweep. The `precondition` field these scenarios carried was prose
    that nothing enforced, which is the same shape of bug as `hosts` before it was
    checked.

    A missing CLI is not a refusal: a host with no built binary already gets a
    different, honest answer from whichever runner it reaches.
    """
    wanted = (payload.get("requires") or {}).get("companion") or {}
    if not wanted:
        return
    observed = companion_states()
    if observed is None:
        return
    mismatch = companion_mismatch(wanted, observed)
    if mismatch is None:
        return
    state = ", ".join(f"{tool}={wanted[tool]}" for tool in sorted(wanted))
    raise Blocked(
        mismatch,
        "run this scenario on a host set up that way, or set OR_COMPANION_ROOT to "
        f"a folder that holds only the companions it needs (declared: {state})",
    )


def reset_run_stores(report_dir: Path) -> None:
    """Removes the stores a previous run of the same scenario left behind.

    Every run owns its own preset and usage folders under the report directory, so
    a scenario can never touch the person's real ones — but the folder is the SAME
    path on every run, and nothing cleared it. A second run therefore started with
    the first run's state: `effect-favourites` asserts that no FAVOURITES group is
    drawn before a star is pressed, and on the second run in a row it was, because
    `temperature` was still starred; `effect-preset` asserts the look it saves is
    not there yet, and on the second run it was.

    Both read exactly like product defects — a group that draws itself, a look that
    appears from nowhere — and both were reported as such by a sweep that ran every
    scenario twice. A scenario is written to start from nothing, so the harness
    starts it from nothing rather than trusting the last run's leftovers.
    """
    for name in ("presets", "usage"):
        folder = report_dir / name
        if folder.exists():
            shutil.rmtree(folder, ignore_errors=True)


def stage_fixtures(payload: dict, report_dir: Path) -> None:
    """Copy host fixtures into the report directory before the app reads them.

    The scenario runs inside the app's own process, which macOS may refuse to
    let read the repository (TCC protects Documents for unsigned processes).
    Staging the bytes first keeps the import path real — the picker still hands
    the app a file on disk — without depending on the app's file grants.
    """
    fixtures = payload.get("fixtures") or []
    if not fixtures:
        return
    staged_dir = report_dir / "fixtures"
    staged_dir.mkdir(parents=True, exist_ok=True)
    staged: list[str] = []
    for fixture in fixtures:
        text = str(fixture)
        # `input:` stages the file a companion job's dialog answers and
        # `recovery:` stages the sidecar a crashed session leaves beside its
        # project; both need staging because the app still reads them from disk.
        prefix = next(
            (name for name in ("input:", "recovery:", "lut:", "copy:") if text.startswith(name)),
            "copy:",
        )
        if text.startswith(prefix):
            source = Path(text[len(prefix) :])
            if not source.is_absolute():
                source = ROOT / source
            if source.is_file():
                target = staged_dir / source.name
                shutil.copyfile(source, target)
                # A companion tool's record describes the file it sits beside,
                # so staging the fixture stages its provenance too. Copying the
                # media alone would turn a rendered result into a plain import.
                record = source.with_name(source.name + ".orprovenance.json")
                if record.is_file():
                    shutil.copyfile(
                        record, target.with_name(target.name + ".orprovenance.json")
                    )
                staged.append(f"{prefix}{target}")
                continue
            # A declared fixture that does not exist is BLOCKED, not a pass-through.
            #
            # It used to print one stderr line and hand the scenario the missing
            # path, so the scenario failed on the first control that depended on the
            # content: `production-export` waits for `542 clips` and reported
            # `step 3 (wait_label) timeout … no control labelled /542 clips/ appeared
            # within 60000ms`, which reads as a project-open failure and is a file
            # that stopped existing. A scenario is a claim about the app; it cannot
            # be judged on a machine that does not have what it names.
            raise Blocked(
                f"a declared fixture is missing: {source}",
                "recreate it (see the evidence page that first produced it) or run "
                "this scenario on a host that has it; the app was never asked to "
                "open it",
            )
        staged.append(text)
    payload["fixtures"] = staged


# -- execution -------------------------------------------------------------
def failure_reason(steps: list[dict], completed, target: str) -> str:
    """One sentence naming the STEP that failed, or the tail of the log.

    The transcript every runner already writes holds the failing step, its op and
    its detail, and the macOS and Android runners said so. Linux and Windows did
    not: they answered

        the scenario runner exited 1:   Test failed. See exception logs above. |
        The test description was: OR UI scenario |    | 00:08 +0 -1: (tearDownAll)

    which names the harness and nothing about the app. Every sweep runs on Linux,
    so that is the host where a person most needs the sentence -- and in practice
    the report.json beside it already held `step 9 (expect_text) not_found no
    visible text "Choose a file and run…"`, which is the whole answer. A runner
    that writes the diagnosis to a file and prints a shrug costs a reader a file
    read per failure and hides the diagnosis from anyone reading a log.
    """
    failing = [
        (step.get("index", position), step) for position, step in enumerate(steps)
        if step.get("status") != "ok"
    ]
    if failing:
        index, step = failing[0]
        detail = step.get("detail") or step.get("error") or step.get("reason") or ""
        # The selector is named only when the step had one: a `pump`, a `shot` or
        # a `key` names no widget, and printing `None` in its place is a word the
        # reader has to translate. The shape stays `<op> <status>: <selector> -
        # <detail>` because a lane asserts `step 9 (expect_text) not_found`
        # (`scripts/test_or_ui.py`, `test_every_runner_names_the_step_that_failed`),
        # which is the format the macOS runner has always answered.
        selector = step.get("selector")
        where = f"{selector} - " if selector else ""
        return (
            f"step {index} ({step.get('op')}) {step.get('status')}: "
            f"{where}{detail}"
        ).strip()
    tail = [line for line in (completed.stdout + completed.stderr).splitlines() if line.strip()][-8:]
    return f"the {target} runner exited {completed.returncode}: " + " | ".join(tail)


def run_linux(payload: dict, report_dir: Path) -> int:
    require_linux_tools()
    report_dir.mkdir(parents=True, exist_ok=True)
    reset_run_stores(report_dir)
    stage_fixtures(payload, report_dir)
    scenario_path = report_dir / "scenario.json"
    scenario_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    artifacts = report_dir / "artifacts"
    if artifacts.exists():
        shutil.rmtree(artifacts)
    artifacts.mkdir(parents=True)

    environment = dict(
        os.environ,
        OR_UI_SCENARIO_FILE=str(scenario_path),
        OR_UI_ARTIFACT_DIR=str(artifacts),
        # A scenario that types a file path names it as $OR_UI_ROOT/..., which the
        # runner expands from this value; the path then holds on every host.
        GITHUB_WORKSPACE=str(ROOT),
        # A scenario that saves or applies a look, or stars an effect, must not
        # read or write the person's real stores, so every run owns both under
        # the report directory.
        OR_PRESET_ROOT=str(report_dir / "presets"),
        OR_USAGE_ROOT=str(report_dir / "usage"),
    )
    wayland = linux_wayland_display()
    if wayland:
        # Mesa GL on the real device, not llvmpipe: software rendering makes a
        # GPU measurement meaningless and is not what the host was verified on.
        environment["WAYLAND_DISPLAY"] = wayland
        environment["GDK_BACKEND"] = "wayland"
        environment.pop("LIBGL_ALWAYS_SOFTWARE", None)
    else:
        environment["LIBGL_ALWAYS_SOFTWARE"] = "1"
        environment["GDK_BACKEND"] = "x11"
    # The preflight entry point is reused, not reimplemented: it stages the
    # project-local Cargo/pub caches, mirrors a writable Flutter SDK, scopes the
    # bridge's Rust toolchain manifest to this host and restores it byte for
    # byte, and holds the one shared native lock.
    runner = f"flutter --no-version-check test --no-pub -d linux {SCENARIO_RUNNER}"
    inner = (
        "flutter --no-version-check pub get --offline --enforce-lockfile && "
        + (runner if wayland else f"xvfb-run -a -s '-screen 0 1440x900x24' {runner}")
    )
    command = [sys.executable, str(ROOT / "scripts/run_linux_ui_preflight.py"),
               "--exec", "--", "bash", "-c", inner]
    completed = subprocess.run(command, cwd=ROOT, env=environment,
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=LINUX_BUDGET_SECONDS)
    (report_dir / "run.log").write_text(
        f"$ {' '.join(command)}\n{completed.stdout}\n{completed.stderr}\n",
        encoding="utf-8")
    if completed.returncode == 3:
        # The preflight classifies a host precondition as exit 3: insufficient
        # RAM or disk, a missing tool, or another lane holding the shared native
        # UI lock. That is BLOCKED with a settle command, never a scenario FAIL.
        detail = [line for line in (completed.stdout + completed.stderr).splitlines()
                  if line.strip()]
        raise Blocked(
            detail[-1].strip() if detail else "the Linux preflight reported BLOCKED",
            "free the named precondition (see the run log) and rerun this harness",
        )
    if completed.returncode != 0:
        steps = read_transcript(artifacts, payload["name"]).get("steps", [])
        payload_out = {
            "harness": "or_ui", "target": "linux", "result": "FAIL",
            "reason": failure_reason(steps, completed, "linux"),
            "log": str(report_dir / "run.log"),
            "steps": steps,
        }
        (report_dir / "report.json").write_text(json.dumps(payload_out, indent=2) + "\n")
        print(f"RESULT: OR_UI=FAIL ({payload['name']})")
        print(payload_out["reason"])
        return 1
    return finish(report_dir, artifacts, payload, "linux")


def run_macos(payload: dict, report_dir: Path) -> int:
    """Drive the real macOS app: one integration_test run builds and launches it."""
    require_macos_tools()
    report_dir.mkdir(parents=True, exist_ok=True)
    reset_run_stores(report_dir)
    stage_fixtures(payload, report_dir)
    scenario_path = report_dir / "scenario.json"
    scenario_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    artifacts = report_dir / "artifacts"
    if artifacts.exists():
        shutil.rmtree(artifacts)
    artifacts.mkdir(parents=True)

    environment = dict(
        os.environ,
        OR_UI_SCENARIO_FILE=str(scenario_path),
        OR_UI_ARTIFACT_DIR=str(artifacts),
        GITHUB_WORKSPACE=str(ROOT),
        # A scenario that saves or applies a look, or stars an effect, must not
        # read or write the person's real stores, so every run owns both under
        # the report directory.
        OR_PRESET_ROOT=str(report_dir / "presets"),
        OR_USAGE_ROOT=str(report_dir / "usage"),
    )
    # The debug app has no packaged CLI beside it, and its working directory is
    # not the checkout, so the assistant scenario needs the built CLI named.
    for candidate in ("target/debug/or", "target/release/or"):
        built = ROOT / candidate
        if built.is_file():
            environment.setdefault("OR_CLI_PATH", str(built))
            break
    staged = stage_macos_ffmpeg()
    command = ["flutter", "--no-version-check", "test", "--no-pub", "-d", "macos",
               SCENARIO_RUNNER]
    completed = subprocess.run(command, cwd=str(APP), env=environment,
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=MACOS_BUDGET_SECONDS)
    log = (f"$ {' '.join(command)}\nexit {completed.returncode}\n"
           f"{completed.stdout}\n{completed.stderr}\n")
    if staged:
        log = (f"staged {len(staged)} FFmpeg dylibs into the debug bundle\n"
               + log)
    # The host tooling intermittently refuses to foreground the freshly built
    # app ("open returned 1") and the run dies before the first step, which says
    # nothing about the app or the scenario. Retry that launch failure once with a
    # clean artifact directory instead of reporting it as the scenario's verdict.
    if (
        completed.returncode != 0
        and "Failed to foreground app" in (completed.stderr + completed.stdout)
        and not read_transcript(artifacts, payload["name"]).get("steps")
    ):
        shutil.rmtree(artifacts)
        artifacts.mkdir(parents=True)
        completed = subprocess.run(command, cwd=str(APP), env=environment,
                                   capture_output=True, text=True, encoding="utf-8", errors="replace",
                                   timeout=MACOS_BUDGET_SECONDS)
        log = (log + "\n--- retried after a launch failure ---\n"
               f"$ {' '.join(command)}\n{completed.stdout}\n{completed.stderr}\n")
    (report_dir / "run.log").write_text(log, encoding="utf-8")
    if completed.returncode != 0:
        # `flutter test` on macOS fails its teardown when the tool cannot bring the
        # host window forward ("Failed to foreground app; open returned 1"), which
        # says nothing about the scenario. The transcript is the observation, so a
        # complete run with no failing step is a pass even when the runner exits
        # non-zero for that reason; anything else keeps the failure.
        transcript = read_transcript(artifacts, payload["name"])
        steps = transcript.get("steps", [])
        # The host tool exits with 1 or 2 for this, depending on how the window
        # server refused the request, so the code alone cannot separate a tooling
        # artefact from a real failure; the complete transcript can.
        teardown_only = (
            completed.returncode != 0
            and steps
            and all(step.get("status") == "ok" for step in steps)
            and "Failed to foreground app" in (completed.stderr + completed.stdout)
        )
        if teardown_only:
            passed = finish(report_dir, artifacts, payload, "macos")
            return passed
        steps = read_transcript(artifacts, payload["name"]).get("steps", [])
        reason_text = failure_reason(steps, completed, "macos")
        payload_out = {
            "harness": "or_ui", "target": "macos", "result": "FAIL",
            "reason": reason_text,
            "log": str(report_dir / "run.log"),
            "steps": steps,
        }
        (report_dir / "report.json").write_text(json.dumps(payload_out, indent=2) + "\n")
        print(f"RESULT: OR_UI=FAIL ({payload['name']})")
        print(payload_out["reason"])
        return 1
    return finish(report_dir, artifacts, payload, "macos")



def windows_flutter() -> str | None:
    """Find the Flutter entry point; it is a `.bat` file on a Windows host.

    `subprocess` hands the name to CreateProcess, which does not consult
    `PATHEXT`, so a bare "flutter" never resolves here even when the SDK is on
    PATH.
    """
    for name in ("flutter.bat", "flutter.exe", "flutter"):
        found = shutil.which(name)
        if found:
            return found
    return None


def run_windows(payload: dict, report_dir: Path) -> int:
    """Drive the real Windows app: one integration_test run builds and launches it."""
    report_dir.mkdir(parents=True, exist_ok=True)
    reset_run_stores(report_dir)
    stage_fixtures(payload, report_dir)
    scenario_path = report_dir / "scenario.json"
    scenario_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    artifacts = report_dir / "artifacts"
    if artifacts.exists():
        shutil.rmtree(artifacts)
    artifacts.mkdir(parents=True)

    environment = dict(
        os.environ,
        OR_UI_SCENARIO_FILE=str(scenario_path),
        OR_UI_ARTIFACT_DIR=str(artifacts),
        GITHUB_WORKSPACE=str(ROOT),
        # A scenario that saves or applies a look, or stars an effect, must not
        # read or write the person's real stores, so every run owns both under
        # the report directory.
        OR_PRESET_ROOT=str(report_dir / "presets"),
        OR_USAGE_ROOT=str(report_dir / "usage"),
    )
    # The bridge links FFmpeg as shared libraries, so the freshly tested app
    # needs them beside it or on PATH. A packaged build ships them; a debug run
    # borrows the prefix the lane built or the one named here.
    prefix = os.environ.get("FFMPEG_INSTALL_PREFIX") or os.environ.get("OR_FFMPEG_PREFIX")
    if prefix:
        for candidate in (Path(prefix) / "bin", Path(prefix)):
            if (candidate / "avcodec-62.dll").is_file() or list(candidate.glob("avcodec-*.dll")):
                environment["PATH"] = str(candidate) + os.pathsep + environment.get("PATH", "")
                break
    # The debug app has no packaged CLI beside it, so an assistant scenario needs
    # the built one named.
    built = ROOT / "target" / "debug" / "or.exe"
    if built.is_file():
        environment.setdefault("OR_CLI_PATH", str(built))
    flutter = windows_flutter()
    if flutter is None:
        raise Blocked("the Flutter tool is not on PATH",
                      "run this harness on the Windows host with Flutter installed")
    command = [flutter, "--no-version-check", "test", "--no-pub", "-d", "windows",
               SCENARIO_RUNNER]
    completed = subprocess.run(command, cwd=str(APP), env=environment,
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=WINDOWS_BUDGET_SECONDS)
    (report_dir / "run.log").write_text(
        f"$ {' '.join(command)}\nexit {completed.returncode}\n"
        f"{completed.stdout}\n{completed.stderr}\n", encoding="utf-8")
    if completed.returncode != 0:
        steps = read_transcript(artifacts, payload["name"]).get("steps", [])
        reason_text = failure_reason(steps, completed, "windows")
        payload_out = {
            "harness": "or_ui", "target": "windows", "result": "FAIL",
            "reason": reason_text,
            "log": str(report_dir / "run.log"),
            "steps": steps,
        }
        (report_dir / "report.json").write_text(json.dumps(payload_out, indent=2) + "\n")
        print(f"RESULT: OR_UI=FAIL ({payload['name']})")
        print(payload_out["reason"])
        return 1
    return finish(report_dir, artifacts, payload, "windows")


def read_transcript(artifacts: Path, name: str) -> dict:
    path = artifacts / f"{name}.json"
    if not path.is_file():
        return {}
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return {}


def run_android(payload: dict, report_dir: Path) -> int:
    require_guest()
    apk = ensure_ui_apk()
    report_dir.mkdir(parents=True, exist_ok=True)
    artifacts = report_dir / "artifacts"
    if artifacts.exists():
        shutil.rmtree(artifacts)
    artifacts.mkdir(parents=True)

    # The scenario travels to the app-private files directory, which outlives an
    # install and is readable by the app without a permission grant.
    staged = report_dir / "scenario.json"
    staged.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    adb("push", str(staged), "/data/local/tmp/or-ui-scenario.json")
    adb("shell", "run-as", ANDROID_APP_ID, "mkdir", "-p", "files")
    adb("shell", "run-as", ANDROID_APP_ID, "rm", "-rf", GUEST_ARTIFACTS)
    adb("shell", "run-as", ANDROID_APP_ID, "cp",
        "/data/local/tmp/or-ui-scenario.json", GUEST_SCENARIO)
    installed = adb("install", "-r", str(apk))
    if installed.returncode != 0:
        raise Blocked(
            f"adb could not install {apk}: {installed.stderr.strip()[:400]}",
            "adb devices -l  # and check the guest is settled",
        )

    environment = dict(os.environ, GITHUB_WORKSPACE=str(ROOT))
    command = [
        "flutter", "drive", f"--driver={DRIVER}", f"--target={SCENARIO_RUNNER}",
        "-d", ANDROID_SERIAL, "--no-dds", f"--use-application-binary={apk}",
    ]
    completed = subprocess.run(command, cwd=APP, env=environment,
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=ANDROID_BUDGET_SECONDS)
    (report_dir / "run.log").write_text(
        f"$ {' '.join(command)}\n{completed.stdout}\n{completed.stderr}\n",
        encoding="utf-8")

    pulled = pull_guest_artifacts(artifacts)
    if completed.returncode != 0 or not pulled:
        reason = (completed.stdout + completed.stderr).strip().splitlines()[-8:]
        payload_out = {
            "harness": "or_ui", "target": "android", "result": "FAIL",
            "guest": {"serial": ANDROID_SERIAL, "apk": str(apk)},
            "reason": (f"the scenario runner exited {completed.returncode}"
                       f" and {len(pulled)} artifact(s) were recovered: "
                       + " | ".join(reason)),
            "log": str(report_dir / "run.log"),
        }
        (report_dir / "report.json").write_text(json.dumps(payload_out, indent=2) + "\n")
        print(f"RESULT: OR_UI=FAIL ({payload['name']})")
        print(payload_out["reason"])
        return 1
    return finish(report_dir, artifacts, payload, "android")


def pull_guest_artifacts(destination: Path) -> list[str]:
    """Copy the app's artifact directory off the guest with `run-as`."""
    listing = adb("shell", "run-as", ANDROID_APP_ID, "ls", GUEST_ARTIFACTS)
    if listing.returncode != 0:
        return []
    names = [line.strip() for line in listing.stdout.splitlines() if line.strip()]
    recovered = []
    for name in names:
        if "/" in name or name in (".", ".."):
            continue
        result = subprocess.run(
            ["adb", "-s", ANDROID_SERIAL, "exec-out", "run-as", ANDROID_APP_ID,
             "cat", f"{GUEST_ARTIFACTS}/{name}"],
            capture_output=True, timeout=300)
        if result.returncode != 0 or not result.stdout:
            continue
        # `exec-out` is binary-clean, so screenshots survive intact.
        (destination / name).write_bytes(result.stdout)
        recovered.append(name)
    return recovered


def finish(report_dir: Path, artifacts: Path, payload: dict, target: str) -> int:
    transcript = read_transcript(artifacts, payload["name"])
    if not transcript:
        raise Blocked(
            f"the {target} runner wrote no transcript at "
            f"{artifacts / (payload['name'] + '.json')}",
            "read the run log; the app may have failed before the first step",
        )
    steps = transcript.get("steps", [])
    report = {
        "harness": "or_ui",
        "target": target,
        "scenario": payload["name"],
        "result": transcript.get("result"),
        "viewport": transcript.get("viewport"),
        "evidence_class": {
            "semantics": "VERIFIED_SEMANTIC",
            "behaviour": "VERIFIED_BEHAVIORAL",
            "visual": "VERIFIED_VISUAL",
            "native": "NOT ESTABLISHED — a debug app built for this run is not "
                      "an installed or packaged build"
                      if target == "macos" else
                      "NOT ESTABLISHED — a debug app under Xvfb, Weston or an "
                      "emulator is not an installed package or a physical device",
        },
        "limits": [
            "The macOS lane runs the real desktop app through the Flutter test "
            "binding on this Mac; a screenshot here is not a claim about an "
            "installed or release build. Timing is debug-mode evidence."
            if target == "macos" else
            "Linux runs under Xvfb with LIBGL_ALWAYS_SOFTWARE; Android runs on a "
            "SwiftShader x86_64 emulator. Timing here is software-path evidence "
            "on this host, never a GPU or physical-device performance claim."
            if not linux_wayland_display() else
            "Linux ran on a headless Weston compositor with Mesa GL on the host's "
            "real GPU, so a rendering claim here is about that device; timing is "
            "still debug-mode evidence, never a packaged-build performance claim.",
            "The OS file picker is the one substituted host integration: the "
            "runner supplies synthetic fixtures, so the journey is real up to "
            "and beyond the picker but not a native file-dialog claim.",
        ],
        "artifacts": str(artifacts),
        "steps": steps,
        "screens": load_json(artifacts / "screen-inventory.json"),
        "not_run": payload.get("not_run", []),
        "precondition": payload.get("precondition"),
    }
    (report_dir / "report.json").write_text(json.dumps(report, indent=2) + "\n")

    print(f"== or_ui {target}: {payload['name']} ==")
    for step in steps:
        selector = step.get("selector")
        selector_text = json.dumps(selector, separators=(",", ":")) if selector else ""
        print(f"  {step['index']:>2} {step['op']:<12} {step['status']:<9} "
              f"{step.get('elapsed_ms', 0):>8.1f} ms  {selector_text}")
        if step.get("status") != "ok" and step.get("detail"):
            print(f"      {step['detail']}")
        if step.get("measurement"):
            # Latency runs and frame-pacing runs report different fields; print what
            # the step measured instead of assuming one shape.
            measurement = step["measurement"]
            fields = " ".join(
                f"{key}={value}"
                for key, value in measurement.items()
                if key not in {"name", "limits"}
            )
            print(f"      measured {measurement.get('name', step['op'])}: {fields}")
    if report["screens"]:
        print(f"  screens: {report['screens'].get('count')} "
              f"({', '.join(s['destination'] for s in report['screens']['screens'])})")
    print(f"  report: {report_dir / 'report.json'}")
    print(f"RESULT: OR_UI={report['result']}")
    return 0 if report["result"] == "PASS" else 1


def load_json(path: Path) -> dict | None:
    if not path.is_file():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return None


# -- commands --------------------------------------------------------------
def command_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--target", choices=("macos", "linux", "windows", "android"),
                        default=None,
                        help="which target to drive (default: the host's own "
                             "desktop target — macos on a Mac, else linux)")
    parser.add_argument("--report-dir", default=str(DEFAULT_REPORT_DIR),
                        help="where the transcript, artifacts and report go")
    parser.add_argument("--viewport", default=f"{DEFAULT_VIEWPORT[0]}x{DEFAULT_VIEWPORT[1]}",
                        help="WIDTHxHEIGHT for the scenario's logical viewport")
    sub = parser.add_subparsers(dest="command", required=True)

    sub.add_parser("screens", help="list the screens the running app exposes")

    tree = sub.add_parser("tree", help="dump the current semantics tree")
    tree.add_argument("--name", default="current")

    shot = sub.add_parser("shot", help="capture one screenshot")
    shot.add_argument("--name", default="current")

    act = sub.add_parser("act", help="perform one action by semantics, key, role or text")
    act.add_argument("--op", default="tap",
                     choices=("tap", "long_press", "enter_text", "key",
                              "expect", "expect_absent", "expect_state"))
    act.add_argument("--key")
    act.add_argument("--label")
    act.add_argument("--label-regex", dest="label_regex")
    act.add_argument("--text")
    act.add_argument("--role")
    act.add_argument("--value", help="text for enter_text")
    act.add_argument("--chord", help="keyboard chord such as ctrl+d")
    act.add_argument("--state", help="semantic state for expect_state")

    run = sub.add_parser("run", help="run a scenario file")
    run.add_argument("scenario", help="path to a scenario JSON file")

    sweep = sub.add_parser(
        "sweep",
        help="run every shipped scenario, one at a time, and print a tally",
        description=(
            "Runs every scenario under scripts/ui_scenarios in one process, ONE at a "
            "time. The native UI lock is exclusive, so two lanes started together "
            "answer BLOCKED :: 0s — which is a queue artefact, not a product result, "
            "and a sweep that reports it as coverage is lying. Provenance sidecars sit "
            "in the same directory as the media they describe and are not scenarios, so "
            "they are skipped by name. Output is one `name :: RESULT :: Ns` line per "
            "lane, and a line already present is skipped, so an interrupted three-hour "
            "sweep resumes instead of starting over."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    sweep.add_argument("--only", action="append", default=[],
                       help="run only lanes whose name contains this text "
                            "(repeatable; matches the scenario file's stem)")
    sweep.add_argument("--log", default=None,
                       help="append the tally here as well as to stdout "
                            "(default: <report-dir>/sweep.log)")
    sweep.add_argument("--timeout", type=int, default=300,
                       help="seconds one lane may take before it counts as FAIL "
                            "(default: 300)")
    return parser


def build_command_scenario(args: argparse.Namespace) -> dict:
    viewport = parse_viewport(args.viewport)
    if args.command == "screens":
        return scenario("screens", [], screens=True, viewport=viewport)
    if args.command == "tree":
        return scenario("tree", [{"op": "tree", "name": args.name}], viewport=viewport)
    if args.command == "shot":
        return scenario("shot", [{"op": "shot", "name": args.name}], viewport=viewport)
    if args.command == "act":
        selector = {}
        for field in ("key", "label", "label_regex", "text", "role"):
            value = getattr(args, field)
            if value:
                selector[field] = value
        step: dict = {"op": args.op}
        if args.op != "key":
            if not selector:
                raise ScenarioError(
                    "act needs --key, --label, --label-regex, --text or --role")
            step["selector"] = selector
        if args.value is not None:
            step["value"] = args.value
        if args.chord is not None:
            step["chord"] = args.chord
        if args.state is not None:
            step["state"] = args.state
        return scenario(f"act-{args.op}", [step], viewport=viewport)
    raise ScenarioError("no scenario was named")


def default_target() -> str:
    """Drive the host's own desktop app unless the caller names another target."""
    if sys.platform == "darwin":
        return "macos"
    return "windows" if sys.platform == "win32" else "linux"


def parse_viewport(value: str) -> tuple[int, int]:
    try:
        width, height = (int(part) for part in value.lower().split("x", 1))
    except ValueError as error:
        raise ScenarioError(f"--viewport must be WIDTHxHEIGHT, got {value!r}") from error
    if width < 200 or height < 200:
        raise ScenarioError("--viewport is smaller than any OR layout supports")
    return width, height


SWEEP_DIR = ROOT / "scripts/ui_scenarios"


def sweep_scenarios() -> list[Path]:
    """Every shipped scenario, in a stable order, sidecars excluded.

    A provenance record sits beside the media it describes, so this directory
    holds JSON that is DATA rather than a scenario. `scripts/test_or_ui.py` has
    skipped them by name since they were introduced; a sweep that globbed
    `*.json` reported them as `FAIL :: 0s :: ... has no steps`, which is the
    sweep being wrong about the repository rather than the app being wrong about
    itself.

    The negative control is returned like any other lane and marked by its own
    `negative_control` field, because a sweep has to run it and then read the
    result the right way round: `wrong-selector` FAILS when the harness is
    healthy.
    """
    return [
        path
        for path in sorted(SWEEP_DIR.glob("*.json"))
        if not path.name.endswith(".orprovenance.json")
    ]


def is_negative_control(path: Path) -> bool:
    """Whether a lane is supposed to fail.

    `scripts/ui_scenarios/wrong-selector.json` names a control that cannot exist
    and asserts the harness says so; a green run of it would mean the harness had
    stopped checking. Reading the flag from the file rather than hard-coding the
    name keeps the rule where the scenario states it.
    """
    try:
        return bool(json.loads(path.read_text(encoding="utf-8")).get("negative_control"))
    except (OSError, json.JSONDecodeError):
        return False


def sweep_verdict(line: str) -> str | None:
    """The RESULT field of a tally line, or None when it is not one."""
    parts = [field.strip() for field in line.split("::")]
    if len(parts) < 2:
        return None
    return parts[1] or None


def run_sweep(args: argparse.Namespace) -> int:
    """Runs every lane once, one at a time, and reports a tally.

    Sequential on purpose: `scripts/run_linux_ui_preflight.py` holds one
    exclusive native lock, so two lanes started together answer
    `BLOCKED :: another OR lane or process holds the shared native UI lock` —
    and a sweep that counts those as coverage is reporting the queue instead of
    the product. BLOCKED is therefore kept in its own column and never folded
    into PASS.
    """
    report_dir = Path(args.report_dir)
    if not report_dir.is_absolute():
        report_dir = ROOT / report_dir
    log = Path(args.log) if args.log else report_dir / "sweep.log"
    if not log.is_absolute():
        log = ROOT / log
    log.parent.mkdir(parents=True, exist_ok=True)
    log.touch()

    wanted = [text for text in args.only if text]
    lanes = [
        path
        for path in sweep_scenarios()
        if not wanted or any(text in path.stem for text in wanted)
    ]
    if not lanes:
        print(f"or_ui: no scenario under {SWEEP_DIR} matched {wanted or 'any name'}",
              file=sys.stderr)
        return 2

    already = {}
    for line in log.read_text(encoding="utf-8").splitlines():
        verdict = sweep_verdict(line)
        if verdict:
            already[line.split("::")[0].strip()] = verdict

    script = Path(__file__).resolve()
    tally = {"PASS": 0, "FAIL": 0, "BLOCKED": 0, "EXPECTED_FAIL": 0, "SKIPPED": 0}
    failures: list[str] = []
    blocked: list[str] = []
    for path in lanes:
        name = path.stem
        if already.get(name) == "PASS":
            # Only a PASS is skipped. A full pass is hours, so re-running what
            # already answered is how a sweep never ends — but a recorded FAIL or
            # BLOCKED is re-measured, because FAIL may be yesterday's defect and
            # BLOCKED was never a verdict at all: it names the queue (the shared
            # native lock was held), and treating that as coverage is exactly the
            # mistake this subcommand exists to stop.
            tally["SKIPPED"] += 1
            continue
        started = time.monotonic()
        try:
            completed = subprocess.run(
                [
                    sys.executable, str(script),
                    "--target", args.target,
                    "--report-dir", str(report_dir),
                    "--viewport", args.viewport,
                    "run", str(path),
                ],
                capture_output=True,
                text=True,
                timeout=args.timeout,
                check=False,
            )
            output = (completed.stdout + completed.stderr).strip().splitlines()
        except subprocess.TimeoutExpired:
            output = [f"the lane did not finish inside {args.timeout}s"]
        elapsed = int(time.monotonic() - started)
        last = output[-1] if output else "no output"
        said = " ".join(output)
        if "OR_UI=BLOCKED" in said:
            verdict = "BLOCKED"
            blocked.append(f"{name}: {last}")
        elif "OR_UI=PASS" in said:
            # The negative control passing is the harness having stopped
            # checking, so its PASS is this sweep's FAIL and its FAIL is the
            # result it exists to produce.
            verdict = "FAIL" if is_negative_control(path) else "PASS"
            if verdict == "FAIL":
                failures.append(f"{name}: the negative control passed, so the "
                                f"harness accepted a control the app does not have")
        else:
            # The negative control exists to fail at a STEP: a scenario that names a
            # control the app does not have must report `not_found`. A run that never
            # reached a step — the app failed to start, the runner panicked in
            # `setUpAll`, the host had no library — is not that result, and counting it
            # as the expected failure is a green lane on a host where nothing ran.
            # Measured on Debian 2026-12-10: without the bundled FFmpeg on
            # `LD_LIBRARY_PATH` the app cannot load its bridge, the runner exits 1 out
            # of `setUpAll`, and this sweep reported the negative control as its
            # expected failure while no scenario had executed.
            reached_a_step = any("step " in line for line in output)
            if is_negative_control(path) and reached_a_step:
                verdict = "EXPECTED_FAIL"
            else:
                verdict = "FAIL"
                if not reached_a_step:
                    last = (f"the lane never reached a step, so its failure is the "
                            f"host's rather than the control's: {last}")
                failures.append(f"{name}: {last}")
        tally[verdict] += 1
        line = f"{name} :: {verdict} :: {elapsed}s :: {last}"
        print(line, flush=True)
        with log.open("a", encoding="utf-8") as sink:
            sink.write(line + "\n")

    total = sum(tally.values())
    summary = (
        f"SWEEP: {tally['PASS']} PASS, {tally['FAIL']} FAIL, "
        f"{tally['BLOCKED']} BLOCKED, {tally['EXPECTED_FAIL']} expected-fail, "
        f"{tally['SKIPPED']} already answered of {total} lane(s)"
    )
    print(summary, flush=True)
    with log.open("a", encoding="utf-8") as sink:
        sink.write(summary + "\n")
    for failure in failures:
        print(f"  FAIL {failure}", flush=True)
    for note in blocked:
        print(f"  BLOCKED {note}", flush=True)
    return 1 if failures else 0


def main(argv: list[str] | None = None) -> int:
    parser = command_parser()
    args = parser.parse_args(argv)
    if args.target is None:
        args.target = default_target()
    report_dir = Path(args.report_dir)
    if not report_dir.is_absolute():
        report_dir = ROOT / report_dir
    if args.command == "sweep":
        return run_sweep(args)
    try:
        if args.command == "run":
            payload = load_scenario(Path(args.scenario))
            if args.viewport != f"{DEFAULT_VIEWPORT[0]}x{DEFAULT_VIEWPORT[1]}":
                payload["viewport"] = dict(zip(("width", "height"),
                                               parse_viewport(args.viewport)))
        else:
            payload = build_command_scenario(args)
    except ScenarioError as error:
        print(f"or_ui: {error}", file=sys.stderr)
        return 2

    precondition = payload.get("precondition")
    if precondition:
        # Said before the run, not after it fails: a scenario that needs host
        # state reads as a product defect otherwise, which is what these three
        # did when a sweep ran them on a host without it.
        print(f"== precondition: {precondition} ==")
    try:
        require_supported_host(payload, args.target)
        require_companion_state(payload)
        require_speech_state(payload)
        require_local_tts(payload)
        require_live_provider(payload)
        if args.target == "macos":
            return run_macos(payload, report_dir)
        if args.target == "linux":
            return run_linux(payload, report_dir)
        if args.target == "windows":
            return run_windows(payload, report_dir)
        return run_android(payload, report_dir)
    except Blocked as blocked:
        report_dir.mkdir(parents=True, exist_ok=True)
        (report_dir / "report.json").write_text(json.dumps({
            "harness": "or_ui",
            "target": args.target,
            "scenario": payload.get("name"),
            "result": "BLOCKED",
            "reason": blocked.reason,
            "settle": blocked.settle,
        }, indent=2) + "\n", encoding="utf-8")
        print(f"BLOCKED: {blocked.reason}")
        print(f"  settle with: {blocked.settle}")
        print("RESULT: OR_UI=BLOCKED")
        return 3


if __name__ == "__main__":
    sys.exit(main())
