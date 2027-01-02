# Local macOS Development and Verification

Last reviewed: 2026-12-04

Scope: the concrete commands for this host — build, run, check, measure — and
the traps that cost real time. Generic policy is in
[verification.md](verification.md); permissions in [permissions.md](permissions.md).

## Checks

```sh
bash scripts/check-repo.sh                      # hygiene, docs, links, claims, core deps
cargo check -p or_core --all-targets            # focused source check
cargo test -p or_core -p or_ipc -p or_cli       # domain, IPC, CLI contracts
cargo fmt --all -- --check
cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub
```

Run the focused check first; escalate to the workspace only when useful.

### A Dart binary that hangs with no error

Measured 2026-12-04: every `dart` invocation on this host sat at 0.0 % CPU with a
32 KiB resident set and never returned, so `dart format` and every Flutter lane
waited for ever — a hang, not a failure, which is why the gate had to grow a
per-lane bound to report it at all.

```
/opt/homebrew/share/flutter/bin/cache/dart-sdk/bin/dart --version   # never returns
/opt/homebrew/share/flutter/bin/cache/dart-sdk/bin/xdart --version  # same bytes, same
                                                                    # directory: works
```

The binary was a **regular file named `dart`** in that directory and carried
`com.apple.quarantine`, so each launch waited on a Gatekeeper assessment that never
answered. `xattr -c` on it did not help, and neither did copying a clean binary back
over the same name; the answer that worked was to keep the bytes beside it and make
the name a symlink:

```sh
D=/opt/homebrew/share/flutter/bin/cache/dart-sdk/bin
cp "$D/dart" "$D/real-dart" && chmod 755 "$D/real-dart"
rm "$D/dart" && ln -s real-dart "$D/dart"
dart --version   # Dart SDK version: 3.13.4 (stable) ... on "macos_arm64"
```

`spctl -a -vv` on the original said `rejected (the code is valid but does not seem to
be an app)`, `origin=Developer ID Application: FLUTTER.IO LLC (S8QB4VV633)`; the
signature itself was valid, which is what made this look like a broken toolchain
rather than a blocked process.

## Build and run the app

```sh
cd apps/or_app && flutter build macos --debug   # UI harness debug bundle only
# open the bundle the harness step above built
bundle_ref=build/macos/Build/Products/Debug/or_app.app
open "$bundle_ref"
```

Release bundle, including packaging and codesigning:

```sh
scripts/build_macos_release.sh --package io.github.huou07.orApp.local
```

The packaged bundle carries the `or` CLI in `Contents/MacOS/or`, so the in-app
assistant can edit the live project after the app leaves the checkout.

Use an isolated profile/bundle identifier for destructive or repeatable runs, and
close the app when a run ends.

## Local transcription helpers

A local debug build does not ship `whisper-cli` or `or-whisper-provider`. Install
them into the app bundle (and re-sign it ad hoc) with:

```sh
scripts/install_local_transcription_helpers.sh
# or with a verified small model:
scripts/install_local_transcription_helpers.sh path/to/or_app.app --model-file /tmp/ggml-small.bin
```

The whisper CLI is taken from `OR_WHISPER_CLI_PATH`, a packaged local app, or
`PATH`; the provider is rebuilt from this checkout. The optional model file is
verified against the small model's SHA-256 before it is placed in the app's
private model folder. The script never builds whisper.cpp itself, so a missing
CLI is a setup error rather than a silent fallback.

## Pinned FFmpeg runtime

The app loads FFmpeg in-process and refuses a runtime whose license is not exactly
`LGPL version 2.1 or later`. Homebrew's FFmpeg is a **GPL** build, so packaging it
produces an app that starts and then reports `the approved LGPL FFmpeg runtime
could not be loaded` on the first viewer frame or export. Build and install the
pinned LGPL prefix instead:

```sh
scripts/stage_macos_ffmpeg.sh
ln -sfn "$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install" \
  apps/or_app/.dart_tool/macos-ffmpeg-install
```

The script downloads the SHA-512-verified FFmpeg 8.1.3 source, builds the pinned
libvpx/libopus, installs the packaged-helper profile with VideoToolbox H.264/AAC,
and writes `BUILD-INFO.txt` beside the prefix. It pins the FFmpeg and codec
deployment target to macOS 12 (`MACOSX_DEPLOYMENT_TARGET`) so a build on a newer
Mac does not raise it silently. Packaging reads the symlink, copies the matching
libraries into the bundle, removes any stale ABI from an earlier package, refuses
to sign when `libavutil` reports another license, and rejects any Mach-O whose
deployment target is newer than macOS 13. The app's own Xcode target and the
public release claim are macOS 13+.

## FFmpeg library path

Crates that link FFmpeg need the cached prefix on the loader path. Pin it once,
into the cargo config, rather than exporting a variable per command:

