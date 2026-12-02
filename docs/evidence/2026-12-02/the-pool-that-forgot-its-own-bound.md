# The pool that forgot its own bound

**Date:** 2026-12-02
**Defect:** `Nv12ScratchPool::give_back` kept every entry it was handed when the size matched, while
the pool that exists for the same reason — `RgbaReadbackPool`, four hundred lines above — caps at
`CompositorPool::MAX_TARGETS`.

Found while investigating a memory curve that turned out NOT to be a leak (see
`a-water-mark-that-looked-like-a-leak.md`). The curve was Lavapipe's; this asymmetry was real.

## Why it is a defect even though nothing triggered it

The two pools hold staging memory for a queued GPU copy, one per readback layout, and both clear
themselves when the picture SIZE changes. Only the RGBA one refuses to keep more than
`MAX_TARGETS` entries, because only one readback of each layout is in flight at a time — today.

**Nothing holds two pending planes of one size**, so the unbounded branch was UNREACHED, not safe.
That distinction is the whole point: the RGBA pool's bound is a statement about concurrent demand,
and the NV12 pool made the same assumption by OMISSION. A caller that ever drained two frames
before resolving either — a pipeline that wanted two frames in flight, which is exactly the
optimisation `PendingNv12Planes` exists to enable — would grow this pool by 3 MB per 1080p frame
with nothing to stop it.

## Fixed

The rule is now a named function rather than an inline comparison, because proving it should not
need a GPU:

    const fn holds_another(held: usize) -> bool {
        held < CompositorPool::MAX_TARGETS
    }

    fn give_back(&self, entry: Nv12Scratch) {
        ... clear on a size change ...
        if holds_another(entries.len()) { entries.push(entry); }
    }

## Two lanes, and why there are two

1. `a_scratch_pool_keeps_no_more_entries_than_its_rgba_sibling` — the RULE: empty keeps, the last
   slot is available, a full pool drops, over-full drops. Needs no device.
2. `every_scratch_pool_asks_the_rule_before_it_keeps_an_entry` — the CALL SITE: reads this crate's
   own source, finds both pools' `give_back` bodies, and requires an entry limit in each.

**The second lane exists because the first one lied.** I deleted the guard from `give_back` and every
lane in the file stayed green: the pure function was still correct, and nothing checked that anybody
called it. That is the same shape recorded twice already this session — *a green sabotage is a
statement about the lane, not the code* — and the fix is the same one the CLI lanes use: read the
source, because the property is about the file.

The call-site lane then failed for a WRONG reason on its first run: the NV12 pool spells the bound
`holds_another(entries.len())` and the lane demanded the literal `MAX_TARGETS`. A lane that insists on
one spelling fails a correct pool. It now accepts either, with the reason in the code.

**Proven red** by deleting the guard and CONFIRMING the edit landed first (`grep -c` returned 0):

    Nv12ScratchPool::give_back must bound the entries it keeps, or a caller holding several pending
    planes of one size grows it without limit

## What this does NOT claim

- That any caller currently leaks. None does; this closes a door nobody walked through.
- That `MAX_TARGETS` is the right number for this pool. It is the RGBA pool's number, borrowed
  because the two pools have the same concurrency story — if that changes, both numbers move
  together and the lane keeps them equal.
- That the memory curve I was investigating is explained by this. It is not: that curve is a
  software-rasteriser high-water mark, measured in the page next door.
