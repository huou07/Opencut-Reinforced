# All three hosts run the whole gate

**Date:** 2026-12-04
**Hosts:** Debian 13 (`debian`), macOS 27.2 on an M-series Mac (`mac`), Windows 11 (`win11`)
**Commit:** `d3d0ec60` on every host

## What was measured

| host | lanes | result | wall clock |
|---|---|---|---|
| Debian | hygiene, rust, clippy, format, flutter-static, flutter-tests | all `ok` | 186 s |
| Windows 11 | the same six | `{"status": "passed"}`, `flutter test` 1122 passed | 1 297 s |
| macOS | the same six | `flutter test` 1129 passed | ~50 s per Flutter lane |

The Windows number is five times the Debian one, and that is expected rather than
alarming: the rust lane builds from cold, `flutter test` builds the native-assets
bridge, and this host runs the whole thing on a cache it has never warmed for that
commit.

## The two product defects that stood in the way

Neither was test noise. Both had been shipping.

### A detached child could not write its own log

Every Windows companion run logged its header and nothing else:

```
$ ffmpeg -version
# started by OR in ...\ffmpeg
OR_EXIT=0
```

while the same script, the same binary and the same `cmd.exe /C`, run by hand,
wrote 2 283 bytes. `DETACHED_PROCESS` gives the child no standard handles, so
cmd.exe's `>>` has nowhere to go: the file is created and immediately closed.

Measured with one flag changed at a time, same script:

| creation flags | bytes | contains `ffmpeg version` |
|---|---|---|
| none | 2 283 | yes |
| `DETACHED_PROCESS` | 18 | no |
| `CREATE_NEW_PROCESS_GROUP` | 2 283 | yes |
| `CREATE_NO_WINDOW` | 2 295 | yes |

`CREATE_NO_WINDOW` answers what `DETACHED_PROCESS` was added for — the child gets
a console of its OWN, so the launcher's console closing cannot reach it with
`CTRL_CLOSE_EVENT` — and keeps working standard handles. Commit `4516240a`.

### The native-assets hook had no Windows branch

`packages/or_app_bridge/hook/build.dart` passed `FFMPEG_DIR` for Android and for
macOS. Windows got nothing, so `ffmpeg-sys-the-third` fell through to vcpkg and
then pkg-config:

```
error: failed to run custom build command for ffmpeg-sys-the-third v6.0.0+ffmpeg-9.0
Could not find ffmpeg with vcpkg: Could not find Vcpkg tree: No vcpkg installation found
```

The message names a tool that is not the problem. The same crate built from a
shell that HAD `FFMPEG_DIR` set, in 7 minutes. Commit `f4a47813` adds
`windows_ffmpeg_install_root`, sets `FFMPEG_DIR`, `LIB` and `INCLUDE`, and ships
`scripts/stage_windows_ffmpeg.ps1`.

## And one thing about the gate, not the product

`flutter analyze` and `flutter test` both run `pub get` first. Without a network
that cannot finish, and the Flutter tool holds its startup lock while it waits, so
the next command answers "Waiting for another flutter command to release the startup
lock" for eleven minutes. Measured on the Mac: plain `flutter analyze` never
returned; `flutter analyze --no-pub` answered "No issues found! (ran in 3.6s)".
Commit `d3d0ec60` passes `--no-pub` on both lanes and keeps the `.dart_tool`
existence check that makes the omission legible.

## What this does NOT claim

- **Host-side FFmpeg staging is not in the repository** for macOS. The Mac's
  prefix was assembled by hand from Homebrew 9.0.1 (symlinks in `lib`/`include`
  plus a copied `pkgconfig`), and there is no script for it the way there is for
  Windows. A second Mac would need the same manual step.
- **Windows 11 uses Homebrew-equivalent 9.0.1/8.1.3 mixes.** The three hosts do
  not run the same FFmpeg build, so a lane that passes on all three is a lane that
  does not depend on one build's private behaviour — which is what the packet-splice
  `rawvideo` failure taught.
- **The macOS lane order differs in wall clock.** Its rust lane passed in a
  fraction of the Debian one because the earlier run had already built the
  workspace.
- **No push.** These commits are local; the branch `release/0.1.32` still points
  at the last pushed commit and PR #76 has not been updated.

## The pattern, for the fourth time this week

Every one of these was invisible on the machine that wrote the code and immediate
on another one: a path separator, a code page, a missing `fcntl`, a directory
attribute, a process-creation flag, a mising hook branch. That is the whole
argument for running the gate on three hosts rather than reading it.
