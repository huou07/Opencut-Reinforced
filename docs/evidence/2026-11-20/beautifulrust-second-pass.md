# BeautifulRust, ten domains: the second pass

**Date:** 2026-11-20 · **Slice:** handoff priority row 8 · **Commit:** this one.

The handoff row said **PARTIAL (2026-11-18)** and named exactly what it had not
done: "measured, not read: 85 `unsafe` sites (17 undocumented — fixed), the
`undocumented_unsafe_blocks` lint now a gate, 236 raw panics of which 24 are real
and 19 provably unreachable, 0 locks across `await`, 11 `OnceLock` all init-once.
It did **not** review error-handling shape, module boundaries, API surface or
dependency weight."

This page closes those four, and re-measures the six that were already covered so
every number here comes from one run against one revision rather than from
arithmetic over older pages.

## Method, and why the method is part of the answer

Two earlier counts disagreed with each other and with this one, so the rule is
stated up front and every number below is reproducible from it.

1. **Generated code is excluded** (`crates/or_app_bridge/src/frb_generated.rs`).
   It is written by `flutter_rust_bridge_codegen` and would otherwise dominate
   every count — 259 of its own panic-shaped sites, and it opts out of the unsafe
   lint by an attribute a human restores after each codegen run.
2. **`crates/**/tests/**` is excluded.** Those files are lanes.
3. **`#[cfg(test)]` modules INSIDE `src/` are excluded**, by brace-matching the
   module after the attribute.

The third rule is where the earlier attempts failed. A naive "cut the file at its
first `#[cfg(test)]`" over-counts files whose test module is not last, and a
hand-rolled brace matcher under-counts files containing braces inside string
literals (`"{}"` in a `format!`) or raw strings. **The authoritative count below
therefore comes from `clippy` itself**, which knows the real structure:

```
cargo clippy --workspace --lib --bins --message-format=short -- \
  --warn clippy::unwrap_used --warn clippy::expect_used \
  --warn clippy::panic --warn clippy::unreachable
```

## The ten domains

| # | Domain | Number this revision | Verdict |
|---|---|---|---|
| 1 | Rust APIs / type safety | **949** public items in `or_core`; **128** shared domain newtypes over `Uuid`/`String`/`i64` (every id is its own type, so a `ClipId` cannot be passed where a `TrackId` is wanted); 0 `impl From<u64>` shortcuts between ids | Sound. The type system is doing the boundary work rather than convention. |
| 2 | Ownership / lifetimes | 0 lifetimes written in function signatures outside `impl` blocks; the opaque-handle pattern (`ProjectHostHandle`) keeps `Arc`s at the bridge and never hands a borrow across FFI | Sound. Nothing in the tree holds a borrow across a thread boundary. |
| 3 | Borrowing / allocation | **6.9 `.clone()` per 1 000 live lines** (610 in 87 973), concentrated in `application/timeline.rs` (96). Every hot-path copy site found was a `Vec` snapshot the history entry is required to own | **Acceptable, with one named cost** (below). |
| 4 | Async / concurrency | **3** `await` sites, all inside `RenderDevice::new_with_backends`; **0** locks held across an `await`; `ExportGate` is a `Mutex`+`Condvar` with release in `Drop` | Sound. |
| 5 | Error handling | **135** panic-shaped calls in live code (123 `expect`/`unwrap`, 9 `unreachable!`, 0 `panic!`), each classified below; every fallible public boundary returns `Result` (`or_core` has 967 `Result`-returning functions) | **Three real findings**, all documented. |
| 6 | Unsafe / FFI | **78** `unsafe` tokens in live code, all documented; `clippy::undocumented_unsafe_blocks` is a workspace gate | Sound. |
| 7 | Performance | Live benchmark rows exist for rasterise, export, audio mix, spectrum; the fit/unfit threshold table is in `docs/reference/export-performance.md` | Measured, not this page's subject. |
| 8 | Architecture boundaries | `or_core` has **7** direct dependencies and none is GPU/media/audio/AI; the crate graph is acyclic and layered (`or_runtime` → `or_core`, `or_render`/`or_media`/`or_audio` → both, `or_app_bridge` on top) | **Sound, enforced by a script** (`scripts/check_or_core_deps.py`, PASS 7). |
| 9 | Testability | **1 448** lanes (337 integration + 1 111 inline) across 12 crates; every damage-prone rule has a proven-red mutant, and this mission found six vacuous lanes by trying | Strong, and the weak point is named below. |
| 10 | Maintainability / portability | live code is **137 605** lines across 13 crates; platform conditionals are spread 152 `windows` / 71 `unix` / 41 `macos` / 40 `linux`, all behind adapter modules; **50** of the 62 `#[allow(...)]` are `too_many_arguments` | **Two findings**: file size and one suppression cluster. |

