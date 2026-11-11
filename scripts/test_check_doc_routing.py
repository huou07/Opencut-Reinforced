#!/usr/bin/env python3
"""Regression checks for the routing validator.

The validator is the only gate that notices a broken routing tree, so these
tests feed it a good tree and four bad ones and require it to tell them apart.
Run directly or from scripts/check-repo.sh:

    python3 scripts/test_check_doc_routing.py
"""
import importlib.util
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

One rule: follow `docs/operations/docs-maintenance.md`.
"""

SPECS = """# Specifications

Last reviewed: 2026-11-11

| Name and purpose | When to read | Filepath |
|---|---|---|
| Editing specification — the timeline contract | Before changing editing | `docs/specs/editing/spec.md` |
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
        "docs/architecture/system-overview.md": "# System overview\n\nLast reviewed: 2026-11-11\n",
    }
    for name, body in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body)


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
            (root / "docs/specs/orphan/spec.md").write_text("# Orphan\n")

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build(root)
            mutate(root)
            self.assertEqual(check_doc_routing.check(root), 1)

    def test_an_incomplete_entry_fails(self):
        def mutate(root):
            (root / "docs/features").mkdir(parents=True)
            (root / "docs/features/thing.md").write_text("# Thing\n")
            agents = (root / "AGENTS.md").read_text()
            agents += "\n| Features — the capabilities |  | `docs/features/thing.md` |\n"
            (root / "AGENTS.md").write_text(agents)

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_runbook_section_in_agents_fails(self):
        def mutate(root):
            agents = (root / "AGENTS.md").read_text()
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
            (satellite / "docs/workspace.md").write_text("# Workspace\n")
            agents = (root / "AGENTS.md").read_text()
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

    def test_a_content_table_is_not_read_as_routing(self):
        def mutate(root):
            page = root / "docs/reference/release.md"
            page.parent.mkdir(parents=True, exist_ok=True)
            page.write_text(
                "# Release\n\n| Artifact | Size | Path |\n|---|---|---|\n"
                "| `or.dmg` | 1 | `dist/or.dmg` |\n"
            )
            agents = (root / "AGENTS.md").read_text()
            row = "| Reference — facts and numbers | You need a fact | `docs/reference/release.md` |\n"
            header = "\n| Name and purpose | When to read | Filepath |\n|---|---|---|\n"
            agents = agents.replace("\nOne rule:", header + row + "\nOne rule:")
            (root / "AGENTS.md").write_text(agents)

        self.assertEqual(self.run_check(mutate), 0)


if __name__ == "__main__":
    unittest.main()