```sh
PREFIX="$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install"
bash scripts/configure_macos_cargo_for_ffmpeg.sh "$PREFIX"
```

That writes `~/.cargo/config.toml` with three lines that each do a different job:
`rustflags = ["-C", "link-arg=-Wl,-rpath,$PREFIX/lib"]` bakes an **absolute**
rpath into every binary, `FFMPEG_DIR` decides which prefix the build links
against, and `PKG_CONFIG_PATH` names the same one. Without the pin the test
binary aborts with `Library not loaded: @rpath/libavutil.60.dylib`.
`cargo test -p or_core` needs no such thing.

### Why an exported `DYLD_FALLBACK_LIBRARY_PATH` is not the answer

It works for a direct `cargo test`, and that is the trap: it hides a failure that
appears the moment a script wraps the command. **SIP strips every `DYLD_*`
variable from a protected executable, and it strips them from that executable's
children too.** Measured on an Apple M5 with the prefix above as `$P`:

```sh
DYLD_FALLBACK_LIBRARY_PATH=$P/lib /opt/homebrew/bin/python3 -c 'print(os.environ[...])'  # -> $P/lib
DYLD_FALLBACK_LIBRARY_PATH=$P/lib /bin/echo "[$DYLD_FALLBACK_LIBRARY_PATH]"             # -> []
DYLD_FALLBACK_LIBRARY_PATH=$P/lib /usr/bin/timeout 10 /opt/homebrew/bin/python3 -c …    # -> <absent>
```

`/bin/bash`, `/usr/bin/env` and `/usr/bin/timeout` are all protected; homebrew
binaries are not, which is why `cargo` itself carries the variable through. An
`export` inside a script does reach that script's own children, but only the
unprotected ones — and `scripts/acceptance.sh` runs every lane through
`/usr/bin/timeout` (`scripts/acceptance.sh:47-58`), so editing its preamble
cannot fix it either. Two points to remember: a variable given to `bash` is gone
before the script's first line, and a variable the script exports is gone again at
the `timeout` that wraps each lane. The rpath is the only route that survives
both.

Proven red: with an `[env]`-only `~/.cargo/config.toml`,
`/usr/bin/timeout 300 cargo test -p or_media --locked --lib` dies
`dyld[…]: Library not loaded: @rpath/libavutil.60.dylib`; with the `rustflags`
line present the same lane is 41/41 and `otool -l` on the test binary shows
`path …/ffmpeg-install/lib` under `LC_RPATH`.

The `[env]` entries alone also lose to Homebrew at BUILD time:
`ffmpeg-sys-the-third` prepends `/opt/homebrew/lib/pkgconfig` when `PKG_CONFIG_PATH`
does not already contain it (`build.rs:516-531`), so a stale `libavutil.61` GPL
build gets linked and `or_media` fails
`the linked FFmpeg runtime is an approved build`. `FFMPEG_DIR` is the variable
that wins; `cargo clean -p ffmpeg-sys-the-third` after changing it.

A GUI journey needs more than the rpath: `scripts/or_ui.py` launches the app
through `open`, which runs it outside this checkout's build, so the debug bundle
needs the libraries ITSELF. The harness copies them into
`build/macos/Build/Products/Debug/or_app.app/Contents/Frameworks` before every run
for that reason, and a launch failure reported as
`Failed to foreground app; open returned 1` is a missing `libavutil.60.dylib` rather
than a window-server refusal.

## FFmpeg 8 for the acceptance gate

`scripts/acceptance.sh` looks for the media toolchain at `$HOME/.local/ffmpeg8`
and expects an executable at `<dir>/ffmpeg`. The cached prefix ships bare
binaries with no `LC_RPATH`, so a symlink alone fails with
`Library not loaded: @rpath/libavfilter.11.dylib`. Two shims that set the loader
fallback work:

```sh
PREFIX="$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install"
mkdir -p "$HOME/.local/ffmpeg8"
for tool in ffmpeg ffprobe; do
  printf '#!/bin/sh\nexport DYLD_FALLBACK_LIBRARY_PATH="%s/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"\nexec "%s/bin/%s" "$@"\n' \
    "$PREFIX" "$PREFIX" "$tool" > "$HOME/.local/ffmpeg8/$tool"
  chmod +x "$HOME/.local/ffmpeg8/$tool"
done
```

The packaged build deliberately carries no `lavfi` input device, so the two
lanes that generate their own fixtures report `UNVERIFIED` with that reason
while the media crate tests and the export writer still run against FFmpeg 8.

## Trap: microphone permission and the bundle identity

macOS TCC records a grant against the bundle identity, and it only records one
after the app asks with `AVCaptureDevice.requestAccess`. Two consequences:

