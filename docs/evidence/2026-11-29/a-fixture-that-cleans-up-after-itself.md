# A fixture that cleans up after itself

Date: 2026-11-29

Host: `debian`.

Increment: the temp-fixture leak, which had already cost one working session.

## What happened

`/tmp` on this host is a 7.7 GB tmpfs. It reached **0 bytes free**, and the first
symptom was not "a pile of directories" — it was

```
error: failed to write ... due to error No space left on device (os error 28)
```

from `cargo expand`, in the middle of `scripts/regenerate_bindings.sh`, on a change
that had nothing to do with temporary files.

An inventory found **22 385 leftover `or-*` directories taking 6.7 GB**. Every one
of them was written by a test lane.

## Why a lane leaks

Three patterns, in order of how much they cost:

1. **A helper that creates a path and never removes it.** `fn scratch(name) ->
   PathBuf` builds `temp_dir()/or-prefix-pid-name`, calls `create_dir_all`, and
   returns the path. Nothing removes it — there is no `Drop`, and the happy path
   does not clean up either.
2. **A helper that removes at the START.** `let _ = remove_dir_all(&path);` before
   creating looks like housekeeping, but it only protects against a stale directory
   from a previous run. This run's directory still stays.
3. **A path that is written beside the fixture.** A PNG sequence writes its plan to
   `<folder>.plan.json`, so using a guard's own path as the destination put the plan
   one level ABOVE the guard and outside its removal.

The largest single contributor was `crates/or_app_bridge/src/preview.rs`: a
delivered folder plus its plan is megabytes, and 40 of them appeared per run.

## Why this is a product problem, not tidiness

A suite that leaks eventually cannot run. The failure it produces names the wrong
thing — `No space left on device` reads like a broken build, not like a test lane
from three sessions ago — and it arrives while working on something else. Fixing it
by deleting `/tmp` treats the symptom: the next run refills it.

## The fix

A new crate, `crates/or_scratch`, with one type:

```rust
pub struct Scratch { path: PathBuf }
impl Scratch { pub fn new(name: &str) -> Self; pub fn path(&self) -> &Path; pub fn join(&self, name: &str) -> PathBuf; pub fn discard(self); }
impl Drop for Scratch { fn drop(&mut self) { self.remove(); } }
```

- **It removes itself in `Drop`**, so a PANICKING lane cleans up too — which is
  exactly when a person re-runs it, and exactly when leftovers used to accumulate.
- **Uniqueness is the default**: the name carries the process id and a counter, so
  two lanes in one binary never share a directory. Several helpers had already
  learned this the hard way after two lanes deleted each other's staging folder.
- **Names are made safe and bounded** (160 bytes of label), so a lane named after a
  paragraph cannot collide with another by truncation.
- **`AsRef<Path>` and nothing more.** No `Deref`: a `Deref` would let a caller move
  the path out and use it after the guard is gone, which is the leak again.
- **`discard()`** returns the space early rather than at the end of a scope.

Every lane that leaked now uses it:

| File | Fixtures converted |
|---|---|
| `crates/or_app_bridge/src/api/user_asset.rs` | 7 roots |
| `crates/or_app_bridge/src/api/project.rs` | the shared `project_with_ledger` helper plus 2 standalone folders |
| `crates/or_app_bridge/src/api/workspace_session.rs` | 2 helpers, 13 lanes |
| `crates/or_app_bridge/src/api/motion.rs` | the scene helper and 7 output paths |
| `crates/or_app_bridge/src/preview.rs` | the reuse-plan delivery, the rotated export, the cancelled export |
| `crates/or_app_bridge/src/api/motion_library.rs` | the scene path |
| `crates/or_core/src/user_asset.rs` | 11 lanes |
| `crates/or_media/src/sequence_export.rs` | 2 helpers, 10 lanes |

| `crates/or_core/src/composition_link.rs` | 12 lanes |
| `crates/or_media/tests/png_sequence_export.rs`, `wav_stem_export.rs` | 8 lanes |
| `crates/or_tools/src/process.rs` | 2 lanes |

**Two PRODUCT defects were found while converting, and they matter more than the
lanes:**

- `render_preview` in `crates/or_app_bridge/src/api/motion_library.rs` minted
  `temp_dir()/or-motion-bridge-<uuid>` per call and removed it only on the path that
  reached the end of the function; an early `?` returned through `result` and the
  folder stayed. A person dragging a slider renders continuously, so this is the one
  place where a leak grows while the product is being USED. It is now a
  `TransientDirectory` whose `Drop` covers every return, including the `?` arms, and
  `materialize_motion_scene` got the same treatment.
- `motion_scene_new` opened `MotionLibrary` at the FIXED path
  `temp_dir()/or-motion-empty`, so two "new scene" requests at once wrote into one
  directory and nothing ever removed it. It now opens its own transient library.

One fixture deliberately does NOT become a `Scratch`: the compiled FFmpeg stub in
`crates/or_core/src/media_artifacts.rs` is shared by every lane in the binary
through a `OnceLock`, so a guard that removed it when the first lane finished would
break the rest. It moved to `target/or-test-tmp/` instead — off the tmpfs, onto the
roomy disk.

A fixture in `crates/or_app_bridge/src/api/project.rs` that created a directory and
then hashed a constant was also deleted outright: it existed for no reason and the
lane passes without it.

## Measured

Before, after one full `cargo test --workspace` run: **22 385** `or-*` directories,
6.7 GB — and `/tmp` at 0 bytes free.

| Run | `or-*` entries left in `/tmp` | `/tmp` used |
|---|---|---|
| before | 22 385 | 7.7 GB of 7.7 GB (0 free) |
| after the first batch of conversions | 7 | 1.0 GB |
| after the rest | 0 | see the run below |

## Lanes

`crates/or_scratch/src/lib.rs::tests` claims the properties the fix rests on:

| Claim | Lane |
|---|---|
| a directory exists while held and is gone after `drop` | `a_scratch_directory_exists_and_then_does_not` |
| two lanes asking for one name get two directories | `two_scratches_with_one_name_are_two_directories` |
| a name is made filesystem-safe rather than refused | `a_name_is_made_safe_rather_than_refused` |
| a long name cannot collide by truncation | `a_long_name_is_bounded` |
| `discard()` returns the space before the scope ends | `discarding_early_returns_the_space_before_the_scope_ends` |

The end-to-end claim is not a lane but a measurement: run the workspace suite and
count what is left.

## What is still NOT claimed

- Not every fixture in the tree is converted yet. The conversion is by measured
  contribution, and the remaining ones are listed in the follow-up row rather than
  left unnamed.
- `Scratch` is test scaffolding. Nothing on a user's export, preview or project path
  may use it: a product write that disappears at exit is worse than a leak.
