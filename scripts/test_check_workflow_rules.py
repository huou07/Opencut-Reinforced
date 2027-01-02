#!/usr/bin/env python3
"""Regression checks for the workflow-rule validator.

Each rule the gate enforces is a rule a rewrite can silently drop. These tests
feed the validator a good tree and one broken variant per rule, so a check that
stops seeing its defect fails here rather than passing silently in the gate.

    python3 scripts/test_check_workflow_rules.py
"""
import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check_workflow_rules.py")
spec = importlib.util.spec_from_file_location("check_workflow_rules", SCRIPT)
check_workflow_rules = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_workflow_rules)

AGENTS = """# Agent Guide

Last reviewed: 2027-01-04

One line of intro.

| Name and purpose | When to read | Filepath |
|---|---|---|
| **Rule 1 — Architecture direction** | You need the shape of the code | `docs/architecture/system-overview.md` |
| **Rule 2 — Documentation rule** | Any substantive change | `docs/ops-doc.md` |
| **Rule 3 — Test rule** | Before handing work back | `docs/ops-verify.md` |
| Operations — index of every procedure | You are doing the work | `docs/operations/README.md` |
"""

OPS_INDEX = """# Operations

Last reviewed: 2027-01-04

| Name and purpose | When to read | Filepath |
|---|---|---|
| Github release — zero-build CI | You are verifying a release | `docs/operations/github-release.md` |
"""

RELEASE_WORKFLOW = """name: GitHub Release fresh-machine
on:
  workflow_dispatch:
    inputs:
      tag:
        required: true
permissions:
  contents: write
jobs:
  fresh-linux:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
      - run: gh release download "$OR_RELEASE_TAG" --pattern '*.deb' --pattern 'SHA256SUMS.txt' --pattern 'COMMIT.txt'
      - run: sudo apt-get install -y "./downloaded.deb"
  fresh-macos:
    runs-on: macos-15
    steps:
      - run: hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$dmg"
  fresh-windows:
    runs-on: windows-latest
    steps:
      - run: ./setup.exe /VERYSILENT
  publish:
    needs: [fresh-linux, fresh-macos, fresh-windows]
    runs-on: ubuntu-latest
    steps:
      - run: gh release edit "$OR_RELEASE_TAG" --draft=false
      - run: echo "verified with or test"
"""

BUILD_RS = '''
const LINUX_PROFILE: Profile = Profile { adapter_id: "deb-x86" };
const MACOS_PROFILE: Profile = Profile { adapter_id: "mac-arm" };
const WINDOWS_PROFILE: Profile = Profile { adapter_id: "win-x86" };
const BUILD_ACTIONS: [&str; 3] = ["deb", "mac", "windows"];
'''

TEST_RS = '''
pub(super) const TEST_ACTIONS: [&str; 3] = ["linux", "macos", "windows"];
// adapters: deb-x86, mac-arm, win-x86
fn build_report() -> Value { json!({ "mode": "full", "overall_status": "pass",
  "summary": { "failed": 0, "skipped_fast": 0 } }) }
fn flags(options: &Options) { let _ = options.flag("--fast"); }
'''

ALLOWLIST = "\n".join(
    ["# header"]
    + [f"scripts/file-{n}.sh 0 1 tool-script-linux" for n in range(10)]
)


def build(root: Path) -> None:
    files = {
        "AGENTS.md": AGENTS,
        "docs/operations/README.md": OPS_INDEX,
        "docs/operations/github-release.md": "# Github release\n\nLast reviewed: 2027-01-04\n",
        "docs/architecture/system-overview.md": "# System overview\n\nLast reviewed: 2027-01-04\n",
        "docs/ops-doc.md": "# Doc rule\n\nLast reviewed: 2027-01-04\n",
        "docs/ops-verify.md": "# Test rule\n\nLast reviewed: 2027-01-04\n",
        "apps/or_app/pubspec.yaml": "name: or_app\nversion: 0.1.33+1\n",
        "Cargo.toml": '[workspace.package]\nversion = "0.1.33"\n',
        "scripts/os-boundary-allowlist.txt": ALLOWLIST,
        "crates/or_cli/src/commands/build.rs": BUILD_RS,
        "crates/or_cli/src/commands/test.rs": TEST_RS,
        ".github/workflows/github-release.yml": RELEASE_WORKFLOW,
    }
    for name, body in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")


