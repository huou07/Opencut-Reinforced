#!/usr/bin/env python3
"""Regression checks for the routing validator.

The validator is the only gate that notices a broken routing tree, so these
tests feed it a good tree and four bad ones and require it to tell them apart.
Run directly or from scripts/check-repo.sh:

    python3 scripts/test_check_doc_routing.py
"""
import importlib.util
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check_doc_routing.py")
spec = importlib.util.spec_from_file_location("check_doc_routing", SCRIPT)
check_doc_routing = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_doc_routing)

AGENTS = """# Agent Guide

Last reviewed: 2026-11-11

One line of intro.

| Name and purpose | When to read | Filepath |
|---|---|---|
| Specifications — the contracts | Before changing behaviour | `docs/specs/README.md` |
| Overview — the product summary | You need what OR is | `README.md` |
| Architecture — how it is built | You are changing a subsystem | `docs/architecture/README.md` |
| Evidence — dated receipts | You need the observation behind a row | `docs/evidence/README.md` |

One rule: follow `docs/operations/docs-maintenance.md`.
"""

SPECS = """# Specifications

Last reviewed: 2026-11-11

| Name and purpose | When to read | Filepath |
|---|---|---|
| Editing specification — the timeline contract | Before changing editing | `docs/specs/editing/spec.md` |
"""

EVIDENCE = """# Evidence

Last reviewed: 2026-11-11

| Name and purpose | When to read | Filepath |
|---|---|---|
| 2026-12 receipts | You need a December observation | `docs/evidence/2026-12/README.md` |
"""

ARCH = """# Architecture

Last reviewed: 2026-11-11

| Name and purpose | When to read | Filepath |
|---|---|---|
| System overview — one core, three clients | You need the shape of the system | `docs/architecture/system-overview.md` |
"""


def build(root: Path) -> None:
    files = {
        "AGENTS.md": AGENTS,
        "README.md": "# Product\n\nLast reviewed: 2026-11-11\n",
        "docs/specs/README.md": SPECS,
        "docs/specs/editing/spec.md": "# Editing spec\n\nLast reviewed: 2026-11-11\n",
        "docs/architecture/README.md": ARCH,
        "docs/evidence/README.md": EVIDENCE,
        "docs/evidence/2026-12/README.md": "# Evidence — 2026-12\n",
        "docs/architecture/system-overview.md": "# System overview\n\nLast reviewed: 2026-11-11\n",
    }
    for name, body in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")


