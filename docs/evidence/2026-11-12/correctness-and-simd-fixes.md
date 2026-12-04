# 2026-11-12 — correctness fixes beside the SIMD build change

Last reviewed: 2026-11-12

Scope: the defects this session found by audit, the evidence that each one was
real, the fix and the regression test that now holds it. Performance work that
came from the same session lives in
[2026-11-12-simd-build.md](../../reference/performance/2026-11-12-simd-build.md);
this page is the correctness half.

## The shipped FFmpeg prefix had no SIMD

Already recorded in the campaign page. One line here because it is the reason
several measurements below were retaken: FFmpeg `configure:8193` turns
`--disable-asm` into `arch=c`, so the packaged prefix had no NEON, no SSE and no
AVX — `config.h` read `ARCH_AARCH64 0`, `HAVE_NEON 0` on macOS and `ARCH_X86_64 0`
on Debian. The flag is gone from every recipe and
`scripts/verify_ffmpeg_helpers.py` now rejects it, so a prefix that carries it
cannot be shipped or short-circuited as valid.

## An external-tools test asserted behaviour the product had outgrown

`crates/or_app_bridge/src/api/external_tools.rs` held
`a_job_that_needs_a_file_says_which_file`, which asserted
`ffmpeg.job_input_label.is_none()` with the message "a job that needs nothing must
not ask for a file". Commit `1954af08` gave FFmpeg a compress job that does need a
source video (`input: Some(JobInput { label: "Video", extensions: &["mp4", "mov",
"m4v", "mkv", "webm"] })` at `crates/or_core/src/external_tools.rs:405-412`), so
the assertion was stale, not the product: `docs/specs/features/external-tools/spec.md`
R8 requires `input` to state what the dialog asks for and which extensions.

Renamed to `a_job_says_which_file_it_needs_and_a_jobless_tool_says_nothing`. It now
pins the whole shape: Lottie asks for "Lottie animation" over `["json"]`, FFmpeg
asks for "Video" and its extensions contain `mp4`, and the jobless `node` tool has
neither a job label nor an input label. This was the one pre-existing failure in
`cargo test -p or_app_bridge`; the workspace is green now.

## A refused subtitle file said "could not be parsed" instead of naming the format

`CaptionImportError::UnsupportedFormat` → `CAPTION_FORMAT_UNSUPPORTED` was declared
in `crates/or_core/src/subtitle_io.rs` and never constructed anywhere in the
repository. `parse_caption_file` collapsed every parse failure into
`InvalidFile`, so an ASS/SSA, TTML/iTT/DFXP, SBV, LRC, SAMI, MPL2, MicroDVD,
SubViewer, SCC or EBU STL file — all of them well-formed subtitles a person might
drag in — were reported as corrupt.

Root cause is in the dependency, not in OR's own code: `subtitler` is built with
only the `srt` and `vtt` features (`crates/or_core/Cargo.toml:13`), its
`parse_bytes` calls `detect_format(data).ok_or(ParseError::UnknownFormat)`, and
`detect_format` only probes the compiled-in formats. A format the build does not
support is therefore indistinguishable from junk at the parser's boundary.

Fix: `import_error_for` maps `ParseError::UnknownFormat` through a bounded sniff
(`looks_like_foreign_subtitle_format`, at most 256 KiB and 400 lines, over
`subtitler::encoding::try_decode_for_detection`) that recognises a known family's
signature and returns `UnsupportedFormat`; anything else stays `InvalidFile`. The
sniff runs only after the parser has already failed, so it cannot take a file the
engine can read.

The second half was in the app. `rust_project_gateway.dart`'s
`previewTimelineCaptions` was the one throwing method in that file that did not
translate `rust.ProjectBridgeError` into `ProjectGatewayException`, and
`app_shell.dart::_importTimelineCaptions` ended in `catch (_)` with a fixed
sentence, so even a correct code arrived as "The selected caption file could not
be imported." Both are fixed; the shell now shows the engine's own sentence.

