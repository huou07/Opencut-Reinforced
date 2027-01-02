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


# Windows builder home paths, as they appear in Rust panic locations, PDB
# paths, `env!("CARGO_MANIFEST_DIR")` strings and Flutter tool output:
#   C:\Users\<name>...   C:/Users/<name>...   \\?\C:\Users\<name>...
# (one or two separators between the components). Both UTF-8 and UTF-16LE
# (MSVC/CER/PE wide string tables) are scanned. Only the builder home
# (`<drive>:\Users\<name>`) is rewritten, same byte length as the original;
# runtime constants such as `C:\Program Files` or `%LOCALAPPDATA%` paths are
# never a match and therefore survive — the same rule the Mach-O pass uses for
# `/opt/homebrew/bin` and `Library/Caches`.
WINDOWS_BUILDER_HOME = re.compile(
    rb"(?:\\\\\?\\)?(?:[A-Za-z]:[\\/]{1,2})Users[\\/]{1,2}([A-Za-z0-9._ -]+?)(?=[\\/])"
)


def windows_home_replacements(homes: list[bytes]) -> list[tuple[bytes, bytes]]:
    """(original, same-length replacement) pairs for UTF-8 and UTF-16LE."""
    pairs: list[tuple[bytes, bytes]] = []
    for home in homes:
        marker = replacement_for(home)
        if (home, marker) not in pairs:
            pairs.append((home, marker))
    return pairs


def windows_homes_in(data: bytes) -> list[bytes]:
    """Windows builder-home prefixes (`C:\\Users\\<name>`) found in one file."""
    found: list[bytes] = []
    for match in WINDOWS_BUILDER_HOME.finditer(data):
        found.append(match.group(0))
    # UTF-16LE forms of the same pattern: build a regex from the ASCII pieces
    # with a NUL between characters, for the common `C:\Users\<name>` shape.
    text = data.decode("utf-16le", errors="ignore")
    for match in re.finditer(
        r"(?:\\\\\?\\)?[A-Za-z]:[\\/]{1,2}Users[\\/]{1,2}([A-Za-z0-9._ -]+?)(?=[\\/])",
        text,
    ):
        found.append(match.group(0).encode("utf-16le"))
    return found


def is_pe_file(path: Path) -> bool:
    try:
        with path.open("rb") as handle:
            head = handle.read(64)
    except OSError:
        return False
    if len(head) < 64 or head[:2] != b"MZ":
        return False
    import struct

    offset = struct.unpack_from("<I", head, 0x3C)[0]
    try:
        with path.open("rb") as handle:
            handle.seek(offset)
            return handle.read(4) == b"PE\0\0"
    except OSError:
        return False


def discover_windows_builder_homes(root: Path, explicit: list[str]) -> list[bytes]:
    """Windows builder homes to strip: explicit `C:\\Users\\<name>` plus any
    `C:\\Users\\<name>` found in the payload's PE/UTF-8/UTF-16 strings."""
    homes: list[bytes] = []
    for value in explicit:
        if not value:
            continue
        encoded = value.encode()
        if b"Users" in encoded and encoded not in homes:
            homes.append(encoded)
    for path in root.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        if not (b"Users" in data or "Users".encode("utf-16le") in data):
            continue
        for home in windows_homes_in(data):
            if home not in homes:
                homes.append(home)
    return homes


def replacement_for(home: bytes) -> bytes:
    # Keep the same byte length so ELF string offsets stay valid.
    return (b"/build/" + b"x" * max(0, len(home) - 7))[: len(home)].ljust(
        len(home), b"x"
    )


# Arbitrary builder **tree** prefixes (not just a user home): a CI or lane
# scratch checkout such as `C:\orb\rel-build\ffmpeg-8.1.3` or
# `/c/orb/rel-build/...`, written by FFmpeg's `__FILE__` macros, MSVC PDB
# paths or cargo manifest dirs. `discover_windows_builder_homes` only knows the
# `<drive>:\Users\<name>` shape, so a build root outside a home survived.
# The caller names these explicitly (`--tree <path>`); each is rewritten to a
# same-length `C:\build\xxxx...` / `/build/xxx...` marker so PE/ELF string
# offsets stay valid and no runtime constant is ever touched.
def tree_prefix_variants(prefix: str) -> list[bytes]:
    """Byte forms of one builder tree prefix: Windows, forward-slash, MSYS."""
    prefix = prefix.rstrip("\\/")
    if not prefix:
        return []
    variants: list[bytes] = []
    text = prefix.replace("/", "\\")
    variants.append(text.encode())
    variants.append(prefix.replace("\\", "/").encode())
    drive_msys = None
    if len(text) >= 2 and text[1] == ":" and text[0].isalpha():
        drive_msys = "/" + text[0].lower() + text[2:].replace("\\", "/")
        variants.append(drive_msys.encode())
    # UTF-16LE form of the Windows spelling (PDB/wide string tables).
    if text:
        variants.append(text.encode("utf-16le"))
    return [variant for variant in variants if variant]


def tree_replacements(prefixes: list[str]) -> list[tuple[bytes, bytes]]:
    pairs: list[tuple[bytes, bytes]] = []
    for prefix in prefixes:
        for variant in tree_prefix_variants(prefix):
            marker = replacement_for(variant)
            if (variant, marker) not in pairs:
                pairs.append((variant, marker))
    return pairs


