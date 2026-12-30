#!/usr/bin/env python3
"""Remove builder paths from a packaged bundle and normalise its ELF RUNPATHs.

Release packages must not carry the builder's home-directory path or its
source-checkout path in Rust/FFmpeg/Flutter debug or panic-location metadata,
and every ELF in the payload must resolve its neighbours through the install
layout (`$ORIGIN` or `$ORIGIN/lib`), never through the build tree, the builder's
home, or a developer machine's JDK.

Two passes:

* **Builder paths.** Every absolute path under a builder home (`/home/<user>`
  or `/Users/<user>`) that names the source checkout, the Cargo registry, the
  FFmpeg build prefix or Flutter's ephemeral directory is rewritten in place to
  a same-length `/build/…` marker, so ELF string-table offsets stay valid.
  The caller may pass the builder home explicitly; when it does not, the
  homes are discovered from the payload itself so a lane whose `$HOME` is a
  sandbox (`deb-home`) still strips the real builder's `/home/<user>` paths.

* **ELF RUNPATH/RPATH.** A payload ELF whose RUNPATH names a path outside the
  payload is rewritten through `patchelf`: top-level programs (`or_app`, `or`,
  `ffmpeg`, `ffprobe`) get `$ORIGIN/lib`, libraries in `lib/` get `$ORIGIN`.
  The JDK runpath `jni`'s `libdartjni.so` carries (`/usr/lib/jvm/...`) and the
  Flutter build tree plugins carry (`.../flutter/ephemeral`) are both removed:
  a clean machine has neither path, and `$ORIGIN` already finds the bundled
  `libflutter_linux_gtk.so`.
"""
from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

# A builder home path: `/home/<name>` or `/Users/<name>` at the start of a path
# string. `/home/…/` appears inside the payload only as a build artifact; the
# install layout is `/opt/opencut-reinforced`.
BUILDER_HOME = re.compile(rb"/(?:home|Users)/([A-Za-z0-9._-]+)")


def elf_rpath(path: Path) -> str | None:
    """The RUNPATH or RPATH of an ELF file, or None when it has neither."""
    try:
        output = subprocess.run(
            ["readelf", "-d", str(path)],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        return None
    match = re.search(r"\((?:RUNPATH|RPATH)\)\s+Library (?:runpath|rpath): \[([^\]]*)\]", output)
    return match.group(1) if match else None


def is_elf(path: Path) -> bool:
    try:
        with path.open("rb") as handle:
            return handle.read(4) == b"\x7fELF"
    except OSError:
        return False


def discover_builder_homes(root: Path, explicit: list[str]) -> list[bytes]:
    """Builder homes to strip: the explicit ones plus any found in the payload.

    Always scanning the payload matters: the local packaged lane runs its build
    step with `HOME` pointing at a sandbox (`.../local-lanes/deb-home`), so the
    caller's `$HOME` is not the builder home the compiled artifacts recorded.
    Reading the homes out of the payload strips the real `/home/<user>` path
    from the binaries instead of leaving it in a published package.
    """
    homes: list[bytes] = []
    for value in explicit:
        if not value or value == "/":
            continue
        encoded = value.encode()
        if encoded not in homes:
            homes.append(encoded)
    found: list[bytes] = []
    for path in root.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        for match in BUILDER_HOME.finditer(data):
            home = match.group(0)
            if home not in found:
                found.append(home)
    for home in found:
        if home not in homes:
            homes.append(home)
    return homes


def replacement_for(home: bytes) -> bytes:
    # Keep the same byte length so ELF string offsets stay valid.
    return (b"/build/" + b"x" * max(0, len(home) - 7))[: len(home)].ljust(
        len(home), b"x"
    )


def sanitize_text_prefixes(root: Path, homes: list[bytes]) -> int:
    changed = 0
    for path in root.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        original = data
        for home in homes:
            if home in data:
                data = data.replace(home, replacement_for(home))
        if data != original:
            path.write_bytes(data)
            changed += 1
    return changed


def normalize_runpaths(root: Path) -> list[tuple[str, str]]:
    """Rewrite a payload ELF's RUNPATH to its install location.

    Returns the `(relative path, new runpath)` pairs that were rewritten. An
    ELF with no RUNPATH/RPATH is left alone: `libapp.so` is loaded by the
    Flutter engine by absolute path, and a program the loader already runs from
    `lib/` resolves siblings through the process's opened libraries.
    """
    patchelf = shutil.which("patchelf")
    if patchelf is None:
        print("warning: patchelf is missing; RUNPATHs were not normalised", file=sys.stderr)
        return []
    rewritten: list[tuple[str, str]] = []
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not path.is_file() or not is_elf(path):
            continue
        current = elf_rpath(path)
        if current is None:
            continue
        relative = path.relative_to(root)
        in_lib = relative.parts and relative.parts[0] == "lib"
        wanted = "$ORIGIN" if in_lib else "$ORIGIN/lib"
        # An already relative runpath that names the install layout needs no
        # rewrite; anything absolute or pointing outside the payload is reset.
        allowed = {"$ORIGIN", "$ORIGIN/lib", "$ORIGIN/Resources", "$ORIGIN/../Resources"}
        entries = [entry for entry in current.split(":") if entry]
        if entries and all(entry in allowed for entry in entries):
            continue
        subprocess.run(
            [patchelf, "--set-rpath", wanted, str(path)],
            check=True,
            capture_output=True,
            text=True,
        )
        rewritten.append((str(relative), wanted))
    return rewritten


def main() -> int:
    if len(sys.argv) < 2:
        print(
            "usage: sanitize_bundle_paths.py <bundle-dir> [builder-home ...]",
            file=sys.stderr,
        )
        return 2
    root = Path(sys.argv[1])
    explicit = [value for value in sys.argv[2:] if value]
    if not root.is_dir():
        print(f"sanitize_bundle_paths: not a directory: {root}", file=sys.stderr)
        return 1
    homes = discover_builder_homes(root, explicit)
    changed = sanitize_text_prefixes(root, homes)
    runpaths = normalize_runpaths(root)
    print(
        f"sanitized builder path in {changed} file(s) under {root}"
        + (f" (homes: {', '.join(h.decode() for h in homes)})" if homes else "")
    )
    for relative, wanted in runpaths:
        print(f"normalised RUNPATH {relative} -> {wanted}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
