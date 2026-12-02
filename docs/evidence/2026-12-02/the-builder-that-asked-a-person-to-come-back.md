# The builder that asked a person to come back

**Date:** 2026-12-02
**Defect:** the staleness guard added the same morning REFUSED to run instead of rebuilding.

## What it did

    $ bash scripts/acceptance_audio.sh
    FAIL: the release or_app_bridge test binary is older than the newest source;
          cargo test -p or_app_bridge --release --lib --no-run --locked

The instruction is correct and the refusal is in the wrong place. A person running an end-to-end
builder wants the answer to "does this capability still hold"; being told to run a compiler and come
back turns one command into three, and the second command is one the script can run itself.

Worse, it fires on the COMMON case: any edit to any `.rs` under `crates/` makes every prebuilt
release binary stale by definition, so the guard refused on essentially every run after every
commit.

## What it does now

    -- the benchmark binary is older than the newest source; rebuilding it
    -- the benchmark binary is older than the newest source; rebuilding it
    RESULT: every cue is audible where it was placed and the bed is continuous

It rebuilds through the same `cargo test --release --lib --no-run` the message named, then
re-selects the newest binary — because the rebuild writes a NEW deps file and the path the script
computed before no longer exists. It rebuilds twice in one run because the builder calls the export
script twice, which is honest: the second call finds a fresh binary and the message is the only
visible trace.

The guard's PURPOSE is unchanged and still served: no measurement is ever taken with a binary that
predates the source. The difference is who runs the compiler.

## What this does NOT claim

- The rebuild costs about two minutes on this host and happens whenever any crate changed, which is
  most of the time during development. A builder that reused a verified binary would be faster; that
  needs a stamp recording WHICH source revision the binary was built from, and a mtime comparison
  cannot tell "rebuilt from this tree" from "copied into place".
- `scripts/acceptance_adjustment.py` has the same guard and still RAISES. It is one of five
  builders; the two now behave differently, and nothing enforces that they agree.
