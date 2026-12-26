#!/usr/bin/env python3
"""Remove the builder's home-directory path from packaged binaries/text.

Release packages must not carry `/home/<builder>` strings from Rust/FFmpeg debug
or panic-location metadata. Replacements keep the same byte length so ELF
offsets and string tables remain valid; symlinks and directories are untouched.
"""
from __future__ import annotations

import os
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: sanitize_bundle_paths.py <bundle-dir> [builder-home]", file=sys.stderr)
        return 2
    root = Path(sys.argv[1])
    builder_home = (sys.argv[2] if len(sys.argv) > 2 else os.environ.get("HOME", "")).encode()
    if not builder_home or builder_home == b"/":
        return 0
    # Keep the same byte length so ELF string offsets stay valid.
    replacement = (b"/build/" + b"x" * max(0, len(builder_home) - 7))
    replacement = replacement[: len(builder_home)].ljust(len(builder_home), b"x")
    changed = 0
    for path in root.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        data = path.read_bytes()
        if builder_home not in data:
            continue
        path.write_bytes(data.replace(builder_home, replacement))
        changed += 1
    print(f"sanitized builder path in {changed} file(s) under {root}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
