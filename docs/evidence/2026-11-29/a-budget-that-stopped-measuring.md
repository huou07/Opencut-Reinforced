# A budget that stopped measuring

Date: 2026-11-29

## The symptom

Every acceptance run after the first source edit in a stretch reported:

```
row motion-scene-profile: UNVERIFIED — the prebuilt release motion_scene_profile binary is
  77.7 min older than the newest source
RESULT: PERFORMANCE_BUDGET=UNVERIFIED
```

Re-building the binary did not clear it for long: any subsequent edit anywhere under
`crates/` brought it back. The row self-marked UNVERIFIED, which is a *safe* answer — it
refuses to report a number rather than reporting a stale one — but a gate that refuses every
time after the first edit is a gate that no longer measures anything.

## The cause

`find_release_test_binary` decided staleness by comparing the binary's mtime against the
newest `.rs` file anywhere under `crates/`:

```python
for crate in (ROOT / "crates").rglob("*.rs"):
    source = max(source, crate.stat().st_mtime)
if source and newest.stat().st_mtime < source:
    raise Unmeasurable(...)
```

That is wrong in both directions:

- **Too strict.** The binary is `or_render`'s `motion_scene_profile` test. A change to
  `or_core` that `or_render` does not rebuild touches nothing the binary is made of, and the
  row still refused. This is what actually happened, repeatedly, all day.
- **Too loose where it counts.** It trusted mtimes, and a checkout, a `cp`, or a restored file
  can set an mtime to anything — so it was also possible to be told "fresh" about a binary
  nobody had rebuilt.

The original comment explains why *some* check was needed: `acceptance_compositing.py` once
reported PASS on a stale binary and hid a wrong sign. That reason is still good. The method
was not.

## The fix

Ask Cargo, which is the only thing that knows what a binary was built from:

```
cargo test -p or_render --release --test motion_scene_profile --no-run --locked --offline
  --message-format=json
```

`compiler-artifact` carries `fresh: true` exactly when the binary is up to date with every
input Cargo tracks — sources, features, dependencies, the compiler itself. On this tree it
answers `fresh= True` immediately (0.18 s, nothing rebuilt) and the row measures again:
`rasterize p50 78.055 ms … budget p50 157.0 ms on Linux`.

**Proven live**: forcing the helper to answer `False` made the row UNVERIFIED again with the
new sentence, so the check is not merely decorative.

## Why not the dependency file

The obvious alternative is to read `target/release/deps/motion_scene_profile-*.d`. On this
toolchain it lists **four** paths — the test source and three lines of metadata:

```
crates/or_render/tests/motion_scene_profile.rs:
…
# env-dep:CARGO_MANIFEST_DIR=…/crates/or_render
```

Cargo's dep-info for a release test is not a full input list here, so a checker built on it
would have been confidently wrong in the dangerous direction. Reading a file that looks like an
answer and is not one is worse than asking the tool.

## What this does NOT claim

- **Not that every budget row is checked this way.** Only `find_release_test_binary` changed;
  the rows that measure a CLI binary use their own path.
- **Not that the numbers moved.** The measurement was always correct when it ran; what changed
  is whether it runs.