- `xcodebuild test` runs the app as a test host: the native test reads the
  permission status and must never call the request method, or it blocks on a
  system dialog.
- Re-signing the Debug bundle (every `xcodebuild` run) changes an ad-hoc
  build's code identity, so a grant may be asked for again. Clear a stale entry
  with `tccutil reset Microphone io.github.huou07.orApp`.

## Trap: stale bridge hook cache

After `flutter_rust_bridge_codegen`, a release build can link an old
`libor_app_bridge.dylib` from the native-assets hook cache (not the crate's
`target/`). Symptom: a black window while debug is fine, and
`Bad state: Content hash on Dart side … different from Rust side …` in the
terminal. Fix:

```sh
rm -rf apps/or_app/.dart_tool/hooks_runner/shared/or_app_bridge/build
rm -rf apps/or_app/.dart_tool/flutter_build
cd apps/or_app && flutter --no-version-check build macos --release
```

## Trap: codegen wipes the clippy exemption

**Use `scripts/regenerate_bindings.sh`, not the generator directly.** The script runs
`flutter_rust_bridge_codegen generate` from `packages/or_app_bridge` and then restores
the exemption below, so the post-condition holds whether or not anyone remembered.
`scripts/regenerate_bindings.sh --check` verifies it without regenerating, and
`scripts/check-repo.sh` calls that, which makes the gate fail on the loss instead of
leaving it to a lane that only `cargo test --workspace` runs.

`flutter_rust_bridge_codegen generate` rewrites
`crates/or_app_bridge/src/frb_generated.rs` whole, and the crate's own
`#![allow(clippy::undocumented_unsafe_blocks)]` — an inner attribute placed
after the generated `#![allow(...)]` block — is not part of what it generates.
Four commits carried the missing header on 2026-11-22 without any gate
noticing, because the lane that checks it lives in a test binary:
`crates/or_app_bridge/tests/generated_bindings_header.rs::the_generated_bindings_still_exempt_themselves`.
`cargo test --workspace` runs it; a per-crate `cargo test -p <crate>` does not.

After every regeneration, restore the block:

```rust
// Code generated by `flutter_rust_bridge_codegen`, DO NOT EDIT (except for this
// block). Regenerating WIPES this exemption, which is why
// `crates/or_app_bridge/tests/generated_bindings_header.rs` asserts it is here:
// the generated spans below are the binding layer's own `unsafe`, checked by
// hand once, and re-warning on all of them hides the warnings that matter.
#![allow(clippy::undocumented_unsafe_blocks)]
```

It must precede every item: a copy after the first `fn` compiles and does
nothing, which is worse than a missing one, so
`::the_exemption_is_an_inner_attribute_before_any_item` checks the position too.

## Measuring playback pacing

`flutter test` cannot run a release build, so record pacing from the app:

```sh
cd apps/or_app
flutter --no-version-check build macos --release --dart-define=OR_PACING_LOG=/tmp/or-perf.jsonl
open -n build/macos/Build/Products/Release/or_app.app
# play a few seconds, quit
cat /tmp/or-perf.jsonl
```

Each line covers 120 frames (fps, build/raster p50/p95, vsync gaps). Read
`build_p95_ms` and `raster_p95_ms` against the 16.68 ms budget; `fps` includes
idle time between interactions.

## Measuring decode throughput

```sh
DYLD_FALLBACK_LIBRARY_PATH="$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib" \
  cargo test -p or_media --test decode_throughput -- --ignored --nocapture
```

It is a measurement, not a gate. Quote the printed numbers.

## Driving the built app

- Prefer the semantic harness ([ui-harness.md](ui-harness.md)); it names what it
  acted on.
- For the packaged bundle, capture only its window, never the full screen:

```sh
pid=$(pgrep -f "or_app.app/Contents/MacOS/or_app" | head -1)
rect=$(osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to get {{position, size}} of window 1" | tr -d '{},' | awk '{print $1","$2","$3","$4}')
screencapture -x -R "$rect" /tmp/packaged-window.png
```

- `System Events` cannot type into native AppKit panels on this host; click rows
  and confirm buttons instead. CoreGraphics events (`scripts/packaged_drive.py`)
  reach the Flutter view when the app is frontmost.
- A Retina capture is 2x: compute points-per-pixel with the driver's `scale`
  command instead of assuming 1x.

## Bundled FFmpeg is a media-interchange build

The bundled build ships muxers `image2`, `image2pipe`, `matroska`, `mov`, `wav`,
`webm` and no `null`/raw-PCM muxer; it has `afftdn` but not `astats`/`ametadata`.
Anything that relies on a statistics-printing filter will fail on shipped builds.

## Related

- [ui-harness.md](ui-harness.md)
- [verification.md](verification.md)
- [reference/tooling.md](../reference/tooling.md)
