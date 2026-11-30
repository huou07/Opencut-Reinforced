# A lane that stopped being run

Date: 2026-11-30
Host: Debian 13.

## What was wrong

Inserting a function into a Rust test file by anchoring on the text `}\n\nfn <name>(` consumes the
`#[test]` attribute of the lane BELOW the insertion point. The result still compiles: the body
stays, the attribute is gone, the function becomes dead code — and **`cargo test` reports every
remaining lane green while one has silently stopped being run**.

It happened **eight times in one session**. Each time the fix was the same (re-insert `#[test]`),
and each time the only thing that caught it was `cargo clippy --workspace --all-targets -D warnings`,
which reports `function … is never used`. That command runs in `scripts/acceptance.sh` and **not**
in `cargo test`, so the failure survived every intermediate test run.

## Why a person cannot be the guard

Reading a 5000-line test file for a missing attribute is exactly the kind of check a machine should
do, and the signal is entirely local: a function with no `#[test]`, a `()` signature, and an
assertion in its body is a lane that is not being run.

## The guard

`crates/or_cli/tests/commands.rs::every_lane_in_this_file_still_carries_its_test_attribute` reads
its own source — unusual, and deliberate, because the failure is a property of the FILE rather than
of any behaviour, and no amount of running the suite reveals a lane that is no longer in it.

A helper is told from a lane by two things: a lane returns nothing (`()`), and a lane asserts
something. `fn spawn(args: &[&str]) -> Output` returns a value and is skipped; a lane whose
attribute was eaten returns nothing and contains `assert!`.

## Two defects in the guard itself, both caught by running it

1. `std::fs::read_to_string(file!())` answered `No such file or directory`: `file!()` is the path
   as written in the crate, not relative to the test's working directory. Fixed with
   `concat!(env!("CARGO_MANIFEST_DIR"), "/tests/commands.rs")`.
2. The signature was collected with `take_while(|line| !line.contains('{'))` — but a one-line
   signature CONTAINS `{`, so the result was empty, every lane looked like a helper, and the guard
   passed with an attribute deliberately removed. **This is why the sabotage mattered**: the lane
   was green, and green meant nothing. Fixed by pushing lines until one contains `{`, inclusive.

## Proven red

With `#[test]` removed from `a_composition_sweep_needs_the_app_only_when_a_render_is_due`:

```
these functions assert but have no #[test], so they are not run:
  ["a_composition_sweep_needs_the_app_only_when_a_render_is_due"]
```

It names the lane, which is the difference between a guard that says "something is wrong" and one
that says what.

## What is NOT claimed

The guard covers this ONE file. `crates/or_cli/tests/semantic_cli.rs`, `crates/or_app_bridge`'s test
modules and every inline `#[cfg(test)] mod tests` are still unguarded, and the same edit technique
has been used in all of them. Generalising it means a shared helper every test file can call, which
is worth doing and is not this slice.
