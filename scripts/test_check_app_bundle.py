#!/usr/bin/env python3
"""Hermetic checks for the packaging entrypoint guard.

The 2026-10-19 Developer Preview shipped desktop bundles whose Dart entrypoint
was the integration-test listener, so the app opened to a black screen. These
checks pin the guard that makes that packaging mistake fail loudly, without a
Flutter SDK or a device: a fake bundle is enough to prove the classification.
"""
from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "check_app_bundle.py"

PRODUCT_KERNEL = (
    b"\xd9\x01\x00\x00kernel package:or_app/main.dart package:flutter/material.dart"
)
TEST_KERNEL = (
    b"\xd9\x01\x00\x00kernel package:or_app/main.dart "
    b"file:///tmp/flutter_tools.X/flutter_test_listener.Y/listener.dart "
    b"package:integration_test/integration_test.dart "
    b"integration_test/core_bridge_test.dart"
)


def run(platform: str, bundle: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), "--platform", platform, str(bundle)],
        capture_output=True,
        text=True,
        timeout=60,
    )


def make_bundle(root: Path, platform: str, kernel: bytes) -> Path:
    if platform == "macos":
        bundle = root / "or_app.app"
        (bundle / "Contents/MacOS").mkdir(parents=True)
        (bundle / "Contents/MacOS/or_app").write_bytes(b"launcher")
        kernel_path = (
            bundle
            / "Contents/Frameworks/App.framework/Resources/flutter_assets"
            / "kernel_blob.bin"
        )
    else:
        bundle = root / "bundle"
        (bundle / "data/flutter_assets").mkdir(parents=True)
        launcher = "or_app.exe" if platform == "windows" else "or_app"
        (bundle / launcher).write_bytes(b"launcher")
        kernel_path = bundle / "data/flutter_assets/kernel_blob.bin"
    kernel_path.parent.mkdir(parents=True, exist_ok=True)
    kernel_path.write_bytes(kernel)
    return bundle


def make_windows_release_bundle(root: Path, snapshot: bytes = PRODUCT_KERNEL) -> Path:
    """A minimal Windows release bundle: AOT data/app.so, no kernel_blob.bin,
    the app-local DLLs/helpers and the web editor."""
    bundle = root / "bundle"
    (bundle / "data/flutter_assets").mkdir(parents=True)
    (bundle / "data/web").mkdir(parents=True)
    for name in (
        "or_app.exe",
        "or.exe",
        "ffmpeg.exe",
        "ffprobe.exe",
        "whisper-cli.exe",
        "or-whisper-provider.exe",
        "flutter_windows.dll",
        "or_app_bridge.dll",
        "vcruntime140.dll",
        "msvcp140.dll",
    ):
        (bundle / name).write_bytes(b"stub")
    (bundle / "data/app.so").write_bytes(snapshot)
    (bundle / "data/icudtl.dat").write_bytes(b"icu")
    (bundle / "data/web/index.html").write_bytes(b"<html></html>")
    (bundle / "data/web/main.dart.js").write_bytes(b"// web")
    return bundle


