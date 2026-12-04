# A layer that names a shader

Date: 2026-11-29

Host: `debian` (Intel UHD 770, Vulkan, Mesa 25.0.7).

Increment: row 130, fourth layer — a shader becomes something a LAYER can use.

## What was already there, and what was not

`check_user_shader` could say no to a bad source, a project could store one (schema
16), and `render_user_shader` could draw one over a picture. None of that reached a
timeline: nothing in a clip's settings could name a shader, so the three layers added
up to a feature an agent could use and a person's edit could not.

## What a layer now carries

```json
{
  "shader": {
    "name": "Warm fade",
    "amount_basis_points": 5000,
    "parameters": [250, -1500]
  }
}
```

- **The name**, not an id. `or_core` may not depend on a graphics stack
  (`scripts/check_or_core_deps.py` forbids `wgpu`, and therefore `naga`), so the document
  cannot judge WGSL. It can hold a name; the renderer resolves it. That is the same split
  `LutReference` already had.
- **Integer thousandths**, not floats. Two projects edited the same way must encode the
  same bytes, and `0.1 + 0.2` is not `0.3` in a format that stores what the machine
  rounded to. The renderer divides once.
- **An amount**, because a look at full strength is often the wrong look — the argument
  that already gave a lookup table an intensity.

## The two decisions that took thought

**A name that resolves to nothing draws the layer unshaded.** A shader deleted from a
project must cost one look, not the whole render: refusing the frame would turn a
missing file into "this project will not open". The lane
`a_layer_naming_a_shader_the_project_lacks_still_loads` holds that down.

**A shader that resolves but will not compile IS reported.** The opposite case, and the
reason for the asymmetry: a person editing a shader must see why their edit did not
land, so the failure travels as `VISUAL_PROCESS_FAILED` carrying the checker's own
words.

**The mix is premultiplied.** A straight-alpha lerp pulls the colour of a transparent
neighbour into a visible pixel and leaves a dark fringe on every soft edge — and a title
with a shader on it is exactly the layer with soft edges.

## Two real defects the lanes found

1. **The renderer skipped a shader-only layer.** `rgba_frame_needs_processing` was the
   predicate that decides whether a decoded frame is graded at all, and it did not know
   about a shader. A clip whose ONLY look was a shader never entered the processor, so
   the shader was silently not drawn. This is the tenth decision that predicate has had
   to be taught, and it is kept as a comment on the function. The text path had the same
   shape — `clip.shader.is_none()` had to join the shortcut's condition.
2. **`shader.remove` could have orphaned a layer.** The command refuses while any clip
   still names the shader, exactly like a sequence a compound clip draws; the lane
   `a_shader_a_layer_still_draws_cannot_be_removed` builds the layer through the public
   `insert_timeline_clip_content` command, so it cannot pass on a model no command
   produces.

## A note on how this slice was built

The first attempt at adding the field to `VideoClip` inserted `shader: None` into every
line that ended in `VideoClip {` — including two function SIGNATURES — and the tree had
to be restored from `git show HEAD:`. The second attempt used the compiler's own error
list as the work list, which is slower and cannot corrupt a signature. Recorded because
the failure mode is not obvious from the text: a brace-keyed text edit cannot tell a
struct literal from a block that begins the same way.

## What is NOT claimed

- **The app has no editor.** A person cannot write, paste or pick a shader in the
  window. The feature is reachable from `or timeline add-shader|set-shader|remove-shader`
  and from the model, and **row 130 therefore stays PARTIAL**.
- No shader is fused with an effect or with another layer's shader, and the draw pays
  the same upload/readback the compositor already pays.
- A shader cannot read a second picture, a buffer, or anything outside the one uniform
  block; that is the contract, not an oversight.
