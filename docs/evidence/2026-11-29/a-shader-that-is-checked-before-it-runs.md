# A shader that is checked before it runs

Date: 2026-11-29

Host: `debian`.

Increment: the first layer of capability-matrix row 130 (`Shader authoring`), which was
MISSING with the note "fixed shaders only".

## Why the contract comes before the feature

`docs/architecture/security-boundaries.md` says every imported artifact is untrusted
and validated at its boundary, and that a project file never causes code execution on
open. A user-authored shader is the hardest case in that family: it IS code, it runs on
the GPU, and its language has loops. Building the renderer half first would have meant
a path that runs whatever a file says and a contract bolted on afterwards, which is the
order that produces holes.

So the first shipped piece answers one question: *may this source be drawn at all?*

## What the contract is

| Rule | Why that rule |
|---|---|
| WGSL | the renderer already speaks it; a second language would be a second front end to keep honest |
| parses and validates through `naga` | a shader that would fail at pipeline creation is refused while it is being pasted, not during a render |
| declares `fs_main` as a fragment entry point | that is the name the renderer calls; a shader without it cannot draw |
| no non-uniform storage space, no atomics | a fragment pass that cannot write memory cannot do anything but draw |
| every binding in `@group(0)` | the renderer binds one group; a second would draw from unbound data |
| at most one texture | the shader is given the picture; a second would need a second upload path |
| single-sampled 2D float texture or a uniform | the two resources the pass actually has |
| 64 KiB, refused before parsing | an unbounded source makes every open of that project slower |

The 64 KiB bound is roughly twenty times the largest shader the renderer ships (the
compositor's blend fragment is about 3 KiB), so it is roomy for a real colour operation.

## The defect the lanes found

The first version tested `variable.space != Handle` and refused every uniform — because a
uniform's own space IS `Uniform`, not a handle. Six of seven lanes passed and the
accepted-shader lane failed, which is the useful direction: a contract that refuses
everything correct is a contract nobody can use, and it failed immediately rather than
after the renderer half existed.

## The verb

The check is not GUI-only, because a refusal has to be inspectable: a person writing a
shader needs the reason, and an agent scripting one needs a code.

```
$ or effects check-shader --source tint.wgsl --json
{"accepted": true, "bytes": 412,
 "bindings": [{"group": 0, "binding": 0, "kind": "texture"},
              {"group": 0, "binding": 1, "kind": "uniform"}]}

$ or effects check-shader --source writes.wgsl --json ; echo $?
{"error": {"category": "effects_check_shader",
           "code": "USER_SHADER_OUTSIDE_CONTRACT",
           "message": "this shader does more than draw a picture: `scratch` lives in Storage { access: ReadWrite }, and a shader may only bind resources"}}
4
```

## Lanes

Seven in `crates/or_render/src/shader.rs::tests`:

| Claim | Proven red by |
|---|---|
| a shader that draws one picture is accepted, and reports its bindings in declaration order | the uniform-space bug above |
| a source that is not WGSL is refused with the line it failed on | — |
| a shader without `fs_main` is refused | — |
| a storage buffer is refused | — |
| two textures are refused | forcing the texture count false: the lane accepted both bindings |
| whitespace-only source is refused | — |
| an oversized source is refused before parsing | forcing the size bound false: the lane reported the parse failure instead |
| the verb accepts a drawing and refuses a writer, with the code a caller branches on | `crates/or_cli/tests/semantic_cli.rs::effects_check_shader_accepts_a_drawing_and_refuses_the_rest` |

## What this does NOT claim

- **Row 130 stays MISSING.** A checker is not authorship: nothing in the app lets a
  person write a shader, nothing stores one in a project, and nothing draws one. The
  matrix says so, and this page exists so the next increment starts from a contract
  instead of inventing one.
- A validated shader may still fail to COMPILE on a weaker adapter. That is reported
  as a compile failure — pipeline creation returns an error rather than aborting — but
  it is not prevented, and it cannot be: validation is adapter-independent by design.
- `vs_main` is the renderer's own vertex stage. A user shader supplies the fragment
  half only, so it cannot move geometry.
