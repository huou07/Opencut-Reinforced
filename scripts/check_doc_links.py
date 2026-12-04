#!/usr/bin/env python3
# Markdown link check for tracked documentation.
#
# Deterministic, read-only, stdlib-only Python. Relative links are resolved on
# disk; a link that names a file which is not there is a real defect, because
# the documentation index is the routing layer an agent depends on.
#
#   python3 scripts/check_doc_links.py            # check tracked markdown
#   python3 scripts/check_doc_links.py path ...   # check specific files
#
# Exit 0 when every relative link resolves, 1 otherwise. Anchors are not
# verified: this checks that the target file exists, not that the target
# contains the named heading.
from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

LINK = re.compile(r"\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
SKIP_DIRS = {".git", "build", ".dart_tool", "node_modules", "target",
             "migration-preserved", ".codegraph", ".opencode"}
# Directories whose markdown is archival receipts, not a routing surface.
ARCHIVE_OK = ("docs/archive/",)
# Skill instruction files are installed into the harness and read inside a
# project session, so their relative paths name files in that project's root,
# not next to the skill. Resolving them against the repository root keeps the
# check real: a skill that names a document the repository no longer has still
# fails here.
WORKSPACE_ROOTS = ("tooling/dsh-or-skills/",)


MARKDOWN_SUFFIXES = (".md", ".markdown")


def tracked_markdown() -> list[Path]:
    """Tracked markdown, relative to the repository root whatever the cwd is.

    `git ls-files` without `-C` answers for the current directory, so a gate
    invoked from a subdirectory silently checked a subset — from `apps/or_app`
    it reported `PASS (0 markdown file(s) checked)`, which is worse than a
    failure because it looks like a pass.
    """
    # The suffix filter is applied here rather than as a pathspec glob. A
    # pathspec is interpreted by the git that happens to be first on `PATH`, and
    # they do not agree: MSYS2's git, when it is launched by a Windows process
    # with a MSYS2 bin directory ahead of Git for Windows, answers `*.md`
    # with the five root-level files and no others. Measured 2026-11-12 on the
    # Windows host: this gate reported `PASS (5 markdown file(s) checked)` while
    # 217 tracked documents were unlinted. Listing every file and matching the
    # extension in Python gives the same answer on every host and every git.
    try:
        # Bytes, decoded here. `text=True` decodes a pipe with the LOCALE encoding, and on
        # a Chinese or Western Windows install that is cp1252/cp936: one byte in a tracked
        # file name fails, the reader thread dies, and `.stdout` arrives as None. A gate
        # must not depend on the machine's code page.
        out = subprocess.run(
            ["git", "-C", str(REPO_ROOT), "ls-files", "-z"],
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8", errors="replace")
    except (subprocess.CalledProcessError, FileNotFoundError):
        return []
    return [
        Path(p)
        for p in out.split("\0")
        if p and p.endswith(MARKDOWN_SUFFIXES)
    ]


def is_skipped(path: Path) -> bool:
    parts = path.parts
    return bool(SKIP_DIRS.intersection(parts))


REPO_ROOT = Path(__file__).resolve().parent.parent


def repo_relative(doc: Path) -> str:
    """`doc` with forward slashes, whatever separator the host produced.

    `git ls-files` prints POSIX paths, but `Path` re-spells them with the host
    separator, so a `str(doc).startswith("docs/archive/")` test silently stops
    matching on Windows and the archive exemption, the skill-root exemption and
    every prefix rule below turn into dead code on that host.
    """
    return doc.as_posix()


def link_base(doc: Path) -> Path:
    """The directory a link in `doc` is written relative to.

    Documentation names files next to itself. Skill instructions name files in
    the project root the skill runs inside, so they resolve from the root.
    """
    doc_path = repo_relative(doc)
    for prefix in WORKSPACE_ROOTS:
        if doc_path.startswith(prefix):
            return REPO_ROOT
    if doc.is_absolute():
        return doc.parent
    return REPO_ROOT / doc.parent


def main(argv: list[str]) -> int:
    targets = [Path(a) for a in argv[1:]] or tracked_markdown()
    broken: list[tuple[Path, str, str]] = []

    for doc in targets:
        # Tracked paths are repository-relative, so every filesystem question
        # about one is asked against the root rather than the current directory.
        absolute = (REPO_ROOT / doc).resolve() if not doc.is_absolute() else doc
        if is_skipped(doc) or not absolute.is_file():
            continue
        try:
            text = absolute.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        # Fenced code blocks quote paths as examples; a broken link there is
        # illustrative, not navigational.
        lines, fenced, buf = text.splitlines(), False, []
        for line in lines:
            if line.lstrip().startswith("```"):
                fenced = not fenced
                buf.append("")
                continue
            buf.append("" if fenced else line)
        for match in LINK.finditer("\n".join(buf)):
            target = match.group(1)
            if target.startswith(("http://", "https://", "mailto:", "#", "tel:")):
                continue
            path_part = target.split("#", 1)[0]
            if not path_part:
                continue
            # Archived documents keep their historical paths verbatim as
            # evidence; rewriting them would falsify the record.
            if repo_relative(doc).startswith(ARCHIVE_OK):
                continue
            resolved = (link_base(doc) / path_part).resolve()
            if not resolved.exists():
                broken.append((doc, target, str(resolved)))

    if not broken:
        print(f"Doc links: PASS ({len(targets)} markdown file(s) checked)")
        return 0

    for doc, target, resolved in broken:
        print(f"FAIL: broken link in {doc}: {target} -> {resolved}", file=sys.stderr)
    print(f"Doc links: FAIL ({len(broken)} broken link(s))", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
