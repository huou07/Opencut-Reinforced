# The macOS recipe worked only until a script wrapped it

*2026-11-25. `79e4c15d` passed every gate on the Debian host and on the Windows
host. On the Mac it failed `scripts/acceptance.sh` with three lanes reporting
`Library not loaded: @rpath/libavutil.60.dylib`, while the identical `cargo test`
commands from the same shell passed. The documentation's answer — export
`DYLD_FALLBACK_LIBRARY_PATH` — was right for a hand-run `cargo test` and wrong
for every lane the gate runs. The cause is SIP, and it makes the variable route
structurally impossible rather than merely inconvenient.*

## What the failure looked like

```
== Rust bridge, IPC and runtime tests ==
dyld[48120]: Library not loaded: @rpath/libavutil.60.dylib
  Referenced from: …/target/debug/deps/or_app_bridge-…
  Reason: tried: '…/target/debug/build/libsqlite3-sys-…/out/libavutil.60.dylib' (no such file)
RESULT: FAIL (exit 101) — Rust bridge, IPC and runtime tests
PROJECT_ACCEPTANCE=FAIL — 3 check(s) failed
```

Three lanes, all media, all the same dyld line. Run by hand with the prefix:

```
$ cargo test -p or_media --locked --lib
test result: ok. 41 passed; 0 failed
$ cargo test -p or_app_bridge --no-fail-fast
test result: ok. 233 passed; 0 failed; 13 ignored
$ cargo test -p or_cli
… 68 passed
```

So the libraries existed, the prefix existed, and the difference between the two
invocations was not the code. It was who started the process.

## SIP strips `DYLD_*`, and it strips them from children

`scripts/acceptance.sh` runs every lane through `/usr/bin/timeout`
(`scripts/acceptance.sh:47-58`). `/usr/bin/timeout` is a protected executable.
Protected executables do not merely ignore `DYLD_*` for themselves: dyld removes
the variables from the environment they hand to their children. Measured on the
Apple M5, with `P` the pinned prefix:

| command | what the child saw |
|---|---|
| `DYLD_FALLBACK_LIBRARY_PATH=$P/lib /opt/homebrew/bin/python3 -c 'print(os.environ[…])'` | `$P/lib` |
| `DYLD_FALLBACK_LIBRARY_PATH=$P/lib /bin/echo "[$DYLD_FALLBACK_LIBRARY_PATH]"` | `[]` |
| `DYLD_FALLBACK_LIBRARY_PATH=$P/lib /usr/bin/env \| grep DYLD` | nothing |
| `DYLD_FALLBACK_LIBRARY_PATH=$P/lib /usr/bin/timeout 10 /opt/homebrew/bin/python3 -c …` | `<absent>` |

Homebrew's `cargo` is not protected, which is the whole confusion: a direct
`cargo test` receives the variable and passes it to the test binary, so the
documented recipe demonstrably works there. Put one protected program between the
export and the test — bash itself, or the `timeout` the gate uses — and the
variable is gone.

An `export` inside a script does reach its children — measured, a script that
exports and then runs an unprotected `/opt/homebrew/bin/python3` prints the value
— but it reaches only the children that are themselves unprotected, and the gate
puts `/usr/bin/timeout` in between. That is the last row of the table above, and
it is why `scripts/acceptance.sh` cannot be fixed by editing its own preamble.
A variable passed in from outside is already gone by the time bash starts:

```
$ DYLD_FALLBACK_LIBRARY_PATH=/tmp/x /bin/bash -c 'echo [$DYLD_FALLBACK_LIBRARY_PATH]'
[]
```

## The fix: bake an absolute rpath

