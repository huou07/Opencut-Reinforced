# A folder that was never a delivery

**Date:** 2026-12-02
**Defect:** two different mistakes about `--reuse-from` shared one sentence, and that sentence
described neither.

    $ or export start ... --reuse-from /tmp/nope-nothing-here
    INVALID_ARGUMENTS: --reuse-from must name a folder a sequence was delivered to

    $ or export start ... --reuse-from /tmp/rt3/s.json      (a path that IS a file)
    INVALID_ARGUMENTS: --reuse-from must name a folder a sequence was delivered to

## Why it matters more than it looks

"Must name a folder a sequence was delivered to" is a claim about history. A person reading it is told
that a delivery exists somewhere and they have named the wrong one — so they go looking for a delivery
that, in the first case, was never made and, in the second case, could never be a folder at all.

The first is the common case: a person types a path to a folder they are ABOUT to write into, because
`--reuse-from` reads like "the folder to reuse into". It is in fact the folder a previous PNG sequence
was written to.

## Fixed

    fn reuse_from_refusal(path: &Path, _json: bool) -> String {
        if path.exists() {
            "--reuse-from names {p}, which is not a folder; point it at the folder a PNG sequence was written to"
        } else {
            "--reuse-from names {p}, which does not exist; point it at the folder a PNG sequence was written to"
        }
    }

Both sentences name the path — which is the one thing the person can check — and both end by saying what
the flag wants, because "does not exist" alone still leaves the question of what to point it at.

Measured after:

    --reuse-from /tmp/nope-nothing-here -> "--reuse-from names /tmp/nope-nothing-here, which does not exist; …"
    --reuse-from /tmp/rt3/s.json        -> "--reuse-from names /tmp/rt3/s.json, which is not a folder; …"

## The lane

Extracted to a free function so it can be read without a session, a project and a destination — the same
move `background_choice` makes for the alpha refusal, and for the same reason.

`a_reuse_folder_that_is_missing_is_not_a_render_that_never_happened` asserts the two sentences differ,
that the missing case does NOT contain "delivered to", and that the file case names the file. **Proven
red** by making the existence test constant:

    --reuse-from names /tmp/or-scratch-reuse-refusal-41464-0/a-file.png, which does not exist; …

## What this does NOT claim

- That `--reuse-from` is well-named. It is not: it reads as the destination to reuse INTO. Renaming a
  flag is a breaking change to a documented surface, and I did not propose it here.
- That the other two refusals on this flag are right. `--reuse-from must be an absolute path` and
  "only a PNG sequence can reuse frames" were not examined.
- That a valid-looking folder with no plan in it is refused well. That branch is inside the bridge
  (`previous_plan_for`), and I tested only what the CLI refuses before reaching it.
