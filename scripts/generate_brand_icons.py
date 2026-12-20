#!/usr/bin/env python3
"""Generate every OR application icon from the one canonical logo.

The source of truth is ``assets/branding/OR-logo.png``. Every web, PWA,
desktop, Android, macOS, Windows and Flatpak icon is derived from it; no icon
is hand-edited and no second brand mark is drawn.

Usage:
    python3 scripts/generate_brand_icons.py [source.png]

Requires FFmpeg (already a runtime dependency of OR) for the resize, and only
the Python standard library otherwise.
"""

from __future__ import annotations

import base64
import os
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_SOURCE = os.path.join(ROOT, "assets", "branding", "OR-logo.png")
TRANSPARENT = "0x00000000"
DARK = "0x090909ff"

WEB_ICONS = os.path.join(ROOT, "crates", "or_web", "assets", "icons")
APP_WEB_ICONS = os.path.join(ROOT, "apps", "or_app", "web", "icons")
APP_WEB = os.path.join(ROOT, "apps", "or_app", "web")
LINUX_ICONS = os.path.join(ROOT, "apps", "or_app", "linux", "packaging", "icons")
MAC_ICONS = os.path.join(
    ROOT, "apps", "or_app", "macos", "Runner", "Assets.xcassets", "AppIcon.appiconset"
)
ANDROID_RES = os.path.join(ROOT, "apps", "or_app", "android", "app", "src", "main", "res")
WINDOWS_ICO = os.path.join(ROOT, "apps", "or_app", "windows", "runner", "resources", "app_icon.ico")
FLATPAK_ICON = os.path.join(ROOT, "flatpak", "icon.png")
WEB_SVG = os.path.join(WEB_ICONS, "or-logo.svg")
SCENARIO_SVG = os.path.join(ROOT, "scripts", "ui_scenarios", "companion-or-logo.svg")


def square(source: str, out: str, size: int, fraction: float, background: str) -> None:
    inner = max(1, round(size * fraction))
    vf = (
        f"scale={inner}:-1:flags=lanczos,"
        f"pad={size}:{size}:(ow-iw)/2:(oh-ih)/2:color={background},format=rgba"
    )
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-v",
            "error",
            "-i",
            source,
            "-vf",
            vf,
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgba",
            out,
        ],
        check=True,
    )


def ico(png_paths: list[str], out: str) -> None:
    """Write a multi-image ICO whose entries are PNG-compressed."""
    images = [open(path, "rb").read() for path in png_paths]
    count = len(images)
    header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    entries = bytearray()
    for path, data in zip(png_paths, images):
        with open(path, "rb") as handle:
            width, height = struct.unpack(">II", handle.read(24)[16:24])
        entries += struct.pack(
            "<BBBBHHII",
            0 if width >= 256 else width,
            0 if height >= 256 else height,
            0,
            0,
            1,
            32,
            len(data),
            offset,
        )
        offset += len(data)
    with open(out, "wb") as handle:
        handle.write(header)
        handle.write(entries)
        for data in images:
            handle.write(data)


def svg_wrapper(icon_512: str, out: str) -> None:
    with open(icon_512, "rb") as handle:
        encoded = base64.b64encode(handle.read()).decode("ascii")
    body = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" '
        'viewBox="0 0 512 512">\n'
        f'  <image width="512" height="512" href="data:image/png;base64,{encoded}"/>\n'
        "</svg>\n"
    )
    with open(out, "w", encoding="utf-8") as handle:
        handle.write(body)


