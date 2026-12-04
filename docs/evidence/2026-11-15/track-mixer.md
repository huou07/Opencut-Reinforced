# A track became a mixer channel

Date: 2026-11-15. Revision before this round: `42a8c714`.
Scope: `crates/or_core/src/timeline.rs`, `crates/or_core/src/application/timeline.rs`,
`crates/or_app_bridge/src/preview.rs`, `crates/or_app_bridge/src/api/{views,project,timeline}.rs`,
`apps/or_app/lib/{project,screens}/**`, `crates/or_cli/src/commands.rs`.

## The gap

Gain and pan existed only per clip. A person mixing ten narration cues had to set
the same level ten times, and moving a cue between tracks changed nothing about
how loud it was — there was no "track" to move it on. Every mixer in every editor
has a channel strip for exactly this reason, and the capability matrix had this
row as `MISSING`.

## What shipped

- `TrackState` carries `gain_millidecibels` and `pan_basis_points`, both omitted
  from the file at unity so a project written before they existed opens and
  reserialises byte-identically (`track_mix_is_optional_and_round_trips`).
- The command refuses a state outside the mixer's range with
  `INVALID_ARGUMENTS` instead of clamping
  (`a_track_fader_and_pan_travel_with_the_track_state`).
- The mixer applies the track's fader **after** the clip's own gain and fades, so
  the two compose the way a real signal path does
  (`a_track_fader_and_pan_change_the_mix`).
- Pan is a balance, not a rotation.
- CLI: `or timeline set-track-state … --gain -6020 --pan 10000`; on disk
  `{'gain_millidecibels': -6020, 'pan_basis_points': 10000}`.
- UI: an audio track header carries `timeline-track-mix-<trackId>` (tinted when
  the mix is not unity), which opens `Mix <track>` — a fader and a pan slider
  plus the six exact values an edit actually reaches for (−6 dB, −12 dB, Unity,
  Left, Centre, Right), and the level in words as well as millidecibels. The
  sliders are there for sweeping; the chips are there because a slider cannot be
  set to an exact level and a fader is exactly where someone wants "−6 dB".

## The defect this round found — and how

The journey passed on the first run and the fader still had not reached the file.
`track-mixer.json` asserted the dialog's own words (`Level: -6.0 dB`,
`Pan: 100% left`), which only proves the local `StatefulBuilder` state moved; the
saved project showed both tracks at
`{'locked': False, 'visible': True, 'muted': False, 'solo': False}` and the
revision never advanced past 5.

Root cause: `ProjectHostHandle::set_timeline_track_state`
(`crates/or_app_bridge/src/api/timeline.rs:82`) rebuilt the state with
`TrackState::new(locked, visible, muted, solo)` — the two new fields were silently
dropped at the bridge boundary. Every layer below it was already correct, which is
why the CLI path worked and only the GUI lost the value.

The lesson is the one this mission keeps re-learning in new clothes: **a UI
assertion is not a persistence assertion.** The journey now reads the saved
project, and that is the assertion that found the defect. After the fix the same
run writes `{'gain_millidecibels': -6020, 'pan_basis_points': -10000}` at
revision 6.

## How it was verified

| Check | Result |
|---|---|
| `cargo test -p or_core --lib` | 451 passed |
| `cargo test -p or_app_bridge --lib` | 87 passed, 12 ignored |
| `crates/or_app_bridge/src/preview.rs::a_track_fader_and_pan_change_the_mix` | red before the `apply_track_mix` call existed (`a right pan must silence the left`), green after |
| `crates/or_core::timeline::tests::track_mix_is_optional_and_round_trips` | green; unity omits both fields |
| `crates/or_core::application::tests::queries::a_track_fader_and_pan_travel_with_the_track_state` | green; 999 000 mdB refused with `INVALID_ARGUMENTS` |
| `scripts/ui_scenarios/track-mixer.json` | PASS; saved file holds −6 020 mdB and a full left pan |
| `cargo clippy -p or_core -p or_app_bridge -p or_cli --all-targets --locked -- -D warnings` | clean |
| `flutter analyze --no-pub` | clean |

## Limits

- The pan law is a balance. A mono source panned partly left therefore does not
  get a −3 dB centre compensation; that is a deliberate choice for a stereo bus
  and would need a per-track layout to change.
- Track automation (a moving fader) is not implemented; the fader is a constant.
- Gain and pan are verified on macOS only so far in the GUI; the Rust rules run on
  all three hosts.
