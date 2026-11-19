# Alpha in a delivered container — the matte the format could keep, and the one it cannot

**Date:** 2026-11-20
**Revision:** `75b26565` onward, this commit
**Host:** macOS M5 (10 cores)

## The gap

The previous slice made the PNG sequence composite over transparency and proved
it by reading `frame_000001.png` back: 227 260 transparent pixels, 2 146 opaque,
236 distinct alpha values. The capability matrix's priority row 2 still listed
its remaining work as *"an alpha channel in the delivered video containers"*.

That sentence needed a measurement before it could be answered either way. The
lossless profile already encodes `format::Pixel::BGRA` — the encoder needs a
repack from the compositor's RGBA anyway, and the repack kept the fourth byte —
so the question was whether the frames reaching it were opaque or whether they
were transparent and the CONTAINER dropped them.

Measured, with a one-letter project and a temporary transparent background:

```
ffprobe → codec_name=ffv1 pix_fmt=bgra
decoded frame → alpha distinct 236, opaque 2146, zero 227260
```

The lossless Matroska profile keeps alpha end to end. MP4/H.264 and WebM/VP9 are
YUV formats with no alpha plane at all, so for them the same request can only
arrive black.

## The contract, in four rules

1. **The background is a request.** `ExportRequest::Start` gained
   `transparent_background: Option<bool>`; `None` is not "opaque", it is "ask the
   profile". `ExportProfile::default_transparent_background()` answers it: a
   profile that writes a DIRECTORY is a matte pass and defaults to transparent,
   everything else defaults to the opaque background it has always had.
2. **A request the format cannot honour is refused.** `ALPHA_NOT_SUPPORTED`,
   naming the profiles that can carry one. Filling the hole with black while
   reporting success is the failure mode this slice exists to remove — it is
   exactly what the PNG sequence did for every frame it ever wrote.
3. **Two contradictions are usage errors, not preferences.** Both background
   flags in one command, and an alpha request the profile cannot store.
4. **Silence never becomes a claim.** A caller that says nothing gets the
   profile's answer; the GUI passes `null` when the dialog's selection was never
   touched, so the dialog cannot disagree with the engine about what its own
   default means.

`fn background_choice(profile, requested) -> Result<bool, (&'static str, String)>`
is the whole rule, extracted so it can be asserted without a session, a
destination and an encoder probe in front of it. A pure function is what made
the earlier `usable_bus_name` refusals assertable too.

## The lanes

| lane | what it holds |
|---|---|
| `alpha_background_tests::a_profile_without_an_alpha_plane_refuses_a_transparent_request` | `ALPHA_NOT_SUPPORTED`, and the message names a profile that CAN |
| `alpha_background_tests::the_two_profiles_that_store_alpha_accept_a_transparent_request` | a refusal here would be a feature nobody can reach |
| `alpha_background_tests::the_default_background_belongs_to_the_profile` | sequence transparent, MP4 opaque, FFV1 stores alpha, VP9 does not |
| `software_export.rs::a_lossless_matroska_export_keeps_the_alpha_channel_it_was_given` | a real FFV1/MKV encode, decoded back: alpha `[0, 255]` |
| `semantic_cli.rs::export_verbs_reject_missing_or_malformed_arguments` | both flags → exit 2, "cannot both be given" |
| `export_flow_test.dart::a transparent background reaches the host for a profile that keeps alpha` | the dialog's answer reaches the gateway |
| `widget_test.dart::the export dialog offers a background only where it can be kept` | no control on an MP4, one on a sequence, default selected, the choice reaches the host |

Four proven red:

- the refusal deleted → `an H.264 encode has no alpha plane and must refuse
  rather than deliver black: true`;
- the writer forcing the alpha byte opaque (`| 0xFF00_0000` in the BGRA repack) →
  `left: [255, 255] right: [0, 255]`;
- the flow not forwarding the choice → `Expected: true Actual: <null>`;
- the control offered for every profile → `Found 1 widget with key
  [<'export-background-transparent'>]`.

The container lane is the one that would have caught the original defect: it asks
what the FILE says, not what the renderer returned. The renderer's own alpha lane
(`png_sequence_alpha_tests`) and this one fail for different reasons, which is
why both exist.

## What this is not

- **No alpha in MP4 or WebM.** Both refuse the request. A product that offered
  them and wrote black would be lying politely; offering them and writing a
  silent alpha-less file would be lying quietly.
- **No premultiplied output.** The compositor stores straight alpha, which is
  what a PNG and BGRA both mean.
- **No second alpha path for effects.** An adjustment layer's grade still
  multiplies into an existing picture; nothing here changes that.
- **Not a drag-to-mask gesture.** A mask is still typed as percentages
  (`docs/reference/capability-matrix.md` priority 2 keeps that row open).
