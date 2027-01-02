#!/usr/bin/env python3
"""Guard the OS adapter boundary.

New `#[cfg(...target_os...)]` / `cfg!(...target_os...)` (also `cfg(windows)`,
`cfg(unix)`, `cfg(target_family = …)`), `LD_LIBRARY_PATH`,
host path literals (`/tmp/`, `/usr/bin/`) and Dart process OS hardcodes are
allowed only in `crates/or_os_adapter_*` and the composition root
(`crates/or_app_bridge/src/platform.rs`). Existing legacy sites are frozen in
`scripts/os-boundary-allowlist.txt` as per-file maximum counts with one of three
labels: `legitimate-leaf`, `awaiting-mac-win-host`, `tool-script-linux`.

    python3 scripts/check_os_boundary.py
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOWLIST = ROOT / "scripts" / "os-boundary-allowlist.txt"
EXEMPT_PREFIXES = ("crates/or_os_adapter_",)
EXEMPT_FILES = {
    "crates/or_app_bridge/src/platform.rs",
    "scripts/check_os_boundary.py",
}
SCANNED_SUFFIXES = {".rs", ".sh", ".py", ".ps1"}
ALLOWED_LABELS = {"legitimate-leaf", "awaiting-mac-win-host", "tool-script-linux"}

# `target_os = "…"` plus the family gates that do the same job: a `cfg(windows)`
# or `cfg(unix)` branch is an OS rule and must live in `or_os_adapter_*` or the
# composition root like any other. `cfg(target_family = "…")` is the same rule
# written another way.
CFG_TARGET_OS = re.compile(
    r"#\[cfg\b[^\]]*(?:target_os|target_family|\bwindows\b|\bunix\b)"
    r"|cfg!\([^)]*(?:target_os|target_family|\bwindows\b|\bunix\b)",
    re.DOTALL,
)
LD_LIBRARY_PATH = re.compile(r"\bLD_LIBRARY_PATH\b")
RUST_HARDCODED_HOST_PATH = re.compile(r"""["'](?:/tmp/|/usr/bin/)""")
DART_PROCESS_OS = re.compile(
    r"""Process\.run\(\s*['"](?:open|chmod|xdg-open)['"]"""
)
DART_HARDCODED_HOST_PATH = re.compile(r"""["'](?:/tmp/|/usr/bin/)""")
TEST_CFG_START = re.compile(r"^\s*#\[cfg\((?:test|all\(test\b)")


def is_exempt(path: str) -> bool:
    return path in EXEMPT_FILES or path.startswith(EXEMPT_PREFIXES)


def repository_files() -> list[str]:
    try:
        tracked = subprocess.run(
            ["git", "-C", str(ROOT), "ls-files", "-z"],
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8", errors="replace").split("\0")
        untracked = subprocess.run(
            ["git", "-C", str(ROOT), "ls-files", "-z", "--others", "--exclude-standard"],
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8", errors="replace").split("\0")
        return sorted({path for path in tracked + untracked if path})
    except (subprocess.CalledProcessError, FileNotFoundError):
        return sorted(
            path.relative_to(ROOT).as_posix()
            for path in ROOT.rglob("*")
            if path.is_file()
            and not any(part in {".git", "target", "node_modules", ".dart_tool"} for part in path.parts)
        )


def load_allowlist() -> dict[str, tuple[int, int, str]]:
    allowed: dict[str, tuple[int, int, str]] = {}
    for raw in ALLOWLIST.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) != 4:
            raise SystemExit(f"FAIL: malformed allowlist row: {line!r}")
        path, cfg, ld, label = parts
        if label not in ALLOWED_LABELS:
            raise SystemExit(f"FAIL: allowlist row has unknown label {label!r}: {line!r}")
        allowed[path] = (int(cfg), int(ld), label)
    return allowed


def production_rust_lines(text: str) -> list[str]:
    """Lines before the first test module, with `//` comments stripped."""
    lines: list[str] = []
    for raw in text.splitlines():
        if TEST_CFG_START.match(raw):
            break
        lines.append(raw.split("//", 1)[0])
    return lines

def main() -> int:
    try:
        allowed = load_allowlist()
    except OSError as error:
        print(f"OS boundary: FAIL (cannot read allowlist: {error})", file=sys.stderr)
        return 1

    problems: list[str] = []
    totals = [0, 0]
    label_totals = {label: 0 for label in sorted(ALLOWED_LABELS)}
    for path in repository_files():
        if is_exempt(path):
            continue
        suffix = Path(path).suffix
        if suffix not in SCANNED_SUFFIXES and suffix != ".dart":
            continue
        file_path = ROOT / path
        if not file_path.is_file():
            continue
        text = file_path.read_text(encoding="utf-8", errors="replace")
        if suffix == ".rs" and "/tests/" not in path and not path.endswith("frb_generated.rs"):
            # Count the OS gates in production code only: a test module's
            # `#[cfg(unix)]` describes the fixture host, not a product rule,
            # and flutter_rust_bridge's generated file is not hand-written code.
            cfg_text = "\n".join(production_rust_lines(text))
        else:
            cfg_text = ""
        cfg = len(CFG_TARGET_OS.findall(cfg_text)) if suffix != ".dart" else 0
        ld = len(LD_LIBRARY_PATH.findall(text)) if suffix != ".dart" else 0
        if cfg or ld:
            allowed_cfg, allowed_ld, label = allowed.get(path, (0, 0, ""))
            if cfg > allowed_cfg:
                problems.append(
                    f"{path}: cfg(target_os) {cfg} exceeds allowlist {allowed_cfg}; "
                    "move it into or_os_adapter_* or the composition root"
                )
            if ld > allowed_ld:
                problems.append(
                    f"{path}: LD_LIBRARY_PATH {ld} exceeds allowlist {allowed_ld}; "
                    "move loader handling into the OS adapter"
                )
            totals[0] += cfg
            totals[1] += ld
            if label:
                label_totals[label] += 1

        is_dart_lib = path.startswith("apps/or_app/lib/") and suffix == ".dart"
        is_rust_prod = (
            path.startswith("crates/")
            and suffix == ".rs"
            and "/tests/" not in path
        )
        if is_dart_lib:
            code = "\n".join(
                raw.split("//", 1)[0] for raw in text.splitlines()
            )
            if DART_PROCESS_OS.search(code):
                problems.append(
                    f"{path}: Process.run('open'|'chmod'|'xdg-open') must go through "
                    "HostPlatform or the Rust adapter"
                )
            if DART_HARDCODED_HOST_PATH.search(code):
                problems.append(
                    f"{path}: hardcoded /tmp/ or /usr/bin/ path must come from the "
                    "host/Rust adapter"
                )
        if is_rust_prod:
            code = "\n".join(production_rust_lines(text))
            if RUST_HARDCODED_HOST_PATH.search(code):
                problems.append(
                    f"{path}: hardcoded /tmp/ or /usr/bin/ path in a shared crate; "
                    "move it into or_os_adapter_* or a hint struct"
                )

    if problems:
        for problem in problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        print(f"OS boundary: FAIL ({len(problems)} problem(s))", file=sys.stderr)
        return 1
    print(
        f"OS boundary: PASS ({len(allowed)} allowlisted legacy file(s); "
        f"{totals[0]} cfg(target_os) and {totals[1]} LD_LIBRARY_PATH site(s) remain; "
        f"labels {label_totals})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
