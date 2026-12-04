# The device that seven files still built

**Date:** 2026-12-03

## What failed

CI `Rust checks` on the release pull request, in `preview_export_parity`:

```
error: test failed, to rerun pass `-p or_render --test preview_export_parity`
Caused by: process didn't exit successfully: .../preview_export_parity-52ce1e40e841c19d
  (signal: 11, SIGSEGV: invalid memory reference)
```

The suite had reported `failed=0` for that same run. **A process killed by a signal never
writes a `test result` line to count**, so an exit code of 101 with zero assertions is the
signature of a crash, and the summary said nothing.

## The cause, twice removed

`crates/or_render/tests/support/mod.rs` shipped `device()` and `render_lock()` as separate
functions, documenting that the application renders under `PreviewRuntime::render_lock` and
that many threads on one adapter is a shape the product never has. `e84e8ef0` fixed the
INTEGRATION binaries by returning the guard WITH the device. `9ec8709b` fixed the twelve
lanes inside `crates/or_render/src/lib.rs`.

Seven files were missed, and `preview_export_parity` built **five** devices of its own in one
binary. `grep -c 'block_on(RenderDevice::new())'` across `crates/or_render/tests/`:

| file | private devices |
|---|---|
| preview_export_parity.rs | 5 |
| pipelined_packed_readback.rs | 3 |
| pipelined_readback.rs | 2 |
| compose_stage_cost.rs, effect_golden_frames.rs, queue_priority.rs, render_frame_time.rs | 1 each |

All fourteen now go through `support::device()`, binding the guard as `_paint`.

## What the conversion cost, and why

Four mechanical passes failed before one worked, each for a different reason:

1. A regex over the whole file removed `RenderDevice` from **arguments and signatures**
   (`renderer: &snapshot: RenderSnapshot`) because the identifier appears in both.
2. A `mod support;` insert keyed on "the last `use` line" landed **inside** a multi-line
   `use std::{ … }` block, which does not parse.
3. Deleting the now-unused local `ThreadWaker`/`block_on` helpers cascaded into unused
   imports of `Context`, `Poll`, `Wake`, `Waker`, `Future`, `Pin`, `Arc` and `thread` —
   eight more edits per file, each with its own chance of hitting a body.
4. `support::device()` already yields `&'static RenderDevice`, so two call sites' `&renderer`
   became a double reference clippy refuses.

The pass that worked touched **only whole statements**: line-based, from
`let renderer = match block_on(RenderDevice::new())` to the matching `};`, plus the `use`
lines clippy itself named. Everything else was reverted from `git show HEAD:` each time.

The local waker helpers stay, behind a file-level `#![allow(dead_code)]` with a comment.
They are dead because the shared device replaced their one caller, and deleting them would
be eight more edits whose only benefit is a smaller test file.

## What is claimed

The seven files no longer construct devices, clippy is clean at `-D warnings`, and the four
affected binaries pass locally (5 + 1 + 2 + 22 lanes). Whether CI's SIGSEGV is gone is a
claim for the next run, not this page.
