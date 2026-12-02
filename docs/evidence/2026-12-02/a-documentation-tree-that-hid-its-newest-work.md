# A documentation tree that hid its newest work

**Date:** 2026-12-02
**Defect:** every receipt written in December was reachable from no index the agent
could follow, and the routing gate reported PASS.

## Two failures in one tree

**The index stopped at November.** `docs/evidence/README.md` was one table of 273
rows, every one of them dated `2026-11-*`. It had grown to **140 KB**, its rows
restated whole receipts (median 374 characters, longest 2 122), and its newest entry
was 2026-11-30 — because a row was written by hand when the author remembered and
nothing compared the index to the folders.

```
$ find docs/evidence -name "*.md" | wc -l          → 582
$ grep -c "2026-12" docs/evidence/README.md        → 0
$ find docs/evidence/2026-12-* -name "*.md" | wc -l → 55
```

**The gate could not see it.** `MUST_ROUTE` in `scripts/check_doc_routing.py` lists
the document patterns that must be reachable from `AGENTS.md`. Evidence pages are
deliberately excluded — there are hundreds, and a receipt is not current truth. That
exemption is right about the RECEIPTS and wrong about the INDEX to them: the one page
that routes 400+ receipts was routable, and the fact that it routed only November was
never checked.

## What the tree is now

Two levels, as the owner asked: `AGENTS.md` → one domain index → the page.

- **Platforms** were four levels (`platforms/` → `platforms/<os>/` →
  `platforms/<os>/performance/profiling.md`). The per-OS index and its profiling
  document are now **one page per OS**:
  `docs/platforms/{macos,linux,windows}.md`, each with a `## Profiling` section.
  Files: 6 → 3.
- **Evidence** is written by the day and read by the **month**:
  `docs/evidence/YYYY-MM/README.md` lists every receipt in that month's day folders,
  and the domain index routes the months. `docs/evidence/README.md` went from
  **140 KB to 1.3 KB**.
- **Archive** keeps one index for its four scopes; the three nested `README.md` files
  that were indexes over history became `overview.md` — a page about a subject, not a
  route to one.

## The guard the tree needed

`scripts/check_doc_routing.py::audit_evidence_months` fails when:

- a dated folder (`docs/evidence/YYYY-MM-DD/`) has no month index at
  `docs/evidence/YYYY-MM/README.md`; or
- a receipt the month index does not list, so no route reaches it.

**Three defects in that guard, each found by running it rather than reading it:**

1. `month.glob("20??-??-??/*.md")` — but `month` IS `docs/evidence/2026-12`, so a day
   folder is a SIBLING and not a child. The glob matched nothing, the guard reported
   zero problems, and it looked correct. Fixed by globbing from
   `root/"docs/evidence"`.
2. The guard produced `problems` while `check()` collects `errors`, so its output was
   computed and discarded.
3. The routing TESTS had no evidence domain in their fixture, so the new passing case
   failed for a reason that had nothing to do with the guard.

The first is the one worth remembering: **a guard that cannot fail looks exactly like
one that passes.** It was found by removing a row from a real month index and
requiring a failure — the same rule the project applies to every lane.

Proven: removing one row names the receipt
(`…a-choice-that-could-only-write-silence.md is not listed in
docs/evidence/2026-12/README.md`); deleting a month index names both dated folders;
with the guard stubbed to `return []`, two tests fail.

## What this does NOT claim

- **Nothing measured how long a task takes.** The four-hop platform path and the
  140 KB index are counted, not timed. The argument that fewer reads cost fewer steps
  is a design argument with a file count behind it, not a benchmark.
- **Only the four domains that had extra levels were changed.** `docs/specs/` keeps
  `features/<feature>/spec.md` and `components/<component>/spec.md` because those
  directories are grouping, not routing — the domain index names every spec, and
  those 20 files are reached in the same two hops as before.
- **`.hub/` was edited by accident.** The relink pass walked `grep -r` output and
  touched two untracked scratch checkouts under `.hub/`, which git ignores. They hold
  a stale copy of an older layout; nothing in the repository depends on them and there
  is no source to restore them from. Recorded because "I changed files I did not mean
  to" is worth saying out loud even when the files do not matter.
