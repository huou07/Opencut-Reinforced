# A test binary that invented a harsher machine than the product

Last reviewed: 2026-11-16

## The symptom

`cargo test --workspace` on the Debian host failed with exit 101 and

```
process didn't exit successfully: .../blend_modes-8319a81fd2136186
  (signal: 11, SIGSEGV: invalid memory reference)
```

after `running 10 tests` and **before any test name was printed**. It happened
twice, at two different revisions, so it was a pattern rather than a flake. Eight
isolated re-runs of the file passed 10/10; ten more produced **exactly one**
crash; `--test-threads=1` never crashed.

## What the test was doing that the product never does

`crates/or_render/tests/blend_modes.rs` called `RenderDevice::new()` inside each of
its ten tests. The application does not: `crates/or_app_bridge/src/preview.rs:208`
holds `static RENDER_DEVICE: OnceLock<Result<RenderDevice, String>>` and serialises
renders with `render_lock: Mutex<()>` (`:225`, taken at `:1071` and `:1083`).

So ten threads each stood up a Vulkan device on one integrated GPU — a shape the
product never has, and one the driver does not survive every time. The lane was
not testing the compositor more thoroughly; it was testing the driver's
tolerance.

## The fix

`crates/or_render/tests/support/mod.rs` (new) shares one device across a whole
test binary through a `OnceLock`, mirroring the application. `blend_modes.rs`,
`masks.rs` and `chroma_key.rs` each declare `mod support;` and call `device()`.

The render lock was **not** needed and is not used: with a shared device the lanes
turned out not to be racing for the GPU at all — they spend their time in pipeline
compilation, which the driver serialises itself.

## Measured, because the first version was slower

The shared-device version looked like a regression: **6.8 s against 0.78 s**. Do
not accept a slowdown without finding out what it buys, so:

| measurement | result |
|---|---|
| `RenderDevice::new()`, cold, first call in the process | **18 429 ms** |
| `RenderDevice::new()`, second and third call | 16.1 ms, 16.3 ms |
| one 8×8 composite, warm device | **2.7 ms** |
| `blend_modes`, device per test (old) | 18.6 s |
| `blend_modes`, shared device (new) | **6.8 s** |

The 18 s is one-time driver and pipeline initialisation, paid by the first device
in the process. The old shape paid it ten times *in parallel*, which is why the
wall clock looked like 0.8 s — the ten threads overlapped each other's driver
initialisation, narrowly, and occasionally the driver lost. The new shape pays it
once and then does real work, so it is both **2.7× faster in wall clock** and
honest about what a device costs.

The single-lane measurement confirms the same numbers: one lane on a shared device
takes 6.7 s (initialisation) and a second lane in the same binary is free.

## After the fix

- Twelve consecutive runs of `blend_modes` on macOS: **0 crashes**.
- Six consecutive runs of `blend_modes` on Debian: **0 crashes**.
- The full Debian gate that had failed twice with exit 101 now reports
  **1 184 passed / 0 failed / 33 ignored, `EXIT=0`** at `7bd5840d`.
- `masks` (6 lanes) 18.1 s and `chroma_key` (6 lanes) 18.4 s, both single lanes in
  their own binary, both paying the one-time initialisation once.
- `cargo clippy -p or_render --all-targets -- -D warnings` clean.

## The lesson, stated so it can be applied again

A test that builds more of a subsystem than the application does is not a stricter
test of the product — it is a test of something else, and its failures say nothing
about a user. The signal that this was happening was in the code from the start:
the application holds one device in a `OnceLock`, and the test held ten.
