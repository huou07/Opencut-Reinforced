#!/usr/bin/env python3
"""Hermetic checks for the bundle path sanitiser and RUNPATH normaliser.

The 2026-12-30 clean-machine audit found a release `.deb` built by the local
packaged lane still carried `/home/<builder>` in eleven payload files and three
ELFs with a RUNPATH into the build tree or a dev JDK. `sanitize_bundle_paths.py`
now strips every builder home it finds in the payload (not just the caller's
`$HOME`, which the lane points at a sandbox) and rewrites any ELF RUNPATH that
leaves the payload to `$ORIGIN`/`$ORIGIN/lib`.

These checks pin that behaviour on fake bundles; the ELF part needs a C
compiler and `patchelf` and skips cleanly without them.
"""
from __future__ import annotations

import importlib.util
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "sanitize_bundle_paths.py"


def run(*arguments: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *arguments],
        capture_output=True,
        text=True,
        timeout=120,
    )


class SanitizeBundlePathsTest(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory(prefix="or-sanitize-")
        self.root = Path(self.directory.name)
        self.bundle = self.root / "bundle"
        (self.bundle / "lib").mkdir(parents=True)

    def tearDown(self) -> None:
        self.directory.cleanup()

    def test_builder_home_is_found_in_the_payload_not_only_in_argument(self) -> None:
        binary = self.bundle / "lib" / "libapp.so"
        binary.write_bytes(
            b"prefix /home/builder/.cargo/registry/src/x/crate/src/lib.rs suffix"
        )
        # The caller passes the lane's sandboxed HOME, which is not the path in
        # the payload: discovery has to read the payload's own strings.
        sandbox = self.root / "deb-home"
        result = run(str(self.bundle), str(sandbox))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn(b"/home/builder/", binary.read_bytes())
        self.assertIn(b"/build/xxxxxx/.cargo/registry", binary.read_bytes())

    def test_macho_header_and_load_commands_stay_untouched_while_strings_are_stripped(
        self,
    ) -> None:
        # A minimal thin 64-bit little-endian Mach-O header: 32 bytes with
        # ncmds=0, sizeofcmds=0, so the payload starts at byte 32.
        import struct

        header = struct.pack(
            "<IiiIIII",
            0xFEEDFACF,
            0x0100000C,
            0,
            6,
            0,
            0,
            0,
        ) + struct.pack("<I", 0)
        self.assertEqual(len(header), 32)
        binary = self.bundle / "lib" / "libprobe.dylib"
        # `/opt/homebrew/bin` and `Library/Caches` are shipping-code constants
        # (optional-tool search directories, the cache root): they must survive
        # the builder-home rewrite, or the packaged app cannot find a harness
        # and its cache folder changes to `Library/Cachxx`.
        binary.write_bytes(
            header
            + b"/Users/meomeo/dev/prefix\x00/opt/homebrew/bin\x00/usr/local/bin\x00"
            + b"Library/Caches/x\x00"
        )
        result = run(str(self.bundle), "/Users/meomeo")
        self.assertEqual(result.returncode, 0, result.stderr)
        data = binary.read_bytes()
        self.assertEqual(data[:32], header, "header bytes must be untouched")
        body = data[32:]
        self.assertNotIn(b"/Users/meomeo", body)
        self.assertIn(b"/opt/homebrew/bin", body)
        self.assertIn(b"/usr/local/bin", body)
        self.assertIn(b"Library/Caches", body)
        self.assertEqual(len(data), 32 + len(body))

    def test_same_byte_length_is_kept(self) -> None:
        binary = self.bundle / "or"
        original = b"x/home/builder/y"
        binary.write_bytes(original)
        result = run(str(self.bundle))
        self.assertEqual(result.returncode, 0, result.stderr)
        rewritten = binary.read_bytes()
        self.assertEqual(len(rewritten), len(original))
        self.assertEqual(rewritten[:1], b"x")
        self.assertEqual(rewritten[-2:], b"/y")

    def test_macos_user_path_is_stripped_too(self) -> None:
        binary = self.bundle / "lib" / "libdylib.dylib"
        binary.write_bytes(b"/Users/alice/Library/Caches/thing")
        result = run(str(self.bundle))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn(b"/Users/alice/", binary.read_bytes())

    def test_windows_builder_home_is_stripped_from_utf8_and_utf16le_while_runtime_constants_survive(self) -> None:
        # A field of UTF-8 panic-location / PDB strings and a wide (UTF-16LE)
        # table, as an MSVC PE carries: C:\Users\builder\... with both
        # separator styles and the \\?\ prefix, plus runtime constants the
        # package legitimately contains.
        utf8_text = (
            r"src\main.rs at C:\Users\builder\or\crates\a\b.rs failed; "
            r"alt C:/Users/builder/or/scripts/x.py; "
            r"extended \\?\C:\Users\builder\AppData\Local\x; "
            r"runtime C:\Program Files\nodejs\node.exe %LOCALAPPDATA%\io.github.huou07.orApp "
            r"C:\Windows\System32\cmd.exe"
        ).encode()
        wide_text = (
            r"C:\Users\builder\or\crates\x\y.rs|C:/Users/builder/or/z|"
            r"C:\Program Files\Opencut Reinforced\or.exe|C:\Windows\System32"
        ).encode("utf-16le")
        binary = self.bundle / "or_app.exe"
        header = b"MZ" + b"\0" * 58 + b"\x80\0\0\0" + b"\0" * 64 + b"PE\0\0"
        binary.write_bytes(header + utf8_text + b"\0\0" + wide_text + b"\0\0")
        original_len = len(binary.read_bytes())
        result = run(str(self.bundle))
        self.assertEqual(result.returncode, 0, result.stderr)
        data = binary.read_bytes()
        self.assertEqual(len(data), original_len, "same byte length keeps PE offsets valid")
        self.assertNotIn(b"Users\\builder", data)
        self.assertNotIn(b"Users/builder", data)
        self.assertNotIn("Users\\builder".encode("utf-16le"), data)
        self.assertIn(b"C:\\Program Files\\nodejs", data)
        self.assertIn(b"%LOCALAPPDATA%\\io.github.huou07.orApp", data)
        self.assertIn(b"C:\\Windows\\System32\\cmd.exe", data)
        self.assertIn(r"C:\Program Files\Opencut Reinforced\or.exe".encode("utf-16le"), data)
        self.assertIn(r"C:\Windows\System32".encode("utf-16le"), data)

    def test_an_explicit_builder_tree_is_stripped_in_windows_and_msys_spellings(self) -> None:
        # An FFmpeg/MSVC build tree outside a user home (`C:\\orb\\rel-build`)
        # is not a `<drive>:\\Users\\<name>` home, so the home pass never
        # matched it; the caller names the root with `--tree`. All three
        # spellings an FFmpeg/cargo build embeds are rewritten same-length:
        # Windows `C:\\...`, forward-slash `C:/...` and MSYS `/c/...`.
        text = (
            rb"C:\orb\rel-build\ffmpeg-8.1.3\libavcodec\put_bits.h; "
            rb"C:/orb/rel-build/ffmpeg-8.1.3/libavcodec/ac3dec.c; "
            rb"--prefix=/c/orb/rel-build/ffmpeg-codecs-install; "
            rb"runtime C:\Program Files\FFmpeg\bin"
        )
        binary = self.bundle / "avcodec-62.dll"
        header = b"MZ" + b"\0" * 58 + b"\x80\0\0\0" + b"\0" * 64 + b"PE\0\0"
        binary.write_bytes(header + text + b"\0\0")
        original_len = len(binary.read_bytes())
        result = run(str(self.bundle), "--tree", r"C:\orb\rel-build")
        self.assertEqual(result.returncode, 0, result.stderr)
        data = binary.read_bytes()
        self.assertEqual(len(data), original_len, "same byte length keeps PE offsets valid")
        self.assertNotIn(b"C:\\orb\\rel-build", data)
        self.assertNotIn(b"C:/orb/rel-build", data)
        self.assertNotIn(b"/c/orb/rel-build", data)
        self.assertIn(b"C:\\Program Files\\FFmpeg\\bin", data)

    def test_a_pe_file_is_recognised_by_its_mz_and_pe_headers(self) -> None:
        script = importlib.util.spec_from_file_location("sanitize_bundle_paths", SCRIPT)
        module = importlib.util.module_from_spec(script)
        script.loader.exec_module(module)
        pe = self.bundle / "x.dll"
        pe.write_bytes(b"MZ" + b"\0" * 58 + b"\x80\0\0\0" + b"\0" * 64 + b"PE\0\0" + b"\0" * 10)
        not_pe = self.bundle / "y.dll"
        not_pe.write_bytes(b"MZnotpe" + b"\0" * 100)
        self.assertTrue(module.is_pe_file(pe))
        self.assertFalse(module.is_pe_file(not_pe))

    def test_an_absolute_elf_runpath_is_rewritten_to_the_install_layout(self) -> None:
        if shutil.which("cc") is None or shutil.which("patchelf") is None:
            self.skipTest("a C compiler and patchelf are needed for the ELF checks")
        source = self.root / "lib.c"
        source.write_text("int or_test_symbol(void) { return 1; }\n")
        library = self.bundle / "lib" / "libfixture_plugin.so"
        compiled = subprocess.run(
            ["cc", "-shared", "-fPIC", str(source), "-o", str(library)],
            capture_output=True,
            text=True,
        )
        self.assertEqual(compiled.returncode, 0, compiled.stderr)
        subprocess.run(
            ["patchelf", "--set-rpath", "/home/builder/Projects/OR/ephemeral", str(library)],
            check=True,
        )
        top = self.bundle / "or_app"
        top.write_bytes(b"launcher")
        result = run(str(self.bundle))
        self.assertEqual(result.returncode, 0, result.stderr)
        output = subprocess.run(
            ["readelf", "-d", str(library)], capture_output=True, text=True, check=True
        ).stdout
        self.assertIn("RUNPATH", output)
        self.assertIn("[$ORIGIN]", output)
        self.assertNotIn("/home/builder", output)

    def test_a_relative_runpath_is_left_alone(self) -> None:
        if shutil.which("cc") is None or shutil.which("patchelf") is None:
            self.skipTest("a C compiler and patchelf are needed for the ELF checks")
        source = self.root / "lib.c"
        source.write_text("int or_test_symbol(void) { return 1; }\n")
        library = self.bundle / "lib" / "libfixture_plugin.so"
        subprocess.run(
            ["cc", "-shared", "-fPIC", str(source), "-o", str(library)],
            check=True,
            capture_output=True,
        )
        subprocess.run(["patchelf", "--set-rpath", "$ORIGIN", str(library)], check=True)
        result = run(str(self.bundle))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("normalised RUNPATH", result.stdout)


if __name__ == "__main__":
    unittest.main()
