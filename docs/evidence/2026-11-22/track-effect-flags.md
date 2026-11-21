# A track could hold twelve effects and name four

The inspector's track dialog reuses the effect browser, so a track can carry
every effect a clip can. The CLI offered `--brightness`, `--contrast`,
`--saturation` and `--blur-radius`, and nothing said why the other eight were
missing. A person could put a vignette on a clip and not on the track above it.

## What happened

Two readers had grown apart. `timeline set-clip-visual` read twenty effect flags;
`timeline set-track-state` read four. The renderer was never the limit —
`crates/or_app_bridge/src/preview.rs` hands `track.state.effects()` and
`track.state.bypassed()` to the same effect pipeline a clip uses, and the track
dialog writes them through `timeline.track.set_state`. Only the CLI's reader was
short.

A second difference hid in the same place. `set-clip-visual` cleared the stack
**after** reading its flags, so `--clear-effects` was the last word;
`set-track-state` cleared **before**, so the same call kept whatever the flags
had added. Two orderings for one rule.

## The fix

`fn apply_effect_flags(options: &Options, effects: &mut Vec<EffectReference>, bypassed: &mut u32, json: bool) -> Result<(), CliError>` in
`crates/or_cli/src/commands.rs` holds the one ladder: every effect flag, the
two-number effects that read the partner they already have, `--bypass KIND`, and
`--clear-effects` last. Both readers call it. The track reader starts from the
track's own stack and the clip reader from the clip's, which is the only line
that differs.

Moving it also fixed a defect the move exposed: the track reader's `--bypass`
had never existed, so a track's bypassed effects could only be set by the
dialog. `apply_effect_flags` gives both surfaces the flag.

`--clear-effects` now clears at the end for both, which is a behaviour change
worth stating: `set-clip-visual --clear-effects --vignette 800` used to keep the
vignette (clear ran before the flag) and now ends empty. The lane asserts both
surfaces agree rather than pinning one interpretation.

## Proven red

`crates/or_cli/tests/semantic_cli.rs::a_track_takes_every_effect_a_clip_takes_and_every_flag_keeps_the_others`
grades a video track with four effects no track flag could reach, bypasses one
and checks the others survive a switch, then checks the clearing rule on both
surfaces.

Restoring the four-flag ladder:

```
thread 'a_track_takes_every_effect...' panicked at crates/or_cli/tests/semantic_cli.rs:239:5
"message": "unknown option: --vignette"
test result: FAILED. 0 passed; 1 failed
```

## Measured after the fix

Run against `target/debug/or` on the M5 in a scratch project:

```
or timeline set-track-state --track … --vignette 800 --pixelate 24000 \
    --clarity 3000 --clarity-radius 30000 --grain-amount 2000
  → effects: vignette, grain, clarity, pixelate
     clarity value: {amount_basis_points: 3000, radius_milli: 30000}
or timeline set-track-state --track … --bypass pixelate --muted true
  → effects: 4 kept, bypassed: 8, muted: true
or timeline set-track-state --track … --clear-effects
  → effects: none, bypassed: 0, muted: true
```

And the suites: `cargo test -p or_cli` → four `test result:` lines, 5 + 31 + 5 +
62 passed, 0 failed, EXIT=0; `OR_SKIP_ANDROID=1 ./scripts/check-repo.sh` → PASS.

## What this is not

- Not a new effect or a new renderer path: the renderer already applied a
  track's stack through the clip pipeline.
- Not a claim that the track dialog and the CLI now write identical stacks. The
  dialog states the whole stack; the CLI states only the effects its flags name,
  which is the same partial-write rule the clip reader follows.
- Not the end of the surface-parity question. The same question — "can the CLI
  name everything a dialog can?" — is worth asking of the audio chain and the
  text formatter, and this page does not answer it.
