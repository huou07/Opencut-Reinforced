# A guard that could not fail

Date: 2026-11-30
Host: Debian 13.

## The defect it exists for

Inserting a function above another by text consumes the attribute of the lane BELOW the insertion
point. The body stays, the attribute is gone, the function becomes dead code — and `cargo test`
reports every remaining lane green, because a function without `#[test]` is simply a function.

**Eleven times in one session.** Only `cargo clippy --all-targets` notices (`duplicated attribute`,
then `function … is never used`), and clippy is not what a person runs while iterating.

`crates/or_cli/tests/commands.rs` already had a guard for its own file (`every_lane_in_this_file_still_carries_its_test_attribute`). One file. The defect is repository-wide.

## The guard

`scripts/check-lane-attributes.py`, run by `scripts/check-repo.sh`.

It finds functions that **assert** something and return nothing, and requires `#[test]` (or
`#[rstest]`, `#[test_case]`) above each. Two distinctions make it work, and both were learned by
running it:

- **A helper that asserts is still a helper** if something else in the file calls it. The first
  version reported four: `timeline_command`, `client_application_error`, `drain_video`, `close`. A
  checker that cries wolf is one nobody reads.
- **A method inside an `impl` block is called through the type**, so the file never shows the call —
  e.g. `impl TranscriptionRequestHandler for FakeTranscriptionHandler`.

## The bug in the guard itself, which is the point of this page

My first `inside_impl` returned `True` for every line after the first `impl` in the file. Most files
have an `impl`, so the guard found **nothing, ever** — and it printed a cheerful
`every asserting lane in 190 file(s) carries its test attribute` while a lane I had just sabotaged
sat there with no attribute.

**A checker that cannot fail has the same defect as a lane that cannot go red.** The only reason
this was caught is that I removed an attribute on purpose before trusting the result:

```
$ # remove #[test] above the_blender_adapter_renders_frames_headlessly_and_stitches_them
$ python3 scripts/check-lane-attributes.py
every asserting lane in 190 file(s) carries its test attribute      ← WRONG
$ # after the fix
these functions assert but have no #[test], so they are not run:
  crates/or_core/src/external_tools.rs:1846: the_blender_adapter_renders_frames_headlessly_and_stitches_them
```

The fixed version tracks `impl` blocks by BRACE DEPTH, so a block that has closed does not keep the
flag set.

## Result

190 files scanned, no offenders in the real tree, and one deliberate sabotage caught by name.

**This does not replace clippy**, which still catches the same defect by a different mechanism. Two
independent readers of one property is not redundancy when the property is "this test never runs".
