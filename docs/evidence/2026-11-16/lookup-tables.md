# Lookup tables the project owns

Revision: delivered on top of `f1f4c8c7`, 2026-11-16.

## What was missing

Twelve effects and ten transitions were reachable, curves were shaped, and yet a
grade a person already owns — a `.cube` from a camera profile, a look they built
elsewhere — could not be applied at all. The only routes were to approximate it
with exposure and temperature sliders, which is not the same operation, or to
grade the footage in another application before importing it, which is exactly
the "stitch external tools to cover OR's basic gaps" the mission forbids.

## The decision that shapes the storage

A table lives **beside** the project, in `<project>.or-luts/`, and a clip stores
only its name and strength.

- A 65-point cube is about 3.4 MB of text. Inside the project file it would be
  rewritten on every save, every autosave, every undo checkpoint — for a grade
  that changes twice.
- A `.cube` is a format other tools read. In a folder, a person can drop one in,
  open it in a colour tool, or replace it while the project stays as it is.
- The cost is honest: a project that moves without its folder is a project whose
  grade is missing. That is why a name the folder does not hold is **refused
  where it is written** (CLI and bridge both), rather than stored and rendered
  ungraded — a silent ungraded frame is worse than a refusal that says where to
  put the file.

## The four decisions inside the arithmetic

Each is a spec rule now (R3k):

1. **Domain 0..1 only.** An HDR domain is a different operation, not a table this
   build can honour, so it is refused with its own message instead of being
   reinterpreted as an SDR table.
2. **A file that declares both a 1D and a 3D size is ambiguous.** The parser
   refuses it (`AmbiguousKind`) instead of preferring one, because guessing would
   apply a table the person did not write.
3. **A 3D cube is sampled trilinearly** (red fastest, then green, then blue), so a
   17-point cube is not visibly terraced and a 2-point cube still lands on its
   corners exactly.
4. **Order: effects → curves → table → transitions.** Proven, not asserted: the
   inversion table does not commute with exposure. Exposure-then-invert reads 55,
   invert-then-exposure reads 255, a 200-level difference.

## The defect class, fourth instance

`clip_covers_output` and `rgba_frame_needs_processing` are the two shortcuts that
skip the visual processor. A live table had to be refused by both — the fourth
time this shape has appeared (mask, chroma key, curves, now table). The test
`a_looked_up_layer_never_takes_the_direct_path` pins it and was **proven red** by
deleting both clauses:

```
a looked-up clip would skip the processor and draw the source
```

## Measured end to end

A 32×32 project whose clip is a flat `#808080` image, graded with a 3-point warm
ramp (`0→0`, `128→140`, `255→255` on red), exported as FFV1+PCM mkv:

| state | centre pixel |
|---|---|
| no table | `808080` |
| table at 100% | **`8d8080`** (expected `8c8080`: the table's own value, 140) |

The export grew from 196 905 to 197 172 bytes, i.e. one picture changed rather
than the container.

The first attempt measured `808080` unchanged and the CLI was the culprit, not
the renderer: `--lut-amount` takes a **percentage** because that is what a person
says, and it was being stored as basis points unconverted, so `100` meant 1%.
Fixed with `percent.saturating_mul(100)`; the project now reads
`{"amount_basis_points": 10000, "name": "warm"}`.

## What a person can do now

- `or lut list|import|remove --project P [--file F] [--name N]` manages the
  folder; `timeline set-clip-visual --lut NAME|none --lut-amount PERCENT`
  applies it.
- The inspector's **LOOKUP TABLE** section lists the folder's tables by name
  (`inspector-visual-lut`), and shows a strength slider
  (`inspector-visual-lut-strength`) only when a table is named.
- Reset clears the table along with every effect and curve
  (`updateLut: true` in `ProjectTimelineVisualSettings.identity`), because a
  Reset that leaves the grade is the same defect Reset already had once.

## Three-host result

| Host | `cargo test --workspace` | `flutter test` | `lut-look.json` |
|---|---|---|---|
| macOS (M5) | 1 157 passed / 0 failed / 33 ignored | 653 passed | **PASS** 23/23 |
| Debian (i5-13500T) | 1 156 / 0 / 33 | 648 passed + 5 skipped | **PASS** 23/23 |
| Windows (Core 5 120U) | 1 136 / 0 / 33 | 647 passed + 6 skipped | **not run** — see Limits |

`check-repo.sh` PASS (1 218 tracked files), `cargo fmt --all -- --check` clean,
`cargo clippy -p or_core -p or_render -p or_cli -p or_app_bridge -p or_ipc
--all-targets -- -D warnings` clean on all three.

## Journey

`scripts/ui_scenarios/lut-look.json` (23 steps, `hosts: [macos, linux, windows]`):
new project → import a clip → select it → scroll to the picker → choose
`warm-film` → Apply → save → read the project file back.

- **PASS** on macOS: `21 expect_file_json ok {"lut.name": "warm-film"}`,
  `22 expect_file_json ok {"lut.amount_basis_points": 10000}`.
- **Proven able to fail**: stashing the bridge's write path
  (`git stash push -- crates/or_app_bridge/src/api/project_clip_settings.rs`)
  gives `step 21 (expect_file_json) wrong_value: None - expected
  project.timeline.tracks.0.clips.0.settings.value.lut.name to be warm-film but
  it is null`.
- The harness gained a `lut:<path>` fixture prefix that copies the `.cube` into
  `.scenario.or-luts/` beside the staged project, because a table that is not in
  that folder is refused on purpose and a journey that put it anywhere else
  would be testing a path the product does not support.

## Limits

- Only `.cube` is read. Other table formats (`.3dl`, `.look`, ICC) are a
  different parser each and none is named in the mission brief.
- The folder is not yet synchronised or packed when a project is moved; the
  missing-table refusal names the folder so a person can act on it.
- Reading a table happens once per program build, not per frame, so the cost is
  paid on the first frame after an edit rather than during playback.
- The journey ran on macOS and Debian only. Windows Task Scheduler has not
  started a task on that host since the 2026-11-15 block (`Status: Queued`,
  `Last result: 0`, no log), and running the harness over SSH would be session 0,
  which the mission forbids substituting for the desktop. The Rust lane, the CLI
  round trip and the Flutter suite are all verified there; what is unverified is
  that the picker renders and accepts a tap in a real Windows desktop session.
