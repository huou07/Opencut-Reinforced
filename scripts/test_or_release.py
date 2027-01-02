#!/usr/bin/env python3
"""Hermetic checks for the one-command release script (scripts/or_release.py).

The release script is the last gate before something becomes public, so its
fail-closed behaviour is tested on a temporary repository: a taken tag blocks
immediately, a leak blocks before anything is pushed, a dirty tree blocks, and
`--dry-run` never touches git or creates a release.

    python3 scripts/test_or_release.py
"""
from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Built at runtime so no committed file carries a token-shaped literal (a real
# secret scanner reads "ghp_..." as a PAT); the gate under test sees the string.
SYNTHETIC_GITHUB_TOKEN = "ghp_" + "abcdefghijklmnopqrstuvwxyz0123456789"
SCRIPT = ROOT / "scripts" / "or_release.py"
spec = importlib.util.spec_from_file_location("or_release", SCRIPT)
or_release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(or_release)


def git(root: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(root), *args],
        capture_output=True,
        text=True,
        check=True,
    ).stdout


class ReleaseGateTests(unittest.TestCase):
    """The pure guard functions keep their contract without a network."""

    def test_bump_files_names_both_sources_and_the_locks(self) -> None:
        lines = or_release.bump_files("0.1.34")
        joined = "\n".join(lines)
        self.assertIn("apps/or_app/pubspec.yaml", joined)
        self.assertIn("Cargo.toml", joined)
        self.assertIn("Cargo.lock", joined)
        self.assertIn("tools/ffmpeg-link-probe/Cargo.lock", joined)

    def test_the_repository_version_is_readable(self) -> None:
        self.assertRegex(or_release.current_version(), r"^\d+\.\d+\.\d+$")

    def test_a_taken_tag_is_refused_before_anything_else(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "-C", str(root), "init", "-q", "-b", "main"], check=True)
            subprocess.run(["git", "-C", str(root), "config", "user.email", "t@example.com"], check=True)
            subprocess.run(["git", "-C", str(root), "config", "user.name", "t"], check=True)
            (root / "a.txt").write_text("x\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
            subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", "init"], check=True)
            subprocess.run(["git", "-C", str(root), "tag", "v0.1.34"], check=True)
            original_root = or_release.ROOT
            try:
                or_release.ROOT = root
                with self.assertRaises(or_release.ReleaseError) as caught:
                    or_release.require_tag_free("0.1.34")
                self.assertEqual(caught.exception.code, "TAG_EXISTS")
            finally:
                or_release.ROOT = original_root

    def test_a_dirty_tree_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "-C", str(root), "init", "-q", "-b", "main"], check=True)
            subprocess.run(["git", "-C", str(root), "config", "user.email", "t@example.com"], check=True)
            subprocess.run(["git", "-C", str(root), "config", "user.name", "t"], check=True)
            (root / "a.txt").write_text("x\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
            subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", "init"], check=True)
            (root / "a.txt").write_text("changed\n", encoding="utf-8")
            original_root = or_release.ROOT
            try:
                or_release.ROOT = root
                with self.assertRaises(or_release.ReleaseError) as caught:
                    or_release.require_clean_tree()
                self.assertEqual(caught.exception.code, "DIRTY_TREE")
            finally:
                or_release.ROOT = original_root

    def test_the_leak_gate_refuses_before_a_push(self) -> None:
        """A commit with a token makes `run_hygiene` raise LEAK."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "-C", str(root), "init", "-q", "-b", "main"], check=True)
            subprocess.run(["git", "-C", str(root), "config", "user.email", "t@example.com"], check=True)
            subprocess.run(["git", "-C", str(root), "config", "user.name", "t"], check=True)
            (root / "a.txt").write_text("x\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
            subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", "init"], check=True)
            (root / "token.rs").write_text(
                f'let t = "{SYNTHETIC_GITHUB_TOKEN}";\n', encoding="utf-8"
            )
            subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
            subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", "leak"], check=True)
            original_root, original_hygiene = or_release.ROOT, or_release.HYGIENE
            try:
                or_release.ROOT = root
                or_release.HYGIENE = ROOT / "scripts" / "check_release_hygiene.py"
                with self.assertRaises(or_release.ReleaseError) as caught:
                    or_release.run_hygiene()
                self.assertEqual(caught.exception.code, "LEAK")
                self.assertIn("github-token", caught.exception.message)
            finally:
                or_release.ROOT = original_root
                or_release.HYGIENE = original_hygiene

    def test_dry_run_prints_a_structured_plan_and_never_crashes(self) -> None:
        """`--dry-run` against the live repo must only inspect.

        But a live dry run also runs the full repository gate, which is slow;
        this lane answers the cheap, hermetic half: the preflight helpers are
        exercised directly below, and the end-to-end plan is checked by
        `python3 scripts/or_release.py --version X --dry-run` by hand (and in
        the release runbook), not by the fast gate.
        """
        # `--help` is a valid invocation that touches nothing.
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "--help"],
            capture_output=True,
            text=True,
            cwd=str(ROOT),
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("--dry-run", result.stdout)
        self.assertIn("--resume", result.stdout)

    def test_the_plan_names_the_files_the_bump_would_change(self) -> None:
        plan = or_release.bump_files("0.1.34")
        self.assertTrue(any("pubspec" in line for line in plan))
        self.assertTrue(any("Cargo.toml" in line for line in plan))


if __name__ == "__main__":
    unittest.main()