Evidence that the tests hold the behaviour: `reports_a_recognised_but_unsupported_subtitle_format`
fails with `Err(InvalidFile)` when the sniff is stubbed out, and
`a refused caption file says why it was refused` fails at
`apps/or_app/test/widget_test.dart:2638` when the shell arm is reverted. Flutter
suite 638 tests pass (one more than before), `flutter analyze` clean.

## The streaming export re-opened every noise-gate tail

`docs/specs/features/effects-audio/spec.md` R15 requires the streaming mixer to
keep gate state across blocks "so a hiss tail is not re-opened per block", and
`docs/specs/components/audio-mixer/spec.md` requires one gate per clip that keeps
state across render blocks. The preview path honoured it — `produce_audio` hoists
its `HashMap<String, NoiseGate>` outside the playback loop. The export path did
not: `write_export_audio_until` declared the map as its first statement, and the
writer calls that function once per video frame, so every 250 ms
(`AUDIO_BUFFER_FRAMES = 12_000`) block started each clip's gate from
`NoiseGate::default()`.

The audible effect is mechanical: an unstarted gate sets `gain = 1.0` and learns
`peak` from its block's own first envelope value, so a hiss tail arrives at
`ratio ≈ 1` → `openness = 1` → `target = 1.0` and is passed through untouched. The
first 250 ms after any block boundary was therefore ungated.

This only affects the streaming path, which the export takes when the estimated
audio cache would exceed `MAX_EXPORT_AUDIO_CACHE_BYTES` (1 GiB) — a long timeline,
not a small project. The cached path gates once over the whole clip before
splitting it into chunks, which is why the defect did not show in ordinary exports.

Fix: the map is hoisted to `export_program`, next to `audio_cursor` and mirroring
`produce_audio`, and `write_export_audio_until` takes `&mut HashMap<String,
NoiseGate>` plus a frame sink. The sink is not cosmetic — it is what lets the
regression test drive the real streaming mixer without an encoder.

Measured on the real mixer with a real decoded WAV (1 s: a 0.8-amplitude sine for
the first 9 600 frames, then ±0.004 hiss; 18 dB reduction; 30 mixer calls of 1 600
frames each):

| Run | Tail energy | Meaning |
|---|---|---|
| one map across all calls (fixed) | 0.0172 | gate holds the tail down |
| a fresh map per call (pre-fix shape) | 1.1507 | gate re-opens at unity |

Open energy for that tail is 1.152, so the pre-fix run passes the tail through at
essentially full level — the test's failure message is "the export re-opened the
hiss tail: 1.1507347226142883 against 1.152 open". The 67× difference is the
evidence that the map's lifetime is what carries the behaviour.

The negative control is a real one this time: my first attempt cleared the
caller's map inside the function, which broke both runs and produced two identical
numbers — a control that cannot distinguish the two shapes proves nothing. The
control that counts declares a function-local map, exactly the pre-fix shape.

Specs updated: R15 gained the "the gate map belongs to the export, not to a block"
sentence and AC11; `docs/specs/components/audio-mixer/spec.md` gained R11, the
matching invariant and AC9. Both name the same test.

## What this page does not establish

- No Windows run: the host answered ping at 3.4-14.5 ms all session but had SSH
  and RDP closed, so every Windows number and every Windows-only path is BLOCKED,
  not passed.
- No Debian real-device audio: that host has no output device, so the gate fix is
  verified through the mixer and the export path, not through speakers.
- The caption sniff recognises families by signature. A malformed file that
  happens to carry one of those signatures is reported as unsupported rather than
  invalid; that is the intended trade, since the parser has already refused it.

## The third host, finally measured

The Windows host (Core 5 120U) came back online late in the session and was
measured at the same revision as the other two. Everything ran in the interactive
desktop session through `schtasks /IT`, because a session-0 process is demoted by
Power Throttling — the same encode row read 41.2 fps over SSH against 60.3 fps in
the desktop session.

