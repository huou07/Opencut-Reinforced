#!/usr/bin/env python3
"""Routing check for the documentation tree.

A routing tree can break in ways the link gate cannot see. This checks the three
that matter:

1. every filepath in a routing entry exists on disk;
2. every current document is reachable from `AGENTS.md` by following routing
   links, so nothing is orphaned when a document moves;
3. every routing entry carries all three fields (name/purpose, when to read,
   filepath), and `AGENTS.md` stays a routing page rather than a runbook.

Two catalogues live in this repository. The project catalogue starts at
`AGENTS.md` and uses repository-root paths. The assistant workspace under
`tooling/or-agent-workspace/` is a second catalogue: it ships to an installed
workspace, so its index uses paths relative to that directory. A satellite root
below is reached by one repository-root routing entry, and every document under
it is then reachable through its own index.

Deterministic and dependency-free. Usage:

    python3 scripts/check_doc_routing.py              # check this repository
    python3 scripts/check_doc_routing.py --list       # print the derived tree
    python3 scripts/check_doc_routing.py --root DIR   # check another tree
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

DEFAULT_ROOT = Path(__file__).resolve().parent.parent

TABLE_ROW = re.compile(
    r"^\|\s*(?P<name>[^|]+?)\s*\|\s*(?P<when>[^|]+?)\s*\|\s*`(?P<path>[^`]+)`\s*\|\s*$"
)
BULLET_NAME = re.compile(r"^- \*\*(?P<name>.+?)\*\*\s+—\s+")
BULLET_WHEN = re.compile(r"^\s+When:\s*(?P<when>.+)$")
BULLET_PATH = re.compile(r"^\s+Path:\s*`(?P<path>[^`]+)`\s*$")
MD_LINK = re.compile(r"\[[^\]]*\]\((?P<target>[^)\s#]+)(?:#[^)]*)?\)")

# Documents that must be reachable from AGENTS.md. History is excluded: the
# archive keeps its original paths and dates, and dated receipts are reached
# through the index of their day rather than one entry per file.
MUST_ROUTE = [
    "docs/specs/**/*.md",
    "docs/architecture/*.md",
    "docs/features/*.md",
    "docs/design/*.md",
    "docs/operations/*.md",
    "docs/reference/*.md",
    "docs/platforms/**/*.md",
    "docs/adr/README.md",
    "docs/evidence/README.md",
    "docs/evidence/claims/README.md",
    # The month indexes are the only route to 400+ dated receipts, so a month that
    # exists without one is a month an agent cannot find. `audit_evidence_months`
    # below enforces the pairing.
    "docs/evidence/2026-*/README.md",
    "docs/archive/README.md",
    "README.md",
]

SKIP_DIRS = {".git", "node_modules", "target", "build", ".dart_tool", ".codegraph", ".opencode"}
ROUTING_PAGES = {"AGENTS.md", "README.md"}
MAX_AGENTS_LINES = 80

# Directories that ship as their own catalogue, with the index that routes them.
# Paths inside a satellite index are relative to the satellite root, not to the
# repository root, because the directory is copied out as a unit.
SATELLITE_INDEXES = {
    "tooling/or-agent-workspace": "AGENTS.md",
    "tooling/dsh-or-skills": "README.md",
}

# Files a satellite index routes but never commits: the app stages them into an
# installed workspace, and `tooling/or-agent-workspace/build.mjs` treats them as
# per-install state so one user's copy never ships. Listing them here keeps the
# entry honest without inventing a file in the repository.
SATELLITE_STAGED = {"tooling/or-agent-workspace/tools/or"}


def satellite_root(doc: Path, root: Path) -> Path | None:
    """Return the satellite directory that owns `doc`, relative to `root`."""
    rel = doc.relative_to(root)
    for directory, index in SATELLITE_INDEXES.items():
        prefix = Path(directory)
        if rel.parts[: len(prefix.parts)] == prefix.parts and rel.name == index:
            return prefix
    return None


def is_routing_page(path: Path) -> bool:
    return path.name in ROUTING_PAGES


def routing_entries(
    text: str, where: Path, base: Path | None = None
) -> list[tuple[str, str, str]]:
    """Return (name, when, path) for every routing entry on a routing page.

    `base` is the directory that entry paths are relative to; it is the
    satellite root when `where` is a satellite index and the repository root
    otherwise.

    Only AGENTS.md and README.md files are routing pages. Their entries are
    either rows under an explicit three-column header (`Name and purpose |
    When to read | Filepath`) or the bullet form defined in
    docs/operations/docs-maintenance.md. Content tables elsewhere are not
    routing entries and are ignored.
    """
    if not is_routing_page(where):
        return []
    entries: list[tuple[str, str, str]] = []
    in_table = False
    pending: dict[str, str] | None = None
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("|"):
            cells = [c.strip().lower().strip("*_ ") for c in stripped.strip("|").split("|")]
            if (
                len(cells) == 3
                and cells[0] in {"name", "name and purpose", "tên / công dụng"}
                and cells[1] in {"when", "when to read", "khi nào cần đọc"}
                and cells[2] in {"filepath", "path"}
            ):
                in_table = True
                continue
            if in_table:
                if set(stripped) <= set("|-: "):
                    continue
                row = TABLE_ROW.match(line)
                if row:
                    entries.append(
                        (
                            row.group("name"),
                            row.group("when"),
                            _resolve_entry(row.group("path").strip(), base),
                        )
                    )
                else:
                    entries.append((line, "", ""))
                continue
        else:
            in_table = False
        if bullet := BULLET_NAME.match(line):
            if pending:
                entries.append(
                    (
                        pending["name"],
                        pending.get("when", ""),
                        _resolve_entry(pending.get("path", ""), base),
                    )
                )
            pending = {"name": bullet.group("name")}
            continue
        if pending is not None:
            if match := BULLET_WHEN.match(line):
                pending["when"] = match.group("when").strip()
                continue
            if match := BULLET_PATH.match(line):
                pending["path"] = match.group("path").strip()
                continue
            if not line.strip():
                continue
            entries.append(
                (
                    pending["name"],
                    pending.get("when", ""),
                    _resolve_entry(pending.get("path", ""), base),
                )
            )
            pending = None
    if pending:
        entries.append(
            (
                pending["name"],
                pending.get("when", ""),
                _resolve_entry(pending.get("path", ""), base),
            )
        )
    return entries


def _resolve_entry(path: str, base: Path | None) -> str:
    """Prefix a satellite-relative entry path with the satellite directory."""
    if base is None or not path:
        return path
    return (base / path).as_posix()


TRACKED_CACHE: dict[Path, set[str] | None] = {}


def tracked_markdown(root: Path) -> set[str] | None:
    """Repository-relative POSIX paths of every markdown file Git tracks.

    `rglob` sees whatever the working tree happens to hold, and this repository
    git-ignores the assistant workspace's `videos/` and `work/` directories
    because they are a developer's productions. Reading them makes a gate's
    result depend on the host rather than the commit, which is exactly the
    non-determinism a gate exists to rule out.

    Returns None when `root` is not a Git work tree, which is the case for the
    fixture trees the regression tests build: there is no tracked set to filter
    by, so the caller must not filter rather than filtering everything away.
    """
    if root not in TRACKED_CACHE:
        try:
            # Every tracked file, filtered by suffix in Python: a pathspec
            # glob is interpreted by whichever git is first on `PATH`, and
            # MSYS2's answers `*.md` with the root-level files only. That made
            # this gate count 152 reachable documents on Windows against 170
            # here, on one commit.
            # Bytes, decoded here: `text=True` uses the machine's code page, and a tracked
            # name with one byte outside it kills the reader thread and yields None.
            out = subprocess.run(
                ["git", "-C", str(root), "ls-files", "-z"],
                capture_output=True,
                check=True,
            ).stdout.decode("utf-8", errors="replace")
        except (subprocess.CalledProcessError, FileNotFoundError):
            out = None
        TRACKED_CACHE[root] = (
            None
            if out is None
            else {
                path
                for path in out.split("\0")
                if path and path.endswith((".md", ".markdown"))
            }
        )
    return TRACKED_CACHE[root]


def repo_relative(root: Path, doc: Path) -> str:
    """`doc` relative to `root` with forward slashes, on every host."""
    try:
        return doc.relative_to(root).as_posix()
    except ValueError:
        return doc.as_posix()


def walk(root: Path) -> tuple[dict[Path, list[tuple[str, str, str]]], set[Path], list[str]]:
    """Walk the tree from AGENTS.md and return pages, reachable files and errors."""
    routed: dict[Path, list[tuple[str, str, str]]] = {}
    errors: list[str] = []
    reachable: set[Path] = set()
    queue = [root / "AGENTS.md"]
    while queue:
        doc = queue.pop()
        if doc in reachable or not doc.is_file():
            continue
        reachable.add(doc)
        # An explicit encoding is not a style choice: this file is parsed for
        # an em dash, and a host whose default encoding is cp1252 (Windows)
        # turns every one into mojibake, so the entry regex matches nothing and
        # a routed satellite page silently reads as an empty one. `errors`
        # stays because a broken byte should not crash the gate.
        text = doc.read_text(encoding="utf-8", errors="replace")
        satellite = satellite_root(doc, root)
        entries = routing_entries(text, doc, satellite)
        if entries:
            routed[doc] = entries
        for name, when, path in entries:
            if not name.strip() or not when.strip() or not path.strip():
                errors.append(f"{doc.relative_to(root)}: incomplete routing entry {name!r}")
                continue
            target = root / path
            if not target.exists() and path not in SATELLITE_STAGED:
                errors.append(f"{doc.relative_to(root)}: path does not exist: {path}")
                continue
            if target.suffix in {".md", ".markdown"}:
                queue.append(target)
        for match in MD_LINK.finditer(text):
            target_rel = match.group("target")
            if not target_rel.endswith((".md", ".markdown")):
                continue
            target = (doc.parent / target_rel).resolve()
            try:
                target.relative_to(root)
            except ValueError:
                continue
            if target.suffix in {".md", ".markdown"}:
                queue.append(target)
    tracked = tracked_markdown(root)
    for directory in SATELLITE_INDEXES:
        index = root / directory / SATELLITE_INDEXES[directory]
        if index in reachable:
            for doc in sorted((root / directory).rglob("*.md")):
                # A satellite is copied out as a unit, so every document it
                # ships must be reachable from its index. Local artifacts are
                # not documents: `videos/` and `work/` hold a developer's
                # productions and are git-ignored, and counting them makes the
                # reachable total depend on whether that machine happens to
                # have run one. Tracking is the test for "ships".
                if tracked is None or repo_relative(root, doc) in tracked:
                    reachable.add(doc)
    return routed, reachable, errors


def audit_evidence_months(root: Path) -> list[str]:
    """Every dated evidence folder must be reachable through a month index.

    A receipt is written on a day and read months later, so the route to it is the
    month page and not this repository's memory. The tree broke in exactly that way:
    `docs/evidence/README.md` was one 140 KB table covering November only, so 55
    December receipts — the whole of the newest work — were reachable from nowhere
    while the routing gate passed, because evidence pages are exempt from
    `MUST_ROUTE`. An exemption that is right about dated RECEIPTS is wrong about the
    INDEX to them, which is why the pairing is checked here instead.
    """
    problems: list[str] = []
    months = sorted(
        path for path in (root / "docs/evidence").glob("20??-??") if path.is_dir()
    )
    for month in months:
        index = month / "README.md"
        if not index.exists():
            problems.append(
                f"{month.relative_to(root)} holds dated receipts but has no README.md; "
                f"nothing routes to the receipts inside it"
            )
            continue
        # An explicit encoding, for the same reason the routing pages above carry one:
        # the host default on Windows is cp1252, where byte 0x9D is undefined — so a
        # receipt row holding a UTF-8 curly quote makes `read_text()` RAISE, and the
        # gate dies with a traceback instead of judging the tree. Measured 2026-12-08
        # on the Windows host: `UnicodeDecodeError: 'charmap' codec can't decode byte
        # 0x9d in position 548` out of this line, while Debian and macOS passed.
        listed = set(
            re.findall(
                r"`(docs/evidence/[^`]+)`",
                index.read_text(encoding="utf-8", errors="replace"),
            )
        )
        # `month` IS `docs/evidence/2026-12`, so a day folder is a sibling of it and not a
        # child. The first version globbed `month/"20??-??-??/*.md"`, matched nothing, and
        # reported no problems — a guard that cannot fail, which is why it was run against a
        # tree with a row deliberately removed before it was trusted.
        for receipt in sorted((root / "docs/evidence").glob(f"{month.name}-??/*.md")):
            # POSIX on every host. On Windows `relative_to` answers with backslashes, so the
            # comparison against a Markdown table of forward-slash paths failed for 423
            # receipts and this gate reported a routing problem that did not exist.
            rel = receipt.relative_to(root).as_posix()
            if rel not in listed and receipt.name != "README.md":
                problems.append(
                    f"{rel} is not listed in {index.relative_to(root).as_posix()}, so no route reaches it"
                )
    for date_folder in sorted((root / "docs/evidence").glob("20??-??-??")):
        month_index = root / "docs/evidence" / date_folder.name[:7] / "README.md"
        if not month_index.exists():
            problems.append(
                f"{date_folder.relative_to(root).as_posix()} has no month index at "
                f"{month_index.relative_to(root).as_posix()}"
            )
    return problems


def check(root: Path, list_tree: bool = False) -> int:
    routed, reachable, errors = walk(root)
    reachable_rel = {p.relative_to(root) for p in reachable}
    errors.extend(audit_evidence_months(root))

    for pattern in MUST_ROUTE:
        for doc in sorted(root.glob(pattern)):
            rel = doc.relative_to(root)
            if SKIP_DIRS & set(rel.parts):
                continue
            if rel not in reachable_rel:
                errors.append(f"document is not reachable from AGENTS.md: {rel}")
    agents = (root / "AGENTS.md").read_text(encoding="utf-8", errors="replace").splitlines()
    if len(agents) > MAX_AGENTS_LINES:
        errors.append(
            f"AGENTS.md is {len(agents)} lines; it is a routing page, not a runbook"
        )
    for line in agents:
        if line.startswith(("## ", "### ")):
            errors.append(f"AGENTS.md has a content section: {line.strip()!r}")

    if list_tree:
        for doc in sorted(routed):
            print(doc.relative_to(root))
            for name, _when, path in routed[doc]:
                print(f"    {name} -> {path}")
        print()
        print(f"{len(routed)} routing page(s), {len(reachable_rel)} reachable document(s)")

    if errors:
        for error in errors:
            print(f"FAIL: {error}", file=sys.stderr)
        print(f"Doc routing: FAIL ({len(errors)} problem(s))", file=sys.stderr)
        return 1
    print(
        f"Doc routing: PASS ({len(routed)} routing page(s), "
        f"{len(reachable_rel)} reachable document(s))"
    )
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--list", action="store_true", dest="list_tree")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "AGENTS.md").is_file():
        print(f"FAIL: no AGENTS.md under {root}", file=sys.stderr)
        return 1
    return check(root, args.list_tree)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