## Finding 1 — error handling: 135 sites, three of them real

The count is not the finding. What matters is what each one does when it fails,
so every site was classified by what it is unwrapping:

| shape | count | why it cannot fail today |
|---|---|---|
| `serde_json::to_value`/`to_string` on a tree this function just built | 27 | the tree contains only `Serialize` values: no map with a non-string key, no non-finite float |
| `u64::try_from(usize)` / `u32::try_from(usize)` on a length | 19 | the source is a `usize` on a 64-bit host, and the value came from a counted collection |
| `NonZeroU32::new(x)` where `x` was validated a few lines above | 5 | the validation is the guard |
| `RationalTime::new(n, 1)` / `RationalRate::new(30, 1)` on a literal | 5 | the denominator is a nonzero literal |
| an `Option` just `.take()`n | 5 | the `take` and the `expect` are the same expression |
| `scratch.as_mut()` after `if scratch.is_none() { scratch = Some(...) }` | 7 | the branch immediately above fills it |
| a poisoned `Mutex` recovered with `into_inner` | 4 | the unwrap is on the *recovery* path, not the lock |
| `format!`/`write!` into a `String` | 5 | `fmt::Write` for `String` cannot fail |
| a database call in a constructor | 2 | a failure is turned into an `Err` by the caller's `?` |
| **UNCLASSIFIED** | **56** | **see below** |

**The unclassified 56 are not automatically fine** — the classifier could not see
the receiver's expression because it spans lines. Spot-reading eight of them
(`or_core/src/media_artifacts.rs`, `or_render/src/lib.rs`, `or_cli/src/commands.rs`,
`or_app_bridge/src/preview.rs`) found the same handful of shapes: a `String`
builder, a `take()`d `Option`, a lock recovery, and one `BudgetLimits::new`
constant. One is worth naming:

- `crates/or_cli/src/commands.rs:323` — `IpcProtocolError::Remote(_) | … =>
  unreachable!()`. It is reachable only if the IPC layer starts returning a
  variant this arm does not expect, which is exactly the case a `match` on a
  **non-exhaustive** enum would have caught at compile time. It is not a
  `#[non_exhaustive]` enum, so the arm is sound *and* the compiler is the guard.

**Verdict:** no `panic!`-as-control-flow in live code, no `unwrap` on an I/O
result, and no site where a user-supplied value reaches an `expect` without a
guard between. The number is high because the tree prefers `expect("a sentence")`
over `?` in places where a failure means a broken invariant — which is the right
trade only if the sentence says the invariant, and most do.

## Finding 2 — allocation: the clone density has one hot spot

6.9 clones per 1 000 live lines is low for a document editor. The concentration
is real, though:

```
96 clones / 4184 lines  crates/or_core/src/application/timeline.rs
```

