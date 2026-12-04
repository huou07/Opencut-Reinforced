# Release 0.1.31 — the first build with a compositor

Date: 2026-11-15 (built 2026-11-16). Revision `1830e951`.

## What is in it that 0.1.30 is missing

0.1.30 was cut before this round, so it carries four effects, three transitions
and no compositing primitives at all. A person installing 0.1.31 gets:

| | 0.1.30 | 0.1.31 |
|---|---|---|
| Effects | brightness, contrast, saturation, gaussian blur | **twelve**: those four plus exposure, temperature, tint, vibrance, vignette, sharpen, posterize, hue rotate |
| Effect stack | append only | append, **reorder**, **remove**, **bypass any entry**, reset clears all twelve |
| Transitions | three | **ten**: cross dissolve, fade to black, fade to white, wipe, diagonal wipe, radial wipe, iris, barn door, push, glitch |
| Blending | normal only | **ten modes**, evaluated against the real backdrop |
| Masks | none | **rectangle or ellipse**, feather, rotation, inversion, in the layer's own space |
| Keying | none | **chroma key in CbCr** with spill suppression, so an unevenly lit screen still keys |
| Audio | clip gain, pan, fades, noise gate, ducking | plus **three-band EQ** and a **compressor** per clip, and a **track fader with pan** |
| Missing source | `FFmpeg operation failed: No such file or directory` | `Source file is missing — Relink Source to point at it again` |
| Reset | cleared four of twelve effects | clears all twelve, the stack, the mask, the blend and the key |

Underneath: the cached and streaming audio mixers now agree sample for sample; a
windowed audio decode is primed with codec history; the decode trim keeps the
samples that straddle a range; a save removes the checkpoint it supersedes;
undoing back to the saved content reads **Saved**, not Unsaved; and a reversed clip
plays silent instead of playing its audio forwards.

## The file

```
/Users/meomeo/Documents/vibecode projects/Opencut Reinforced/dist/Opencut-Reinforced-0.1.31-arm64.dmg
```

- **39 254 361 bytes**
- **sha256 `f78c34ab998dc3c50e27615dd7d4c5ba5942ed681a0ad974db4d1695f622fa15`**
- `CFBundleShortVersionString` **0.1.31**, read from the mounted bundle
- `hdiutil verify` **VALID** (APFS checksum `$71869647`)

Built with:

```
OR_WHISPER_CLI_PATH="$PWD/dist/whisper-cli-macos13" bash scripts/build_macos_dmg.sh
```

## Installing it

Ad-hoc signed, not notarised, so the first launch needs **right-click → Open**
once. The DMG is arm64 only; `dist/` is gitignored, so none of this touches the
tree.

## What was verified before shipping, and what was not

Verified on this host at `0e20b66f` (the revision the build was cut from):
`cargo test --workspace` 1 111 discovered / **1 078 passed** / 0 failed / 33
ignored; `flutter test` **652 passed**; `flutter analyze` clean; `cargo fmt
--check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean;
`scripts/check-repo.sh` PASS (1 198 tracked files); `scripts/check-locks.sh` 2
workspaces resolve without a write.

**Not verified in the packaged app**: every GUI journey in this repository ran
against the harness build, not against a DMG-installed copy, so what is proven is
the app's behaviour, not this installer's. That distinction is the same one the UI
harness page has carried since 2026-11-13, and it is repeated here rather than
implied.
