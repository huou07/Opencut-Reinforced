#!/usr/bin/env python3
"""Unit tests for the documentation link checker.

The bug these cover is host-dependent, so the tests never rely on the separator
the running platform happens to produce: they build the paths the way each host
would and assert the checker classifies them identically.
"""
from __future__ import annotations

import os
import pathlib
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_doc_links as checker


class RepoRelativeTests(unittest.TestCase):
    def test_a_posix_path_is_unchanged(self) -> None:
        self.assertEqual(
            checker.repo_relative(Path("docs/archive/2026-01-01/note.md")),
            "docs/archive/2026-01-01/note.md",
        )

    def test_a_windows_path_keeps_its_repository_prefix(self) -> None:
        # `Path` re-spells a joined path with the host separator, so a prefix
        # rule written against "docs/archive/" has to see forward slashes. The
        # `PureWindowsPath` case is what the Windows host actually produces, and
        # it is injected here because a POSIX `Path` cannot express it.
        joined = Path("docs") / "archive" / "note.md"
        self.assertEqual(checker.repo_relative(joined), "docs/archive/note.md")
        self.assertTrue(checker.repo_relative(joined).startswith(checker.ARCHIVE_OK))
        windows_spelling = pathlib.PureWindowsPath("docs", "archive", "note.md")
        self.assertEqual(checker.repo_relative(windows_spelling), "docs/archive/note.md")


class LinkBaseTests(unittest.TestCase):
    def test_ordinary_documentation_resolves_next_to_itself(self) -> None:
        # Tracked paths are repository-relative, so the base has to be too: a
        # gate invoked from `apps/or_app` must resolve the same links the same
        # way as one invoked from the root.
        doc = Path("docs/specs/features/export/spec.md")
        self.assertEqual(checker.link_base(doc), checker.REPO_ROOT / doc.parent)
        self.assertEqual(
            (checker.link_base(doc) / "spec.md").resolve(),
            (checker.REPO_ROOT / doc).resolve(),
        )

    def test_the_tracked_list_is_the_same_from_any_directory(self) -> None:
        """`git ls-files` answers for the cwd, so the gate must pin it.

        Invoked from `apps/or_app` it used to report
        `PASS (0 markdown file(s) checked)`: a gate that passes because it
        looked at nothing is worse than one that fails.
        """
        here = checker.tracked_markdown()
        self.assertGreater(len(here), 100)
        original = os.getcwd()
        try:
            os.chdir(checker.REPO_ROOT / "apps" / "or_app")
            from_subdirectory = checker.tracked_markdown()
        finally:
            os.chdir(original)
        self.assertEqual(here, from_subdirectory)

    def test_a_skill_resolves_against_the_repository_root(self) -> None:
        # A skill's relative links name project files, not files next to the
        # skill, and that rule has to hold whatever separator the host uses.
        doc = Path("tooling") / "dsh-or-skills" / "skills" / "or-motionscene" / "SKILL.md"
        self.assertEqual(checker.link_base(doc), checker.REPO_ROOT)
        self.assertTrue(
            checker.repo_relative(doc).startswith(checker.WORKSPACE_ROOTS[0])
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
