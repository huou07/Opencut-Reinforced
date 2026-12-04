# The verb an agent asks "what can this build do" answered three bootstrap ids

Revision: after `b716efaa`, macOS (Apple M5), 2026-11-18.

## What was wrong

`or capabilities --json` returned:

```
core.app_info, core.health, core.capabilities
```

An agent that starts where the docs tell it to start learned that the core could identify
itself, report its health, and list its capabilities. Nothing about the project file, the
timeline, media, export or the job pool — the things the CLI's own `or commands --json`
would show it, but only if it knew to ask.

The list was not stale by accident. **Both lanes that covered it asserted the array
literal**:

- `crates/or_core/src/lib.rs`, `capabilities_are_unique_and_limited_to_implemented_core_api`
  → `assert_eq!(ids, ["core.app_info", "core.health", "core.capabilities"])`
- `crates/or_cli/tests/commands.rs`, `capabilities_json_contains_only_bootstrap_capabilities`
  → the same three, and the test's NAME said "only bootstrap capabilities", so the
  restriction was the intent.

A lane that restates the implementation cannot notice that the implementation is wrong.
This is the same shape as the golden that asserted a directory was absent for a reason
unrelated to its claim, and the filter lane whose data made both branches equal.

## The change

`CORE_CAPABILITY_IDS` in `crates/or_core/src/lib.rs` is now a grouped, commented list of
twenty ids: bootstrap, project files (read/write/recovery/audit/history), timeline
(read/edit/animation), media (read/write/probe), export (profiles/start/jobs), and
background work (ownership/priority/progress).

Verified through the shipped binary:

```
$ target/debug/or capabilities --json
20 capabilities
core.app_info, core.health, core.capabilities, project.read, project.write,
project.recovery, project.audit, project.history, timeline.read, timeline.edit,
timeline.animation, media.read, media.write, media.probe, export.profiles,
export.start, export.jobs, jobs.ownership, jobs.priority, jobs.progress
```

## Lanes

Three, and the point is that none of them restates the array.

1. `capabilities_describe_the_surfaces_clients_test_for` (or_core) — unique ids, every
   version ≥ 1, more than three entries, seven named surfaces present, every id shaped
   `<surface>.<action>`.
2. `each_surface_has_an_entry_point_that_exists` (or_core) — the list's risk after this
   change is the opposite of the old one: claiming a surface that is not there. Each
   surface is bound to an entry point taken AS A FUNCTION VALUE, so renaming or deleting
   one is a compile error rather than a capability that answers to nothing. The lane also
   checks the other direction: no id names a prefix with no declared entry point.
   **Proven red** by adding `nonsense.surface` to the list: `nonsense is listed but no
   entry point is declared for it`.
3. `capabilities_json_describes_the_surfaces_a_client_tests_for` (or_cli) — the same
   properties observed through the shipped verb, so a core list that never reached the
   output would still fail.

## What this does not do

- **It does not replace `or commands --json`.** Capability ids are what a client
  feature-tests (does this build accept a timeline edit); `commands` is what it can
  invoke. The two are different questions and both have to be answerable.
- **It does not version-gate anything.** Every id is version 1 and no code compares
  versions; the field exists so a future change can be told apart from the current one,
  and pretending otherwise would be the same defect in a new place.
- `capabilities()` is not what the GUI reads to decide what to offer; the bridge passes the
  same list through (`crates/or_app_bridge/src/api/mod.rs`) and its lane compares it to the
  core's, so the app and the CLI agree, but no app behaviour is derived from it.
