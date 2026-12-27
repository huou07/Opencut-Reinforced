# Opencut Reinforced — CI smoke fixture (1 second, 100% synthetic)

Reusable fresh-machine fixture for Debian/Ubuntu/Flatpak CI and future
macOS/Windows smoke lanes. All media is generated locally by
`scripts/make_ci_smoke_fixture.sh`; no user project or third-party asset is
included. Every media source is a portable `project_file` path under `media/`.

## Contents (0.0 → 1.0 s, 30 fps, 640×360)

- **Video base** (`V1`): 0.6 s animated test pattern with brightness, contrast,
  saturation, exposure, temperature, curves, blur and a fade-out transition;
  a second 0.6 s video clip overlaps 0.4–1.0 s on `V2` with a cross dissolve and
  screen blend.
- **PiP video** (`V3`): 320×180 clip resized, cropped, screen-blended, moving
  and scaling on x/y/scale_x/opacity keyframes.
- **3D scene** (`V2/V3` area): primitive box + sphere with object animation and
  moving 3D camera keyframes, clipped as an ellipse-masked overlay.
- **PNG with alpha** (`V4`): transparent still with scale/move/rotation
  keyframes and overlay blend.
- **Text + dynamic captions**: animated title text on a text track, plus two
  caption clips changing content at 0.5 s (`0.0–0.5` and `0.5–1.0`).
- **3 audio tracks**: synthetic chord music bed, syllable-like voice bursts and
  a whoosh SFX, with gain/pan/fade/compressor/reverb settings so the mix is
  clearly non-silent.

## Rebuild

```sh
scripts/make_ci_smoke_fixture.sh --out fixtures/ci-smoke-1s
```

## Validate / export

```sh
/opt/opencut-reinforced/or project validate --file fixtures/ci-smoke-1s/ci-smoke-1s.orproj --json
OR_DISABLE_HW_ENCODE=1 /opt/opencut-reinforced/or export start --help
```

The CI lane exports this project to MP4 (H.264 8-bit software), WAV and a PNG
sequence, checks 30 frames / 1.0 s / BT.709 TV range and verifies the audio mix
RMS is above silence.
