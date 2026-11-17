# Two controls that only existed in the CLI now have a journey

Date: 2026-11-17
Revision: `05f320ea` + this round

## Why these two

The echo round and the master-bus round each ended with the same sentence in their
own evidence page: *the control is reachable and was exercised by hand, but no
journey drives it*. That is a gap in evidence, not a claim of parity — the mission
says a capability is not usable until a person can reach it without the CLI, and
"was exercised by hand" is not something a later reader can re-run.

Both journeys were written to be **provable failures** rather than narratives: each
was run once against a deliberately broken build, and the exact step that should
have failed is recorded below.

## `scripts/ui_scenarios/echo-clip.json` — 30 steps

New project → import `long720_h264_aac.mp4` → insert → select the clip →
`scroll_until inspector-echo-toggle` → tap it on → set `inspector-echo_delay_ms` to
180 and `inspector-echo_mix` to 45 → Apply → ⌘S → two `expect_file_json`
assertions:

| path in the saved project | expected |
|---|---|
| `project.timeline.tracks.0.clips.0.settings.value.audio.echo.delay_milliseconds` | `180` |
| `project.timeline.tracks.0.clips.0.settings.value.audio.echo.mix_hundredths` | `4500` |

The paths say `settings.value.…` rather than `settings.visual.…` because clip
settings are a tagged union: a path written against a guessed shape reports `to be X
but it is null` while the project is correct, which is exactly the mistake the
track-effects journey made a round earlier.

**Proven able to fail:** writing `echo: null` in
`apps/or_app/lib/screens/inspector_audio_validation.dart` — the panel still shows
the switch On and the fields still hold 180 and 45, and the journey fails at step
28 with `expected …echo.delay_milliseconds to be 180 but it is null`. That is the
defect a UI-only assertion hides.

## `scripts/ui_scenarios/master-bus.json` — 22 steps

New project → import → insert → `editor-tool-levels` → `expect
meter-master-controls` → tap `meter-master-ceiling--3000` → ⌘S → one assertion:
`project.timeline.master.ceiling_millidecibels == -3000`.

**Proven able to fail:** making the ceiling chip's callback `() {}` gives
`expected …master.ceiling_millidecibels to be -3000 but it is null`.

## Three of my own assumptions were wrong, and each was corrected

1. **"The master controls appear once a frame has played."** They appear as soon as
   a session exists, so an `expect_absent` first was asserting a rule the product
   does not have. It is `expect` now — the control is reachable before playback,
   which is right: a person sets a ceiling *before* they hit a level.
2. **"The file records the master gain."** It does not: unity is omitted by design
   (`skip_serializing_if = "master_bus_is_unity"`), so asserting `gain == 0` asserts
   the absence of a key and fails while the master is exactly as intended. The
   assertion was dropped rather than the design changed.
3. **"Breaking the slider callback proves the journey covers the slider."** It does
   not — the journey presses a **chip**. The first negative control therefore
   passed on a broken build, which is the most useful result available: it means the
   journey covers the chip path only, and that is now stated instead of assumed.
   The chip path was then broken and the journey failed as recorded above.

## Three-host result

| host | `echo-clip` | `master-bus` | how it ran |
|---|---|---|---|
| macOS M5 | **PASS** 30/30 | **PASS** 22/22 | `python3 scripts/or_ui.py --target macos` |
| Debian i5-13500T | **PASS** | **PASS** | headless Weston on the real GPU, `--target linux` |
| Windows Core 5 120U | **PASS** | **PASS** | `schtasks /run /tn OrEchoMaster` in the interactive desktop session |

**The Windows run failed twice before it passed, and neither failure was the app.**
The first was an MSBuild `INSTALL.vcxproj` error before any scenario step: a stale
`or_app.exe` (pid 26556, started 12:03 AM) still held the install target, and a
`%TEMP%\frb_native_assets_*` directory was left over. Killing the process and
clearing the directory fixed the build. The second failure reached step 10 and threw
`Exception: No Impeller context is available` — because it had been launched over
SSH, which is session 0. Re-running the same script through `schtasks` in the real
desktop session passed both journeys. **A GUI claim is only a claim about the
session it ran in**, and this is the second round where the same trap cost two
attempts.

## Limits

- Neither journey covers the **audible** result: `echo-clip` proves the stage
  reached the project, and the audio measurement in `docs/evidence/2026-11-17/echo.md`
  proves the stage changes the exported samples. They are separate claims and
  neither substitutes for the other.
- `master-bus` covers the ceiling chips, not the gain slider or the drag gesture.
- The echo journey runs on a **video** track's clip. The inspector path is the same
  for an audio track, but that is an inference from reading the widget, not
  something this journey ran.
