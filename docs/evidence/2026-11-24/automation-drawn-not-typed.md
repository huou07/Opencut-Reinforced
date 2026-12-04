# The curve was drawn on the graph, and the file kept it

Date: 2026-11-24
Status: CONFIRMED, implemented and driven end to end by a real journey
Owner surface: `apps/or_app/lib/screens/automation_editor.dart`,
`apps/or_app/lib/screens/editor_inspector_panel.dart`,
`scripts/ui_scenarios/audio-automation.json`

## What was wrong

It was not the feature. It was the claim.

`docs/reference/capability-matrix.md` said, in two places, that automation had
no panel editor:

- row `Volume/pan automation curves` (line 105) ended *"No panel editor yet."*
- priorities row 4 (audio graph) ended *"The automation has no panel editor yet —
  the CLI and the file carry it."*

`apps/or_app/lib/screens/automation_editor.dart` had shipped in `b49b8727`
("feat(audio): draw gain and pan automation in the inspector"), is mounted at
`apps/or_app/lib/screens/editor_inspector_panel.dart:2947` as the last entry of
`_audioFieldWidgets()`, and has five widget lanes in
`apps/or_app/test/automation_editor_test.dart`. Both sentences were false.

A false row is not a cosmetic defect in this repository. The matrix is the page
that decides what the product may be described as doing, and its own rule is that
a row moves in the same commit that moves it. A reader who trusted line 105 would
have concluded the CLI was the only way in.

The second half of the problem is the reason this was not merely a one-line
correction. Every link of the path read correct on inspection — the editor's
`onChanged` writes `_gainCurve`, `_readAudioSettings` formats it into
`gainCurve`, `audioSettingsFromTexts` sets `updateGainCurve: true`, the bridge's
`audio_stages` parses it into `AudioSettings.gain_automation`, and
`crates/or_audio` samples it per frame. But nothing had ever **driven the
pointer** on that graph and then read the saved JSON. Reading the wiring and
believing it is exactly the class of mistake this repository has already recorded
once (`docs/evidence/2026-11-18/chorus.md`: CLI flags wired to the wrong accessor
stored nothing while the help advertised them). The claim deserved a real run,
not a better sentence.

## What the run does

`scripts/ui_scenarios/audio-automation.json` (35 steps) creates a project,
imports the 6 s fixture, inserts it, selects the clip, scrolls to
`automation-graph-gain`, presses twice on the graph, then applies, saves, and
reads the file back.

The two presses are chosen so the arithmetic is checkable by hand. The graph is
240 × 120 logical pixels over a clip whose `clipSeconds` is 6.0, and
`AutomationEditor._pointer` maps a local position as

```
seconds = dx / 240 * 6.0
value   = round(-96000 + (1 - dy / 120) * (24000 - -96000))
```

so

| press at (dx, dy) | seconds | dB |
|---|---|---|
| (30, 24) | 0.75 | 0 |
| (210, 30) | 5.25 | −6000 |

The scenario asserts `2 pts` on `automation-count-gain` before it applies —
proving both presses landed, rather than trusting a later save to reveal it — and
then asserts seven `expect_file_json` addresses against the `.orproj` the app
wrote:

```
project.timeline.tracks.0.clips.0.settings.value.audio.gain_automation.keyframes.0.value               = 0
project.timeline.tracks.0.clips.0.settings.value.audio.gain_automation.keyframes.0.at.numerator        = 3
project.timeline.tracks.0.clips.0.settings.value.audio.gain_automation.keyframes.0.at.denominator      = 4
project.timeline.tracks.0.clips.0.settings.value.audio.gain_automation.keyframes.1.value               = -6000
project.timeline.tracks.0.clips.0.settings.value.audio.gain_automation.keyframes.1.at.numerator        = 21
project.timeline.tracks.0.clips.0.settings.value.audio.gain_automation.keyframes.1.at.denominator      = 4
project.timeline.tracks.0.clips.0.settings.value.audio.pan_automation                                  absent
```

The rational forms are asserted as numerator and denominator because
`RationalTime` serialises normalised by gcd: 0.75 s is `3/4` and 5.25 s is `21/4`.
A test that compared the printed seconds would be comparing a formatting decision.

The last row is the one that would catch a real bug and is easy to leave out: the
pan graph sits directly below the gain graph, and a panel that wrote every field
it displayed would have written an empty `pan_automation` (or worse, the gain
points into it). `absent` asserts the pan key is not in the file at all, which is
what `#[serde(skip_serializing_if = "Option::is_none")]` promises and what makes
an untouched graph invisible rather than a claim of flat.

## Measured

Debian 13 (i5-13500T, UHD 770, Xvfb + Mesa software GL), `python3 scripts/or_ui.py
--target linux run scripts/ui_scenarios/audio-automation.json`:

```
RESULT: OR_UI=PASS
step 14 scroll_until ok 11665.6 ms   (reaching the graph below EQ/compressor/Echo)
step 16 drag         ok   766.1 ms
step 18 drag         ok   732.8 ms
step 20 wait_label   ok     1.2 ms   {"label_regex":"2 pts"}
step 22 tap          ok  1710.5 ms   inspector-visual-apply
step 26 wait_label   ok     0.5 ms   {"label_regex":"Saved"}
steps 28-34 expect_file_json  ok    (seven addresses, no failures)
```

The saved file, read back independently of the harness:

```json
"gain_automation": { "keyframes": [
  { "at": { "numerator": 3,  "denominator": 4 }, "value": 0,     "easing": "linear" },
  { "at": { "numerator": 21, "denominator": 4 }, "value": -6000, "easing": "linear" }
] }
"pan_automation": null
```

`easing: "linear"` is what a press writes: the editor seeds a new handle with the
default easing, and there is no reason for a two-point curve to say otherwise.
The decimals are the point — a press at x = 30 of 240 over 6 seconds is 0.75 s
exactly, and the file says `3/4`, not `0.750`.

The same scenario, same commit, on the other two hosts:

```
macOS 27.2, MacBook Air M5 (Metal), report apps/or_app/build/ui-harness/report.json
RESULT: OR_UI=PASS   (step 25 key 972.8 ms, 26 "Saved" 0.9 ms, 28-34 all ok)

Windows 11 26300, Core 5 120U (Intel Graphics), report C:\Users\hp\ui-ev-automation\report.json
RESULT: OR_UI=PASS   (step 16 drag 717.6 ms, 18 drag 765.2 ms, 20 "2 pts" 4.0 ms,
                      22 apply 1652.4 ms, 26 "Saved" 1.0 ms, 28-34 all ok)
```

The pointer-to-file round trip is therefore the same on all three systems, including
the rationals: each run asserts `3/4 → 0` and `21/4 → -6000` against the file it saved.

## Scope of the claim

This makes the row VERIFIED_BEHAVIORAL on Debian, macOS and Windows. What is NOT
built, and is said so in the row rather than implied: automation is **clip-scope
only** — there is no track automation, no master automation, and no curve on a bus.
The graph also edits gain and pan only, which is what `AudioSettings` carries.

## The transferable part

When a documentation row says a user cannot reach something, the cheapest way to
be wrong is to add the surface and forget the sentence, and the second cheapest is
to fix the sentence after reading the wiring. Both were available here. The run is
what made the difference: it took a pointer, a save and a JSON pointer to turn "the
code looks right" into "the file has `3/4 → 0` and `21/4 → −6000` in it".

It also cost almost nothing. Writing the scenario took less time than reading the
path did, and it now fails loudly if anyone ever breaks the round trip — including
in a way no unit test of the editor could see, because the editor's own lanes test
the widget, not the file.
