# A colour a file declares, and the one OR assumed

Occurred: 2026-11-27

## The defect

OR's decoder passed no colour information to libswscale, so swscale applied its
default matrix — BT.601 — to every file. That is correct for most video and wrong
for every file that says otherwise, and the wrongness is invisible on exactly the
material a test suite is built from: an untagged fixture decodes correctly under
BT.601, so nothing a lane could see was wrong.

Measured on a 128×128 four-quadrant picture at `-qp 0` (lossless planes), decoded
through `SoftwareMediaDecoder` and compared against `ffmpeg -pix_fmt rgba` on the
same file:

| fixture | declares | OR before | OR after | ffmpeg |
|---|---|---|---|---|
| `or-colour-tagged.mp4` | BT.709 | `[189, 78, 43]` | `[197, 87, 40]` | `[197, 87, 40]` |
| `or-colour-untagged.mp4` | BT.601 | `[197, 86, 38]` | `[197, 86, 38]` | `[197, 86, 38]` |
| `or-colour-unspecified.mp4` | nothing | `[197, 86, 38]` | `[197, 86, 38]` | `[197, 86, 38]` |

The tagged file was 12 counts of red away from what it says it is, and its
untagged twin was right — which is exactly why this survived the fixture set.

All four quadrants after the change, against ffmpeg:

```
tagged      OR [[197, 87, 40], [39, 159, 88], [87, 87, 197], [223, 223, 223]]
            ff [[197, 87, 40], [39, 159, 88], [87, 87, 197], [223, 223, 223]]
untagged    OR [[197, 86, 38], [38, 159, 88], [88, 88, 197], [223, 223, 223]]
            ff [[197, 86, 38], [38, 159, 88], [88, 88, 197], [223, 223, 223]]
```

## What was shipped

`ColourMatrix` in `crates/or_media/src/decoder.rs` — `Default601`, `Bt709`,
`Other` — plus `apply_colour_matrix`, which calls `ffi::sws_setColorspaceDetails`
on the context `scaling::Context::get` built, because the wrapper exposes no
colour settings. Read from the decoded FRAME (`VideoFrameBuffer::color_space`),
not the stream header, so a bitstream that changes its declaration is honoured;
the matrix is part of the `ScalerCache` key, so a session rebuilds rather than
keeping the first conversion.

Three fixtures in `crates/or_media/tests/fixtures/` (recipe and SHA-256 in that
directory's README), and four lanes:

- `a_bt709_file_decodes_with_the_matrix_it_declares`
- `an_untagged_file_keeps_the_default_matrix`
- `a_file_that_declares_no_matrix_keeps_the_default_one`
- `the_nv12_path_converts_a_bt709_source_into_the_matrix_its_consumers_invert`

## The three decisions a mutant had to settle

1. **Which side of the conversion the matrix goes on.** A YUV→RGB conversion reads
   only the input table; a YUV→YUV conversion reads both. The first version passed
   the same table for input and output on the NV12 path, which is a no-op:
   measured byte-identical to passing no colour at all. The NV12 destination is
   now the limited-range BT.601 form, because every consumer of those planes in
   this tree inverts that form (`fs_main`, `nv12_to_rgba`, and the encoder's own
   BT.709 tag on what it writes). Mutant `matrix, matrix` → lane red with
   `got [[188, 80, 44], …]` against `[[197, 87, 40], …]`.
2. **The destination RANGE on the NV12 path is load-bearing; on the RGBA path it
   is not.** Mutant `full_range_code()` on the NV12 call → red with
   `got [[208, 85, 29], …]`. The same mutant on the RGBA call **SURVIVED**, and
   that refuted the comment I had written there claiming a limited range "would
   clamp it back into 16..235 and darken every picture". It does not: a YUV→RGB
   conversion ignores the flag. The comment now says so and the R13 clause
   records that only the NV12 value can be proven by a lane.
3. **`needs_override` is an optimisation, not a correctness property.** Mutant
   "call the colour function for every matrix" SURVIVED — naming the default
   table twice is what the context already holds. It was kept, with a doc comment
   saying what it buys (an untagged file takes exactly the code path it took
   before this increment existed) and that no lane can prove it.

Mutants that DID go red, as they should:

| mutant | result |
|---|---|
| `Space::BT709 => Self::Default601` | both tagged lanes red: `got [[187, 79, 43], …], want [[197, 87, 40], …]` |
| NV12 destination = source matrix | NV12 lane red |
| NV12 destination range = full | NV12 lane red |

## What the macOS gate found

The first version of the lanes compared against ffmpeg's Debian numbers with a
one-count tolerance. The macOS gate came back **red on both tagged lanes**:

```
macOS  got [[198, 88, 40], [39, 160, 89], [88, 89, 198], [224, 224, 224]]
Debian got [[197, 87, 40], [39, 159, 88], [87, 87, 197], [223, 223, 223]]
```

The decoder was right on both hosts; the two libswscale builds round the same
coefficients differently. So the tolerance is now two counts, with the
measurement in the comment and the reason: the separation that carries the
claim is TEN counts, and a one-count bound is an assertion that gets deleted
rather than read.

**A second defect in the same lane, found while fixing the first.** The "this
lane could not pass trivially" guard compared the tagged result against the
UNTAGGED fixture — but those are two different encodes of the same picture, and
the untagged one converted with BT.601 lands within two counts of the tagged
one's correct answer. The guard would therefore have stayed green on a decoder
that ignored the declaration completely. It now compares against
`TAGGED_IF_IGNORED`, the numbers the tagged file produces when the fix is
reverted, measured rather than assumed. Both mutants still go red with the wider
tolerance:

```
revert BT709 => Default601
  got [[187, 79, 43], …]     want [[197, 87, 40], …]
  NV12 got [[188, 80, 44], …]
```

## What this does NOT establish

- **Not BT.2020 and not HDR.** A matrix this build cannot name falls back to the
  default rather than guessing, which means a BT.2020 file decodes exactly as it
  did before this change — no better, no worse. HDR remains deferred.
- **No colour PRIMARIES or TRANSFER conversion.** Only the YUV↔RGB matrix. A file
  in a different gamut or with a non-709 transfer curve is still treated as SDR
  BT.709 after the matrix step.
- **No per-clip override.** The matrix is whatever the file declares; a person
  cannot say "this clip is BT.709" for a file that lies.
- **No lane drives a mid-file matrix change.** The declaration is read per frame
  and is part of the cache key, which is the property that makes honouring it
  possible, but no fixture switches matrices part-way and the claim that a session
  rebuilds is stated from the code, not measured.