Gates on that host at `366fbe6a`: `cargo fmt --check`, `cargo clippy --workspace
--all-targets -D warnings`, `cargo test -p or_media -p or_core -p or_tools -p
or_cli`, `flutter analyze`, `flutter test` (633 passed, 5 host-skipped) all green.
Its working tree carried an uncommitted copy of the packed-prep encoder work that
is already committed upstream; it was stashed so the host could be brought to the
same revision, not discarded.

Encode-only, five interleaved rounds, prefix identity confirmed through
`Get-Process.Modules` rather than PATH order: WebM 30.6 → 57.4 fps median
(**1.88x**), MP4 and FFV1 unchanged within noise. Whole project: MP4 33.8/33.3 →
86.9/72.5 fps (**2.2–2.6x**), WebM 24.6 → 31.2 (**1.27x**), FFV1 41.6 → 42.5.

Two things this does not settle, recorded rather than smoothed over:

- The Windows SIMD prefix is an ad-hoc MSVC build with extra FFmpeg components,
  so it is not a flag-only control. The mechanism signature (only the scaler rows
  move) rules that out as an explanation, but a clean flag-only pair is still
  UNVERIFIED — a rebuild through `scripts/build_windows_ffmpeg.sh` failed its
  `opus` pkg-config link probe under MSYS2 and was not pursued further.
- The 2026-11-07 `0xC0000005` abort did not reproduce: all three whole-project
  profiles and 30 encode rows ran on an asm-enabled prefix without a crash.

## An animated clip skipped its own keyframes on the direct path

`clip_covers_output` decides whether a video clip can bypass the compositor and
have its decoded frame handed straight to the viewer or the encoder. It checked
the clip's static `transform`, `crop`, `opacity`, `effects` and transitions — but
not `animation`. A clip whose static values are the identity therefore qualified
even when its keyframes move it, and both preview and export showed the
untransformed source frame.

The failure is silent and shape-dependent, which is why it survived: a slide, zoom
or fade animation on a full-canvas clip has identity static values by
construction, so the exact case the feature exists for is the case that lost its
animation. A project that never loads such a clip shows nothing; `13.orproj` has
288 clips and 0 animated ones, so no benchmark row would ever have caught it.

Fixed by adding `clip.animation.is_empty()` to the predicate, with a regression
test that animates a clip whose static values are identity and asserts the direct
path refuses it. Negative control: with the guard removed the test fails with
`an animated clip must not take the untransformed direct path`; with it the test
passes. The export spec's R15 gained the general rule — a compositor-bypassing
shortcut must prove it leaves the picture unchanged, and an animated clip is never
eligible — plus the test-mapping row.

## The same shape twice more: a shortcut that ignored keyframes

The first bug is above. Looking for its class — a fast path that decides from a
clip's *static* settings — found a second instance in the same release.

`text_scissor` clips a title layer's blend to the rectangle its glyphs occupy, so a
mostly-transparent text canvas does not cost a full-canvas blend. It required an
untouched rasterisation, identity transform and no crop. It did not consider
`animation`, so a title that slides, zooms or spins kept the scissor taken from its
**rest pose** and the glyphs were cut off the moment they moved outside it. A
slide-in title is the canonical case: identity static transform, keyframes doing
all the work.

The fix distinguishes the two kinds of keyframe instead of banning animation
outright. `moves_geometry` returns true for x, y, scale and rotation tracks and
false when only opacity is keyframed, because a fade does not move ink and keeps
the cheaper scissored path. The regression test asserts both halves: a
translate-keyframed title is not scissored, an opacity-keyframed one still is.
Negative control: removing the guard makes the test fail with
`left: Some((10, 20, 100, 40)) right: None`.

Both bugs share a root cause worth naming: eligibility for a picture-changing
shortcut was expressed as a list of the settings someone remembered, not as "is
the picture the same". The export spec's R15 is written the second way now.

