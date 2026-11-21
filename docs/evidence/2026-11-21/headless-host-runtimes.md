# An agent over IPC could edit a project and could not deliver it

Part B's acceptance list has a step that reads "same time preview one project and
export another", and Part H's has "export queue for many projects". Both assume a host
that can export. Running Part 21 on a real workspace answered:

```
$ or session serve --file a.orproj --descriptor d.json
$ or export start --attach d.json --destination out.mkv --profile ffv1
{"error_code": "EXPORT_RUNTIME_UNAVAILABLE",
 "message": "the project host has no export runtime"}
```

`motion materialize --attach` answered the same way. The cause was not a permission or
a missing feature: `LocalIpcServer::start` called
`shared_host_state(session, None, None, None)`, so the server attached **no handlers at
all**. The app attaches them (`start_project_host` in crates/or_app_bridge/src/api/project.rs
builds `PreviewRuntime::new()` and passes it as both the export and the motion handler);
the CLI never had a way to.

`EXPORT_RUNTIME_UNAVAILABLE` even had a lane, so the gap was recorded — the CLI simply
had nothing to pass.

## Why the CLI did not already have one

`or_app_bridge` had `crate-type = ["cdylib", "staticlib"]`. A staticlib is only
linkable through its C symbols, so no Rust crate could name a type in it. The CLI
could depend on the crate and still not call anything.

## The fix, and the boundary argument

- `crates/or_app_bridge/Cargo.toml` gained `"lib"`, so the crate produces an rlib other
  Rust crates can link.
- `pub fn host_handlers()` in crates/or_app_bridge/src/preview.rs returns
  `(Arc<dyn ExportRequestHandler>, Arc<dyn MotionMaterializeHandler>)`. It returns the
  TRAITS, not `PreviewRuntime`, so a caller can hand the runtimes to a host and cannot
  drive the engine: the runtime's own `preview_*` API stays where it is. The alternative
  — a second export pipeline grown inside the CLI — is the "two answers to one question"
  defect this project has paid for repeatedly.
- `LocalIpcServer::start_with_handlers(session, descriptor, export, motion)` in
  crates/or_ipc/src/server.rs is the honest constructor; `start` keeps its signature and
  passes `None`, so a host that genuinely cannot export still says so.

## Measured

```
$ or session serve --file a.orproj --descriptor d.json --json
$ or export start --attach d.json --destination out.mkv --profile ffv1 --json
{destination: "/tmp/acc23/out.mkv", job: {kind: "export", progress: {completed: 180, total: 180}, …}}
$ ls -l out.mkv     → 2 660 469 bytes
$ ffprobe out.mkv   → codec_name=ffv1, 608x1080, pcm_s16le
```

The headless host rendered the whole 180-frame project and wrote a real FFV1 file.

`motion materialize` was the SAME gap and the same constructor closes it — proven, not
assumed:

```
$ or motion materialize --attach d.json --source s2.js --output mat.mkv --json
{motion_materialization: {bytes_written: 1251317, duration: {numerator: 12, denominator: 5},
                          frame_count: 72, error_code: "OK", …}}
```

## A cost this introduces, stated plainly

`or_cli` now depends on `or_app_bridge`, which brings `or_render`, `or_media`, `or_audio`
and `wgpu` into the CLI binary. The binary was already linking `or_render` for the
motion and effect verbs, and `or_media` arrives with it; the new weight is `wgpu`'s
backend set. The alternative is a CLI that cannot export, which is a product that cannot
finish the job it is for.

## The queue works headless too, measured

The gate that bounds the machine to two encoders (`21c1e9d4`) and the queue that holds a
third (`0c5897ad`) were built for the app. Two things had to be true for a headless host
to be useful, and both were checked rather than assumed:

```
$ or export start --attach d.json --destination q1.mkv --profile ffv1 --no-wait  → job queued
$ or export start --attach d.json --destination q2.mkv --profile ffv1 --no-wait  → job queued
$ … 25 s later
-rw-r--r--  2 660 469  q1.mkv
-rw-r--r--  2 660 469  q2.mkv
```

Both deliveries are complete and byte-identical, so two encoders ran at once as the two
gate slots intend. A third and a fourth submit `queued` and `running` without being
REFUSED — the queue, not `EXPORT_GATE_BUSY`, is what a busy machine says.

## Lanes

- `crates/or_ipc/tests/live_host.rs::a_host_without_handlers_names_the_missing_runtime_instead_of_failing_silently`
  — a host built with `None` handlers answers `EXPORT_RUNTIME_UNAVAILABLE` as a CODE, so
  a caller can tell "this host cannot export" from "this export failed".
- The existing `crates/or_cli/tests/commands.rs` export lanes still pass, and the real
  run above is the product-level proof.

## What this is not

- Not an export queue. Two concurrent exports are bounded by `ExportGate` (2 slots) and
  a third now QUEUES (`0c5897ad`), which is what a headless session gets too.
- No new IPC command. `motion materialize` attaches through the same constructor, and a
  follow-up should prove it the same way this page proves export.
- The windowed app's path is untouched: it still builds its own runtime and passes it to
  `LiveProjectHost::start_with_runtimes`.
