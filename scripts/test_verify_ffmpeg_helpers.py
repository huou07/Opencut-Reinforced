#!/usr/bin/env python3
"""Guard the packaged-FFmpeg build-profile checks.

`--disable-asm` used to sit in every desktop and Android recipe. It does not
merely skip hand-written assembly: FFmpeg's configure falls back to `arch=c`
and disables the whole architecture-extension list, so NEON/DotProd and every
vectorised scaler kernel disappear from the shipped runtime. The measured cost
on macOS arm64 at 8.1.3 was 1.5x H.264 decode and 1.67x the RGBA->YUV420P
conversion a VP9 export pays per frame.

Two properties keep that from coming back: the verifier every desktop lane runs
must reject such a prefix, and no recipe may pass the flag. Both are checked
here without a compiler, an FFmpeg source tree or a network.
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from scripts.verify_ffmpeg_helpers import reject_unsupported_build_configuration  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parent.parent
RECIPE_PATHS = (
    REPO_ROOT / ".github/workflows/platform-verification.yml",
    REPO_ROOT / ".github/workflows/desktop-release.yml",
    REPO_ROOT / "scripts/stage_macos_ffmpeg.sh",
    REPO_ROOT / "scripts/stage_android_ffmpeg.sh",
    REPO_ROOT / "scripts/build_linux_ffmpeg.sh",
    REPO_ROOT / "scripts/build_windows_ffmpeg.sh",
)


class RejectsADisabledSimdBuildTest(unittest.TestCase):
    def test_a_prefix_built_without_simd_is_rejected(self) -> None:
        configured = (
            "--disable-static --enable-shared --disable-everything --disable-asm "
            "--enable-decoder=h264 --enable-encoder=libvpx_vp9"
        )
        with self.assertRaises(SystemExit) as raised:
            reject_unsupported_build_configuration(configured, linux=False)
        self.assertIn("--disable-asm", str(raised.exception))

    def test_an_simd_enabled_prefix_passes(self) -> None:
        configured = (
            "--disable-static --enable-shared --disable-everything "
            "--enable-decoder=h264 --enable-encoder=libvpx_vp9"
        )
        reject_unsupported_build_configuration(configured, linux=False)

    def test_the_rejection_is_platform_independent(self) -> None:
        for linux in (True, False):
            with self.assertRaises(SystemExit):
                reject_unsupported_build_configuration("--disable-asm", linux=linux)

    def test_linux_keeps_its_gpl_delivery_profile(self) -> None:
        configured = "--enable-gpl --enable-libx264 --enable-encoder=libx264"
        reject_unsupported_build_configuration(configured, linux=True)

    def test_every_other_lane_stays_lgpl(self) -> None:
        for option in ("--enable-gpl", "--enable-version3", "--enable-nonfree"):
            with self.assertRaises(SystemExit):
                reject_unsupported_build_configuration(option, linux=False)


class NoRecipeDisablesSimdTest(unittest.TestCase):
    def test_no_recipe_passes_disable_asm(self) -> None:
        """The flag must not appear in any argument position.

        Documentation and the verifier's own `!= *--disable-asm*` comparison may
        name the flag; a bare quoted token is what configure actually consumes.
        """
        offenders = []
        for path in RECIPE_PATHS:
            self.assertTrue(path.is_file(), f"missing recipe: {path}")
            for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                code = line.split(" #", 1)[0].strip()
                if not code or code.startswith("#"):
                    continue
                tokens = [token.strip("\"'") for token in code.split()]
                if "--disable-asm" in tokens:
                    offenders.append(f"{path.name}:{number}")
        self.assertEqual(offenders, [], "recipes must not disable SIMD: " + ", ".join(offenders))

    def test_the_desktop_workflows_agree_with_each_other(self) -> None:
        """desktop-release must not drift from platform-verification."""
        sys.path.insert(0, str(REPO_ROOT / "scripts"))
        from ffmpeg_configure_args import read_groups

        verification = read_groups(str(RECIPE_PATHS[0]))
        release = read_groups(str(RECIPE_PATHS[1]))
        for name, value in verification.items():
            self.assertEqual(
                release[name],
                value,
                f"{name} differs between platform-verification.yml and desktop-release.yml",
            )


if __name__ == "__main__":
    unittest.main()
