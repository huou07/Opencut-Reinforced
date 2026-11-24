# Three gates were red at the tip, and none of them was a new defect

*2026-11-24. `afe3b271` was committed on the Mac against this same pinned
toolchain, yet on the Debian checkout it failed `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets --locked -- -D warnings` and the library
build emitted four warnings. Nothing in that list was new logic going wrong: the
pinned toolchain is `1.98.0`, the gates are cheap, and they had not been run
together over the tip.*

## What the four warnings were

`crates/or_app_bridge/src/api/project.rs` declared `mod effect_kind_table_tests`
without `#[cfg(test)]`, at line 4829, one module below
`#[cfg(test)] mod transition_kind_table_tests` at line 4749. Test code compiled
into the library, so the build reported what test code looks like when it ships:

| warning | site |
|---|---|
| `unused_imports` | `mod effect_kind_table_tests`, `crates/or_app_bridge/src/api/project.rs:4829` |
| `function 'settings_with' is never used` | `crates/or_app_bridge/src/api/project.rs:4836` |
| `function 'sample_effect_of' is never used` | `crates/or_app_bridge/src/api/project.rs:4997` |
| `function 'set_modified' is never used` | `crates/or_app_bridge/src/api/project.rs:5053` |

A `cargo build` said all four; the `cargo clippy` gate never reached them because
it refused on the crates below first.

## What clippy refused, crate by crate

Each one is a lint that `1.98.0` enables and the earlier recorded green did not
contain. They are behaviour-preserving by construction, which is exactly why they
were cheap to leave red and worth making green.

| crate | lint | count | site |
|---|---|---|---|
| `or_audio` | `identity_op` | 2 | `Noise::next` in `crates/or_audio/src/sfx.rs`: `self.state ^= (self.state << 13) & 0xFFFF_FFFF;` — `state` is `u32`, so the mask is a no-op |
| `or_audio` | `chunks_exact_to_as_chunks` | 1 | `an_effect_is_audible_and_never_clips`, `bytes[44..].chunks_exact(2)` |
| `or_render` | `needless_return` | 1 | the clarity pass, `return Ok(());` after `std::thread::scope` |
| `or_render` | `needless_range_loop` | 6 | `box_blur_columns_band`: four `destination[row]` walks and two `sums[column]` walks |
| `or_app_bridge` | `needless_borrow` | 2 | `or_core::LutLibrary::beside_project(&path)` in `apply_visual_settings`; 26 more in `or_cli`'s `apply_effect_flags` |
| `or_app_bridge` | `question_mark` | 4 | `match transition_from_view(..) { Ok(t) => t, Err(e) => return Err(e) }` and the same shape twice for the fades |
| `or_app_bridge` | `useless_conversion` | 1 | `1..=u8::from(LAST_EFFECT_KIND)`, and `LAST_EFFECT_KIND` is already `u8` |
| `or_app_bridge` | `field_reassign_with_default` | 1 | a view built as `VisualSettings::default()` then assigned one field |
| `or_cli` | `collapsible_if` | 1 | `if let Some(asset_id) = .. { if !ids.contains(..) { .. } }` in the credits path |

## The blur rewrite did not cost the banding

`box_blur_columns_band` is the vertical running-sum pass that
[blur-banded-across-cores.md](../2026-11-22/blur-banded-across-cores.md) measured
at 12.020 ms (gaussian 8 000) and 18.696 ms (clarity 8 000) on this host. Six
`needless_range_loop`s inside a measured hot path are not a suggestion to write
the obvious `for row in 0..height { .. destination[row] }` back; the iteration
was changed and the arithmetic was not. Re-measured after the change with
`cargo test -p or_render --release --locked --test blur_cost -- --ignored`:

| stack | banded, before | after the rewrite | |
|---|---|---|---|
| no effects | 0.467 | 0.660 | a different run, a different idle state |
| gaussian blur, 8 000 | 12.020 | **11.616** | within spread, not slower |
| gaussian blur, 20 000 | 11.520 | **11.360** | within spread |
| clarity, 8 000 | 18.696 | **18.245** | within spread |
| clarity, 20 000 | 18.190 | **19.653** | one row above the recorded figure |

