# The pulse loop, written from the browser

Date: 2026-12-14. Host: the Debian development host. Head: `68a4fe70` plus the
uncommitted loop work. Project: `/home/huou07/or-demo/demo.orproj` (5 s clip on
`V1`).

The animation card's eighth preset is a loop: Pulse loop repeats a 0.7 s scale
beat across the clip, splitting the clip into whole cycles so the last beat lands
on its end, and a clip too long for 64 keyframes drops to a coarser cycle instead
of exceeding the cap.

```
page: /  → select the 5 s clip → scroll the inspector to ANIMATION
node aria-label "Pulse loop" → activate it
POST /api/command 200 timeline.clip.update, revision 23 → 24
POST /api/save    {"project_revision":24,"status":"saved"}
demo.orproj       scale_x_milli: 15 keyframes
                  0/1 1000 ease_out · 357/1000 1120 · 714/1000 1000 · …
                  last 5/1 1000 linear
history.undo + save → revision 25, no animation on the clip
```

Five seconds at 0.7 s is seven whole beats, so the file holds 1 + 2×7 keyframes and
the last returns to 1000 on 5/1 exactly.

What the first version got wrong, and why it matters: it wrote each pulse's start
separately from the previous pulse's end, so pulses 2..7 had two keyframes on one
instant. The core's validator refuses unsorted duplicates and the page showed it
as `409 INVALID_ARGUMENTS` with the revision unchanged — a real refusal, not a
silent no-op. The builder now writes a pulse's return once and the next pulse
starts from it, and the unit lane pins the strictly-increasing timestamps.

Probe limits. On a 1920×1200 page the third preset row sits at the scroll
container's bottom edge (rect y ≈ 803), where a mouse press falls outside the
clipped viewport; the run above activated the node through the semantics tree
(DOM `click()` on the `flt-semantics` element), which is the same path a screen
reader takes. A mouse-driven probe should scroll in smaller steps until the chip
is fully inside the inspector, not save it from the first hit.
