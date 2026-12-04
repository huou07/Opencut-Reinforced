# A shader a project can hold

Date: 2026-11-29

Host: `debian`.

Increment: the second layer of capability-matrix row 130 — the project format gains
held shaders, schema version **16**.

## Where the shader lives

Once, on the document, addressed by id. Not inside the effect that uses it.

Two clips may use one shader, and a copy per clip is a copy that drifts: editing "Warm
fade" on one clip would leave the other clip drawing the old one while both claim the
same name. This is the same argument that made a sequence a reference
(`docs/adr/0020`'s sibling decision for row 37), and it is the same defect shape.

## What the document judges, and what it refuses to

| The document decides | The document does not decide |
|---|---|
| the name is non-empty after trimming, and within `MAX_SHADER_NAME_BYTES` | whether the source is valid WGSL |
| the source is non-empty, and within `MAX_SHADER_SOURCE_BYTES` | whether the shader draws anything |
| no two shaders share one id | whether the adapter can compile it |
| no more than `MAX_HELD_SHADERS` | what its bindings mean |

The split is not a preference, it is the boundary. `scripts/check_or_core_deps.py`
forbids `wgpu` and everything derived from it inside `or_core`, and the WGSL front end
(`naga`) arrives through `wgpu`. Putting the checker in the data layer would install a
shader compiler in the crate that owns user data — the one crate whose whole purpose is
to be replaceable-independent of the renderer.

So the document stores what a person WROTE, and the renderer decides whether it can be
drawn. A project holding a shader this build cannot compile still opens; the failure
appears when it is drawn, with the checker's own code.

There is one lane that asserts the refusal direction explicitly: a source that is
`this is not wgsl at all` is **stored**. If the document ever grew a WGSL parser, that
lane would go red, which is the point.

## The format

Version 16 is version 15 plus `shaders`. A new payload type, not a field on the old one,
because `ProjectStateV9` carries `deny_unknown_fields` — adding a key in place would
make every project holding a shader read as DAMAGED to a version 15 build instead of as
a newer writer's file.

`shaders` is omitted when empty, so a project that never authored one writes
byte-identical JSON to a version 15 file apart from the number itself.

## The defects the lanes found

1. **The encoder wrote two shaders under one id.** The reader refused duplicates; the
   writer did not, so this build could produce a file it would reject. Found by the
   duplicate-id case in the storage lane, which asserted the encoder refuses and got a
   perfectly valid-looking document with two identical ids in it. The check now runs in
   both directions.
2. **A version 16 file reported its damage as "version 15 data is invalid".** The new
   reader delegates to the version 15 reader, which names its own version — so four
   damage lanes reported a version the writer never produced. Renamed at the seam, and
   the encoder's own refusals now name the version it writes rather than the version a
   check first appeared in.

Both were caught by lanes that already existed and asserted a version-specific answer;
neither would have been visible from a green suite that only counted passes.

## What is NOT claimed

- Nothing draws a shader yet. There is no effect kind that names one, no render path
  that compiles one, and no editor. **Row 130 stays MISSING.**
- The document does not validate WGSL and never will: that is the renderer's contract
  (`check_user_shader`, committed in `bb000d5f`).
