# Auditing a scene's whole animation

Date: 2026-11-19. Host: macOS (Apple M5). Revision: the motion-audit slice.

## The gap

Part A of the mission asks the motion audit to "detect problems across the WHOLE
animation, not just at a few representative timestamps". Only `or motion layout --at T`
existed, which answers one instant somebody typed. The overlap and clipping rules in
`scene_findings` were real, and nothing sampled the duration to find them.

## The verb

`or motion audit --file PATH [--samples N] [--json]`, default 24 samples.

It reuses the SAME per-time code as `layout`: the node payload and the findings moved into
`layout_nodes_at(scene, time)`, and both verbs call it. Two copies would drift, and the
sweep is the one anybody acts on — a per-time finding the sweep cannot reproduce is worse
than no finding at all.

Each finding is reported ONCE per `(node, kind)` with `first_seen_at`, because a title that
leaves the frame for a second would otherwise be one row per sample, and a list of forty
identical rows is a list nobody reads to the end.

## Two defects the first version had

**The last sample was outside the animation.** `[0, duration)` excludes the end — `or motion
evaluate --at DURATION` answers `MOTION_TIME_OUT_OF_RANGE` — and an `--all` flag made the
last sample land exactly there. The evaluator refused that instant, the ink lookup came back
empty, and EVERY text node was reported with a `draws_nothing` finding that was an artefact
of the sampler. Caught by running the verb on the demo fixture: `title draws_nothing first at
4/1s`.

**The sample grid was truncated to whole seconds.** The samples were built on the scene's own
denominator, which is 1 for a six-second scene, so a 24-sample sweep visited 0 s, 0.25 s →
truncated to 0 s, … — every sample collapsed onto whole seconds and the first reported onset
for a title that leaves the frame at 0.25 s was `1/1`. The grid now uses a thousand ticks per
duration unit, so the last sample of a 6 s scene is 5.750 s.

## Glyph coverage rides along

A character the bundled faces lack is silent: shaping substitutes `.notdef`, which paints
nothing. `motion validate` and the materialiser refuse such a scene, but by then the author
is looking at an output rather than a scene. The audit now reports it as an
`unrenderable_text` finding, naming the code points, and it asks the SAME
`crate::renderable::unrenderable_text` helper the other two verbs use — a second glyph
check would be a second answer to one question. The finding carries `first_seen_at` like a
swept one, because a character no face can draw is true of every instant.

## Proof

`crates/or_cli/tests/commands.rs::a_motion_audit_sweeps_the_animation_and_names_when_a_defect_starts`.
The fixture is clean at `0/1` — the lane asserts THAT FIRST, because a sweep that finds a
defect the first instant already had proves nothing about sweeping. **Proven red twice**:

- samples collapsed to the ends of the duration →
  `the sweep must find the title leaving the frame`
- dedupe removed → `left: 10 right: 1`, i.e. one row per sample.
- the glyph report suppressed → `a character no face can draw must be reported`.

Measured on the fixture (6 s, 1920x1080, one text node translating 0 → 1700 px):
`text_clipped_by_frame` and `text_in_subtitle_band` both first seen at `1/4 s`, while
`or motion layout --at 0/1` reports no findings at all.

## What this is not

- It samples; it does not solve. A defect that exists only between two samples is still
  missed, and `--samples` is the only control. Animation-aware BOUNDS (the union of a
  node's box over its keys, computed analytically) are not built.
- `first_seen_at` names the first SAMPLE, and each finding says so in its own field name.
- No camera safe area, no caption safe region beyond the existing bottom-tenth band, and no
  per-glyph clipping — the rules are the ones `scene_findings` already had.
- No GUI: `or motion audit` is a CLI surface, and nothing in the editor shows these findings.
