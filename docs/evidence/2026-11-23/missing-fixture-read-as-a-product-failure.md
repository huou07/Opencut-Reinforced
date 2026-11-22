# A scenario judged a machine that did not have what it named

*2026-11-23. Two of the 142 UI journeys had been failing at their third step —
`no control labelled /542 clips/ appeared` — and the cause was a fixture that stopped
existing four days earlier.*

## What happened

A sweep of `scripts/ui_scenarios/*.json` through `scripts/or_ui.py` left two failures:

| scenario | failure |
|---|---|
| `production-export` | `step 3 (wait_label) timeout: {'label_regex': '542 clips'}` within 60 000 ms |
| `canvas-export-transport` | `step 31 (tap) not_hittable: export-resolution-720` (a separate defect, fixed in `6e3277d0`) |

Both name host state that is not in the repository:
`production-export.json` declares `"fixtures": ["copy:/tmp/or-real-prod/real317.orproj"]`,
and `/tmp/or-real-prod/` is a scratch directory a **documented one-off run** created on
2026-11-15 — 46 rendered scenes, 124 narration cues, a music bed and `captions.srt`,
assembled into a 542-clip project by 354 `or` calls
(`docs/evidence/2026-11-15/production-workflow-end-to-end.md`). `/tmp` was cleaned, so
the file is gone, and the scenario failed 60 seconds later on a control whose content
it could not produce.

## Two mechanisms that knew and did not refuse

1. **`stage_fixtures` passed a missing fixture through.** Its own contract is to copy
   each declared fixture into the report directory before the app reads it, because
   macOS TCC may refuse the app the repository's own paths. A fixture that is not on
   disk printed ONE stderr line — `or_ui: fixture not found, passing through: …` —
   and handed the scenario the missing path. Every later step then failed on a
   consequence.

2. **`precondition` was printed and never checked.** The runner does:

   ```python
   precondition = payload.get("precondition")
   if precondition:
       print(f"== precondition: {precondition} ==")
   ```

   That is all. The comment above it says the sentence exists because "a scenario that
   needs host state reads as a product defect otherwise, which is what these three did
   when a sweep ran them on a host without it" — so the declaration was added for
   exactly this failure and then not enforced. The file already records the same
   lesson for `hosts`: "A declaration the runner ignores is worse than no declaration:
   it looks like coverage."

## The fix

`stage_fixtures` now raises `Blocked` for a declared fixture it cannot find:

```
BLOCKED: a declared fixture is missing: /tmp/or-real-prod/real317.orproj
  settle with: recreate it (see the evidence page that first produced it) or run this
  scenario on a host that has it; the app was never asked to open it
```

`Blocked` already had the right meaning — the host cannot produce an honest result —
and already renders as `RESULT: OR_UI=BLOCKED` with its own report, a verdict distinct
from `PASS` and from `FAIL`. The two scenarios' `precondition` sentences were also
rewritten to name where the tree comes from and to say the scenario is BLOCKED here
rather than failing on a control, so a person who reads the scenario alone learns the
same thing.

Result: `production-export` and `production-per-clip` now report
`RESULT: OR_UI=BLOCKED`, and 139 of the 142 scenarios are unaffected. A preflight
check over every scenario file found exactly these two declaring a fixture that does
not exist.

## Why this is worth a page

The sweep exists to answer "does the interface hold?" A scenario that cannot get its
input answers a different question — "is this machine configured?" — and answers it in
the vocabulary of a product defect. `production-export`'s failure line names 542
clips, which is the harvested project's content and appears nowhere in the product, so
the next person to read it has two wrong leads (the timeline's clip query and the
viewer's texture) before they think about `/tmp`.

Two verdicts that look alike are not: `FAIL` means the interface did not do what the
scenario claims, `BLOCKED` means nothing was asked of it. Keeping them apart is what
makes a sweep's failure list actionable.

## What this is not

- Not a repair of the fixture. The production tree is 700 MB of rendered scenes and
  narration audio that was never in the repository; recreating it is a run of
  `docs/evidence/2026-11-15/production-workflow-end-to-end.md`, not a fix.
- Not a claim that `production-export` passes. It has not been run against a real
  542-clip project at this revision — its 34 steps past the open are unverified.
- Not a change to `require_supported_host`, which already refuses by `hosts`; the
  `precondition` string is still prose a person reads, because turning arbitrary prose
  into a check is not possible and a schema for it would be a second scenario format.
  The check that IS possible — "the fixtures this scenario declares exist" — now fails
  the run instead of narrating it.