Reported as medians of the same lane on the same host, not as a speedup: the
claim is that an iteration rewrite left the arrangement alone.

## Formatting was red too

`cargo fmt --all -- --check` failed at `afe3b271` with no local change applied —
verified by stashing the working tree and re-running on the bare tip. The diff is
import ordering, argument wrapping and one CLI test whose `run(&[..])` argument
list was still on one line. It is a mechanical pass with no behaviour, and it
ships in the same commit as the lints: both touch the same functions of the same
five files (`box_blur_columns_band`, `apply_visual_settings`,
`apply_effect_flags`, `Noise::next`), so splitting would mean hunk-level surgery
on overlapping regions to buy history that says less than one commit saying both.

## Measured after the change

| lane | Debian (i5-13500T, UHD 770) | macOS (M5) | Windows (Core 5 120U) |
|---|---|---|---|
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0, `Finished` | exit 0, 3m 09s | exit 0, 18.73s |
| `cargo fmt --all -- --check` | clean | clean | clean |
| `cargo test --workspace --locked` | 70 binaries, **1 689 passed, 0 failed** | NOT RUN | NOT RUN |
| `flutter analyze --no-pub` | `No issues found! (ran in 6.7s)` | NOT RUN | NOT RUN |
| `flutter test --no-pub` | **905 passed, 6 skipped** | NOT RUN | NOT RUN |
| `bash scripts/check-repo.sh` | PASS (1 460 tracked files) | NOT RUN | NOT RUN |

The Windows run is the one worth writing down, because it failed first for a
reason that was not in the tree. A bare `ssh win11` session invokes
`cargo clippy` and the build dies in `ffmpeg-sys-the-third`'s build script:

```
thread 'main' panicked at ffmpeg-sys-the-third-6.0.0+ffmpeg-9.0/build.rs:536:37:
Cannot find clang: "the `libclang` shared library at
C:\\msys64\\clang64\\bin\\libclang.dll could not be opened: LoadLibraryExW failed"
```

`C:\msys64\clang64\bin\libclang.dll` is present (37 792 768 bytes), so the file is
not missing — the variable naming it is. `docs/operations/local-lab.md` records the
toolchain environment every Windows build needs, and an SSH session starts with
none of it:

```
PATH=...;C:\msys64\clang64\bin;C:\msys64\usr\bin;C:\orb\tmp\ffmpeg-8.1.3-install\bin;%PATH%
FFMPEG_INSTALL_PREFIX=C:\orb\tmp\ffmpeg-8.1.3-install
LIBCLANG_PATH=C:\msys64\clang64\bin\libclang.dll
```

With those set the same command finished in 18.73 s. The reading is that a bare
SSH shell is not the environment the repository documents — the recipe is right and
the session was not applying it, so this is not a defect in the build.

The macOS run reported one warning that is not ours: `the following packages
contain code that will be rejected by a future version of Rust: block v0.1.6`,
a transitive dependency's future-incompatibility, which `-D warnings` does not
turn into an error because it is not a lint of a workspace crate.

Two environment notes, because both look like a product failure and are not.
`cargo test --workspace` needs
`export LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib:$LD_LIBRARY_PATH`;
without it `or_app_bridge`'s test binary dies with
`error while loading shared libraries: libavutil.so.60: cannot open shared object
file`. And `flutter analyze` before `flutter pub get` reported 31 671 issues
including `Target of URI doesn't exist:
'package:integration_test/integration_test_driver.dart'` — missing packages, not
a source defect.

## What this does not establish

These are numbers at one revision, `f3316127`. All three hosts ran the two cheap
gates — clippy and fmt — and only Debian ran the rest, so the macOS and Windows
rows of the table above say "the compiler and the linter agree", nothing more.

No capability class in the matrix changes: this increment makes the gates truthful,
it does not implement anything.

The full local acceptance run that followed found two more lanes that had been red
for a long time and had never been executed on this host —
[two-lanes-had-never-run-locally.md](two-lanes-had-never-run-locally.md).