class AppBundleGuardCase(unittest.TestCase):
    def test_every_platform_accepts_the_product_entrypoint(self) -> None:
        for platform in ("linux", "windows", "macos"):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as directory:
                if platform == "windows":
                    bundle = make_windows_release_bundle(Path(directory))
                else:
                    bundle = make_bundle(Path(directory), platform, PRODUCT_KERNEL)
                completed = run(platform, bundle)
                self.assertEqual(completed.returncode, 0, completed.stderr)
                self.assertIn("APP BUNDLE OK", completed.stdout)

    def test_every_platform_rejects_the_integration_test_entrypoint(self) -> None:
        for platform in ("linux", "windows", "macos"):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as directory:
                if platform == "windows":
                    bundle = make_windows_release_bundle(Path(directory), TEST_KERNEL)
                else:
                    bundle = make_bundle(Path(directory), platform, TEST_KERNEL)
                completed = run(platform, bundle)
                self.assertEqual(completed.returncode, 1, completed.stdout)
                self.assertIn("integration-test build", completed.stderr)
                self.assertIn("flutter_test_listener", completed.stderr)

    def test_the_marker_is_not_reported_for_a_product_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "linux", PRODUCT_KERNEL)
            completed = run("linux", bundle)
            self.assertNotIn("integration-test build", completed.stderr)

    def test_a_missing_kernel_is_refused_instead_of_assumed_good(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "linux", PRODUCT_KERNEL)
            (bundle / "data/flutter_assets/kernel_blob.bin").unlink()
            completed = run("linux", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("no kernel_blob.bin", completed.stderr)

    def test_a_release_macos_bundle_without_kernel_is_checked_by_its_aot_snapshot(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "macos", PRODUCT_KERNEL)
            (bundle / "Contents/Frameworks/App.framework/Resources/flutter_assets/kernel_blob.bin").unlink()
            snapshot = bundle / "Contents/Frameworks/App.framework/Versions/A/App"
            snapshot.parent.mkdir(parents=True)
            snapshot.write_bytes(PRODUCT_KERNEL)
            completed = run("macos", bundle)
            self.assertEqual(completed.returncode, 0, completed.stderr)
            self.assertIn("APP BUNDLE OK", completed.stdout)

    def test_a_release_macos_bundle_with_a_test_aot_snapshot_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "macos", PRODUCT_KERNEL)
            (bundle / "Contents/Frameworks/App.framework/Resources/flutter_assets/kernel_blob.bin").unlink()
            snapshot = bundle / "Contents/Frameworks/App.framework/Versions/A/App"
            snapshot.parent.mkdir(parents=True)
            snapshot.write_bytes(TEST_KERNEL)
            completed = run("macos", bundle)
            self.assertEqual(completed.returncode, 1, completed.stdout)
            self.assertIn("integration-test build", completed.stderr)

    def test_a_macos_bundle_with_the_android_jni_asset_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "macos", PRODUCT_KERNEL)
            (bundle / "Contents/Frameworks/libdartjni.so").write_bytes(b"not really")
            completed = run("macos", bundle)
            self.assertEqual(completed.returncode, 1, completed.stdout)
            self.assertIn("libdartjni.so", completed.stderr)

    def test_a_missing_launcher_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "linux", PRODUCT_KERNEL)
            (bundle / "or_app").unlink()
            completed = run("linux", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("no or_app launcher", completed.stderr)

    def test_the_platform_launcher_name_is_enforced(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "windows", PRODUCT_KERNEL)
            completed = run("macos", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("no Contents/MacOS/or_app launcher", completed.stderr)

    def test_a_windows_release_bundle_missing_a_helper_or_vc_runtime_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_windows_release_bundle(Path(directory))
            (bundle / "whisper-cli.exe").unlink()
            completed = run("windows", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("whisper-cli.exe", completed.stderr)
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_windows_release_bundle(Path(directory))
            (bundle / "vcruntime140.dll").unlink()
            completed = run("windows", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("vcruntime140.dll", completed.stderr)

    def test_a_windows_bundle_with_a_debug_kernel_or_a_builder_path_or_forbidden_lib_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_windows_release_bundle(Path(directory))
            (bundle / "data/flutter_assets/kernel_blob.bin").write_bytes(PRODUCT_KERNEL)
            completed = run("windows", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("kernel_blob.bin", completed.stderr)
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_windows_release_bundle(Path(directory))
            (bundle / "or_app_bridge.dll").write_bytes(b"junk C:\\Users\\builder\\.cargo\\registry\\src junk")
            completed = run("windows", bundle)
            self.assertEqual(completed.returncode, 1)
            self.assertIn("builder path", completed.stderr)
        for forbidden in ("libx264.dll", "libopenh264.dll", "libjvm.dll", "jvm.dll"):
            with self.subTest(forbidden=forbidden), tempfile.TemporaryDirectory() as directory:
                bundle = make_windows_release_bundle(Path(directory))
                (bundle / forbidden).write_bytes(b"x")
                completed = run("windows", bundle)
                self.assertEqual(completed.returncode, 1)
                self.assertIn(forbidden, completed.stderr)

    def test_a_linux_bundle_with_the_android_jni_asset_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bundle = make_bundle(Path(directory), "linux", PRODUCT_KERNEL)
            (bundle / "lib").mkdir()
            (bundle / "lib/libdartjni.so").write_bytes(b"\x7fELF not really")
            completed = run("linux", bundle)
            self.assertEqual(completed.returncode, 1, completed.stdout)
            self.assertIn("libdartjni.so", completed.stderr)
            self.assertIn("Android JNI asset", completed.stderr)

    def test_a_linux_elf_that_needs_libjvm_is_refused(self) -> None:
        if shutil.which("cc") is None or shutil.which("patchelf") is None:
            self.skipTest("a C compiler and patchelf are needed for the ELF check")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundle = make_bundle(root, "linux", PRODUCT_KERNEL)
            (bundle / "lib").mkdir()
            source = root / "jni.c"
            source.write_text("int or_jni_probe(void) { return 1; }\n")
            library = bundle / "lib/libjvmclient.so"
            compiled = subprocess.run(
                ["cc", "-shared", "-fPIC", str(source), "-o", str(library)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            subprocess.run(
                ["patchelf", "--add-needed", "libjvm.so", str(library)],
                check=True,
            )
            completed = run("linux", bundle)
            self.assertEqual(completed.returncode, 1, completed.stdout)
            self.assertIn("libjvm.so", completed.stderr)
            self.assertIn("host JDK", completed.stderr)

    def test_a_clean_linux_bundle_still_passes_the_payload_guard(self) -> None:
        if shutil.which("cc") is None:
            self.skipTest("a C compiler is needed for the ELF check")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundle = make_bundle(root, "linux", PRODUCT_KERNEL)
            (bundle / "lib").mkdir()
            source = root / "plain.c"
            source.write_text("int or_plain_probe(void) { return 1; }\n")
            compiled = subprocess.run(
                [
                    "cc",
                    "-shared",
                    "-fPIC",
                    str(source),
                    "-o",
                    str(bundle / "lib/libplain.so"),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            completed = run("linux", bundle)
            self.assertEqual(completed.returncode, 0, completed.stderr)
            self.assertIn("APP BUNDLE OK", completed.stdout)


if __name__ == "__main__":
    unittest.main()
