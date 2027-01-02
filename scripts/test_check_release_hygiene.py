#!/usr/bin/env python3
"""Hermetic checks for the anti-leak gate (scripts/check_release_hygiene.py).

Every pattern in that gate exists to stop one concrete leak, and a gate that
silently stops seeing its defect passes. These tests build tiny git trees with
one leak each and one legitimate fixture, and require the gate to tell them
apart.

    python3 scripts/test_check_release_hygiene.py
"""
from __future__ import annotations

import importlib.util
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check_release_hygiene.py")
spec = importlib.util.spec_from_file_location("check_release_hygiene", SCRIPT)
hygiene = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hygiene)

USERS = ["huou07", "meomeo", "hp"]

# A synthetic GitHub token shape for the fixtures: built at runtime so the
# source file never carries a literal that a secret scanner (gitleaks) reads as
# a real PAT. The gate under test matches the assembled string.
SYNTHETIC_GITHUB_TOKEN = "ghp_" + "abcdefghijklmnopqrstuvwxyz0123456789"
SYNTHETIC_JWT = (
    "eyJhbGciOiJIUzI1NiJ9" + "." + "eyJzdWIiOiIxMjM0NTY3ODkwIn0" + "." + "abcdefghijklmnopqrstuv"
)


def git(root: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(root), *args],
        capture_output=True,
        text=True,
        check=True,
    ).stdout


def make_repo(root: Path, files: dict[str, str]) -> None:
    git(root, "init", "-q", "-b", "main")
    git(root, "config", "user.email", "t@example.com")
    git(root, "config", "user.name", "t")
    for name, body in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "base")


def commit(root: Path, files: dict[str, str], message: str = "change") -> None:
    for name, body in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", message)


