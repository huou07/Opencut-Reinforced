#!/usr/bin/env python3
"""Hermetic checks for the `or build` → `or test` convenience script.

The script is the one cross-OS build-then-test entrypoint; these checks pin its
CLI surface (--help, argument choices, the JSON summary shape) without running a
real build. A fake `or` binary on PATH-like OR_CLI is used so the build and test
verbs answer deterministically and the script's own logic is what is measured.
"""
from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "or_build_and_test.py"


def run(args: list[str], env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        capture_output=True,
        text=True,
        env=env,
        timeout=120,
    )


class BuildAndTestScriptTests(unittest.TestCase):
    def test_help_names_the_three_targets(self) -> None:
        result = run(["--help"])
        self.assertEqual(result.returncode, 0, result.stderr)
        for target in ("deb", "mac", "windows"):
            self.assertIn(target, result.stdout)

    def test_an_unknown_target_is_refused(self) -> None:
        result = run(["plan9"])
        self.assertNotEqual(result.returncode, 0)

    def test_dry_run_reports_one_json_document(self) -> None:
        """`--dry-run` prints one JSON summary; a missing `or` binary is the
        only acceptable non-pass (the summary still parses as one document)."""
        env = dict(os.environ)
        env["OR_CLI"] = "/nonexistent/or"
        result = run(["deb", "--dry-run"], env=env)
        summary = json.loads(result.stdout)
        self.assertEqual(summary["target"], "deb")
        self.assertEqual(summary["status"], "fail")
        self.assertEqual(summary["error"]["code"], "OR_CLI_NOT_FOUND")

    def test_a_missing_or_binary_is_named_with_the_rebuild_hint(self) -> None:
        env = dict(os.environ)
        env["OR_CLI"] = "/nonexistent/or"
        result = run(["mac", "--dry-run"], env=env)
        summary = json.loads(result.stdout)
        self.assertIn("or_cli", summary["error"]["message"])

    @unittest.skipIf(os.name == "nt", "CreateProcess needs a real .exe; the fake CLI is a script")
    def test_plan_json_matches_or_build_document(self) -> None:
        """The script's `--plan` runs `or build <target> --plan --json` and wraps
        its document under `build`, with `plan` as the summary status."""
        fake_dir = Path(tempfile.mkdtemp(prefix="or-fake-cli-"))
        fake = fake_dir / "or"
        body = (
            'import json,sys\n'
            'if "--help" in sys.argv: print("or build"); sys.exit(0)\n'
            'print(json.dumps({"schema_version": 1, "target": sys.argv[2] if len(sys.argv) > 2 else "deb", "adapter_id": "fake", "status": "plan", "stages": [], "artifacts": [], "error": None}))\n'
        )
        fake.write_text(f"#!/usr/bin/env python3\n{body}", encoding="utf-8")
        fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
        try:
            env = dict(os.environ)
            env["OR_CLI"] = str(fake)
            result = run(["deb", "--plan"], env=env)
            summary = json.loads(result.stdout)
            self.assertEqual(summary["status"], "plan")
            self.assertEqual(summary["build"]["status"], "plan")
            self.assertEqual(summary["target"], "deb")
        finally:
            for path in fake_dir.rglob("*"):
                path.unlink(missing_ok=True)
            fake_dir.rmdir()


if __name__ == "__main__":
    unittest.main()
