# Local gate — the checks that run on the owner's machines

Last reviewed: 2026-12-03

Scope: which checks run where, and why CI is no longer the authority. This is
procedure; the gate's own code is [`scripts/local_gate.sh`](../../scripts/local_gate.sh)
and [`scripts/acceptance.sh`](../../scripts/acceptance.sh).

## Why the split exists

CI used to run everything: the whole Rust workspace, the whole Flutter suite, three
native builds, and a thirty-second 1080p export journey on each of them. That made a
two-core shared runner the authority on whether a 1080p VP9 export works, took twenty
minutes per push, and produced failures nobody could reproduce — a Media Foundation
encoder that opens and never emits a frame, an image that excludes `/usr/share/doc` from
its own installs.

The owner's three hosts are the real targets. They have the GPU, the codecs, the fonts
and the file systems the product ships to. So:

| Where | Runs | Authority |
|---|---|---|
| `debian` (this host) | `scripts/local_gate.sh debian` — hygiene, the whole Rust workspace, clippy, format, Dart format and analyse, the Flutter suite | **The gate.** Nothing is pushed until this passes |
| `ssh mac` | the same script with `macos` | The gate for what runs on macOS: the native bundle, the bridge smoke, `or_motion` |
| `ssh win11` | the same script with `win11` | The gate for what runs on Windows |
| GitHub Actions | the light journey, the matrix build, the descriptors, `release-gate` | **A mechanism check.** It answers "did the wiring break", not "is this fast enough" |

## Running it

```bash
bash scripts/local_gate.sh debian
```

Each host writes `docs/evidence/.local-gate/<label>.json` (git-ignored) with the commit,
branch, verdict, first failure and duration, so three hosts at one commit can be compared
without reading three logs. The per-lane logs are at
`/tmp/or-local-gate-<label>-<lane>.log`.

The **capacity** journey is opt-in because it downloads a pinned 22 MB clip and encodes
720 frames:

```bash
OR_LOCAL_GATE_JOURNEY=1 bash scripts/local_gate.sh debian
```

CI runs the same script with `OR_PACKAGED_JOURNEY_LIGHT=1` instead, which synthesises a
two-second 320×180 clip with the packaged own `ffmpeg` and walks the identical code path —
import, edit, save, restart, export, probe — in seconds.

## What CI still has to do

The light journey proves the mechanism and nothing about speed. Everything about speed
lives in `scripts/acceptance.sh` and its performance budget, which runs here: a shared
runner's timing is a fact about the runner.

## The three hosts at one commit

A local gate on one machine is a statement about one machine. Transport is a bundle, so
nothing needs a network account:

```bash
git bundle create /tmp/or.bundle main
scp /tmp/or.bundle mac:~/or.bundle
ssh mac 'cd ~/Projects/or && git fetch ~/or.bundle main:refs/remotes/bundle/main && git reset --hard bundle/main'
# windows: write a .bat that runs the same two commands and read its log with `type`
rm /tmp/or.bundle
```

Two traps, both found by failing: **macOS resolves `cargo` twice**, so `~/.cargo/bin` must
come first or `cargo test` fails `could not execute process 'rustc -vV' (never executed)`;
**Windows needs the FFmpeg prefix on `LIB`**, not only `PATH`, or the linker answers
`LNK1181: cannot open input file 'avutil.lib'`.