class HygieneScanTests(unittest.TestCase):
    def scan(self, files_after: dict[str, str], base_files: dict[str, str] | None = None):
        """Create a repo with a base commit, then an unpushed commit."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            make_repo(root, base_files or {"README.md": "# Project\n"})
            commit(root, files_after)
            findings, commits = hygiene.scan_history(root, "HEAD~1", "HEAD", USERS)
            return findings, commits

    # -- secrets ---------------------------------------------------------

    def test_a_github_token_in_a_new_commit_fails(self) -> None:
        findings, _ = self.scan({"src/main.rs": f'const TOKEN: &str = "{SYNTHETIC_GITHUB_TOKEN}";\n'})
        self.assertTrue(any(f.code == "github-token" for f in findings), findings)

    def test_a_private_key_in_a_new_commit_fails(self) -> None:
        findings, _ = self.scan({"deploy/key.txt": "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n"})
        self.assertTrue(any(f.code == "private-key" for f in findings), findings)

    def test_an_api_key_and_jwt_fail(self) -> None:
        findings, _ = self.scan(
            {
                "src/a.rs": 'let k = "sk-1234567890abcdefghijklmnopqrstuv";\n',
                "src/b.rs": f'let jwt = "{SYNTHETIC_JWT}";\n',
            }
        )
        codes = {f.code for f in findings}
        self.assertIn("openai-key", codes)
        self.assertIn("jwt", codes)

    def test_a_tracked_env_file_fails(self) -> None:
        findings, _ = self.scan({"config/.env.local": "OR_WEB_TOKEN=abc\n"})
        self.assertTrue(any(f.code == "tracked-local-config" for f in findings), findings)

    # -- personal machine traces ----------------------------------------

    def test_a_developer_home_path_fails(self) -> None:
        findings, _ = self.scan({"src/paths.rs": 'let p = "/home/huou07/Projects/OR/x";\n'})
        self.assertTrue(any(f.code == "personal-path" for f in findings), findings)

    def test_a_windows_builder_path_fails(self) -> None:
        findings, _ = self.scan({"scripts/build.ps1": '$p = "C:\\Users\\hp\\or-build\\x"\n'})
        self.assertTrue(any(f.code == "personal-path" for f in findings), findings)

    def test_a_private_ip_fails(self) -> None:
        findings, _ = self.scan({"scripts/run.sh": "curl http://10.8.0.3:8737/health\n"})
        self.assertTrue(any(f.code == "private-ip" for f in findings), findings)

    def test_a_personal_data_folder_path_fails(self) -> None:
        findings, _ = self.scan({"scripts/backup.sh": '/home/huou07/OR Projects/x\n'})
        self.assertTrue(any(f.code == "personal-data" for f in findings), findings)

    # -- legitimate fixtures are not reported ---------------------------

    def test_a_synthetic_test_fixture_is_not_reported(self) -> None:
        findings, _ = self.scan(
            {
                "apps/or_app/test/path_test.dart": (
                    "expect(line, 'file:///home/huou07/Projects/OR/apps');\n"
                    "expect(address, '192.168.1.20:8737');\n"
                ),
                "crates/or_core/tests/fixture.rs": (
                    '#[test] fn a_user_path() { assert_eq!(name("C:\\\\Users\\\\hp\\\\a.mp4"), "a.mp4"); }\n'
                ),
            }
        )
        self.assertEqual([f for f in findings if f.code in ("personal-path", "private-ip")], [], findings)

    def test_the_documented_relay_address_is_not_reported(self) -> None:
        findings, _ = self.scan({"docs/features/remote-web-surface.md": "The relay answers on 10.8.0.1:8737.\n"})
        self.assertEqual([f for f in findings if f.code == "private-ip"], [], findings)

    def test_a_real_build_artifact_is_a_stray_file(self) -> None:
        findings, _ = self.scan({"target/debug/or": "binary\n", "nohup.out": "log\n"})
        paths = {f.path for f in findings if f.code == "stray-file"}
        self.assertIn("target/debug/or", paths)

    def test_the_unpushed_range_counts_its_commits(self) -> None:
        findings, commits = self.scan({"README.md": "# Project\n\nchanged\n"})
        self.assertEqual(commits, 1)
        self.assertEqual(findings, [])

    # -- post-package (artifact hygiene) --------------------------------

    def test_artifact_scan_reports_a_builder_path_in_a_checksum_side_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "COMMIT.txt").write_text("commit 1234\n", encoding="utf-8")
            (root / "SHA256SUMS.txt").write_text("a" * 64 + "  Opencut-Reinforced-0.1.34-linux-x64.deb\n", encoding="utf-8")
            (root / "notes.md").write_text("built at /home/huou07/or-build\n", encoding="utf-8")
            findings = hygiene.scan_artifacts(root, root, USERS)
            self.assertTrue(any(f.code == "personal-path" and "notes.md" in f.path for f in findings), findings)

    def test_artifact_scan_requires_a_commit_sha(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "COMMIT.txt").write_text("commit abcd\n", encoding="utf-8")
            (root / "SHA256SUMS.txt").write_text("a" * 64 + "  x.deb\n", encoding="utf-8")
            findings = hygiene.scan_artifacts(root, root, USERS)
            self.assertTrue(any(f.code == "artifact-commit" for f in findings), findings)

    def test_artifact_scan_rejects_a_malformed_checksum_line(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "COMMIT.txt").write_text("commit " + "a" * 40 + "\n", encoding="utf-8")
            (root / "SHA256SUMS.txt").write_text("deadbeef  x.deb\n", encoding="utf-8")
            findings = hygiene.scan_artifacts(root, root, USERS)
            self.assertTrue(any(f.code == "artifact-checksum" for f in findings), findings)

    def test_cli_exit_is_nonzero_on_a_leak(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            make_repo(root, {"README.md": "# Project\n"})
            commit(root, {"src/token.rs": f'let t = "{SYNTHETIC_GITHUB_TOKEN}";\n'})
            env = dict(os.environ)
            env["OR_DEV_USERS"] = ",".join(USERS)
            result = subprocess.run(
                [sys_python(), str(SCRIPT), "--root", str(root), "--base", "HEAD~1", "--json"],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertNotEqual(result.returncode, 0)
            document = json.loads(result.stdout)
            self.assertGreater(document["violations"], 0)

    def test_cli_passes_on_a_clean_commit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            make_repo(root, {"README.md": "# Project\n"})
            commit(root, {"src/lib.rs": "pub fn answer() -> u32 { 42 }\n"})
            result = subprocess.run(
                [sys_python(), str(SCRIPT), "--root", str(root), "--base", "HEAD~1"],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("PASS", result.stdout)


def sys_python() -> str:
    import sys

    return sys.executable


if __name__ == "__main__":
    unittest.main()
