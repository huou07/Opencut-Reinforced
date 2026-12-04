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

## The guard that could never be satisfied

Making it rebuild surfaced a second defect in the same check, and this one was mine from the
morning:

    FAIL: the rebuilt release or_app_bridge test binary is still older than the newest source;
          the tree may have changed while cargo was running

It had not. The staleness test walked **every** `.rs` under `crates/`, including
`crates/or_core/tests/*`. `cargo test -p or_app_bridge --lib --no-run` builds the LIB target, and a
change to a test file in another crate does not — and should not — produce a new binary. So the
check demanded a rebuild, the rebuild correctly rebuilt nothing, and the check then reported a
cause that was false.

That is the worst shape a check can take: it fired, its prescribed remedy could not resolve it, and
its message named a reason that was not the reason. Measured at the moment of failure — binary
`07:36`, "newest source" `08:26` (a test file), newest **library** source `07:34`.

Fixed by excluding `tests`, `benches` and `examples` from the walk while keeping `build.rs` (which
runs at build time and can change the output), in both the Python helper and the shell half.

After the fix all five builders run green end to end:

| builder | result |
|---|---|
| compositing | `RESULT: acceptance A composites in both output layouts ...` |
| cinematic | `RESULT: acceptance B cuts, ramps, freezes, transitions ...` |
| audio | `RESULT: every cue is audible where it was placed ...` |
| code-video | `RESULT: four code sources became scenes OR drew ...` |
| full production | `RESULT: one project holds every pillar, survives a reopen ...` |

## What this does NOT claim

- Excluding `tests/` makes the check correct for a `--lib` target and WRONG for a lane that runs
  the test binary's own `#[test]` functions — `export_project_benchmark` IS such a test. A change
  to `crates/or_app_bridge/src/*` triggers a rebuild (it is library source); a change to an
  `or_app_bridge` TEST file would not, and this guard would let a stale binary through. That hole
  exists because the target that is built and the target that is run are not the same, and
  `--lib --no-run` is what makes the binary exist at all.
- Three copies of the staleness rule became one Python helper plus one shell block. The shell
  cannot import it, so there are still two, and nothing enforces that they agree.

## The leak that moved

Giving the benchmark a private directory removed one leak and created another. After all five
builders ran green:

    /tmp/or-export-bench-2lc7vh9e      (empty)
    /tmp/or-export-bench-_0y2516b      (empty)
    ...  seven in total

`tempfile.mkdtemp` does not clean up. These scripts leave through `return`, through
`raise SystemExit`, and through an uncaught exception, and only the first is easy to hook — the same
"cleaned up only on the happy path" shape the product's own fixtures had before `or_scratch`.

`acceptance_compositing.py` and `acceptance_adjustment.py` now take their directory from
`_transient_directory(prefix)`, which registers `shutil.rmtree` with `atexit` — covering a normal
return, `SystemExit` and an exception alike. After all five builders: **0** directories left.

## Three wrong shapes of one fix, in order

1. Two programs writing into one literal path (the original leak-and-collision).
2. One half given a private directory while the other still read the literal — `FAIL: the exporter
   wrote no file` about a render that had SUCCEEDED.
3. A bulk edit that assigned `OR_EXPORT_BENCH_DIR` twice, to two different directories, so the
   exporter wrote into one and the script read the other. The duplicate survived an edit that read
   perfectly sensibly in the diff, because both lines were plausible on their own.

Each was found by running the builder, not by reading the code. That is the argument for these
scripts existing at all, and also the argument against trusting a diff of them.

## What this does NOT claim

- `atexit` does not run when a process is killed by a signal. A builder killed mid-run still leaves
  its directory; the next run does not sweep it, because nothing sweeps `or-export-bench-*`. The
  product's IPC endpoint has that sweep (`sweep_dead_runtime_directories`, verified: a new server
  removes a dead one's directory, and a clean shutdown removes its own) — these builders do not.