class WorkflowRulesTest(unittest.TestCase):
    def run_check(self, mutate=None):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            build(root)
            if mutate:
                mutate(root)
            return check_workflow_rules.check(root)

    def test_a_complete_tree_passes(self):
        self.assertEqual(self.run_check(), 0)

    def test_agents_missing_a_rule_fails(self):
        def mutate(root):
            path = root / "AGENTS.md"
            path.write_text(path.read_text().replace("Rule 3", "Rule three"), encoding="utf-8")

        self.assertEqual(self.run_check(mutate), 1)

    def test_agents_growing_a_content_section_fails(self):
        def mutate(root):
            path = root / "AGENTS.md"
            path.write_text(path.read_text() + "\n## Cross-OS rules\n\nNever harmonize.\n")

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_second_copy_of_the_cross_os_rules_fails(self):
        def mutate(root):
            path = root / "AGENTS.md"
            path.write_text(
                path.read_text() + "\nCross-OS rules, in one breath: do not harmonize.\n"
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_missing_review_date_fails(self):
        def mutate(root):
            (root / "docs/features").mkdir(parents=True)
            (root / "docs/features/thing.md").write_text("# Thing\n", encoding="utf-8")

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_version_mismatch_fails(self):
        def mutate(root):
            (root / "apps/or_app/pubspec.yaml").write_text(
                "name: or_app\nversion: 0.1.34+1\n", encoding="utf-8"
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_an_allowlist_over_budget_fails(self):
        def mutate(root):
            rows = [f"scripts/file-{n}.sh 0 1 tool-script-linux" for n in range(36)]
            (root / "scripts/os-boundary-allowlist.txt").write_text(
                "\n".join(rows), encoding="utf-8"
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_two_targets_sharing_an_adapter_fails(self):
        def mutate(root):
            path = root / "crates/or_cli/src/commands/build.rs"
            path.write_text(
                path.read_text().replace('MACOS_PROFILE: Profile = Profile { adapter_id: "mac-arm" }',
                                          'MACOS_PROFILE: Profile = Profile { adapter_id: "deb-x86" }'),
                encoding="utf-8",
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_or_test_losing_an_adapter_fails(self):
        def mutate(root):
            path = root / "crates/or_cli/src/commands/test.rs"
            path.write_text(path.read_text().replace("win-x86", "win-dropped"), encoding="utf-8")

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_build_step_in_the_release_lane_fails(self):
        def mutate(root):
            path = root / ".github/workflows/github-release.yml"
            path.write_text(
                path.read_text().replace(
                    "      - run: sudo apt-get install -y \"./downloaded.deb\"",
                    "      - run: cargo build --release -p or_cli\n      - run: sudo apt-get install -y \"./downloaded.deb\"",
                ),
                encoding="utf-8",
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_toolchain_install_in_the_release_lane_fails(self):
        def mutate(root):
            path = root / ".github/workflows/github-release.yml"
            path.write_text(
                path.read_text().replace(
                    "      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
                    "      - uses: dtolnay/rust-toolchain@abc # v1\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
                ),
                encoding="utf-8",
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_hand_glued_packaging_command_in_a_doc_fails(self):
        def mutate(root):
            page = root / "docs/operations/local-lab.md"
            page.write_text(
                "# Local lab\n\nLast reviewed: 2027-01-04\n\nRun:\n\n```sh\ncargo build --release\n```\n",
                encoding="utf-8",
            )

        self.assertEqual(self.run_check(mutate), 1)

    def test_a_missing_release_workflow_fails(self):
        def mutate(root):
            (root / ".github/workflows/github-release.yml").unlink()

        self.assertEqual(self.run_check(mutate), 1)


if __name__ == "__main__":
    unittest.main()