def main() -> int:
    source = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_SOURCE
    if not os.path.isfile(source):
        print(f"error: canonical logo not found: {source}", file=sys.stderr)
        return 2
    for directory in (
        WEB_ICONS,
        APP_WEB_ICONS,
        LINUX_ICONS,
        MAC_ICONS,
        os.path.dirname(WINDOWS_ICO),
        os.path.dirname(FLATPAK_ICON),
        os.path.join(ANDROID_RES, "mipmap-mdpi"),
    ):
        os.makedirs(directory, exist_ok=True)

    written: list[str] = []

    with tempfile.TemporaryDirectory(prefix="or-brand-") as tmp:
        def make(size: int, fraction: float, background: str) -> str:
            path = os.path.join(tmp, f"png-{size}-{fraction}-{background}.png")
            square(source, path, size, fraction, background)
            return path

        def emit(path: str, size: int, fraction: float, background: str) -> None:
            square(source, path, size, fraction, background)
            written.append(path)

        # Native web client and PWA.
        emit(os.path.join(WEB_ICONS, "icon-192.png"), 192, 0.88, TRANSPARENT)
        emit(os.path.join(WEB_ICONS, "icon-512.png"), 512, 0.88, TRANSPARENT)
        emit(os.path.join(WEB_ICONS, "icon-maskable-192.png"), 192, 0.68, DARK)
        emit(os.path.join(WEB_ICONS, "icon-maskable-512.png"), 512, 0.68, DARK)
        emit(os.path.join(WEB_ICONS, "apple-touch-icon.png"), 180, 0.82, DARK)
        emit(os.path.join(WEB_ICONS, "favicon-16.png"), 16, 0.92, TRANSPARENT)
        emit(os.path.join(WEB_ICONS, "favicon-32.png"), 32, 0.92, TRANSPARENT)
        emit(os.path.join(WEB_ICONS, "favicon.png"), 32, 0.92, TRANSPARENT)

        # Flutter Web asset directory (kept in step for a Flutter Web build).
        emit(os.path.join(APP_WEB_ICONS, "Icon-192.png"), 192, 0.88, TRANSPARENT)
        emit(os.path.join(APP_WEB_ICONS, "Icon-512.png"), 512, 0.88, TRANSPARENT)
        emit(os.path.join(APP_WEB_ICONS, "Icon-maskable-192.png"), 192, 0.68, DARK)
        emit(os.path.join(APP_WEB_ICONS, "Icon-maskable-512.png"), 512, 0.68, DARK)
        emit(os.path.join(APP_WEB_ICONS, "apple-touch-icon.png"), 180, 0.82, DARK)
        emit(os.path.join(APP_WEB, "favicon.png"), 32, 0.92, TRANSPARENT)

        # Linux packaging.
        for size in (16, 32, 48, 64, 128, 256, 512):
            emit(
                os.path.join(LINUX_ICONS, f"io.github.huou07.or_app-{size}.png"),
                size,
                0.86,
                TRANSPARENT,
            )

        # macOS app icon set.
        for size in (16, 32, 64, 128, 256, 512, 1024):
            emit(os.path.join(MAC_ICONS, f"app_icon_{size}.png"), size, 0.84, TRANSPARENT)

        # Android launcher icons.
        for folder, size in (
            ("mipmap-mdpi", 48),
            ("mipmap-hdpi", 72),
            ("mipmap-xhdpi", 96),
            ("mipmap-xxhdpi", 144),
            ("mipmap-xxxhdpi", 192),
        ):
            emit(
                os.path.join(ANDROID_RES, folder, "ic_launcher.png"),
                size,
                0.82,
                TRANSPARENT,
            )

        # Windows .ico carries 16/32/48/256 frames.
        ico_sizes = [16, 32, 48, 256]
        ico_paths = [make(size, 0.86, TRANSPARENT) for size in ico_sizes]
        ico(ico_paths, WINDOWS_ICO)

        # Flatpak.
        emit(FLATPAK_ICON, 256, 0.86, TRANSPARENT)

    optimizer = shutil.which("optipng")
    if optimizer:
        subprocess.run([optimizer, "-quiet", "-o2", *written], check=False)

    # SVG entries embed the same canonical square so every consumer reads one mark.
    canonical_512 = os.path.join(WEB_ICONS, "icon-512.png")
    svg_wrapper(canonical_512, WEB_SVG)
    svg_wrapper(canonical_512, SCENARIO_SVG)
    print(f"generated {len(written)} OR icons from {os.path.relpath(source, ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
