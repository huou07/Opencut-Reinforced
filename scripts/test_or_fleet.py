#!/usr/bin/env python3
"""Hermetic checks for the optional parallel fleet runner (scripts/or_fleet.py).

The fleet runner is only for the cross-OS mode; these checks pin the parts that
must never hang or crash: argument selection, an offline remote host reported
promptly (`offline`, not a hang), and the merged JSON document shape.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "or_fleet.py"


def run(args: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        capture_output=True,
        text=True,
        timeout=120,
    )


class FleetTests(unittest.TestCase):
    def test_help_names_the_optional_targets(self) -> None:
        result = run(["--help"])
        self.assertEqual(result.returncode, 0, result.stderr)
        for flag in ("--deb", "--mac-ssh", "--win-ssh"):
            self.assertIn(flag, result.stdout)

    def test_no_target_is_refused(self) -> None:
        result = run(["--json"])
        self.assertNotEqual(result.returncode, 0)

    def test_an_offline_host_is_reported_at_once_not_a_hang(self) -> None:
        """A non-existent host must come back `offline` well under the probe
        timeout budget instead of stalling on a connection."""
        started = time.monotonic()
        result = run(
            [
                "--mac-ssh",
                "or-fleet-no-such-host.invalid",
                "--ssh-timeout",
                "3",
                "--json",
            ]
        )
        elapsed = time.monotonic() - started
        document = json.loads(result.stdout)
        self.assertEqual(document["status"], "fail")
        self.assertEqual(document["summary"]["offline"], 1)
        target = document["targets"][0]
        self.assertEqual(target["target"], "mac")
        self.assertEqual(target["status"], "offline")
        self.assertEqual(target["error"]["code"], "HOST_OFFLINE")
        self.assertLess(elapsed, 30, "an offline host must not hang the fleet")


class FleetSchemaTests(unittest.TestCase):
    """The fleet must report a malformed build_and_test document as a row.

    An early `or build` failure left `build: null` in the summary and the old
    `summarise_target` called `.get` on `None`: the run died with
    `'NoneType' object has no attribute 'get'` and the real error was lost.
    """

    @classmethod
    def setUpClass(cls) -> None:
        import importlib.util

        spec = importlib.util.spec_from_file_location("or_fleet", SCRIPT)
        cls.fleet = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.fleet)

    def test_null_build_and_test_is_a_failed_row_not_a_crash(self) -> None:
        row = self.fleet.summarise_target(
            "deb", "local", 1,
            json.dumps({"status": "fail", "build": None, "test": None,
                        "error": {"code": "BUILD_FAILED", "message": "preflight"}}),
            "", 5,
        )
        self.assertEqual(row["status"], "fail")
        self.assertEqual(row["error"]["code"], "BUILD_FAILED")

    def test_a_fail_without_an_error_still_names_a_reason(self) -> None:
        row = self.fleet.summarise_target("deb", "local", 1, json.dumps({"status": "fail"}), "", 5)
        self.assertEqual(row["status"], "fail")
        self.assertEqual(row["error"]["code"], "TARGET_FAILED")

    def test_non_object_json_is_rejected_with_a_message(self) -> None:
        row = self.fleet.summarise_target("deb", "local", 1, "null", "", 5)
        self.assertEqual(row["status"], "fail")
        self.assertEqual(row["error"]["code"], "INVALID_JSON")

    def test_a_green_document_summarises_its_commit_and_test(self) -> None:
        row = self.fleet.summarise_target(
            "mac", "m5", 0,
            json.dumps({
                "status": "pass",
                "build": {"duration_ms": 3, "commit": "abc123", "artifacts": [{"path": "a.dmg"}]},
                "test": {"overall_status": "pass", "mode": "full", "summary": {"failed": 0}},
            }),
            "", 9,
        )
        self.assertEqual(row["status"], "pass")
        self.assertEqual(row["commit"], "abc123")
        self.assertEqual(row["test"]["mode"], "full")
        self.assertEqual(row["artifacts"][0]["path"], "a.dmg")


class FleetSyncTests(unittest.TestCase):
    """`--sync-sha` proves every host is on the same commit before building."""

    @classmethod
    def setUpClass(cls) -> None:
        import importlib.util

        spec = importlib.util.spec_from_file_location("or_fleet", SCRIPT)
        cls.fleet = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.fleet)

    def _fixture_repo(self):
        import tempfile
        from pathlib import Path

        directory = tempfile.TemporaryDirectory(prefix="or-fleet-sync-")
        self.addCleanup(directory.cleanup)
        repo = Path(directory.name)
        subprocess.run(["git", "-C", str(repo), "init", "-q", "-b", "main"], check=True)
        subprocess.run(["git", "-C", str(repo), "config", "user.email", "t@example.com"], check=True)
        subprocess.run(["git", "-C", str(repo), "config", "user.name", "t"], check=True)
        (repo / "a.txt").write_text("one\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
        subprocess.run(["git", "-C", str(repo), "commit", "-q", "-m", "one"], check=True)
        first = subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "HEAD"],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        (repo / "a.txt").write_text("two\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
        subprocess.run(["git", "-C", str(repo), "commit", "-q", "-m", "two"], check=True)
        second = subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "HEAD"],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        return repo, first, second

    def test_local_sync_checks_out_the_target_sha(self) -> None:
        repo, first, second = self._fixture_repo()
        result = self.fleet.git_sync_local(first, repo)
        self.assertTrue(result["ok"], result)
        self.assertEqual(result["head"], first)
        # And the checkout is really on it.
        self.assertEqual(
            subprocess.run(
                ["git", "-C", str(repo), "rev-parse", "HEAD"],
                capture_output=True, text=True, check=True,
            ).stdout.strip(),
            first,
        )

    def test_local_sync_refuses_a_dirty_worktree(self) -> None:
        repo, first, _ = self._fixture_repo()
        (repo / "a.txt").write_text("dirty\n", encoding="utf-8")
        result = self.fleet.git_sync_local(first, repo)
        self.assertFalse(result["ok"])
        self.assertEqual(result["code"], "DIRTY_WORKTREE")

    def test_local_sync_refuses_an_unknown_sha(self) -> None:
        repo, _, _ = self._fixture_repo()
        result = self.fleet.git_sync_local("0" * 40, repo)
        self.assertFalse(result["ok"])
        self.assertEqual(result["code"], "SYNC_SHA_UNKNOWN")

    def test_sync_rejects_a_host_that_cannot_reach_the_sha(self) -> None:
        row = self.fleet.git_sync_remote("mac", "or-fleet-no-such-host.invalid", "$HOME/x", "0" * 40, 2)
        self.assertFalse(row["ok"])
        self.assertIn(row["code"], ("SYNC_SSH", "SYNC_FAILED"))

    def test_the_config_resolves_a_root_and_env_per_host(self) -> None:
        # host_config reads the gitignored local file; with no file it is empty
        # and the env override still wins.
        os.environ["OR_FLEET_MAC_ROOT"] = "/tmp/fixture-root"
        try:
            self.assertEqual(self.fleet.host_config("mac").get("root"), "/tmp/fixture-root")
        finally:
            os.environ.pop("OR_FLEET_MAC_ROOT", None)


if __name__ == "__main__":
    unittest.main()
