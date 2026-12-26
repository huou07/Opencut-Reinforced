# ADR 0028 — Export GPU handoff stays host-mapped; DMA-BUF zero-copy deferred

- Status: Accepted — DMA-BUF path deferred, host-mapped GPU conversion kept
- Date: 2026-12-26

## Context

Phase 2 moved per-clip effects, grades, transitions and 10-bit conversion onto
the GPU, so a 1080p export now renders at 11–15 ms/frame and no longer hides
the handoff to the encoder. On the Debian host (Intel UHD 770, Mesa iHD,
FFmpeg 8.1.3 linked) the Phase 2 gate measured:

| Arm | Wall ms/frame | `resolve` ms | `encode` ms | (resolve+encode) / wall |
|---|---:|---:|---:|---:|
| H.264 8-bit MP4 (`h264_vaapi`) | 12.02 | 2.77 | 5.98 | 72.8 % |
| HEVC 8-bit MP4 (`hevc_vaapi`) | 14.57 | 7.69 | 3.73 | 77.2 % |
| HEVC 10-bit MP4 (`hevc_vaapi`) | 15.63 | 7.74 | 5.92 | 86.1 % |

`resolve` is the GPU copy/map wait for the tight NV12/YUV10 planes; `encode`
includes `av_hwframe_transfer_data` into the VAAPI surface pool and packet
draining. The conditional threshold for attempting a DMA-BUF import
(`resolve + VAAPI upload >= 25–30 %` of wall) is therefore exceeded.

## Options

1. **Host-mapped planes (current).** Composite and convert on the same wgpu
   device, copy the planes into pooled CPU-readable buffers, then let VAAPI
   upload them. Simple, portable across Metal/DX12/Vulkan, works with both
   hardware and software encoders; pays one GPU readback + one upload per frame.
2. **`VK_EXT_external_memory_dma_buf` + VAAPI DRM import.** Keep the converted
   plane in a wgpu/Vulkan image exported as a DMA-BUF fd and import it into an
   `AVDRMFrameDescriptor` surface so `h264_vaapi`/`hevc_vaapi` encode without a
   CPU copy.
3. **Raw Vulkan/VAAPI path beside wgpu.** Replace the export render spine with a
   second renderer that owns VkImages and DRM modifiers. Refused for the same
   reason ADR 0015 refused a second Metal compositor.

## Decision

Option 1 stays. Option 2 is deferred with the evidence above rather than
half-implemented in the main export path:

- wgpu 25.0.2 exposes no external-memory/DMA-BUF export API (`wgpu-hal` has no
  `VK_EXT_external_memory_dma_buf` import/export surface for this build); doing
  it requires unsafe raw Vulkan allocations and a second memory owner beside the
  render spine.
- Intel iHD + Mesa ANV require negotiating DRM format modifiers (tiling,
  `DRM_FORMAT_MOD_INVALID` vs `I915_FORMAT_MOD_*`) between the Vulkan image,
  the DMA-BUF fd and the VAAPI surface; a modifier mismatch fails at
  allocation or silently produces a different layout, and this host has no
  automated lane that can prove fence/ownership correctness across drivers.
- The measured 73–86 % share includes `encode` packet draining and, for
  HEVC 10-bit, a GPU already 96 % busy (the hardware encoder itself), so even a
  perfect zero-copy handoff cannot remove all of that time; the CPU copy is
  only one component.
- The portable alternatives already landed in Phase 2: GPU NV12/YUV10
  conversion (removes swscale and the 8.3 MB RGBA frame), queued readback
  (`PendingNv12Planes`/`PendingYuv10Planes`), and a bounded render-ahead queue.

## Consequences

- The export path remains portable and byte-stable on all backends; no driver
  specific DMABUF negotiation is shipped.
- Reopen this record if wgpu exposes external-memory export in the pinned
  version, if a supported Linux-only export crate is added, or if a real 4K/8K
  VAAPI workload shows the readback copy dominates after the GPU encoder is no
  longer saturated. The acceptance bar for reopening is a same-frame A/B with a
  clean fallback path and a fence/ownership lane on this host.
