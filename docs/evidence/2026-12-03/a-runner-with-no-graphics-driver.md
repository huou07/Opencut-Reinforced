# A runner with no graphics driver

**Date:** 2026-12-03

## What CI said

`Rust checks` on the pull request answered, for eighteen separate lanes:

```
the frame renders: PreviewError { code: "RENDER_UNAVAILABLE", message: "no usable wgpu
adapter: No suitable graphics adapter found; noop not requested, vulkan drivers/libraries
could not be loaded, metal not requested, dx12 not requested, gl drivers/libraries could
not be loaded, webgpu not requested" }
```

and the binary ended `test result: FAILED. 335 passed; 18 failed; 16 ignored` here, with
`flutter test`, `flutter analyze`, Repository hygiene, the editor's check and the
descriptor boundary all green.

## Why the eighteen are the ones that failed

They are exactly the lanes that render a real frame: `png_sequence_alpha_tests`,
`sequence_reuse_tests`, `missing_source_tests`, `rotated_source_export_tests`,
`shutter_integration_tests`, `delivery_reuse_export_tests`. **None of them existed at
`50d20202`** — the base of this branch — because they were written in this stretch to
prove defects fixed in it (a compound clip that could not be laid out, a title inside a
shot, a splice that kept the sound of the frames it copied). So the branch made CI fail by
adding proof, not by breaking code.

`ubuntu-latest` has no Vulkan ICD and no GL driver. The product handles that properly —
`RENDER_UNAVAILABLE` is a real refusal, and the app says so to a person — but a **lane**
that proves a frame draws cannot pass on a machine that cannot draw.

## The fix, and the one I rejected

`mesa-vulkan-drivers` (lavapipe) is installed before the build in both `Rust checks` and
the Linux native job, and the step now ends with one line that FAILS if no software
Vulkan device exists:

```
vulkaninfo --summary | grep -qi "llvmpipe\|lavapipe" || exit 1
```

Fail there, in a single line, rather than eighteen lanes later: if lavapipe is missing,
everything after that point is measuring nothing.

**Rejected:** an `is_err() { return }` guard in the eighteen lanes. It would have made CI
green by removing the only place that proves a compound clip draws its sequence, a title
inside a shot reaches the picture, and a spliced delivery keeps its copied frames' sound.
`docs/specs/components/renderer/spec.md:129` already treats a software rasteriser as a
legitimate and REPORTED path, so the lane and the code were right and the runner was
incomplete.

## Verified here before being trusted there

This host has both the Intel UHD 770 and lavapipe, so the claim "it will pass on lavapipe"
was testable rather than hopeful: the whole `or_app_bridge` library, pinned to the software
ICD alone,

```
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
cargo test -p or_app_bridge --lib
→ test result: ok. 353 passed; 0 failed; 16 ignored; finished in 7.38s
```

353 including all eighteen. `vulkaninfo --summary` under that pin reports
`deviceName = llvmpipe (LLVM 19.1.7, 256 bits)`, `driverName = llvmpipe`.

## Not claimed

That lavapipe renders identically to the hardware this session measured on. The
byte-identity lanes compare two PATHS on ONE device, so they hold on either — that is
their design — but every TIMING in this repository was taken on the Intel device and none
of it transfers. No lane in this change measures time.

Also not claimed: that the local acceptance gate would have caught this. It runs on a host
with a GPU, and `scripts/acceptance.sh` declares no lane that needs one to be absent. The
scope difference that let the earlier `flutter analyze` gap through is recorded in
`docs/evidence/2026-12-03/`-adjacent commits; this one is the opposite shape — a check that
cannot fail locally for the same reason it cannot pass remotely.