# Mach-O magic numbers (thin 32/64 big/little endian, fat).
MACHO_MAGICS = (
    b"\xcf\xfa\xed\xfe",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xfe\xed\xfa\xce",
    b"\xca\xfe\xba\xbe",
    b"\xbe\xba\xfe\xca",
)
# No other token is rewritten in a Mach-O binary. `/opt/homebrew/bin`,
# `/usr/local/bin` and `Library/Caches` are LEGITIMATE strings in the shipping
# code (the macOS adapter's optional-tool search directories and its
# `~/Library/Caches` cache root, the default cache folder). Rewriting them as
# if they were builder paths changed the adapter's own constants to
# `/build/hmbrew/bin` and `Library/Cachxx`, so the packaged app could not find
# a harness installed through Homebrew (codex/pi/opencode, `node` for their
# shebangs) and looked for its cache in a folder that does not exist. Load
# commands (`LC_RPATH`, `LC_LOAD_DYLIB`, `LC_ID_DYLIB`) are checked separately
# with otool; only a builder HOME path (`/Users/<name>`, `/home/<name>`) is
# stripped from the string region.


def is_macho_file(path: Path) -> bool:
    try:
        with path.open("rb") as handle:
            return handle.read(4) in MACHO_MAGICS
    except OSError:
        return False


def macho_payload_start(data: bytes) -> int:
    """Byte offset where Mach-O data (not the header/load commands) begins.

    Only the region after the header and load commands is rewritten by the raw
    string pass; load commands (LC_RPATH, LC_LOAD_DYLIB) are owned by
    `install_name_tool`, and editing their bytes would corrupt the header.
    """
    import struct

    if len(data) < 32:
        return len(data)
    magic = data[:4]
    if magic == b"\xcf\xfa\xed\xfe":  # 64-bit little endian
        ncmds, sizeofcmds = struct.unpack_from("<II", data, 16)
        return min(len(data), 32 + sizeofcmds)
    if magic == b"\xce\xfa\xed\xfe":  # 32-bit little endian
        ncmds, sizeofcmds = struct.unpack_from("<II", data, 16)
        return min(len(data), 28 + sizeofcmds)
    if magic == b"\xfe\xed\xfa\xcf":  # 64-bit big endian
        ncmds, sizeofcmds = struct.unpack_from(">II", data, 16)
        return min(len(data), 32 + sizeofcmds)
    if magic == b"\xfe\xed\xfa\xce":  # 32-bit big endian
        ncmds, sizeofcmds = struct.unpack_from(">II", data, 16)
        return min(len(data), 28 + sizeofcmds)
    if magic in (b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca"):  # fat
        endian = ">" if magic == b"\xca\xfe\xba\xbe" else "<"
        count = struct.unpack_from(endian + "I", data, 4)[0]
        # The fat header lists each arch's offset/size; any raw string replace
        # is same-length, so skipping the fat header plus a conservative slice
        # header cannot shift offsets.
        return min(len(data), 8 + count * 20 + 64)
    return len(data)


def sanitize_text_prefixes(
    root: Path,
    homes: list[bytes],
    windows_homes: list[bytes] | None = None,
    tree_pairs: list[tuple[bytes, bytes]] | None = None,
) -> int:
    windows_homes = windows_homes or []
    tree_pairs = tree_pairs or []
    changed = 0
    for path in root.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        original = data
        if is_macho_file(path):
            # Header/load commands are left to install_name_tool; only the
            # string-bearing region after them has the builder HOME rewritten
            # (same byte length). Other tokens are code constants and stay.
            head_len = macho_payload_start(data)
            head, body = data[:head_len], data[head_len:]
            for home in homes:
                if home in body:
                    body = body.replace(home, replacement_for(home))
            data = head + body
        else:
            for home in homes:
                if home in data:
                    data = data.replace(home, replacement_for(home))
            for home in windows_homes:
                if home in data:
                    data = data.replace(home, replacement_for(home))
            for needle, marker in tree_pairs:
                if needle in data:
                    data = data.replace(needle, marker)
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
    raw = sys.argv[2:]
    trees: list[str] = []
    explicit: list[str] = []
    index = 0
    while index < len(raw):
        value = raw[index]
        if value == "--tree":
            index += 1
            if index < len(raw) and raw[index]:
                trees.append(raw[index])
        elif value:
            explicit.append(value)
        index += 1
    if not root.is_dir():
        print(f"sanitize_bundle_paths: not a directory: {root}", file=sys.stderr)
        return 1
    homes = discover_builder_homes(root, explicit)
    windows_homes = discover_windows_builder_homes(root, explicit)
    tree_pairs = tree_replacements(trees)
    changed = sanitize_text_prefixes(root, homes, windows_homes, tree_pairs)
    runpaths = normalize_runpaths(root)
    # Decode the Windows homes OUTSIDE the f-string: a backslash inside an
    # f-string expression is a SyntaxError before Python 3.12, and the macOS
    # build host's /usr/bin/python3 is 3.9.
    windows_home_labels = [
        h.decode("utf-16le", errors="replace") if b"\x00" in h else h.decode()
        for h in windows_homes
    ]
    print(
        f"sanitized builder path in {changed} file(s) under {root}"
        + (f" (homes: {', '.join(h.decode() for h in homes)})" if homes else "")
        + (
            f" (windows homes: {', '.join(windows_home_labels)})"
            if windows_home_labels
            else ""
        )
    )
    for relative, wanted in runpaths:
        print(f"normalised RUNPATH {relative} -> {wanted}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
