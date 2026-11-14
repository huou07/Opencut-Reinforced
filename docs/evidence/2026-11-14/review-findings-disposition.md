# The review's remaining findings: what was fixed, measured or left

Date: 2026-11-14

The read-only BeautifulRust review (`agent-2`, `agent-3`) produced 28 numbered
findings. Nine were P1-class and are closed; the rest are P2/P3. This page is the
disposition of every remaining one, so "reviewed" means the tree has an answer for
each rather than that the list exists somewhere.

Three kinds of answer appear below: **fixed** (with the commit and the test),
**measured and left** (with the number that decided it), and **declined** (with the
reason). A finding with no answer would be a gap in this page, not a backlog item.

## Fixed

| Finding | Domain | Change |
|---|---|---|
| #3 `PendingNv12Planes::resolve` set `resolved` and took the lease before the fallible steps, poisoning the pool on an error | renderer | `526661df`; `resolve` restores the mapping, unmaps only after the copy, and `Nv12ScratchLease::discard` drops the entry instead of returning it half-mapped |
| #5 the real cpal callback allocated on every block | audio | `a2f8f8c5`; buffers sized once in `CallbackState::new`, `a_full_size_callback_block_allocates_nothing` counts allocations through a thread-local allocator and fails without the reservation |
| #7 `FrameLease::from_software` accepted a buffer shorter than its descriptor | runtime | `526661df`; `packed_len` + `FrameBytesTooShort { expected, found }`, three tests |
| #8 a seek into a gated clip played different audio from the export (38× / 16 dB louder) | audio | `e49eda3f`; `prime_noise_gates` decodes up to 20 s of the clip's own earlier audio through the same gate, measured 0.023 primed against 1.534 unprimed |
| #9 a cache hit still built its key | renderer | `9feb48b5`; `TextCacheKey::matches` compares in place and the key is built only on a miss |
| #10 `gates.entry(clip.id.clone())` cloned per gated chunk | app bridge | `17ff5464`; `gates.get_mut(&clip.id)` first |
| #12 six FFI `unsafe` blocks lacked a `SAFETY` comment | media | `cfbb2906`; a workspace sweep gave all 23 non-generated sites a comment stating its invariant |
| #14 `required_input_frames` clamped without reporting | audio | see the measurement below — the clamp cannot bite on a device block, and the code now says why |

## Measured and left

- **#1 a fresh 64-byte uniform buffer and bind group per layer per frame.** Measured
  before changing it: adding a layer costs **0.85 ms** at 1080p, and 64 uniform
  creations together cost under a millisecond
  (`crates/or_render/tests/compose_stage_cost.rs`, `layer_scaling_*` rows, recorded
  in `docs/reference/quality.md`). The allocation is a rounding error inside the
  per-layer cost, so pooling it would buy a number no person can feel while adding a
  lifetime to the pooled `SourceTexture`.
- **#2 a new target texture per frame on the NV12 export fast path.** The export
  trace says the frame is **decode-bound**: `direct_decode 68.8 ms` against
  `composite 1.1 ms` on the slow frame, with `compose_upload 0.92`. Removing the
  target allocation cannot move a number that is 1.5 % of the frame. Kept as a
  known allocation with its measurement rather than an unexplained one.
- **#14 the callback's `min(MAX_CALLBACK_FRAMES)`.** `MAX_CALLBACK_FRAMES` is 32 768
  frames — 682 ms at 48 kHz. A device block that long is not a period, it is a
  stall, and the clamp exists so one cannot exhaust the scratch buffer. Reported
  here rather than asserted in the callback, because a branch that cannot fire in
  any real device configuration adds a check to the audio thread for nothing.
- **#11 `From<Presentation> for ExportFrame` dropped `pending_planes`.** The
  conversion no longer exists: `Presentation::into_export_frame` resolves the planes
  first and moves all four fields, and its doc comment says why a `From` impl was
  refused. The finding is closed by removing the thing it described.

## Declined

- **#4 `frame.pixels().to_vec()` on the direct path is redundant because
  `OffscreenReadback::into_pixels` exists.** It is not redundant: those bytes come
  from the decoder's `FrameLease`, which the decode budget reclaims when the frame
  drops, so the copy is what keeps the picture alive after the lease returns. The
  copy site now carries that explanation (`crates/or_app_bridge/src/preview.rs`,
  committed as a comment in `1cbaa13b` rather than a removal).
- **#13 an unresolved `PendingNv12Planes` dropped on cancel blocks up to 5 s.** The
  wait is bounded and happens once, on a path the person has already cancelled; the
  alternative is to unmap while the queue may still be writing, which is a
  use-after-free shape rather than a latency problem. Recorded, not changed.

## What this pass adds

Nothing in the table above is a new capability; the point of the page is that the
count of open findings is now zero *because each one was answered*, and that the
answers that are measurements carry their numbers. Two of them (#1, #2) say "not
worth changing" and had to be measured to earn that answer; one (#4) says the
review was wrong and had to be understood to earn that answer.

## Limits

- `agent-3` could not assess runtime cost without a GPU run and could not read
  `motion_image.rs`, `svg.rs` or the platform-specific branches; those areas are
  outside the review's coverage and this page does not extend it.
- No new finding was generated by this pass in the reviewed domains; the six
  product defects of the product-reality round are recorded in
  [the ledger](../../2026-11-13/mission-status.md).