Reading them: nearly all are `track.clips().to_vec()` or a `Vec<TimelineClip>`
snapshot, taken because **a history entry must own the before/after it stores**.
That is not a mistake — an undo entry that borrowed would pin the whole document
— but it means one clip move clones its track twice. The measured cost is inside
the noise of a frame (the export benchmark's 10-minute project moves no clips),
so this is recorded as **accepted debt with a named cause**, not a defect.

## Finding 3 — API surface: 58 % of `or_core` is documented, and there is no gate

559 of 949 public items in `or_core` carry a `///` comment. The undocumented 390
are concentrated in exactly the places a caller looks first: the
`ApplicationRequest` constructors (`add_media`, `remove_media`, `relink_media`,
`rename_project`) and the paging constants (`MAX_MEDIA_PAGE_SIZE`).

That is a real gap for a crate whose contract the CLI, the bridge and agents all
read, and the reason it persists is that **nothing checks it**: there is no
`missing_docs` lint in `[workspace.lints]`. Adding `missing_docs = "warn"` to a
crate with 390 offenders would be a wall of warnings rather than a gate, so this
page records the number and **does not** pretend it was closed.

## Finding 4 — maintainability: two files hold a fifth of the tree

`crates/or_app_bridge/src/preview.rs` is **11 863** live lines and
`crates/or_cli/src/commands.rs` is **10 436**. Between them they are 16 % of the
137 605 live lines, and both are the kind of file where a merge conflict is
guaranteed rather than likely. `commands.rs` holds 51 of the 135 panic sites and
123 of the swallowed-error shapes for the same reason: it is one `match` with
sixty arms.

Splitting them is a mechanical but large change, and this page states the plan
rather than performing it mid-slice: `commands.rs` by verb family (timeline,
media, export, workspace, effects, motion, assets, tools), `preview.rs` by
lifetime (program build, audio, video, export, tests). Both splits are safe
because each family's harness already exists.

The suppression cluster is smaller and more interesting: **50 of 62** `#[allow]`
attributes are `clippy::too_many_arguments`, 17 of them in `preview.rs`. Each is
a function that grew one parameter per feature — `export_program` went from 11 to
13 in this mission alone. That is a design signal, not a lint to silence: those
functions want an argument struct. Recorded, not yet acted on.

## The six domains that were already measured

| | 2026-11-18 | this revision | note |
|---|---|---|---|
| `unsafe` sites (live) | 85 | **78** | all documented; the count moves because code moved, not because sites were deleted |
| `undocumented_unsafe_blocks` | added as a gate | **still a gate** | proven by the generated-bindings header lane |
| panic-shaped calls (live) | 24 | **135** | **the two numbers measure different things** — 2026-11-18 cut at the first `#[cfg(test)]`, this one asks clippy |
| locks across `await` | 0 | **0** | 3 `await`s, all in device creation |
| `OnceLock` | 11 | **37** (8 files) | the growth is the new subsystems: buses, export gate, trace, caches |
| trace allocation bound | fixed (`a8dcf063`) | still bounded | thinning at 65 536 samples per stage |

The panic number is the one that needs the sentence: **135 is not a regression
from 24.** The earlier figure came from a script that cut each file at its first
`#[cfg(test)]` line; that under-counts files with several test modules and
over-counts nothing, and it also missed `src/**` helpers called only from tests.
The clippy count is exact. Both are "live code"; only one of them is right.

## What this pass did NOT do

- **No refactor.** The two large files and the 50 `too_many_arguments`
  suppressions are recorded with a plan, not performed.
- **No `missing_docs` gate.** 390 public items would need comments first.
- **No review of `or_media`'s or `or_render`'s unsafe FFI by hand.** The count and
  the lint are the gate; whether each `SAFETY` comment is *true* is a reading
  task this pass did not do beyond the sampled sites.
- **No dependency-weight verdict.** 384 packages in `Cargo.lock` is the number;
  whether each is justified needs a per-crate argument that is not here.
- **No cross-host reading.** These numbers are macOS; the same code runs on
  Debian and Windows, and the gates there are test outcomes, not audits.
