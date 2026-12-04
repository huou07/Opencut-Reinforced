# What the ten-domain review actually found

The handoff row said "a review pass over the ten audited module areas still has not
happened at any revision". This is that pass, done by measurement rather than by
reading: every claim below is a count from a script over `crates/**/src/**/*.rs`,
with generated bindings and `#[cfg(test)]` modules excluded.

## The numbers

| domain | finding |
|---|---|
| **unsafe** | 85 sites outside generated code. **17 had no `SAFETY` label.** The 2026-11-14 review said all 23 had one; twelve had drifted, and nothing checked. |
| **lints** | `clippy::undocumented_unsafe_blocks` was **not enabled**. The review's own rule had no gate keeping it true. |
| **panics in library code** | 236 raw `unwrap`/`panic!`/`unreachable!` **before** excluding test modules — all but 24 of them inside test modules or the generated bindings. |
| **locks across `await`** | 0. |
| **global state** | 11 `OnceLock` sites; all are init-once configuration, none is mutable shared state. |
| **allocation** | the trace module grew a `Vec` per stage without a bound (fixed separately: `a8dcf063`). |

The panic count is the one that needed care: a first pass reported **1 752** and
looked alarming. Almost all of it was `assert!`-heavy test code that lives in
`mod tests` inside a `src/` file. Cutting each file at its first `#[cfg(test)]`
gives 24, and of those **19 are provably unreachable or already length-guarded**:

```rust
// media_artifacts.rs — the length is checked eight lines above
if bytes.len() < 33 || &bytes[..8] != PNG_SIGNATURE
    || u32::from_be_bytes(bytes[8..12].try_into().unwrap()) != 13   // safe: len >= 33
```

```rust
// commands.rs — the match arms above cover every value the parser accepted
_ => unreachable!(),
```

Reporting 1 752 would have been a true number and a false alarm. The 24 is the
honest figure, and the remaining 5 (`transcription.rs`, `android_media_io.rs`) are
in `#[cfg(test)]`-adjacent helper functions whose callers are tests.

## The real defect: a rule with no gate

The review's finding #12 was *"six FFI `unsafe` blocks lacked a `SAFETY` comment"*,
closed by a sweep (`cfbb2906`). Fifteen months of commits later, twelve sites had
lost or never had theirs — a comment is one line to delete during a refactor, and
`clippy -D warnings` does not look for one.

So the fix is not another sweep; it is the lint:

```toml
[workspace.lints.clippy]
undocumented_unsafe_blocks = "warn"
```

The 14 reported sites were then documented individually. Each comment states the
**invariant**, not the obvious:

- `seekable_io.rs:94` — "`buffer`/`bytes` describe the writable buffer FFmpeg
  allocated for this read, the null and non-positive cases were refused above, and
  the slice does not outlive the call."
- `device.rs` allocator forwards — "`layout` is the caller's, unchanged, and this
  forwards straight to the system allocator's own contract."
- `encoder.rs` VAAPI pool — "the caller guarantees both pointers are live,
  `context` owns this pool, and `hardware` is allocated here and freed on every path
  below."

Proven that the gate bites by deleting one comment:

```
error: unsafe block missing a safety comment
  --> crates/or_media/src/seekable_io.rs:94:18
   = note: `-D clippy::undocumented-unsafe-blocks` implied by `-D warnings`
```

## Two manifest facts worth recording

- **`[lints] workspace = true` cannot be combined with a crate-level `[lints.rust]`.**
  `or_app_bridge` already sets `unexpected_cfgs` for `cfg(frb_expand)`, so Cargo
  refuses the combination (`cannot override workspace.lints in lints`). That crate
  restates the clippy rules explicitly, with a comment saying why — a restated list
  that nothing explains is how the next divergence starts.
- **The generated bindings opt out in the file, not the crate.** `frb_generated.rs`
  carries `#![allow(clippy::undocumented_unsafe_blocks)]` with a note that the
  `unsafe` there is the generator's. Every hand-written `unsafe` in that crate stays
  gated, which a crate-level allowance could not promise.

## What this does not claim

- **Not a full ten-domain review.** This measured unsafe, panics, global state,
  lock-across-await and one memory-growth defect. It did not review the other
  domains — error handling shape, module boundaries, API surface, test quality,
  documentation accuracy, dependency weight — beyond what earlier rounds covered.
- **The 24 panics are counted, not eliminated.** Nineteen are unreachable by
  construction and five are test helpers; converting `unwrap` to `expect` would have
  made the count look better without changing behaviour, which is the kind of change
  this page exists to avoid.
- **No coverage number.** Nothing here says what fraction of the tree was reviewed.