### End-to-end proof that the picture changes

A unit test proves the predicate returns false; it does not prove the exported
pixels differ. That check was run on a real artifact.

A one-clip project was built with the product's own CLI (`project create`,
`media add`, `timeline add-track`, `insert-clip`, `add-keyframe --channel x`,
`set-frame-rate`), an `x` keyframe moving the clip 200 milli-canvas units over
1 s, then a single FFV1 frame was exported 24 frames in:

| Build | Content x-range in the decoded frame |
|---|---|
| with the guard | 312–1912 (shifted, the keyframe applied) |
| guard removed (control) | 0–1912 (unshifted, same as the un-animated project) |

Same project, same revision, same one-frame export, one predicate changed. So the
bug was visible in exported pixels, not only in a predicate's return value.

## Three gates that only passed on the machine they were written on

Bringing the Windows host to the same revision and running the full gate set
there exposed three defects in the gates themselves. All three passed on macOS
and failed, or silently differed, on Windows — which is the failure mode a gate
exists to prevent.

**1. The link checker's exemptions were dead on Windows.**
`check_doc_links.py` decides a document's exemption from a prefix of its path and
built that prefix with `str(Path)`. `git ls-files` prints POSIX paths, but `Path`
re-spells them with the host separator, so every `startswith("docs/archive/")`
test stopped matching: the archive exemption and the skill-root exemption both
became dead code. The same tree reported **91 broken links instead of none**.
Fixed with `repo_relative()`, which normalises to forward slashes before any
prefix test. It survived review because under MSYS bash the gate runs the MSYS
Python, where `Path` uses POSIX separators and the rules still match — the gate
passed in one shell and failed in another on the same host.

**2. The routing total depended on local artifacts.**
The satellite walk used `rglob` over the whole directory, so it counted files Git
ignores. The assistant workspace ignores `videos/` and `work/` because they hold a
developer's productions, so the same commit reported **174 reachable documents
here and 170 on the Windows host** — a passing gate with two totals, which is what
a reader takes as the tree's health. The walk now filters by `git ls-files` and
falls back to counting everything when the root is not a work tree, so the
fixture trees the tests build still work.

**3. A UTF-8 assumption that only held off Windows.**
The satellite index uses the bullet form, whose name and purpose are separated by
an em dash. Python reads text with the host default encoding, which on Windows is
cp1252: the em dash became mojibake, `BULLET_NAME` never matched, and **a routed
satellite page silently parsed as an empty one** — 12 routing pages here against
11 there, both runs printing PASS. Both reads now name UTF-8 explicitly, and
`probe_media_matrix.py` (which read a Rust source with non-ASCII comments the same
way) got the same fix.

Each fix ships a regression test wired into `check-repo.sh`, and each test was
checked against a deliberate revert:

| Test | Failure when the fix is reverted |
|---|---|
| `test_check_doc_links.py` (4 tests) | the `PureWindowsPath` case stops matching |
| `::test_an_ignored_satellite_artifact_does_not_change_the_count` | `9 != 8`, the count moves |
| `::test_a_bullet_index_survives_a_host_whose_default_encoding_is_not_utf8` | `0 != 1`, the page parses to nothing |

The third test needed a `Path.read_text` stand-in that defaults to cp1252,
because a UTF-8 host cannot otherwise reproduce the condition — worth knowing the
next time a "passes here" gate is trusted across hosts.

After the three fixes, Windows reports **12 routing pages and 170 reachable
documents**, the same as macOS, and the link gate passes on both.

**4. The link checker checked whatever directory it was launched from.**
`git ls-files` without `-C` answers for the current directory, and the checker
used the returned paths relative to that directory too. Invoked from
`apps/or_app` it printed `PASS (0 markdown file(s) checked)` — a gate passing
because it looked at nothing, which is worse than a failure because the output
reads as success. It also never appeared in `check-repo.sh`, which runs from the
root; it appeared when the gate was run by hand from a subdirectory, which is
exactly how a person investigates a docs change.

