# A sweep that wanted an app to say nothing

Date: 2026-11-30
Host: Debian 13, pinned FFmpeg 8.1.3 via `LD_LIBRARY_PATH`.

## What was wrong

`or composition refresh` demanded `--attach` BEFORE it read the ledger:

```rust
let project = required_path(&options, "--project", json)?;
let root = project_root(&project);
let attach = required_path(&options, "--attach", json)?;   // ← unconditionally
let ledger = load_composition_ledger(&project, json)?;
```

Every sibling verb in that family — `list`, `status`, `dependencies`, `watch`, `remove` — accepts
`--project` alone, because they are reads and edits of a file beside the project. `refresh` is the
one that can DRIVE a render, and a render needs the attached app; but the demand was made before
the verb knew whether there was anything to render.

The consequence is the shape that matters. The commonest use of `refresh --all` is *"does anything
need re-rendering?"* — and that question answered

```
$ or composition refresh --project p.orproj --all
--attach requires a path
```

on a project whose every render was current. A refusal about the wrong thing: the person asked a
question about their project and was told about a flag.

## The fix, in two halves

1. **The descriptor is read where it is used**, not at the top. The ledger is read first; if the
   candidate set is empty the verb answers "nothing to refresh" and never opens an app.
2. **The client is opened on the first link that actually has a render to do**, and its
   `describe()` runs there too — it was previously called before the loop, which is a round trip a
   sweep that renders nothing should not pay.

Both halves are asserted, because the lazy open has an obvious failure mode: a client that is
never opened would pass a lane about the no-op case and break the only case that renders.

## The lane

`crates/or_cli/tests/commands.rs::a_composition_sweep_needs_the_app_only_when_a_render_is_due`:

| Step | Claim |
|---|---|
| record a link against a source, render a file, sweep `--all` with no `--attach` | succeeds, `refreshed` is empty |
| edit the source so a render IS due, sweep `--all` with no `--attach` | fails, and the refusal names `--attach` |

**Proven red** by restoring the eager `required_path`/`attached_client` pair:

```
a sweep of current renders refused: {
  "error": { "category": "usage", "code": "INVALID_ARGUMENTS", …
```

## Why it was not caught

`refresh` had lanes, and they all passed `--attach`, because the ones that assert a RENDER has to
have an app. The no-op path had no lane of its own — it was reachable only through the render
lanes, which had already supplied what the defect demanded. That is the general shape: a
precondition hoisted to the top of a function is invisible to every lane that satisfies it.

## What is NOT claimed

`--id` on a link that needs no render still refuses, and still runs only after the ledger is read —
an explicit id is somebody asking about THAT link, and "nothing to do" is the answer rather than a
silent success. The lane does not touch that path.

The attached app is still required for `composition record`'s sibling `refresh` when a render is
due; nothing here makes a render possible without one.
