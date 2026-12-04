# A shader a person can write

Date: 2026-11-29

Host: `debian` (Intel UHD 770, Vulkan, Mesa 25.0.7).

Increment: row 130, fifth layer — the window. This is the layer that closes the row.

## Why the editor is not decoration

The four previous layers made a shader storable, checkable, drawable and nameable by a
layer. Every one of them was reachable from `or` and from the model, and **not one was
reachable from the window**: a person could not write a shader, could not see which ones
their project held, and could not apply one to a clip. A feature whose only user is an
agent is not a feature of an editor.

## What the window now has

- **The inspector's SHADER row**, directly after the lookup table, because a shader is a
  look and the look order is table-then-shader. It offers the project's own library, a
  strength slider, and **Edit shader** / **Write a shader**.
- **`ShaderEditorDialog`** — a name, and the source in a monospace multi-line field.
  Three decisions worth naming:
  * **A starting source is offered**, because an empty field teaches nothing about what
    the renderer binds. It defines `fs_main`, which is the entry point the renderer calls.
  * **A nameless shader cannot be saved.** The picker offers NAMES, so a shader with no
    name is a shader a person cannot choose — the row that stores it would be a row nobody
    can apply.
  * **Remove is offered only for a shader the project holds.** A New dialog with a Remove
    button would be a button that cannot mean anything.
- **The library is reloaded after every write**, because the picker offers what the
  project holds: a dialog that wrote a shader the list never learned about would leave a
  person looking at their own work missing from the menu. The same reload clears a layer's
  reference when the name it held no longer exists, so a rename cannot leave a clip
  pointing at a name that draws nothing.
- A refusal from the engine is shown **beside the picker** rather than swallowed: the two
  codes that reach here are `SHADER_NOT_FOUND` (a name the project lost) and
  `SHADER_IN_USE` (a removal a layer still needs).

## The one defect the suite found

`ProjectTimelineVisualSettings.copyWith` did not carry the four new fields, and
`apps/or_app/test/visual_settings_copy_test.dart` failed on the class:

```
every copyWith states every field of its class
```

That is the defect this project has already made three times by hand — a drag that rebuilt
the value from the fields its author thought about, and therefore cleared a mask, a key,
a grade. The lane exists so the fourth time is caught by a machine, and it was. **This is
why the copy lane is worth its cost**: it fired on the very increment that added the
fields.

## What is NOT claimed

- No shader is fused with an effect or with another layer's shader.
- The editor does not validate WGSL as you type; it stores what you wrote and the
  renderer reports a source it cannot compile where the layer is drawn.
- A shader still takes exactly one picture and at most one uniform block. That is the
  contract, and it is checked before a project ever holds a source.

Row 130 is **EXISTING_GOOD** after this increment: a person can write a shader in the
window, hold it in the project, name it from a layer, and see it drawn.
