#!/usr/bin/env python3
"""Safety checks for `or-garbage-clean`.

The cleaner deletes files by an allowlist, so the thing that needs a guard is
the allowlist itself: it may only act on a verified OR checkout, only on the
named build/cache/temp paths, never on source, project, backup or a directory
outside OR - and `--dry-run` must remove nothing. Each of those is exercised
here against a throwaway tree.
"""
from __future__ import annotations

import importlib.util
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("or-garbage-clean.py")
spec = importlib.util.spec_from_file_location("or_garbage_clean", SCRIPT)
cleaner = importlib.util.module_from_spec(spec)
# `dataclass` looks its class's module up in `sys.modules`, which the loader
# does not register for a spec loaded from a path.
sys.modules[spec.name] = cleaner
spec.loader.exec_module(cleaner)


def make_or_checkout(root: Path, *, with_core: bool = True, with_app: bool = True) -> Path:
    """A minimal tree that passes `is_or_checkout`."""
    (root / "crates" / "or_core").mkdir(parents=True, exist_ok=True)
    (root / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/or_core"]\n')
    if with_core:
        (root / "crates" / "or_core" / "Cargo.toml").write_text('[package]\nname = "or_core"\n')
    if with_app:
        (root / "apps" / "or_app").mkdir(parents=True, exist_ok=True)
        (root / "apps" / "or_app" / "pubspec.yaml").write_text("name: or_app\n")
    return root


def touch(path: Path, size: int = 8, mtime: float | None = None) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"x" * size)
    if mtime is not None:
        os.utime(path, (mtime, mtime))
    return path


class GarbageCleanSafetyTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="or-garbage-test-")
        self.home = Path(self.temporary.name) / "home"
        self.home.mkdir()
        self.tmp = Path(self.temporary.name) / "tmp"
        self.tmp.mkdir()
        self.root = make_or_checkout(self.home / "Projects" / "OR")

    def tearDown(self) -> None:
        self.temporary.cleanup()

    # -- the allowlist's entry test ----------------------------------------

    def test_is_or_checkout_needs_all_three_markers(self) -> None:
        self.assertTrue(cleaner.is_or_checkout(self.root))
        self.assertFalse(cleaner.is_or_checkout(self.home / "Projects"))
        partial = self.home / "partial"
        (partial / "crates" / "or_core").mkdir(parents=True)
        (partial / "Cargo.toml").write_text("[workspace]\n")
        (partial / "crates" / "or_core" / "Cargo.toml").write_text("")
        self.assertFalse(cleaner.is_or_checkout(partial), "no apps/or_app/pubspec.yaml")

    def test_discovery_ignores_plain_directories_and_unverified_neighbours(self) -> None:
        # a directory that merely looks close but is not an OR checkout
        (self.home / "Projects" / "random-project").mkdir()
        (self.home / "Projects" / "random-project" / "Cargo.toml").write_text("[package]\nname='x'\n")
        # one nested under .hub is a real checkout and is found as well
        hub = make_or_checkout(self.root / ".hub" / "release-debug-main")
        found = cleaner.discover_checkouts(self.home)
        self.assertIn(self.root.resolve(), found)
        self.assertIn(hub.resolve(), found)
        self.assertNotIn((self.home / "Projects" / "random-project").resolve(), found)

    def test_a_root_argument_still_has_to_be_an_or_checkout(self) -> None:
        not_or = self.home / "some-other-repo"
        not_or.mkdir()
        (not_or / "target" / "debug" / "incremental").mkdir(parents=True)
        self.assertEqual(cleaner.verified_roots([not_or]), [])

    # -- the plan only names allowlisted paths -----------------------------

    def test_plan_names_only_the_allowlisted_build_paths(self) -> None:
        touch(self.root / "target" / "debug" / "incremental" / "x", 16)
        touch(self.root / "apps" / "or_app" / "build" / "main.dart.js", 32)
        touch(self.root / "apps" / "or_app" / ".dart_tool" / "flutter_build" / "k.dill", 64)
        # anything not on the list must not appear in the plan
        touch(self.root / "apps" / "or_app" / "lib" / "main.dart", 8)
        touch(self.root / "docs" / "readme.md", 8)
        touch(self.root / "target" / "release" / "or", 8)
        touch(self.root / "scratch.orproj", 8)

        items = cleaner.plan([self.root], False, self.tmp, self.home, None)
        planned = {item.path for item in items}
        self.assertIn(self.root / "target" / "debug" / "incremental", planned)
        self.assertIn(self.root / "apps" / "or_app" / "build", planned)
        self.assertIn(
            self.root / "apps" / "or_app" / ".dart_tool" / "flutter_build", planned
        )
        for kept in (
            self.root / "apps" / "or_app" / "lib",
            self.root / "docs",
            self.root / "target" / "release",
            self.root / "scratch.orproj",
        ):
            self.assertNotIn(kept, planned)
        self.assertFalse(
            any(self.root / "apps" / "or_app" / "lib" in path.parents for path in planned),
            "no planned path may sit inside the source tree",
        )

    def test_deep_paths_are_only_planned_with_the_deep_flag(self) -> None:
        touch(self.root / "apps" / "or_app" / ".dart_tool" / "hooks_runner" / "x", 16)
        touch(self.root / "apps" / "or_app" / ".dart_tool" / "aeh-pub-cache" / "y", 16)
        shallow = cleaner.plan([self.root], False, self.tmp, self.home, None)
        deep = cleaner.plan([self.root], True, self.tmp, self.home, None)
        self.assertFalse(any("hooks_runner" in str(i.path) for i in shallow))
        self.assertFalse(any("aeh-pub-cache" in str(i.path) for i in shallow))
        self.assertTrue(any("hooks_runner" in str(i.path) for i in deep))
        self.assertTrue(any("aeh-pub-cache" in str(i.path) for i in deep))

    # -- the superseded-artifact rule --------------------------------------

    def test_superseded_artifacts_keep_the_newest_per_lane_and_nothing_else(self) -> None:
        deps = self.root / "target" / "debug" / "deps"
        deps.mkdir(parents=True)
        old = touch(deps / "or_core-0123456789abcdef", 32, mtime=1_000)
        new = touch(deps / "or_core-aaaaaaaaaaaaaaaa", 32, mtime=2_000)
        other_lane = touch(deps / "or_core-bbbbbbbbbbbbbbbb.d", 8, mtime=2_001)
        unrelated = touch(deps / "notes.txt", 8)
        unrelated_short_hash = touch(deps / "shape-0a1b2c3d", 8)  # not 16 hex digits

        doomed, freed = cleaner.cargo_superseded(deps)
        self.assertEqual(doomed, [old])
        self.assertEqual(freed, 32)
        self.assertNotIn(new, doomed)
        self.assertTrue(new.exists())
        self.assertTrue(other_lane.exists(), "a different extension is a different lane")
        self.assertTrue(unrelated.exists())
        self.assertTrue(unrelated_short_hash.exists())

    def test_every_lane_keeps_a_survivor(self) -> None:
        deps = self.root / "target" / "debug" / "deps"
        deps.mkdir(parents=True)
        for index in range(4):
            touch(deps / f"or_runtime-{index:016x}", 4, mtime=1_000 + index)
        doomed, freed = cleaner.cargo_superseded(deps)
        self.assertEqual(
            sorted(path.name for path in doomed),
            [
                "or_runtime-0000000000000000",
                "or_runtime-0000000000000001",
                "or_runtime-0000000000000002",
            ],
        )
        self.assertEqual(freed, 12)
        # `cargo_superseded` only names the files; `remove` deletes them and
        # keeps the newest of the lane.
        items = cleaner.plan([self.root], False, self.tmp, self.home, None)
        for item in items:
            cleaner.remove(item, [self.root])
        remaining = sorted(p.name for p in deps.iterdir())
        self.assertEqual(remaining, ["or_runtime-0000000000000003"])

    # -- /tmp and live processes -------------------------------------------

    def test_a_dead_ipc_directory_is_removed(self) -> None:
        dead = self.tmp / "or-ipc-11111111-1111-4111-8111-111111111111"
        dead.mkdir()
        (dead / "s").write_text("not a socket")
        probes = {p.path.name: p for p in cleaner.or_temp_items(self.tmp)}
        self.assertTrue(probes[dead.name].remove, "a non-answering socket is dead")

    def test_an_answering_ipc_socket_is_not_touched(self) -> None:
        live = self.tmp / "or-ipc-33333333-3333-4333-8333-333333333333"
        live.mkdir()
        server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            server.bind(str(live / "s"))
            server.listen(1)
            probes = {p.path.name: p for p in cleaner.or_temp_items(self.tmp)}
            self.assertFalse(probes[live.name].remove)
            self.assertIn("live", probes[live.name].detail)
        finally:
            server.close()

    def test_an_assistant_pointer_for_a_dead_pid_is_removed_and_a_live_one_kept(self) -> None:
        dead = self.tmp / "or-web-assistant"
        dead.mkdir(parents=True)
        (dead / "session-pointer-999999999.json").write_text("{}")
        probes = {p.path.name: p for p in cleaner.or_temp_items(self.tmp)}
        self.assertTrue(probes["or-web-assistant"].remove)
        dead_live = self.tmp / "or-web-assistant"
        (dead_live / f"session-pointer-{os.getpid()}.json").write_text("{}")
        probes = {p.path.name: p for p in cleaner.or_temp_items(self.tmp)}
        self.assertFalse(probes["or-web-assistant"].remove)

    def test_unrelated_tmp_entries_are_never_selected(self) -> None:
        (self.tmp / "something-important").mkdir()
        (self.tmp / "or-other-tool").mkdir()  # not an allowlisted prefix
        probes = cleaner.or_temp_items(self.tmp)
        self.assertEqual(probes, [])

    # -- the entrypoints ---------------------------------------------------

    def run_cleaner(self, *arguments: str) -> subprocess.CompletedProcess[str]:
        environment = dict(os.environ)
        environment["HOME"] = str(self.home)
        environment["TMPDIR"] = str(self.tmp)
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--root", str(self.root), *arguments],
            capture_output=True,
            text=True,
            check=False,
            env=environment,
        )

    def test_root_restricts_the_run_to_that_checkout_only(self) -> None:
        touch(self.root / "target" / "debug" / "incremental" / "a", 16)
        result = self.run_cleaner("--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("OR checkouts (1):", result.stdout)
        lines = [line for line in result.stdout.splitlines() if line.startswith("  /")]
        self.assertTrue(lines, result.stdout)
        self.assertTrue(all(str(self.root.resolve()) in line for line in lines), result.stdout)

    def test_dry_run_removes_nothing(self) -> None:
        touch(self.root / "target" / "debug" / "incremental" / "a", 16)
        touch(self.root / "apps" / "or_app" / "build" / "b", 16)
        source = touch(self.root / "apps" / "or_app" / "lib" / "main.dart", 16)

        result = self.run_cleaner("--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.root / "target" / "debug" / "incremental").exists())
        self.assertTrue((self.root / "apps" / "or_app" / "build").exists())
        self.assertTrue(source.exists())
        self.assertIn("dry run", result.stdout)
        self.assertIn("would be freed", result.stdout)

    def test_a_real_run_removes_the_allowlisted_items_and_keeps_the_rest(self) -> None:
        touch(self.root / "target" / "debug" / "incremental" / "a", 16)
        touch(self.root / "apps" / "or_app" / "build" / "b", 16)
        touch(self.root / "apps" / "or_app" / ".dart_tool" / "flutter_build" / "c", 16)
        source = touch(self.root / "apps" / "or_app" / "lib" / "main.dart", 16)
        project = touch(self.root / "My Project.orproj", 16)
        backup = touch(self.home / "backups" / "opencut-reinforced-pre-final-x" / "or", 16)
        release = touch(self.root / "target" / "release" / "or", 16)
        (self.root / ".git").mkdir()
        touch(self.root / ".git" / "HEAD", 16)

        result = self.run_cleaner()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.root / "target" / "debug" / "incremental").exists())
        self.assertFalse((self.root / "apps" / "or_app" / "build").exists())
        self.assertFalse((self.root / "apps" / "or_app" / ".dart_tool" / "flutter_build").exists())
        for kept in (source, project, backup, release, self.root / ".git" / "HEAD"):
            self.assertTrue(kept.exists(), f"must be kept: {kept}")
        self.assertIn("Total freed", result.stdout)

    def test_missing_paths_are_skipped_cleanly(self) -> None:
        result = self.run_cleaner()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Total freed: 0 B", result.stdout)

    def test_remove_refuses_a_path_outside_the_roots(self) -> None:
        outside = touch(self.home / "precious.txt", 16)
        item = cleaner.Item(
            category="cargo-incremental",
            root=str(self.root),
            path=outside,
            bytes=16,
        )
        freed = cleaner.remove(item, [self.root])
        self.assertEqual(freed, 0)
        self.assertTrue(outside.exists())


if __name__ == "__main__":
    unittest.main()
