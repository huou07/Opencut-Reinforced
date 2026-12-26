#!/usr/bin/env python3
"""Guard the OS adapter boundary.

New `#[cfg(...target_os...)]` / `cfg!(...target_os...)` and `LD_LIBRARY_PATH`
occurrences are allowed only in `crates/or_os_adapter_*` and the composition
root (`crates/or_app_bridge/src/platform.rs`). Existing legacy sites are frozen
in `scripts/os-boundary-allowlist.txt` as per-file maximum counts; debt may only
decrease.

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

CFG_TARGET_OS = re.compile(
    r"#\[cfg\b[^\]]*target_os|cfg!\([^)]*target_os",
    re.DOTALL,
)
LD_LIBRARY_PATH = re.compile(r"\bLD_LIBRARY_PATH\b")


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


def load_allowlist() -> dict[str, tuple[int, int]]:
    allowed: dict[str, tuple[int, int]] = {}
    for raw in ALLOWLIST.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) != 3:
            raise SystemExit(f"FAIL: malformed allowlist row: {line!r}")
        path, cfg, ld = parts
        allowed[path] = (int(cfg), int(ld))
    return allowed


def main() -> int:
    try:
        allowed = load_allowlist()
    except OSError as error:
        print(f"OS boundary: FAIL (cannot read allowlist: {error})", file=sys.stderr)
        return 1

    problems: list[str] = []
    totals = [0, 0]
    for path in repository_files():
        if is_exempt(path) or Path(path).suffix not in SCANNED_SUFFIXES:
            continue
        file_path = ROOT / path
        if not file_path.is_file():
            continue
        text = file_path.read_text(encoding="utf-8", errors="replace")
        cfg = len(CFG_TARGET_OS.findall(text))
        ld = len(LD_LIBRARY_PATH.findall(text))
        if cfg == 0 and ld == 0:
            continue
        allowed_cfg, allowed_ld = allowed.get(path, (0, 0))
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

    if problems:
        for problem in problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        print(f"OS boundary: FAIL ({len(problems)} problem(s))", file=sys.stderr)
        return 1
    print(
        f"OS boundary: PASS ({len(allowed)} allowlisted legacy file(s); "
        f"{totals[0]} cfg(target_os) and {totals[1]} LD_LIBRARY_PATH site(s) remain)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
