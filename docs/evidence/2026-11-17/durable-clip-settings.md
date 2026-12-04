# The file format stopped sharing a type with the renderer

Date: 2026-11-17
Revision: `3f732ea5` (measured and changed on this tree)

## The debt

`docs/reference/capability-matrix.md` carried this as priority #1 for the whole
mission: *"Typed effect graph with scope and versioning — the on-disk settings shape
is still the live `ClipSettings`, so a field rename still has no migration path."*

The code was one line:

```rust
struct TimelineClipV6 {
    ...
    settings: ClipSettings,   // the type the renderer and the mixer use
}
```

One type served two contracts. That is not a style problem, it is the reason the
format could not be reasoned about:

- A **refactor** of `ClipSettings` — renaming `bypassed`, splitting `audio` out,
  changing `noise_reduction_decibels` from `u32` to a validated newtype — was
  simultaneously a **file format change**, and nothing in the compiler could tell
  you that, because there was no second type for it to disagree with.
- A **format change** had nowhere to be written down. `CURRENT_PROJECT_SCHEMA_VERSION`
  moved when somebody remembered, and the version's own doc rule already said the
  number must move whenever an older build would refuse the file — a rule that had
  to be enforced by reading, not by code.
- `deny_unknown_fields` on the live type meant the renderer's struct definition was
  load-bearing for whether a three-month-old project opens.

## The change

New types in `crates/or_core/src/project_document.rs`, private to the codec:

```
DurableClipSettings { Visual(DurableVisualSettings), Audio(DurableAudioSettings) }
```

They mirror `ClipSettings`/`VisualSettings`/`AudioSettings` field for field, with the
same serde attributes — including the `skip_serializing_if` rules, which are format
facts and are now **declared locally** (`blend_mode_is_default`, `is_empty_effect_bypass`,
`is_false`) rather than borrowed from `timeline`. Borrowing them would have left a
back door: changing what the domain calls "default" would silently change what the
file omits.

Conversion is explicit, `into_domain()` / `from_domain()`, not `From`, so a future
version that needs a real conversion has the place to put it. `TimelineClipV6.settings`
is now `DurableClipSettings`; the two encode sites and the one decode site go through
the conversion.

**No version bump, deliberately.** The project-format page states the rule: *the
version moves whenever an added field would make an older build refuse the file.*
Nothing here adds a field. The bytes are identical — which is a claim, so it was
measured rather than asserted.

## The drift lane

`the_durable_settings_mirror_still_matches_the_live_type` serialises both the live
value and the mirror and compares the JSON as a value, for a visual and an audio
clip. `the_durable_settings_mirror_declares_every_live_key` compares the declared key
sets directly, because the value comparison alone can pass when both sides omit the
same field.

**Proven able to fail.** Adding `#[serde(rename = "transform_v2")]` to the mirror's
`transform`:

```
the_durable_settings_mirror_declares_every_live_key ... FAILED
  left:  ["audio","crop","effects","opacity","transform_v2",…]
  right: ["audio","crop","effects","opacity","transform",…]
the_durable_settings_mirror_still_matches_the_live_type ... FAILED
  the durable mirror drifted from the live type
```

Both lanes went green again when the rename was removed.

## The lane that matters: real projects, not fixtures

A mirror only earns its keep if the bytes it writes match the bytes that were being
written before. `crates/or_core/tests/project_settings_roundtrip.rs` (ignored; needs
`OR_PROJECT_REENCODE=<path>`) decodes a real project, re-encodes it, reopens what it
wrote, and compares **every clip's `settings` object** between the input file and the
output file.

Every project on this host was run through it — twenty-six files, versions 7 through
11, 2 400+ clips in total:

| Project | version in | version out | clips | values changed | keys added by the existing v8→v9 migration |
|---|---|---|---|---|---|
| 17.orproj (10-minute programme) | 11 | 12 | 540 | **0** | 0 |
| 19.orproj | 11 | 12 | 171 | **0** | 0 |
| caption-test.orproj | 8 | 12 | 242 | **0** | 242 |
| 7.orproj | 8 | 12 | 241 | **0** | 241 |
| 13.orproj | 9 | 12 | 288 | **0** | 288 |
| video2.orproj | 8 | 12 | 210 | **0** | 210 |
| …21 more | 7–11 | 12 | — | **0** | — |

The lane distinguishes two promises because two different things are happening. A file
already at the current version is not being migrated, so its settings must be
**byte-identical**. A file from an older version *is* being migrated, and the
migration is allowed to add a key the old file could not have written — version 8
visual settings carry no `audio` block, which version 11 added. What no migration may
do is change a value the old file already held. So for old files the lane walks every
leaf of the input and requires it to still be present with the same value, counting
the keys the migration added separately.

The first draft of the lane compared the objects with `==` regardless of version and
reported 139 changed clips on `10.orproj` — every one of them the `audio` key the v8→v9
migration legitimately adds. The lane was wrong, not the code; it was rewritten rather
than relaxed.

**Proven able to fail on a real project.** Making the mirror write
`crop: Crop { left_basis_points: 7, ..settings.crop }` turned `repro.orproj` red:

```
a save round trip changed the document
  left:  … crop: Crop { left_basis_points: 7, … }
  right: … crop: Crop { left_basis_points: 0, … }
```

**Proven equal to the old writer.** The same lane was run against the pre-change tree
(`git stash` of `project_document.rs` only) on `10.orproj`; it reported the identical
`values_changed=0 keys_added_by_migration=139`. So the numbers above describe the
format, not the change.

## What this does and does not buy

**Bought:** the format and the domain are now two names. A domain refactor that
should not touch the file fails the drift lane and stops; a format change has one
place to be made and needs a version and a migration. The question "will this rename
break old projects?" is answered by a test instead of by reading serde attributes.

**Not bought, yet:** this is a mirror, not a settings *ledger*. It does not pin a
snapshot per revision, does not carry per-effect schema versions, and does not let two
effects of the same kind hold different parameter names. Those are the remaining half
of "typed effect graph with scope and versioning" and they are still listed as
PARTIAL in the capability matrix. What changed is that a migration now has somewhere
to land.

## What this round did not do

- No Debian or Windows verification for this revision; macOS gates only.
- Effect *parameters* are still the per-variant fields of `EffectReference` rather
  than a keyed, versioned parameter map. The mirror freezes today's shape, which is
  what made that future change safe to plan, not what implements it.
- No GUI change: this is invisible to a user by design, which is the point.
