# The effect library: finding a thing by what it does

Date: 2026-11-16
Scope: `crates/or_core/src/effect_catalog.rs` (new), `crates/or_render/src/lib.rs`,
`crates/or_cli/src/commands.rs`, `crates/or_app_bridge/src/api/effect_library.rs` (new),
`apps/or_app/lib/screens/effect_browser_panel.dart` (new),
`apps/or_app/lib/screens/editor_inspector_panel.dart`.

## What was wrong, in the product's own terms

OR had twelve effects and ten transitions and one way to reach them: a numbered
field for each effect in the inspector, in the order the enum declares them. That
is a list, not a library, and it has three consequences a person feels.

* **Nothing is discoverable.** Someone who wants a warmer picture has no way to
  learn that "Temperature" is the answer; the field exists only for a person who
  already knows the name.
* **Nothing shows what it does.** The names are honest and still insufficient:
  "Posterize" and "Vibrance" mean different things to different editors, and the
  only way to find out was to apply one, wait for a re-render, and look.
* **Applying is two decisions.** Fill a field, press Apply. The number to fill is
  a third decision, so a first try at an effect asked a person to guess a value
  before they could see whether they wanted the effect at all.

The mission names this directly (§5, §7): an effects library that is classified,
searchable and previewable, and an effect inspector that is not a row of numbers.

## What was built

**A catalogue in the engine, not in the UI** (`crates/or_core/src/effect_catalog.rs`).
Each entry carries an id, a label, a category (`transform`, `colour`, `detail`,
`stylize`), a target (`clip` or `transition`), one sentence of summary, the tags a
person would search for, and the value it applies at. It holds data and matching
policy only — no widget, no renderer, no process — so the CLI, the app and a test
can ask the same question and get the same answer.

`matches` is case-insensitive across the label, the summary, the category name and
every tag. That is the whole reason `warm` finds Temperature and `bokeh` finds the
Gaussian blur: a search that only matches labels is a filter wearing a search box.

**A swatch drawn by the renderer** (`or_render::effect_preview`). Every preview
goes through `process_visual_rgba_bypassed` — the same function an exported frame
takes — so a preview cannot promise something the export will not do. The
reference picture is generated: a hue sweep across the top half and a grid on mid
grey in the bottom half, so a colour effect, a detail effect and a spatial effect
each have something to act on.

**A CLI verb** so the assistant can browse the same catalogue the app shows:
`or effects list [--query] [--category] [--target] [--json]` and
`or effects preview --id ID --output PATH.png [--width N] [--height N]`.

**A browser panel in the inspector**
(`apps/or_app/lib/screens/effect_browser_panel.dart`): search with a 180 ms
debounce, category chips, entries grouped by category with their swatch, an empty
state that names the vocabulary to try, and a pick that applies immediately.

**One apply path.** A pick fills the numeric fields from the catalogue's own
default and then calls the same `_readSettings()` → `_apply()` path the Apply
button uses. A browser pick and a typed value therefore cannot diverge, and a
person can tune what the pick wrote in the fields below.

## The defect this round found in its own fixture

The first reference picture was fully saturated colour beside grey. `vibrance`
only acts on colours that are *not* already at full chroma, so its swatch was
**byte-identical to the reference** — a tile that looks like a button and does
nothing. The lane `every_catalog_entry_changes_its_own_preview` caught it before
the panel existed. Fix: mix each reference colour 45 % toward its own luma.

Same class as the bypass and Reset defects of 2026-11-15: a control that appears to
work and does not. The cheap way to find it is to assert that every entry *changes
something*, not that every entry renders.

## Proven able to fail

| Claim | How it was proven | What the failure said |
|---|---|---|
| Every effect the renderer draws is in the catalogue | deleting the posterize entry | `every_effect_the_renderer_draws_is_in_the_catalog` fails |
| Every transition the renderer draws is in the catalogue | deleting one transition | the same lane fails |
| Every entry changes the picture at its own default | the 45 % chroma fix above | `every_catalog_entry_changes_its_own_preview` |
| `warm` finds Temperature through a tag, not a label | making the test loader skip the tag match | `a search for "warm" must find the temperature entry` |
| A pick writes the catalogue default and persists it | the journey reading the saved file | `expected … effects.0.kind to be temperature but it is null` |

## The GUI journey

`scripts/ui_scenarios/effect-library.json` (27 steps, `hosts: [macos, linux,
windows]`): new project → import `long720_h264_aac.mp4` → insert → select the clip
→ scroll the inspector to the library → type `warm` → assert the Temperature entry
appears and Contrast does not → tap Temperature → assert no inspector error → save
→ **read the saved project**: `…settings.value.effects.0.kind == "temperature"`
and `…effects.0.value.amount_milli == 300`.

PASS on **macOS and Debian**, both at 1440×900 and both 27/27. The applied
screenshot reads `Effect library • Saved`; the library screenshot shows the
category chips and the grouped tiles with their swatches.

Two harness mistakes worth recording, because both would have hidden a real
failure:

* `{"op": "wait", "selector": {"key": …}}` waits for *text*, so it timed out on a
  widget that was present. The op is `wait_key`.
* `_jsonPointer` splits on dots and indexes a list with a numeric segment, so an
  array position is `.0.`, not `[0]`. The first version of the journey claimed the
  effect was missing when the file had it.

## Limits

* The Windows GUI journey has not run. Task Scheduler on that host stopped
  starting tasks (`Queued`, `Last Result: 0`), and running the harness over SSH
  would be session 0, which is the substitute the mission forbids. What *is*
  verified there: `cargo test --workspace` **1 072 passed / 0 failed / 33
  ignored** at `2ef57b7e`, so the catalogue, the CLI verb and the bridge compile
  and pass on Windows. The panel's Windows rendering is not verified.
* The catalogue has twelve effects and ten transitions because that is what the
  renderer draws. A real library over a small set is not evidence of a large one.
* No favourites, no recents and no saved presets yet: this is a browse-and-apply
  library, and those three remain open.
* Gate counts after this round: Rust **macOS 1 126 discovered / 1 093 passed**,
  **Debian 1 125 / 1 092**, **Windows 1 105 / 1 072**, all 33 ignored; Flutter
  **653 passed** on macOS and **648 + 5 skipped** on Debian.
