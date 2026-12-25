---
name: or-ui-ux
description: Design, change or review an OR user-visible screen or interaction, including information architecture, layout, pointer and keyboard behavior, accessibility, visual consistency and interaction performance. Pair with ui-ux-pro-max (design_recommend / design_review / design_search) for the generic craft library; this skill owns the OR decision. Do NOT use for backend-only editing logic (or-edit-feature), media pipeline design (or-media-render), MotionScene data/rendering with no UI change (or-motionscene), or build mechanics (or-dev-loop).
---

# OR UI/UX

Two layers, one decision. `ui-ux-pro-max` retrieves generic design craft —
styles, palettes, typefaces, 141 UX rules, charts, GSAP, 22 stacks. This skill is
the OR contract that accepts, rejects or overrides what it returns. Answer no OR
visual question from the library alone, and do not restate a general UX checklist
here: ask the library, then decide.

## Querying the library

| You need | Call | What carries into OR |
|---|---|---|
| a new screen, panel or flow | `design_recommend(query, stack: "flutter")`, query at least two words | layout, density, form and state guidance |
| a verdict on a real interaction | `design_review(target, platform: "desktop")`, target names the screen, the interaction and the symptom | the ranked rules; `desktop` is scored as web |
| one gap: chart, icon, colour, ux rule, font | `design_search(query, domain)` | the category it names |

Reject on the way in: style presets and palettes (glassmorphism, gradients,
neon, brutalist), marketing or landing patterns, Phosphor/Heroicons as a new
dependency (the app draws Material `Icons.*` in `apps/or_app/lib`), a Google font
stack (the type scale is `ThemeData`), and web-only platform rules. The design
language forbids those outright; a library suggestion is not a review exception.

## Authorities

- `docs/design/design-language.md` — tokens, hard visual rules, shell, motion.
- `docs/design/README.md` — the design domain index, if you need another surface.
- `docs/design/ux-invariants.md` — behaviour that must not regress, and the
  evidence a UI change needs.
- `docs/features/workspace-ui.md` — where controls live and interaction parity.

## OR-specific rules

- Use the existing Focused Monochrome design and shell slots; integrate into an
  existing slot instead of inventing a region.
- Every pointer action needs a keyboard path; controls expose honest labels,
  roles, states and actions — do not add semantics wrappers to satisfy a test.
- Keep visible project state grounded in Rust query results; hover/ghost states
  are presentation only.
- Preserve the invariants' contrast, type-size and hit-target thresholds.
- The current runtime target is the real macOS app; check compact layouts only
  when the task changes them.
- A new interaction model is an architecture decision: write the information
  architecture down first (panels, zones, visibility, pointer, keyboard), then
  rebuild widgets against it.

## Craft baseline distilled from the library

These hold unless an OR authority above says otherwise; they are the useful
part of a generic review, already reconciled with OR's numbers.

- **Design every state.** Empty, loading (skeleton, not a spinner alone), error
  (names the consequence and the recovery), disabled (and why). Transient
  messages go through the shared snackbar.
- **Feedback is timed, not felt.** Press response within 80–150 ms, functional
  transitions ≤200 ms (design-language cap), reduced-motion honoured, and a
  press state never changes layout bounds.
- **Icons are vectors from one family.** No emoji as a structural icon; one size
  and stroke token set, with text labels still carrying the meaning.
- **Targets.** 44 px in compact and mobile layouts; desktop trim handles keep a
  24 px hit area while the painted bar stays thin.
- **Theme parity.** Light and dark are measured separately, focus is ≥3:1 and
  text ≥4.5:1 against background, raised and surface; no state is carried by
  colour alone.
- **Tokens over literals.** Semantic `--or-*` values, 4/8 px rhythm, borders
  instead of shadows; no per-screen hex.
- **Density is the editor's default, not the library's.** The desktop editor is
  dense by design; treat the density knob as a range hint.

## Review

Describe the journey and its state, then inspect the real interaction with
`scripts/or_ui.py` (`tree` plus `scripts/or_tree_outline.py` answers hierarchy,
labels, rects, states and keyboard reachability). Capture a screenshot only when
it answers a visual question. Assert semantics and canonical state at their own
layers. Report uncovered viewports and states as UNVERIFIED.

Name the library query you used, and when a library rule contradicts an OR
invariant, record the decision and its reason instead of silently picking one.

Update `docs/design/ux-invariants.md` when a lasting guard or acceptance rule
changes.
