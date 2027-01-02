#!/usr/bin/env python3
"""Hermetic checks for the optional parallel fleet runner (scripts/or_fleet.py).

The fleet runner is only for the cross-OS mode; these checks pin the parts that
must never hang or crash: argument selection, an offline remote host reported
promptly (`offline`, not a hang), and the merged JSON document shape.
"""
from __future__ import annotations

import json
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


if __name__ == "__main__":
    unittest.main()
