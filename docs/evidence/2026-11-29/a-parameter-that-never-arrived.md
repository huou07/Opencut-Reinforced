# A parameter that never arrived

Date: 2026-11-29

## The defect

`or effects render-shader` is the verb that draws a shader over a picture so a person can
see what they wrote. It was added with this call:

```rust
let drawn = renderer
    .render_user_shader(width, height, &picture, &source, &[])
    .map_err(...)?;
```

That `&[]` is an empty uniform buffer. The renderer's `render_user_shader` takes
`parameters: &[f32]` and writes them into the shader's parameter slot, so a shader that
declares a uniform read **zero for every value** — and the verb returned success, wrote a
PNG, and reported its size.

For a gain shader that is a black frame. For a tint shader it is one colour. Nothing
failed. The lane that shipped beside the verb
(`effects_render_shader_writes_a_picture_of_the_requested_size`) checks the PNG signature,
the size, the round trip and a refusal — all of which a shader drawing nothing passes.

## Why it survived

The verb had no way to TAKE a parameter. `Options` already had a repeatable-flag mechanism
(`parse_with` plus `Options::all`, used for `--clip a --clip b`), and the verb never
registered a flag with it. So there was no argument a person could pass that would have
revealed the empty slice, and no test could have expressed the difference.

A feature that cannot be exercised is not a feature that works; it is a feature nobody has
asked to do its job yet.

## The fix

`--parameter F` is repeatable, one float each, in declaration order:

```
or effects render-shader --source gain.wgsl --output out.png --parameter 0.25
```

`fn parse_shader_parameters` bounds the count at the renderer's own slot count
(`or_render::shader::MAX_USER_SHADER_PARAMETER_BYTES / 4` — sixteen) and refuses a value
that is not a finite number, both with a sentence naming `--parameter` rather than a device
error. Bound refused at the verb because the sentence is what a person acts on.

## The lane that would have caught it

`effects_render_shader_passes_its_parameters_to_the_shader` draws a `texel.rgb * params.gain`
shader **twice** through the verb — at a gain of 1.0 and at 0.25 — and requires the two PNGs
to differ. It also draws at 0.25 twice and requires the bytes to be identical, so the
fixture is proved stable before the difference is allowed to mean anything. A shader that
ignores its uniform draws the same picture both times, which is exactly the bug.

**Proven red** by restoring `&[]`:

```
assertion `left != right` failed: a gain of 1.0 and a gain of 0.25 drew the same bytes,
so --parameter never reached the shader
```

## One thing the fixture had to learn

The uniform must be declared as a **struct**:

```wgsl
struct Gains { gain: f32 }
@group(0) @binding(1) var<uniform> params: Gains;
```

The first fixture used `var<uniform> gain: f32` and the checker refused it:
`USER_SHADER_OUTSIDE_CONTRACT — "a shader may bind a texture or a uniform, nothing else"`.
That is correct and worth writing down: the classification reads the binding's TYPE, and
only a struct is a uniform block. The buffer holds sixteen floats and a shader addresses one
of them as a member. A lane whose fixture the product refuses proves nothing about the
product, which is the same lesson the VHS slice learned about an out-of-range shift.

## What this does NOT claim

- **Not that every shader is now reachable from the CLI.** A shader with no uniform ignores
  `--parameter`, and one whose uniform is a matrix needs sixteen values that mean something
  only in that shader's own convention.
- **Not that the GUI passes parameters.** The inspector writes a `ShaderReference` with
  `parameters_milli`, and that path was already tested; this slice is the standalone verb.
