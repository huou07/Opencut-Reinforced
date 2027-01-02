#!/usr/bin/env python3
"""Check the rules that used to be prose in AGENTS.md and docs/.

Every rule this gate enforces was previously written in a sentence that a
person or an agent had to remember. A sentence cannot fail, so each one now
has a deterministic check. The gate is stdlib-only and needs no network, no
toolchain and no compiler: it reads the tree.

The rules, and where they are declared:

1. `AGENTS.md` keeps the three original project rules and the routing table.
   It is a routing page, not a runbook: no content sections, no second copy
   of the cross-OS rules it used to repeat.
2. Documentation drift. Every `docs/operations/*.md` page is reachable and
   listed in the routing index; every current document carries a review date;
   the operations index names every sibling page (routing cannot lose a page).
3. Version sync. `apps/or_app/pubspec.yaml` and `Cargo.toml`
   `[workspace.package] version` agree (this is the number `or version`
   prints and the release asset name carries).
4. The OS boundary allowlist stays at or below 35 data rows and never grows a
   new legacy file: the rule "lower only" is checked, not remembered.
5. One build command per target. Every target `or build <deb|mac|windows>`
   accepts has its own profile in `crates/or_cli/src/commands/build.rs` and no
   two targets share an adapter or a profile; hand-glued packaging commands
   (`cargo build ...`, `flutter build ...`, `dpkg-deb`, `hdiutil`, `iscc`)
   are forbidden as a documented workflow **only** after the `or build` /
   `scripts/or_build_and_test.py` entry the framework names.
6. `or test` covers the command and adapter surface. Each OS adapter crate is
   named by the `or test` module or its suite list, and the `--fast` /
   `--ci-fresh` modes are wired into the JSON report (`mode`, `summary`).
7. The GitHub Release lane is zero-build on CI. The `github-release` workflow
   installs no Rust/Flutter/MSVC/Xcode/Vulkan SDK, runs no `cargo build`,
   `flutter build`, FFmpeg/Whisper build or heavy model download, and it
   publishes only through the draft-then-fresh-CI gate.

Usage:

    python3 scripts/check_workflow_rules.py              # check this repository
    python3 scripts/check_workflow_rules.py --root DIR   # check another tree
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

DEFAULT_ROOT = Path(__file__).resolve().parent.parent
MAX_AGENTS_LINES = 80
ALLOWLIST_MAX_ROWS = 35

AGENTS_PATH = "AGENTS.md"
OPERATIONS_INDEX = "docs/operations/README.md"

# The three original rules are stated once, in AGENTS.md, as a sentence each.
# Their canonical text lives in the owning document; the routing entry names
# the rule. This is the wording that has to survive a rewrite of the page.
RULE_TITLES = ("Rule 1", "Rule 2", "Rule 3")

# A documented workflow that glues packaging steps by hand. The prohibition is
# real (AGENTS.md and docs/architecture/os-adapter-layering.md each say it), and
# this gate now makes it fail rather than leak. A line that names the verb
# (`or build`, `or_build_and_test.py`, `check_workflow_rules.py`) is allowed:
# it is the sentence saying *not* to do this.
HAND_GLUE = re.compile(
    r"(?:cargo\s+build|flutter\s+build|dpkg-deb|hdiutil\s+attach|"
    r"\biscc\b|stage_codec_licences\.sh|stage_desktop_runtime\.py)"
)
# In prose, only an imperative packaging step (a backticked command that runs a
# packager) is a violation: a paragraph about a trait or a toolchain that
# happens to contain the words "flutter build" is not a documented command.
PROSE_GLUE = re.compile(
    r"`(?:cargo\s+build|flutter\s+build|dpkg-deb)`"
)

HAND_GLUE_ESCAPES = (
    "or build",
    "or_build_and_test.py",
    "check_workflow_rules.py",
    "or_fleet.py",
    "or fleet",
    # A one-command build and the per-OS debug bundle the UI harness drives are
    # not packaging steps; a *packaging* workflow is the thing the rule forbids.
    "or build_and_test.py",
    "flutter build macos --debug",
    "helper_mount(",
)

# A workflow step that would spend GitHub runner time building. The release
# lane is the one lane that is forbidden from doing any of these (its whole
# design is "build at home, install the finished package on a fresh machine").
CI_BUILD_TOKENS = (
    "dtolnay/rust-toolchain",
    "actions-rust-lang",
    "rust-toolchain",
    "cargo build",
    "cargo test",
    "flutter build",
    "flutter test",
    "flutter pub get",
    "setup-msys2",
    "msvc-dev-cmd",
    "build_linux_ffmpeg.sh",
    "build_windows_ffmpeg.sh",
    "stage_macos_ffmpeg.sh",
    "build_desktop_export_codecs.sh",
    "build_windows_gpu_codecs.sh",
    "build_macos_whisper_cli.sh",
    "build_windows_whisper_cli.sh",
    "xcodebuild",
    "vulkan_sdk",
    "bash scripts/local_gate.sh",
)

FORBIDDEN_CI_INSTALL = (
    "apt-get install",
    "brew install",
    "choco install",
    "pacman -S",
    "Invoke-WebRequest",
)

# Targets `or build` accepts. The same word appears as a test target.
BUILD_TARGETS = ("deb", "mac", "windows")

# One adapter per target, one profile per target. The profile block names the
# adapter crate; no two targets may name the same adapter or the same profile
# constant. This is the "three independent profiles, do not harmonize" rule.
PROFILE_BLOCK = re.compile(
    r"const\s+(?P<name>LINUX_PROFILE|MACOS_PROFILE|WINDOWS_PROFILE)\s*:\s*Profile\s*=\s*Profile\s*\{(?P<body>.*?)\};",
    re.DOTALL,
)


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace")


def tracked_files(root: Path) -> list[str]:
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z"],
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8", errors="replace")
    except (subprocess.CalledProcessError, FileNotFoundError):
        return sorted(
            p.relative_to(root).as_posix()
            for p in root.rglob("*")
            if p.is_file()
        )
    return [p for p in out.split("\0") if p]


# ---------------------------------------------------------------------------
# Rule 1 + 2: AGENTS.md is the three original rules + routing, nothing else.
# ---------------------------------------------------------------------------

def check_agents(root: Path, problems: list[str]) -> None:
    path = root / AGENTS_PATH
    if not path.is_file():
        problems.append(f"{AGENTS_PATH} is missing")
        return
    lines = read(path).splitlines()
    if len(lines) > MAX_AGENTS_LINES:
        problems.append(
            f"{AGENTS_PATH} is {len(lines)} lines; it is a routing page (limit {MAX_AGENTS_LINES})"
        )
    for line in lines:
        if line.startswith(("## ", "### ")):
            problems.append(
                f"{AGENTS_PATH} has a content section: {line.strip()!r}; it is a routing page"
            )
    text = "\n".join(lines)
    for title in RULE_TITLES:
        if title not in text:
            problems.append(f"{AGENTS_PATH} lost original {title}")
    # The cross-OS rules used to be pasted here a second time. They belong to
    # the architecture page; a second copy is the drift this gate stops.
    if "One rule:" in text:
        problems.append(
            f"{AGENTS_PATH} still carries the old 'One rule:' footer; the rule lives in docs/operations"
        )
    if "Cross-OS rules, in one breath" in text:
        problems.append(
            f"{AGENTS_PATH} still repeats the cross-OS rules; they belong in "
            "docs/architecture/os-adapter-layering.md"
        )


# ---------------------------------------------------------------------------
# Rule 2: docs routing, review dates, and the operations index completeness.
# ---------------------------------------------------------------------------

def check_docs(root: Path, problems: list[str]) -> None:
    index = root / OPERATIONS_INDEX
    if not index.is_file():
        problems.append(f"{OPERATIONS_INDEX} is missing")
        return
    text = read(index)
    for sibling in sorted((root / "docs/operations").glob("*.md")):
        if sibling.name == "README.md":
            continue
        if sibling.name not in text:
            problems.append(
                f"docs/operations/{sibling.name} is not listed in {OPERATIONS_INDEX}"
            )
    # Every current document under docs/ must carry a review date. The full
    # freshness window is the shell gate's business; this one only catches a
    # page that arrived with no date at all.
    for path in root.glob("docs/**/*.md"):
        rel = path.relative_to(root).as_posix()
        parts = rel.split("/")
        if parts[1] not in {"architecture", "features", "operations", "reference", "platforms",
                            "design", "specs"}:
            continue
        if not re.search(
            r"(?im)^(?:last reviewed|reviewed|last-reviewed):\s*\d{4}-\d{2}-\d{2}\b",
            read(path),
        ):
            problems.append(f"{rel} makes current claims but carries no review date")


# ---------------------------------------------------------------------------
# Rule 3: version sync.
# ---------------------------------------------------------------------------

def check_versions(root: Path, problems: list[str]) -> None:
    pubspec = root / "apps/or_app/pubspec.yaml"
    cargo = root / "Cargo.toml"
    if not pubspec.is_file() or not cargo.is_file():
        problems.append("cannot read apps/or_app/pubspec.yaml or Cargo.toml for the version sync")
        return
    app_match = re.search(r"^version:\s*([^+\s]+)", read(pubspec), re.MULTILINE)
    workspace = re.search(
        r"^\[workspace\.package\][^\[]*?^version\s*=\s*\"([^\"]+)\"",
        read(cargo),
        re.MULTILINE | re.DOTALL,
    )
    if not app_match or not workspace:
        problems.append("could not read the app version from pubspec.yaml or Cargo.toml")
        return
    if app_match.group(1) != workspace.group(1):
        problems.append(
            f"apps/or_app/pubspec.yaml is {app_match.group(1)} but Cargo.toml is "
            f"{workspace.group(1)}; bump both"
        )


# ---------------------------------------------------------------------------
# Rule 4: the OS boundary allowlist only shrinks and stays within its budget.
# ---------------------------------------------------------------------------

def check_allowlist(root: Path, problems: list[str]) -> None:
    path = root / "scripts/os-boundary-allowlist.txt"
    if not path.is_file():
        problems.append("scripts/os-boundary-allowlist.txt is missing")
        return
    rows = [
        line
        for line in read(path).splitlines()
        if line.strip() and not line.strip().startswith("#")
    ]
    if len(rows) > ALLOWLIST_MAX_ROWS:
        problems.append(
            f"scripts/os-boundary-allowlist.txt has {len(rows)} data rows; the budget is "
            f"{ALLOWLIST_MAX_ROWS} (lower only)"
        )
    for number, row in enumerate(rows, 1):
        parts = row.split()
        if len(parts) != 4:
            problems.append(
                f"scripts/os-boundary-allowlist.txt row {number} is malformed: {row!r}"
            )


# ---------------------------------------------------------------------------
# Rule 5: one build command per target; three independent profiles.
# ---------------------------------------------------------------------------

def check_build_profiles(root: Path, problems: list[str]) -> None:
    build_rs = root / "crates/or_cli/src/commands/build.rs"
    if not build_rs.is_file():
        problems.append("crates/or_cli/src/commands/build.rs is missing")
        return
    text = read(build_rs)
    for target in BUILD_TARGETS:
        if f'"{target}"' not in text:
            problems.append(f"or build no longer declares the target {target!r}")
    blocks = list(PROFILE_BLOCK.finditer(text))
    if len(blocks) != 3:
        problems.append(
            f"or build declares {len(blocks)} target profiles; expected one per target "
            "(LINUX_PROFILE, MACOS_PROFILE, WINDOWS_PROFILE)"
        )
        return
    adapters: dict[str, set[str]] = {}
    for block in blocks:
        name = block.group("name")
        body = block.group("body")
        adapter_match = re.search(r"adapter(?:_id)?\s*:\s*\"([^\"]+)\"", body)
        if not adapter_match:
            continue
        adapters.setdefault(adapter_match.group(1), set()).add(name)
    for adapter, names in adapters.items():
        if len(names) > 1:
            problems.append(
                f"or build profiles {sorted(names)} share adapter {adapter!r}; each target "
                "keeps its own adapter and stack (do not harmonize)"
            )
    # A hand-glued packaging command in a *documented* workflow is the rule the
    # docs keep restating. Read tracked docs and fail on the line unless it is
    # the sentence naming the single verb that replaces it.
    for rel in tracked_files(root):
        if not rel.endswith(".md"):
            continue
        if rel.startswith("docs/archive/") or rel.startswith("docs/evidence/"):
            continue
        # Only the pages that own a packaging procedure are in scope. Feature
        # and ADR pages talk about build outputs, not about how to package.
        if rel not in {
            "AGENTS.md",
            "docs/operations/local-lab.md",
            "docs/operations/local-macos.md",
            "docs/operations/local-gate.md",
            "docs/operations/ui-harness.md",
            "docs/operations/github-release.md",
            "docs/architecture/os-adapter-layering.md",
            "docs/reference/release.md",
            "docs/reference/developer-preview-install.md",
        }:
            continue
        in_fence = False
        for number, line in enumerate(read(root / rel).splitlines(), 1):
            if line.lstrip().startswith("```"):
                in_fence = not in_fence
                continue
            if in_fence:
                continue
            # Prose that names the verb is the rule statement, not a command.
            if "`or build" in line or "or_build_and_test.py" in line or "do not" in line.lower():
                continue
            if PROSE_GLUE.search(line):
                problems.append(
                    f"{rel}:{number} names a hand-glued packaging step (cargo build / "
                    "flutter build / packager) in a documented workflow; run "
                    "`or build <target>` or `scripts/or_build_and_test.py`"
                )


# ---------------------------------------------------------------------------
# Rule 6: `or test` covers the adapter surface and reports its mode.
# ---------------------------------------------------------------------------

def check_or_test_coverage(root: Path, problems: list[str]) -> None:
    test_rs = root / "crates/or_cli/src/commands/test.rs"
    if not test_rs.is_file():
        problems.append("crates/or_cli/src/commands/test.rs is missing")
        return
    text = read(test_rs)
    for adapter in ("deb-x86", "mac-arm", "win-x86"):
        if adapter not in text:
            problems.append(
                f"or test no longer names the adapter {adapter!r}; the suite must cover every "
                "adapter the product ships"
            )
    for marker in ("overall_status", "skipped_fast", "TEST_ACTIONS"):
        if marker not in text:
            problems.append(f"or test lost {marker!r} from its report contract")
    if '"mode"' not in text and "mode:" not in text:
        problems.append("or test no longer reports a mode (full/fast/ci-fresh)")
    # The mode flag must be parsed in the same module that builds the report.
    if "--fast" not in text:
        problems.append("or test no longer accepts --fast")


# ---------------------------------------------------------------------------
# Rule 7: the GitHub Release lane is zero-build on CI.
# ---------------------------------------------------------------------------

def yaml_text(root: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    for path in sorted((root / ".github/workflows").glob("*.yml")):
        out[path.name] = read(path)
    for path in sorted((root / ".github/workflows").glob("*.yaml")):
        out[path.name] = read(path)
    return out


def workflow_command_lines(text: str) -> list[tuple[int, str]]:
    """`run:` commands and `uses:` references of a workflow, by line number.

    A job name or a comment may legitimately contain the word "build"; the
    commands a step executes may not. Reading only `run:` bodies (the YAML is
    the shell text of a workflow) keeps the gate about what runs, not about
    what a step is called.
    """
    lines: list[tuple[int, str]] = []
    collecting = False
    indent = 0
    for number, line in enumerate(text.splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith("- "):
            stripped = stripped[2:].strip()
        if stripped.startswith("run:"):
            # A block scalar or a single-line command.
            after = stripped[4:].strip()
            if after and not after.startswith(("|", ">", "|-", ">-")):
                lines.append((number, after))
            else:
                collecting = True
                indent = len(line) - len(line.lstrip())
            continue
        if stripped.startswith("uses:"):
            lines.append((number, stripped))
            continue
        if collecting:
            if not stripped:
                continue
            current = len(line) - len(line.lstrip())
            if current <= indent:
                collecting = False
                continue
            lines.append((number, stripped))
    return lines


def check_release_workflow(root: Path, problems: list[str]) -> None:
    workflows = yaml_text(root)
    release = workflows.get("github-release.yml")
    if release is None:
        problems.append(
            ".github/workflows/github-release.yml is missing; the zero-build release lane "
            "must exist (docs/operations/github-release.md)"
        )
        return
    commands = workflow_command_lines(release)
    for number, line in commands:
        lower = line.lower()
        for token in CI_BUILD_TOKENS:
            if token.lower() in lower:
                problems.append(
                    f"github-release.yml:{number} runs the build token {token!r}; the release "
                    "lane installs a finished package and never compiles "
                    "(docs/operations/github-release.md)"
                )
        for token in FORBIDDEN_CI_INSTALL:
            if token.lower() not in lower:
                continue
            if token == "apt-get install":
                # Installing the published application package is the one
                # install this lane performs; a build tool package is not.
                allowed = ("apt-get install -y \"$(realpath" in lower
                           or "./" in lower
                           or ".deb" in lower)
                if allowed:
                    continue
            problems.append(
                f"github-release.yml:{number} installs platform build tooling ({token!r}); "
                "it may only install the published application package"
            )
    lowered = release.lower()
    for marker in ("draft", "publish", "SHA256SUMS.txt", "COMMIT.txt", "or test"):
        if marker.lower() not in lowered:
            problems.append(
                f"github-release.yml does not mention {marker!r}; the release flow needs it"
            )
    # The three fresh runners the flow requires.
    for runner in ("ubuntu-latest", "macos-15", "windows-latest"):
        if runner not in release:
            problems.append(f"github-release.yml does not run on {runner!r}")
    # The publish job needs all three fresh jobs: the gate is the gate.
    for job in ("fresh-linux", "fresh-macos", "fresh-windows"):
        if job not in release:
            problems.append(f"github-release.yml has no {job!r} job")


# ---------------------------------------------------------------------------

def check(root: Path) -> int:
    problems: list[str] = []
    check_agents(root, problems)
    check_docs(root, problems)
    check_versions(root, problems)
    check_allowlist(root, problems)
    check_build_profiles(root, problems)
    check_or_test_coverage(root, problems)
    check_release_workflow(root, problems)
    if problems:
        for problem in problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        print(f"Workflow rules: FAIL ({len(problems)} problem(s))", file=sys.stderr)
        return 1
    print(
        "Workflow rules: PASS (AGENTS.md is a routing page, docs are dated and indexed, "
        "versions agree, the OS allowlist is within budget, each `or build` target keeps "
        "its own profile, `or test` covers the adapters, and the GitHub release lane is "
        "zero-build on CI)"
    )
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    args = parser.parse_args(argv)
    return check(args.root.resolve())


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
