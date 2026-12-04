#!/usr/bin/env python3
"""Regression checks for the acceptance gate's own reporting.

The gate once printed `PROJECT_ACCEPTANCE=FAIL — 0 check(s) failed:` while a lane
had just reported `RESULT: FAIL`. Only the shared `run` helper appended to
`failed_checks`; three hand-written `case` blocks set the `failed` flag without
naming the lane, so the summary counted zero and `.hub/gate-report.json` still
listed `covered_gates: ["source-integrity"]`. A reader of either surface could
not tell a red run from a green one.

These checks are static: the invariants are about the script text, and running
the whole gate to observe them would take tens of minutes and need a network.
"""
import re
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("acceptance.sh")


def source() -> str:
    return SCRIPT.read_text(encoding="utf-8")


def failure_arms(text: str) -> list[str]:
    """Every line that sets the failure flag, with the flag set removed.

    `failed=1` and `failed=1;` both appear; a `(( failed ))` test on its own line
    is not an assignment and must not match.
    """
    return [line for line in text.splitlines()
            if re.search(r"(?<![(\w])failed=1(?!\d)", line)]


class FailureNamingTests(unittest.TestCase):
    def test_every_failure_arm_names_the_lane_it_failed(self):
        arms = failure_arms(source())
        self.assertGreater(len(arms), 1, "the gate must still record failures")
        for line in arms:
            with self.subTest(line=line.strip()):
                self.assertIn(
                    "failed_checks+=(", line,
                    "a failing lane must append its own name to failed_checks; "
                    "otherwise the summary prints '0 check(s) failed' and the "
                    "gate report cannot show that anything failed",
                )

    def test_the_summary_refuses_to_count_zero_named_failures(self):
        text = source()
        self.assertIn("a lane failed without naming itself", text,
                      "the summary needs a branch for a failure it cannot name")
        # The branch must come before the counted summary, or the counted one wins.
        guard = text.index("a lane failed without naming itself")
        counted = text.index("PROJECT_ACCEPTANCE=FAIL — %d check(s) failed:")
        self.assertLess(guard, counted,
                        "the nameless-failure guard must run before the counted line")

    def test_the_report_records_the_failing_lane_names(self):
        text = source()
        self.assertIn('"failed": lines(failed_path)', text,
                      "the machine-readable report must carry the failing lanes")
        self.assertIn("failed_file=", text)
        self.assertIn('rm -f "$not_run_file" "$covered_file" "$failed_file"', text,
                      "the temporary file must be cleaned up like its neighbours")

    def test_the_report_still_cannot_overstate_coverage(self):
        text = source()
        self.assertIn('covered_gates+=("product-build")', text)
        # `product-build` is only added when nothing failed.
        guard_start = text.index('if (( failed == 0 )); then\n  covered_gates+=("product-build")')
        self.assertGreater(guard_start, 0,
                           "product-build must stay conditional on a clean run")


if __name__ == "__main__":
    unittest.main()
