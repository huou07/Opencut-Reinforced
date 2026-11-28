# A shader that draws

Date: 2026-11-29

Host: `debian` (Intel UHD 770, Vulkan, Mesa 25.0.7).

Increment: the third layer of capability-matrix row 130 — the render path. A shader a
project holds can now be drawn over a picture.

## What was built

| Piece | Where | What it does |
|---|---|---|
| the contract, tightened | `crates/or_render/src/shader.rs` | one `texture_2d<f32>` at `@binding(0)`, at most one uniform at `@binding(1)`, every binding in `@group(0)` |
| the fixed vertex stage | `USER_SHADER_VERTEX_STAGE` | one full-screen triangle, so a person writes colour and not geometry |
| the assembly | `assemble_user_shader` | the only place a user source is pasted into anything, and only after it is checked |
| the pipeline | `build_user_shader_pipeline` | compiles it, and reports a device refusal as `UserShaderError::Invalid` using an error scope |
| the cache | `RenderDevice::user_shader_pipeline` | one compile per source, keyed by the whole source |
| the draw | `RenderDevice::render_user_shader` | picture in, picture out, through that pipeline |
| the verb | `or effects render-shader` | so a person can see what they wrote without a project |

## Why the contract had to be tightened first

The first version allowed a texture anywhere at any binding. That is a shader the
renderer cannot honestly run: it builds ONE pipeline layout and hands it to every user
shader, so a resource at `@binding(3)` is a resource nothing binds, and the shader draws
whatever the device left there. The rule is now the layout.

`@binding(1)` for the uniform block is the same argument on the other side. Without it a
shader could declare its parameters at `@binding(7)`, pass the checker, and read zeros.

## The two shaders on one device

A pipeline cache is the sort of thing that looks correct in every single-shader lane. The
lane draws two DIFFERENT shaders in one session and requires different pictures:

```
two different shaders drew the same picture; a cache is serving one to the other
```

Proven red by keying the cache on a constant — the identity shader then drew the red one.
This is the failure a cache invites, and it is invisible from any lane that only ever
exercises one shader.

## What the device does that the checker cannot promise

A validated shader can still be refused by a weaker adapter. That case is real and is
reported as `UserShaderError::Invalid` carrying the device's own words, not as a panic and
not as a blank frame. `push_error_scope`/`pop_error_scope` is what makes it catchable: a
pipeline that fails otherwise surfaces as an uncaptured device error some frames later.

## One fixture that taught its own lesson

The refusal lane first used `@fragment fn fs_main() {}` — legal WGSL that writes no
colour. The draw SUCCEEDED and returned a cleared frame, so the lane failed while the code
was right. The fixture is now a source with an unclosed brace, which is the parse failure
the lane claims to test. The rule recorded: a fixture has to be checked for the thing it
asserts about.

## What is NOT claimed

- No effect kind names a shader yet, so nothing in a timeline can use one. **Row 130 stays
  MISSING.**
- Nothing in the app lets a person write a shader; the editor is the next slice.
- The pass is a full-frame rewrite. A shader is not fused with anything, and it does not
  avoid the upload/readback the compositor already pays — this is a path that WORKS, and
  its cost is the same round trip ADR 0021 measured.

## The verb, exercised

```
$ or effects render-shader --source fade.wgsl --output out.png --width 64 --height 36 --json
{
  "bytes_written": 3862,
  "height": 36,
  "output": "/tmp/shtest/out.png",
  "width": 64
}
$ or effects render-shader --source fade.wgsl --output out2.png --input out.png --width 64 --height 36 --json
{ "bytes_written": 3707, ... }
```

The second call reads a PNG back in, so the verb composes: a shader can be tried on a
person's own frame, and the result of one can be the input to the next. `--input` at a
size that disagrees with `--width/--height` is refused with a sentence naming both sizes
rather than resampling silently — a resample would be a picture the person did not hand
over.