Every filesystem question about a tracked path is now asked against
`REPO_ROOT`, and the file list is pinned with `git -C`. From `apps/or_app` and
from the root the gate reports the same 222 files.

## The gate fix, proved through a real export (and a hole in the first attempt)

The unit test above pins the map's lifetime. It does not prove that an exported
file sounds different, and it does not reach the mixer the way a user does.

A three-second project was built with the product's own CLI — a 1 s 440 Hz burst at
0.8 amplitude followed by 2 s of ±0.004 hiss, `timeline set-clip-audio
--noise-reduction-db 18` — and exported as FFV1/PCM. Compared with the open hiss
energy of the same window:

| Export | hiss at +50 ms | hiss mid | hiss end |
|---|---:|---:|---:|
| streaming path, one gate map (fixed) | 0.015 | 0.015 | 0.015 |
| streaming path, a map per call (control) | **0.999** | **0.999** | **0.999** |

So the streaming mixer left the tail at full level on every block boundary and the
fix holds it at 1.5 % — uniformly across the whole timeline, not just at the start.

**The first attempt at this measurement was worthless and said so.** The first
export was compared against a control build and both read 0.015 at all three
windows. The reason is that the export pre-decodes its audio when the timeline
fits the cache budget, so it ran the *cached* path in both builds and never
reached the code under test — the mixer the bug lives in is only reached above
1 GiB of decoded audio, which is why the defect survived a release.

That hole is now closed rather than worked around. `OR_EXPORT_AUDIO=streaming`
forces the block mixer, mirroring the existing `OR_EXPORT_PREP=inline` switch, and
`the_export_pre_decodes_its_audio_unless_asked_otherwise` pins the default so an
export cannot silently change which path it takes. With both paths reachable from
one binary the comparison is real: same project, same profile, decoded audio
hashes identical, decoded first frame identical (byte-identical PNG), container
bytes coincidentally equal at 632 864.

## A shortcut that reached no handler, and the journey that only sometimes showed it

Measured 2026-11-12 while running the UI journeys. The `blade-cut` scenario
failed one run in five at the tap that expects two clips after a cut. The
evidence, from the artifacts of the failing run:

- `tree-blade-armed-18.txt` showed `tooltip: "Blade tool (C) · click a clip to
  cut it"` with no `isSelected` flag, where a passing run showed `tooltip:
  "Blade tool on · … (V selects)"` with `flags: isSelected`.
- The failing semantics tree contained **zero** `isFocused` nodes; the passing
  tree had one.
- Temporary probes in the shell's `SetBladeModeIntent` handler recorded either
  zero invocations (failing run) or an invocation with `textFocused=false` and a
  real primary focus node (passing run). A probe on
  `orShellShortcuts(textInputFocused:)` showed the map was never starved of its
  editing shortcuts, so the key was not being filtered — it was never delivered.

The root cause is the shape of the focus tree rather than a missing shortcut.
The shell root was `Focus(autofocus: true)`, and `autofocus` runs once at mount.
When focus is dropped later — a dialog popping, a field disposed mid-edit, a
route handing control back — `primaryFocus` falls back to the enclosing modal
`FocusScopeNode`. A scope node is not a key handler, and `Shortcuts` dispatch
walks *upward* from the focused node, so a map placed below that scope is never
reached. The keystroke is not swallowed by another handler, produces no error,
and leaves no trace: pressing `C` simply does nothing.

The fix gives the shell root an owned `FocusNode` and reclaims the keyboard in
the existing post-frame focus hook whenever the slot is empty or holds only the
enclosing scope. It is a no-op while a text field or any other real node holds
focus, so a shortcut still cannot fire while the user is typing.

