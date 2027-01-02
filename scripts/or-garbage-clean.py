#!/usr/bin/env python3
"""Reclaim the disk space OR's own builds, caches and scratch leave behind.

Daily OR work grows four families of files that nobody reads afterwards:

* Cargo's incremental cache (`target/debug/incremental`) and the superseded
  copies of test binaries and crate artifacts in `target/debug/deps` (cargo
  names each artifact `<lane>-<16 hex digits>`; a lane rebuilt under another
  feature set keeps the old file beside the new one).
* The Flutter/CMake output (`apps/or_app/build`) and the per-configuration
  kernel snapshots under `apps/or_app/.dart_tool/flutter_build`.
* The Flutter native-assets build tree (`hooks_runner`, rebuilt by the next
  `flutter build`) and the gate's project-local pub cache (`aeh-pub-cache`,
  re-staged from the shared `~/.pub-cache` by the preflight) — `--deep`,
  because the native-assets rebuild costs minutes.
* OR's own temp entries in /tmp (dead IPC sockets, stale assistant pointers)
  and the git bundle scratch files written while moving commits between hosts.

Only those allowlisted paths, and only inside a verified OR checkout
(`crates/or_core/Cargo.toml`, `apps/or_app/pubspec.yaml`, a workspace
`Cargo.toml`). Nothing else on the host is touched: no source tree, no `.git`,
no project file, no backup, no installed app, no shared toolchain, no model.

Usage:
  or-garbage-clean [--dry-run] [--deep] [--root PATH ...] [--json] [--quiet]

`--dry-run` lists each item and the space it would free without deleting.
Without it the same items are removed and a summary (df before/after and each
item's size) is printed.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

# A cargo artifact name: `<lane>-<16 hex digits>` with an optional extension
# (the test binary, its `.d` dep file, a crate's `.rlib`/`.rmeta`, or `.exe`
# and `.pdb` on Windows). Deliberately anchored so a version string with a
# hex run is not mistaken for a hash.
CARGO_ARTIFACT = re.compile(r"^(?P<lane>.+)-(?P<hash>[0-9a-f]{16})(?P<ext>\.[A-Za-z0-9_]+)?$")

# Per-checkout allowlist, relative to a verified OR checkout. Every entry is a
# build product the next `cargo build` / `flutter build` regenerates.
FLUTTER_BUILD = "apps/or_app/build"
FLUTTER_KERNEL = "apps/or_app/.dart_tool/flutter_build"
FLUTTER_NATIVE_ASSETS = "apps/or_app/.dart_tool/hooks_runner"
FLUTTER_PUB_CACHE = "apps/or_app/.dart_tool/aeh-pub-cache"
CARGO_INCREMENTAL = "target/debug/incremental"
CARGO_DEPS = "target/debug/deps"

# `/tmp` entries OR creates. A prefix not on this list is never touched: these
# are the names the source writes (or_ipc::runtime_temp_dir, or_web::assistant,
# or_media::can_encode, or_core's per-test scratch), and nothing else.
OR_TMP_PREFIXES = (
    "or-ipc-",
    "or-muxer-probe",
    "or-web-assistant",
    "or-web-surface-sync-",
    "or-assist-sessions-",
    "or-portable-cli-",
    "or-ext-",
    "or-media-artifacts-",
    "or-core-cache-",
    "or-core-storage-",
    "or-workspace-",
    "or-skills-",
    "or-web-pointer-test-",
    "or-web-patch-test-",
    "or-web-outside-export-",
    "or-test-tmp",
)
# OR temp entries whose mere presence is not enough to judge: a live process
# owns one (the IPC socket answers, the assistant pointer names a running pid)
# and those are kept. `or-web-assistant` and `or-ipc-*` are checked below; the
# rest are left alone entirely.
OR_TMP_KEEP_ALWAYS = ("or-bench",)

# `~/or-*.bundle` is the transport scratch a commit range is written into to
# move it between hosts. It is only removed when every head it carries is
# already in the repository - a bundle holding a commit that is not in the
# repo is the only copy of that commit and is kept.
BUNDLE_GLOB_PARENTS = (".", "scratch")

# Where to look for further OR checkouts (clones and worktrees) besides the
# checkout this script lives in. Explicit parents only; a candidate still has
# to pass `is_or_checkout`.
DISCOVERY_PARENTS = (".", "Projects", "or-linux", "or-build", "scratch", "Projects/OR/.hub")

# Paths that are NEVER allowed to be removed even if an allowlisted entry
# would resolve to them (a symlinked root, a stray `--root`). Printed in the
# report as the excluded list.
EXCLUDED_NOTE = (
    "repo sources and .git",
    "docs/ and AGENTS.md",
    "project files (*.orproj, ~/OR Projects)",
    "~/backups and ~/or-build/opt-backup-*",
    "/opt/opencut-reinforced (installed app) and the running or_app",
    "~/or-build (FFmpeg prefixes, Flutter SDK), ~/.cargo, ~/.rustup, ~/.pub-cache",
    "~/.local/share/opencut-reinforced (Models, speech-runtime, voiceover)",
    "~/.local/share/io.github.huou07.or_app (agent-workspace, tts, motion-library)",
    "~/.or/companions, ~/.cache/opencut-reinforced (artifact cache)",
)


def is_or_checkout(path: Path) -> bool:
    """Whether `path` is an OR checkout (not a plain directory next to one)."""
    try:
        return (
            (path / "Cargo.toml").is_file()
            and (path / "crates" / "or_core" / "Cargo.toml").is_file()
            and (path / "apps" / "or_app" / "pubspec.yaml").is_file()
        )
    except OSError:
        return False


def git_worktrees(root: Path) -> list[Path]:
    """The worktrees git records for the repository at `root` (existing dirs)."""
    try:
        result = subprocess.run(
            ["git", "-C", str(root), "worktree", "list", "--porcelain"],
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired):
        return []
    worktrees: list[Path] = []
    for line in result.stdout.splitlines():
        if line.startswith("worktree "):
            candidate = Path(line[len("worktree ") :].strip())
            if candidate.is_dir() and is_or_checkout(candidate):
                worktrees.append(candidate)
    return worktrees


def own_checkout() -> Path | None:
    """The OR checkout this script lives in, following the installed symlink."""
    here = Path(__file__).resolve()
    for candidate in (here.parent, *here.parents):
        if is_or_checkout(candidate):
            return candidate
    return None


def verified_roots(candidates: list[Path]) -> list[Path]:
    """`candidates` that are real OR checkouts, resolved and de-duplicated."""
    found: list[Path] = []
    for candidate in candidates:
        try:
            resolved = candidate.resolve()
        except OSError:
            continue
        if resolved in found or not resolved.is_dir():
            continue
        if is_or_checkout(resolved):
            found.append(resolved)
    return sorted(found)


def discover_checkouts(home: Path) -> list[Path]:
    """Every OR checkout the allowlist may act on, each one verified.

    The checkout this script lives in, its git worktrees, and any OR checkout
    directly under the fixed list of parent directories.
    """
    candidates: list[Path] = []
    own = own_checkout()
    if own is not None:
        candidates.append(own)
        candidates.extend(git_worktrees(own))
    for parent in DISCOVERY_PARENTS:
        directory = home / parent
        try:
            children = list(os.scandir(directory))
        except OSError:
            continue
        candidates.extend(
            Path(entry.path) for entry in children if entry.is_dir(follow_symlinks=False)
        )
    return verified_roots(candidates)


def path_size(path: Path) -> int:
    """Bytes a file or directory holds (without following symlinks)."""
    try:
        if path.is_symlink():
            return 0
        if path.is_file():
            return path.stat().st_size
    except OSError:
        return 0
    total = 0
    for directory, dirnames, filenames in os.walk(path, followlinks=False):
        base = Path(directory)
        for name in filenames:
            try:
                total += (base / name).lstat().st_size
            except OSError:
                continue
        # A symlinked subdirectory is not descended into and counts as 0.
        _ = dirnames
    return total


def within(path: Path, roots: list[Path]) -> bool:
    """Whether `path` is inside one of the verified checkout roots."""
    try:
        resolved = path.resolve()
    except OSError:
        return False
    for root in roots:
        if resolved == root or root in resolved.parents:
            return True
    return False


@dataclass
class Item:
    category: str
    root: str  # the checkout the item belongs to ('' for host-level items)
    path: Path
    bytes: int
    detail: str = ""
    files: int = 0
    # For `cargo-superseded-deps`: the individual artifact files to remove.
    # The directory itself stays (cargo rebuilds into it).
    children: list[Path] = field(default_factory=list)


def cargo_superseded(deps: Path) -> tuple[list[Path], int]:
    """Older `<lane>-<hash>` copies in `deps`, keeping the newest per lane.

    Cargo names each artifact `<lane>-<16 hex digits>`; a lane rebuilt under
    another feature profile keeps the old artifact beside the new one. Keeping
    the newest per (lane, extension) deletes only the copies cargo would never
    pick, and `cargo test` rebuilds any lane whose other profile is needed
    again.
    """
    groups: dict[tuple[str, str], list[tuple[int, str, Path]]] = {}
    try:
        entries = list(os.scandir(deps))
    except OSError:
        return [], 0
    for entry in entries:
        if not entry.is_file(follow_symlinks=False):
            continue
        match = CARGO_ARTIFACT.match(entry.name)
        if not match:
            continue
        try:
            stamp = entry.stat(follow_symlinks=False).st_mtime_ns
        except OSError:
            continue
        key = (match.group("lane"), match.group("ext") or "")
        groups.setdefault(key, []).append((stamp, entry.name, Path(entry.path)))

    doomed: list[Path] = []
    freed = 0
    for files in groups.values():
        if len(files) < 2:
            continue
        files.sort(reverse=True)
        for _stamp, _name, path in files[1:]:
            try:
                freed += path.lstat().st_size
            except OSError:
                continue
            doomed.append(path)
    return doomed, freed


@dataclass
class TempProbe:
    """What a /tmp OR entry looks like, for the liveness decision."""

    path: Path
    bytes: int
    remove: bool
    detail: str = ""


def ipc_endpoint_answers(directory: Path) -> bool:
    """Whether an `or-ipc-<uuid>` directory's socket still accepts a connection.

    The same rule `or_ipc::server::sweep_dead_runtime_directories` uses: a
    socket that answers belongs to a live host, a socket that answers nothing
    (or has no socket at all) is dead. A missing socket with a young directory
    is kept - the server may not have bound it yet.
    """
    socket_path = directory / "s"
    if not socket_path.exists():
        try:
            age = time.time() - directory.stat().st_mtime
        except OSError:
            return True
        return age < 3600
    client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        client.settimeout(1.0)
        client.connect(str(socket_path))
        return True
    except OSError:
        return False
    finally:
        client.close()


def pid_alive(pid: int) -> bool:
    if pid <= 0:
        return False
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def or_temp_items(tmp: Path) -> list[TempProbe]:
    """The OR-owned entries in `tmp` and whether each one is safe to remove."""
    probes: list[TempProbe] = []
    try:
        entries = sorted(os.scandir(tmp), key=lambda e: e.name)
    except OSError:
        return probes
    for entry in entries:
        name = entry.name
        if not any(name.startswith(prefix) for prefix in OR_TMP_PREFIXES):
            continue
        if name in OR_TMP_KEEP_ALWAYS:
            continue
        path = Path(entry.path)
        size = path_size(path)
        if name.startswith("or-ipc-"):
            answers = ipc_endpoint_answers(path)
            probes.append(
                TempProbe(path, size, not answers, "live IPC socket" if answers else "dead IPC dir")
            )
        elif name == "or-web-assistant":
            # The pointer files name the pid that owns the session.
            stale = True
            for pointer in path.glob("session-pointer-*.json"):
                match = re.search(r"session-pointer-(\d+)\.json$", pointer.name)
                if match and pid_alive(int(match.group(1))):
                    stale = False
            probes.append(
                TempProbe(path, size, stale, "live session pointer" if not stale else "stale pointer")
            )
        else:
            probes.append(TempProbe(path, size, True, "OR temp"))
    return probes


def bundle_is_in_repo(bundle: Path, repo: Path) -> bool:
    """Whether every head a git bundle carries is already in the repository."""
    try:
        listed = subprocess.run(
            ["git", "-C", str(repo), "bundle", "list-heads", str(bundle)],
            capture_output=True,
            text=True,
            check=False,
            timeout=60,
        )
    except (OSError, subprocess.TimeoutExpired):
        return False
    if listed.returncode != 0:
        return False
    heads = [line.split()[0] for line in listed.stdout.splitlines() if line.strip()]
    if not heads:
        return False
    for head in heads:
        present = subprocess.run(
            ["git", "-C", str(repo), "cat-file", "-e", f"{head}^{{commit}}"],
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )
        if present.returncode != 0:
            return False
    return True


def bundle_items(home: Path, repo: Path | None) -> list[Item]:
    """`or-*.bundle` transport scratch whose commits are already in the repo."""
    items: list[Item] = []
    if repo is None:
        return items
    for parent in BUNDLE_GLOB_PARENTS:
        directory = home / parent
        try:
            entries = sorted(directory.glob("or-*.bundle"))
        except OSError:
            continue
        for bundle in entries:
            if not bundle.is_file() or bundle.is_symlink():
                continue
            if not bundle_is_in_repo(bundle, repo):
                continue
            items.append(
                Item(
                    category="or-bundles",
                    root=str(directory),
                    path=bundle,
                    bytes=bundle.stat().st_size,
                    detail="transport bundle (heads in repo)",
                )
            )
    return items


def plan(
    roots: list[Path],
    deep: bool,
    tmp: Path,
    home: Path,
    repo: Path | None,
) -> list[Item]:
    """Every allowlisted item that exists right now, with its size."""
    items: list[Item] = []
    for root in roots:
        for category, relative in (
            ("cargo-incremental", CARGO_INCREMENTAL),
            ("flutter-build", FLUTTER_BUILD),
            ("flutter-kernel", FLUTTER_KERNEL),
        ):
            target = root / relative
            if target.is_dir() and not target.is_symlink():
                items.append(
                    Item(
                        category=category,
                        root=str(root),
                        path=target,
                        bytes=path_size(target),
                        detail=relative,
                    )
                )
        if deep:
            for category, relative in (
                ("flutter-native-assets", FLUTTER_NATIVE_ASSETS),
                ("flutter-pub-cache", FLUTTER_PUB_CACHE),
            ):
                target = root / relative
                if target.is_dir() and not target.is_symlink():
                    items.append(
                        Item(
                            category=category,
                            root=str(root),
                            path=target,
                            bytes=path_size(target),
                            detail=relative,
                        )
                    )
        deps = root / CARGO_DEPS
        if deps.is_dir():
            doomed, freed = cargo_superseded(deps)
            if doomed:
                items.append(
                    Item(
                        category="cargo-superseded-deps",
                        root=str(root),
                        path=deps,
                        bytes=freed,
                        detail=f"{len(doomed)} superseded file(s)",
                        files=len(doomed),
                        children=doomed,
                    )
                )

    for probe in or_temp_items(tmp):
        if probe.remove:
            items.append(
                Item(
                    category="or-tmp",
                    root=str(tmp),
                    path=probe.path,
                    bytes=probe.bytes,
                    detail=probe.detail,
                )
            )
    items.extend(bundle_items(home, repo))
    return items


def human(bytes_: int) -> str:
    value = float(bytes_)
    for unit in ("B", "KiB", "MiB", "GiB", "TiB"):
        if value < 1024 or unit == "TiB":
            return f"{value:.1f} {unit}" if unit != "B" else f"{int(value)} B"
        value /= 1024
    return f"{value:.1f} TiB"


def df_line(path: Path) -> str:
    usage = shutil.disk_usage(path)
    return (
        f"{human(usage.used)} used / {human(usage.total)} total, "
        f"{human(usage.free)} free ({usage.used * 100 // usage.total}% used)"
    )


def summarize(items: list[Item]) -> list[tuple[str, int, int]]:
    """(category, bytes, count) per category, in the order first seen."""
    order: list[str] = []
    totals: dict[str, tuple[int, int]] = {}
    for item in items:
        if item.category not in totals:
            order.append(item.category)
            totals[item.category] = (0, 0)
        size, count = totals[item.category]
        totals[item.category] = (size + item.bytes, count + 1)
    return [(name, *totals[name]) for name in order]


def remove(item: Item, roots: list[Path]) -> int:
    """Delete an item; returns bytes freed (0 when the guard refused)."""
    path = item.path
    if not within(path, roots):
        # Host-level items (tmp, bundles) are not inside a checkout root; the
        # caller checked their category explicitly. Anything else is refused.
        if item.category not in ("or-tmp", "or-bundles"):
            return 0
    if path.is_symlink():
        return 0
    try:
        if item.category == "cargo-superseded-deps":
            freed = 0
            for file in item.children:
                try:
                    freed += file.lstat().st_size
                    file.unlink()
                except OSError:
                    continue
            return freed
        size = path_size(path)
        if path.is_file():
            path.unlink()
        elif path.is_dir():
            shutil.rmtree(path, ignore_errors=True)
            if path.exists():
                return 0
        return size
    except OSError:
        return 0


def render(items: list[Item], dry_run: bool, deep: bool, roots: list[Path], home: Path) -> str:
    lines: list[str] = []
    mode = "dry run - nothing will be removed" if dry_run else "cleaning"
    lines.append(f"or-garbage-clean ({mode}; deep={'yes' if deep else 'no'})")
    lines.append(f"home: {home}")
    lines.append(f"OR checkouts ({len(roots)}):")
    for root in roots:
        lines.append(f"  {root}")
    lines.append("")
    if not items:
        lines.append("Nothing to clean.")
    else:
        for item in items:
            lines.append(
                f"  {item.category:<24} {human(item.bytes):>10}  {item.path}"
                + (f"  ({item.detail})" if item.detail else "")
            )
        lines.append("")
        for name, size, count in summarize(items):
            lines.append(f"  {name:<24} {human(size):>10}  {count} item(s)")
    lines.append("")
    lines.append("Kept (never touched): " + "; ".join(EXCLUDED_NOTE))
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="or-garbage-clean",
        description="Reclaim OR build/dev garbage (allowlisted, verified OR checkouts only).",
    )
    parser.add_argument("--dry-run", action="store_true", help="list items and sizes without deleting")
    parser.add_argument("--deep", action="store_true", help="also clean native-assets and pub-cache trees")
    parser.add_argument(
        "--root",
        action="append",
        default=[],
        help="use only this OR checkout (repeatable) instead of discovering them",
    )
    parser.add_argument("--json", action="store_true", help="machine-readable plan/result")
    parser.add_argument("--quiet", action="store_true", help="print only the summary line")
    args = parser.parse_args(argv)

    home = Path.home()
    tmp = Path(os.environ.get("TMPDIR") or "/tmp")
    extra = [Path(value).expanduser() for value in args.root]
    extra += [
        Path(value).expanduser()
        for value in os.environ.get("OR_GARBAGE_ROOTS", "").split(os.pathsep)
        if value
    ]

    # `--root` (or OR_GARBAGE_ROOTS) restricts the run to those checkouts
    # instead of the discovered ones, and each is still verified as an OR
    # checkout first: a path that names anything else is simply not acted on.
    roots = verified_roots(extra) if extra else discover_checkouts(home)
    repo = own_checkout()
    items = plan(roots, args.deep, tmp, home, repo)
    before = df_line(home)

    total_planned = sum(item.bytes for item in items)
    if args.dry_run:
        if args.json:
            print(
                json.dumps(
                    {
                        "dry_run": True,
                        "items": [
                            {
                                "category": item.category,
                                "path": str(item.path),
                                "bytes": item.bytes,
                                "detail": item.detail,
                            }
                            for item in items
                        ],
                        "total_bytes": total_planned,
                    },
                    indent=1,
                )
            )
        elif args.quiet:
            print(f"Total that would be freed: {human(total_planned)}")
        else:
            print(render(items, True, args.deep, roots, home))
            print(f"\nTotal that would be freed: {human(total_planned)}")
            print(f"df before: {before}")
        return 0

    freed_total = 0
    freed_items: list[tuple[Item, int]] = []
    for item in items:
        freed = remove(item, roots)
        freed_total += freed
        freed_items.append((item, freed))

    after = df_line(home)
    if args.json:
        print(json.dumps({
            "dry_run": False,
            "freed_bytes": freed_total,
            "items": [{"category": i.category, "path": str(i.path), "bytes": f, "planned_bytes": i.bytes} for i, f in freed_items],
            "df_before": before,
            "df_after": after,
        }, indent=1))
    else:
        if not args.quiet:
            print(render(items, False, args.deep, roots, home))
            print("")
        print(f"{'category':<24} {'freed':>10}  {'item'}")
        for item, freed in freed_items:
            print(f"{item.category:<24} {human(freed):>10}  {item.path}")
        print("")
        print(f"Total freed: {human(freed_total)}")
        print(f"df before: {before}")
        print(f"df after:  {after}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
