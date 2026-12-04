# A lane that leaked when it failed

**Date:** 2026-12-01
**Defect:** the sweep lane I wrote the same day left `/tmp/or-ipc-sweep-<uuid>.orproj` behind.

## How it was found

Not by a gate. By looking at the temp directory after a test run:

    /tmp/or-ipc-sweep-d10226aa-9d9c-4cd6-ad81-8aeffb6d0a94.orproj   322 bytes

The lane crashed a real `LocalIpcServer` to prove that a dead server's directory is collected,
and it wrote a real project file to do that. Its cleanup was

    assert!(!dead.exists(), "...");
    drop(server);
    let _ = fs::remove_file(&path);

An explicit remove placed AFTER the assertion leaks exactly when the lane is doing its job:
the panic skips the line. **A guard that only runs on success is not a guard**, which is the
same defect this lane was written to catch, one level down — the sweep lane leaked when it
failed, and the product's staging folders leaked when they refused.

## The fix

`or_scratch::Scratch` owns the project file in both halves of the lane. `or_scratch` is a DEV
dependency of `or_ipc`: nothing in the shipped library stages files, and the manifest says so.

## How it was proved

Removing the guard is NOT caught by any lane — a guard is a hygiene measure, not a behaviour,
and no assertion can see a file that fails to appear. So the proof is by running the lane in the
state where it fails, with the product's sweep also disconnected:

    test result: FAILED. 0 passed; 1 failed   (the lane detected the missing sweep)
    leftovers after a FAILING run: 0

That is the claim, and it is the only one available: the lane can fail, and when it does it
leaves nothing behind.

## What this does NOT claim

- No lane enforces this. A future edit that replaces the guard with an explicit remove would
  pass every test and start leaking again. The honest defence is the shared guard and the
  `docs/reference/testing.md` rule that says to use it, not a test.
- The two DIRECTORIES this lane makes were converted too, and by a hand-written
  `RemoveOnDrop` rather than by `Scratch`: the sweep's rule is that an entry is named
  `or-ipc-<uuid>`, so a `Scratch` name (`or-scratch-…`) would not be swept and the lane would
  be testing a directory the product ignores. Proved the same way — with the sweep disconnected
  the lane fails, and `leftovers after FAILING run: 0`.
- Other lanes in `or_ipc` that build their own temp paths were not re-audited.