Evidence:
- `apps/or_app/test/widget_test.dart::a shortcut still works when no node owns
  the keyboard` unfocuses the tree, asserts the shell reclaimed it, and asserts
  `C` still arms the blade tool. With the reclaim disabled the test fails with
  `Expected: Tristate:<Tristate.isTrue>, Actual: Tristate:<Tristate.isFalse>`.
- `scripts/ui_scenarios/blade-cut.json` passes five consecutive runs after the
  fix. It also passed five consecutive runs with the reclaim disabled, which is
  stated here rather than hidden: the journey reproduces the flake about once in
  five runs, so five green runs do not prove the fix. The deterministic widget
  test is what proves the mechanism, and the journey is evidence that the path
  works end to end.

## A gate that passed by checking five files instead of 222

Measured 2026-11-12 while running the gates on the Windows host. The link gate
printed `Doc links: PASS (5 markdown file(s) checked)`, and the repository tracks
222 markdown files. Five is exactly the number of markdown files at the
repository root, which named the mechanism: `git ls-files -z '*.md'
'*.markdown'` was interpreted by MSYS2's git, launched from a Windows process
with an MSYS2 bin directory ahead of Git for Windows, and it treated the glob as
root-only. Git for Windows, given the same arguments, answers 222. The same
script therefore checked a different set depending on which `git.exe` came
first on `PATH` - and both answers printed `PASS`.

The routing gate had the same shape and had already drifted: it counted 152
reachable documents on Windows against 170 on macOS for one commit.

Both gates now list every tracked file and filter the extension in Python, so
the answer depends on the commit and not on the host's `PATH`. The regression
test swaps in a stand-in that fails if any pathspec reaches the git call;
restoring the pathspec form makes it fail with "a pathspec glob leaked into the
git call".

Lesson kept here because it is the second time a gate passed by looking at less
than it claimed: a gate that reports a count must be checked against the count
the repository can prove, not against its own exit code.

## A rotated phone video that could not be exported at all

Found 2026-11-13 while checking that the NV12 direct path handles every source
shape, not only the unrotated case the fixtures mostly are.

Reproduction, entirely on this host: take the repository's own
`crates/or_media/tests/fixtures/phone_portrait_90_h264_aac.mp4` (a 1920x1080
H.264 file carrying a 90-degree display rotation), build a one-clip project from
it with the product CLI, and export the hardware H.264 profile. Every export
failed in 0.03 s with

```
RENDER_FAILED: viewer source frame has an invalid size or pixel buffer
```

The decoder has handled rotated media correctly since the rotation support
landed: `make_video_frame` checks `display_rotation == DisplayRotation::None`
before taking the NV12 branch and otherwise packs RGBA rows with the rotation
applied, producing a frame whose descriptor says `Rgba8` and whose dimensions are
the rotated ones. The bridge then threw that information away:

```rust
.map(|frame| frame.map(DecodedVideoFrame::Nv12))   // before
```

The frame was tagged by the layout that was *requested* rather than the layout
the decoder *produced*, so the plane layer received packed RGBA bytes, rejected
its length, and the export failed. `DecodedVideoFrame::from_decoded` now reads
`frame.descriptor().pixel_format()` and tags accordingly; the same route also
covers any future decoder that returns something other than what was asked for.

Evidence:
- `crates/or_app_bridge/src/preview.rs::a_rotated_source_exports_through_the_nv12_path`
  exports six frames of the rotated fixture through `ExportProfile::Mp4H264Aac`
  and requires success and a non-empty file. With `from_decoded` replaced by the
  old unconditional tag the test fails with the exact message above; restored,
  it passes and the output probes as 32x24 with 12 frames for the 12-frame clip
  used in the manual run.
- The manual run before and after is recorded above: same project, same
  revision, same profile, first a panic, then
  `OR_EXPORT_PROJECT ... frames=12 ... fps=75.9`.

The general lesson is in the spec now (R15): a frame is routed by the pixel
format it carries, not by the format a caller asked for, and a shortcut that
assumes otherwise fails loudly rather than silently.