`crates/or_cli/build.rs` had already solved the same problem for the `or` binary,
for the same reason, in `docs/evidence/2026-11-21/cli-rpath-and-alternation.md`
("requiring `DYLD_LIBRARY_PATH` on every invocation is not a fix: the environment
becomes part of the program"). Nothing wrote that flag for test binaries, so the
gate depended on an environment no shell could carry.

NEW `scripts/configure_macos_cargo_for_ffmpeg.sh` writes the user cargo config
with three lines that do three different jobs:

```toml
[build]
rustflags = ["-C", "link-arg=-Wl,-rpath,<prefix>/lib"]

[env]
FFMPEG_DIR = { value = "<prefix>", force = true }
PKG_CONFIG_PATH = { value = "<prefix>/lib/pkgconfig", force = true }
```

The Linux twin writes `$ORIGIN` because the bundled libraries sit beside the
binaries that load them. Nothing sits beside a `target/debug/deps/…` binary, so
this one writes the absolute prefix, and the packager's `install_name_tool` pass
rewrites it in a bundle exactly as it already does for the app and the CLI.

Verified, on a clean rebuild:

```
$ cargo test -p or_media --locked --lib
test result: ok. 41 passed; 0 failed
$ otool -l target/debug/deps/or_media-7798cd38db26a9ae | grep -A2 LC_RPATH
          cmd LC_RPATH
         path /Users/meomeo/Library/Caches/…/ffmpeg-install/lib (offset 12)
$ bash scripts/acceptance.sh
PROJECT_ACCEPTANCE=PASS with 11 UNVERIFIED lane(s):
```

The 11 unverified lanes are the documented hosted-CI authority list, the two
lavfi-fixture lanes (the packaged build carries no lavfi input device), the
performance budget and the four crates this bounded gate does not select. None of
them is a media lane that silently stopped running.

## Proven red, in the shape the gate runs it

Removing the `rustflags` line and keeping only the `[env]` entries — the config
this session had written earlier, and the one the documentation implied was
enough — reproduces the original failure under the same wrapper:

```
$ /usr/bin/timeout 300 cargo test -p or_media --locked --lib
dyld[48120]: Library not loaded: @rpath/libavutil.60.dylib
```

Restoring the line returns 41/41. So the red is the missing rpath and the green is
that line, not the presence of the prefix on the machine, which was constant
throughout.

## The second, quieter defect: `PKG_CONFIG_PATH` loses to Homebrew

Before any of the above, the Mac linked a *different* FFmpeg than the one it
shipped. Homebrew's `/opt/homebrew/opt/ffmpeg` is `libavutil.61` and
`GPL version 3 or later`, and two lanes said so:

```
or_media::tests::the_linked_ffmpeg_runtime_is_an_approved_build
  the linked FFmpeg runtime must report an approved licence: "GPL version 3 or later"
or_app_bridge::preview::export_gate_tests::a_full_machine_queues_the_export_instead_of_refusing_it
  left: "FFMPEG_UNAVAILABLE"   right: "SEQUENCE_FRAME_RATE_REQUIRED"
```

`PKG_CONFIG_PATH` did not redirect it. `ffmpeg-sys-the-third`'s
`add_pkg_config_path()` (`build.rs:516-531`) PREPENDS `/opt/homebrew/lib/pkgconfig`
when the search path does not already contain it, so Homebrew wins even after
`cargo clean -p ffmpeg-sys-the-third`. `FFMPEG_DIR` is the variable that wins
(`build.rs:695` re-runs on it, `:726` reads it). With it, `or_media` went from two
failures to 41/41 and the bridge to 233/233.

Both facts are now in `scripts/configure_macos_cargo_for_ffmpeg.sh`,
`docs/operations/local-macos.md`, `docs/reference/testing.md`,
`docs/reference/tooling.md` and `docs/operations/local-lab.md`. The old
`DYLD_FALLBACK_LIBRARY_PATH` advice survives in the pages that describe a
hand-run single command, with the SIP limit stated beside it, because it does work
there and a reader deserves to know why it stops working one step later.

## What this was not

Not a regression from `79e4c15d`: `git diff --name-only d545d655 79e4c15d` touches
neither `crates/or_media/src/lib.rs` nor `crates/or_app_bridge/src/preview.rs`, and
the three lanes pass on the same revision once the loader is right. Not a product
defect either — a packaged app carries its libraries beside itself and never
consults a developer's shell. It was a defect in the *local verification method*,
which is why the fix is a script and a page rather than a code change.