class RoutingCheckTest(unittest.TestCase):
    def run_check(self, mutate=None):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build(root)
            if mutate:
                mutate(root)
            return check_doc_routing.check(root)

    def test_a_complete_tree_passes(self):
        self.assertEqual(self.run_check(), 0)

    def test_a_missing_target_fails(self):
        def mutate(root):
            (root / "docs/architecture/system-overview.md").unlink()

        self.assertEqual(self.run_check(mutate), 1)

    def test_an_orphaned_document_fails(self):
        def mutate(root):
            (root / "docs/specs/orphan/spec.md").parent.mkdir(parents=True)
            (root / "docs/specs/orphan/spec.md").write_text("# Orphan\n", encoding="utf-8")

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build(root)
            mutate(root)
            self.assertEqual(check_doc_routing.check(root), 1)

    def test_an_incomplete_entry_fails(self):
        def mutate(root):
            (root / "docs/features").mkdir(parents=True)
            (root / "docs/features/thing.md").write_text("# Thing\n", encoding="utf-8")
            agents = (root / "AGENTS.md").read_text(encoding="utf-8")
            agents += "\n| Features — the capabilities |  | `docs/features/thing.md` |\n"
            (root / "AGENTS.md").write_text(agents)

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_runbook_section_in_agents_fails(self):
        def mutate(root):
            agents = (root / "AGENTS.md").read_text(encoding="utf-8")
            agents += "\n## How to build\n\nRun cargo build.\n"
            (root / "AGENTS.md").write_text(agents)

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_satellite_catalogue_routes_its_own_tree(self):
        def mutate(root):
            satellite = root / "tooling/or-workspace"
            (satellite / "docs").mkdir(parents=True)
            (satellite / "AGENTS.md").write_text(
                "# Satellite\n\n"
                "| Name and purpose | When to read | Filepath |\n"
                "|---|---|---|\n"
                "| Workspace guide — layout and bounds | You are editing a guide | `docs/workspace.md` |\n"
                "| Staged runtime — the CLI the app installs | A tool needs the CLI | `tools/or` |\n"
            )
            (satellite / "docs/workspace.md").write_text("# Workspace\n", encoding="utf-8")
            agents = (root / "AGENTS.md").read_text(encoding="utf-8")
            row = (
                "| Installed workspace — the shipped assistant catalogue | The task changes it | "
                "`tooling/or-workspace/AGENTS.md` |\n"
            )
            agents = agents.replace(
                "| Architecture — how it is built | You are changing a subsystem | `docs/architecture/README.md` |\n",
                "| Architecture — how it is built | You are changing a subsystem | `docs/architecture/README.md` |\n"
                + row,
            )
            (root / "AGENTS.md").write_text(agents)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build(root)
            mutate(root)
            # Register the fixture satellite for this tree only.
            original = check_doc_routing.SATELLITE_INDEXES
            check_doc_routing.SATELLITE_INDEXES = {
                **original,
                "tooling/or-workspace": "AGENTS.md",
            }
            staged = check_doc_routing.SATELLITE_STAGED
            check_doc_routing.SATELLITE_STAGED = staged | {"tooling/or-workspace/tools/or"}
            try:
                self.assertEqual(check_doc_routing.check(root), 0)
                (root / "tooling/or-workspace/docs/workspace.md").unlink()
                self.assertEqual(check_doc_routing.check(root), 1)
            finally:
                check_doc_routing.SATELLITE_INDEXES = original
                check_doc_routing.SATELLITE_STAGED = staged

    def test_an_ignored_satellite_artifact_does_not_change_the_count(self):
        """A gate's total must depend on the commit, not on local artifacts.

        The assistant workspace git-ignores `videos/` and `work/` because they
        hold a developer's productions. `rglob` sees them anyway, so the same
        commit reported a different reachable total on a machine that had run a
        production — the count is what people read to know the tree is intact.
        """

        def mutate(root):
            satellite = root / "tooling/or-workspace"
            (satellite / "docs").mkdir(parents=True)
            (satellite / "AGENTS.md").write_text(
                "# Satellite\n\n"
                "| Name and purpose | When to read | Filepath |\n"
                "|---|---|---|\n"
                "| Workspace guide — layout and bounds | You are editing a guide | `docs/workspace.md` |\n"
            )
            (satellite / "docs/workspace.md").write_text("# Workspace\n", encoding="utf-8")
            agents = (root / "AGENTS.md").read_text(encoding="utf-8")
            row = (
                "| Installed workspace — the shipped assistant catalogue | The task changes it | "
                "`tooling/or-workspace/AGENTS.md` |\n"
            )
            agents = agents.replace(
                "| Architecture — how it is built | You are changing a subsystem | `docs/architecture/README.md` |\n",
                "| Architecture — how it is built | You are changing a subsystem | `docs/architecture/README.md` |\n"
                + row,
            )
            (root / "AGENTS.md").write_text(agents)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build(root)
            mutate(root)
            original = check_doc_routing.SATELLITE_INDEXES
            check_doc_routing.SATELLITE_INDEXES = {
                **original,
                "tooling/or-workspace": "AGENTS.md",
            }
            check_doc_routing.TRACKED_CACHE.clear()
            try:
                self.assertEqual(check_doc_routing.check(root), 0)
                # Commit the tree so the tracked set exists, then drop a
                # production into it the way a real run does.
                subprocess.run(["git", "init", "-q", str(root)], check=True)
                subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
                subprocess.run(
                    ["git", "-C", str(root),
                     "-c", "user.email=t@example.com", "-c", "user.name=t",
                     "commit", "-q", "-m", "fixture"],
                    check=True,
                )
                (root / ".gitignore").write_text(
                    "tooling/or-workspace/work/\n", encoding="utf-8"
                )
                check_doc_routing.TRACKED_CACHE.clear()
                _, before, _ = check_doc_routing.walk(root)
                self.assertEqual(check_doc_routing.check(root), 0)
                production = root / "tooling/or-workspace/work" / "notes.md"
                production.parent.mkdir(parents=True)
                production.write_text("# A developer's local notes\n", encoding="utf-8")
                check_doc_routing.TRACKED_CACHE.clear()
                _, after, _ = check_doc_routing.walk(root)
                self.assertEqual(check_doc_routing.check(root), 0)
                # The bug this pins is a changed total, not a failure: the
                # gate still passed on both machines and reported 174 against
                # 170, which is what a reader takes as the tree's health.
                self.assertEqual(
                    len(after), len(before),
                    "an ignored production must not change the reachable count",
                )
            finally:
                check_doc_routing.SATELLITE_INDEXES = original
                check_doc_routing.TRACKED_CACHE.clear()

    def test_a_bullet_index_survives_a_host_whose_default_encoding_is_not_utf8(self):
        """The satellite index is parsed for an em dash, and must be read as UTF-8.

        Windows defaults to cp1252, which turns that em dash into mojibake, so
        the entry regex matches nothing and a routed satellite page silently
        reads as an empty one: the page count drops with no error at all. The
        simulation below makes `read_text()` without an explicit encoding
        behave the way Windows does, which is the only way to exercise this on a
        UTF-8 host.
        """
        utf8_default = Path.read_text

        def windows_read_text(self, encoding=None, errors=None):
            return utf8_default(self, encoding=encoding or "cp1252", errors=errors)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docs").mkdir(parents=True)
            # The bullet form is the one that depends on the em dash: it is
            # the separator BULLET_NAME matches, so a degraded read loses every
            # entry on the page. (The table form keys on the header cells and
            # survives, which is why only the satellite catalogue regressed.)
            (root / "AGENTS.md").write_text(
                "# Agent Guide\n\n"
                "- **Guide** \u2014 what the em dash separates.\n"
                "  When: you are reading it.\n"
                "  Path: `docs/guide.md`\n",
                encoding="utf-8",
            )
            (root / "docs/guide.md").write_text("# Guide\n", encoding="utf-8")
            Path.read_text = windows_read_text
            try:
                check_doc_routing.TRACKED_CACHE.clear()
                routed, _, errors = check_doc_routing.walk(root)
            finally:
                Path.read_text = utf8_default
                check_doc_routing.TRACKED_CACHE.clear()
            self.assertEqual(errors, [])
            self.assertEqual(
                len(routed), 1, "the bullet index must still parse as routing"
            )

    def test_a_content_table_is_not_read_as_routing(self):
        def mutate(root):
            page = root / "docs/reference/release.md"
            page.parent.mkdir(parents=True, exist_ok=True)
            page.write_text(
                "# Release\n\n| Artifact | Size | Path |\n|---|---|---|\n"
                "| `or.dmg` | 1 | `dist/or.dmg` |\n"
            )
            agents = (root / "AGENTS.md").read_text(encoding="utf-8")
            row = "| Reference — facts and numbers | You need a fact | `docs/reference/release.md` |\n"
            header = "\n| Name and purpose | When to read | Filepath |\n|---|---|---|\n"
            agents = agents.replace("\nOne rule:", header + row + "\nOne rule:")
            (root / "AGENTS.md").write_text(agents)

        self.assertEqual(self.run_check(mutate), 0)


    def test_an_evidence_receipt_with_no_month_index_fails(self):
        # The tree that motivated this guard: a receipt folder with no route. The real
        # repository had 55 such receipts and the gate passed, because evidence pages are
        # exempt from MUST_ROUTE — right about the receipts, wrong about the index to them.
        def mutate(root):
            day = root / "docs/evidence/2026-12-02"
            day.mkdir(parents=True)
            (day / "a-receipt.md").write_text("# A receipt\n", encoding="utf-8")
            month = root / "docs/evidence/2026-12"
            month.mkdir(exist_ok=True)
            (month / "README.md").write_text(
                "# Evidence — 2026-12\n\n| Receipt | Read it when | Filepath |\n"
                "|---|---|---|\n| another receipt | you need it | "
                "`docs/evidence/2026-12-01/another.md` |\n"
            )
            (root / "docs/evidence/2026-12-01").mkdir()
            (root / "docs/evidence/2026-12-01/another.md").write_text("# Another\n", encoding="utf-8")

        self.assertEqual(self.run_check(mutate), 1)

    def test_an_evidence_month_that_does_not_exist_fails_a_dated_folder(self):
        def mutate(root):
            day = root / "docs/evidence/2026-12-02"
            day.mkdir(parents=True)
            (day / "a-receipt.md").write_text("# A receipt\n", encoding="utf-8")

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_month_index_skips_an_index_the_host_cannot_decode(self):
        """The month index is read as UTF-8, whatever the host defaults to.

        The routing pages were pinned first (the bullet lane above), and the
        evidence index was not — so a receipt row holding a UTF-8 curly quote made
        the gate RAISE instead of judging the tree, on the one host whose default
        is cp1252, where byte 0x9D is undefined. Measured 2026-12-08 on the
        Windows host: `UnicodeDecodeError: 'charmap' codec can't decode byte 0x9d
        in position 548`, out of `audit_evidence_months`. Debian and macOS passed.
        """
        utf8_default = Path.read_text

        def windows_read_text(self, encoding=None, errors=None):
            return utf8_default(self, encoding=encoding or "cp1252", errors=errors)

        def mutate(root):
            day = root / "docs/evidence/2026-12-01"
            day.mkdir(parents=True)
            (day / "a.md").write_text("# a\n", encoding="utf-8")
            month = root / "docs/evidence/2026-12"
            month.mkdir(exist_ok=True)
            # The curly quotes are the payload: 0x9D sits inside one of them, and
            # cp1252 has no mapping for it, so a default-encoding read raises.
            (month / "README.md").write_text(
                "# Evidence \u2014 2026-12\n\n| Receipt | Read it when | Filepath |\n"
                "|---|---|---|\n"
                "| \u201ca receipt\u201d | you need it | `docs/evidence/2026-12-01/a.md` |\n",
                encoding="utf-8",
            )

        Path.read_text = windows_read_text
        try:
            self.assertEqual(self.run_check(mutate), 0)
        finally:
            Path.read_text = utf8_default

    def test_a_matching_evidence_month_passes(self):
        def mutate(root):
            for date, name in (("2026-12-01", "a"), ("2026-12-02", "b")):
                day = root / "docs/evidence" / date
                day.mkdir(parents=True)
                (day / f"{name}.md").write_text(f"# {name}\n", encoding="utf-8")
            month = root / "docs/evidence/2026-12"
            month.mkdir(exist_ok=True)
            (month / "README.md").write_text(
                "# Evidence — 2026-12\n\n| Receipt | Read it when | Filepath |\n"
                "|---|---|---|\n"
                "| a | you need it | `docs/evidence/2026-12-01/a.md` |\n"
                "| b | you need it | `docs/evidence/2026-12-02/b.md` |\n"
            )

        self.assertEqual(self.run_check(mutate), 0)


if __name__ == "__main__":
    unittest.main()
