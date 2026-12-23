# Specification — Installed agent workspace

Status: READY
Last reviewed: 2026-12-22

Scope: the workspace the assistant opens by default — its index, guides, skills and
tools, how the app installs and versions it, how it binds to the open project, and
the bounds on what it may write. It does not govern the assistant transport
([assistant spec](../assistant/spec.md)) or the development skills under
`tooling/dsh-or-skills/` ([skills.md](../../../operations/skills.md)).

Owning documents: [agent-workspace.md](../../../features/agent-workspace.md); the
workspace's own index is
[`tooling/or-agent-workspace/AGENTS.md`](../../../../tooling/or-agent-workspace/AGENTS.md).
Implementation: `tooling/or-agent-workspace/` (source tree, bundle build, tools,
tests), `apps/or_app/assets/agent_workspace/bundle.json`,
`apps/or_app/lib/assistant/agent_workspace.dart` (parse, install, runtime files),
`assistant_controller.dart` (workspace mode), `assistant_settings.dart`.

## Purpose

The agent must start in a known, app-installed directory whose index routes it to
the one guide a task needs, with a CLI bound to this build and no path by which it
could corrupt a project file.

## User-visible behaviour

- The assistant opens in the installed agent workspace and can name the open
  project through `project.json`.
- Settings offers three workspace modes: agent workspace (default), project
  folder, or a chosen folder; the choice is a local preference.
- A guide the person edits by hand survives until the bundle version changes.
- Outputs and notes go to `work/` and are never overwritten by an app update.

## Requirements

- **R1** The session starts in an app-installed workspace, not in the project
  folder. The workspace is a normal readable/writable directory.
- **R2** Its `AGENTS.md` is an index with one routing entry per guide, skill and
  tool, carrying the task trigger and the exact path — the same contract as this
  repository's routing.
- **R3** The tree holds `AGENTS.md`, `docs/` (one guide per operating concern),
  `.agents/skills/` (task skills discovered by the harness provider), `tools/`
  (`or` plus the production tools), `scenes/`, `templates/video-pipeline/`,
  `templates/cinematic-story/`, `templates/styles/` and `work/`.
- **R4** The bundle is compiled into the app and packed into
  `apps/or_app/assets/agent_workspace/bundle.json`; `node --test` fails when the
  checked-in bundle drifts from the source tree.
- **R5** Bundle paths are validated at parse time: absolute paths, `..` segments
  and platform separators are refused, so an asset can never write outside the
  install folder.
- **R6** A bundle carries a version. While the version is unchanged a missing
  framework file is restored and an existing one is left alone; when the version
  changes every framework file is refreshed and `work/` plus any unlisted file
  survives. Framework files are app-owned.
- **R7** `tools/or` is regenerated on every connection, quoted for paths with
  spaces and made executable where the platform supports it, so moving the
  checkout or rebuilding the CLI cannot leave a stale path.
- **R8** The CLI is resolved in order: an explicit setting, a checkout
  `target/{debug,release}/or`, then the sibling copy inside a packaged bundle
  (`Contents/MacOS/or`), so the assistant keeps working after the `.app` is moved.
- **R9** The workspace never holds canonical project state. `project.json` carries
  `descriptor_path`, `app_support_path` and `motion_library_path`; `--attach
  project.json` follows the descriptor on every call, and the assistant session
  pointer is what the `tools/or` CLI reads.
- **R10** No secret is written into the workspace; the pointer carries paths, never
  the auth token.
- **R11** Every project edit has a validated CLI verb. Microphone recording, cloud
  narration and the speech-model picker stay app-only because they are capture or
  provider surfaces, not project edits. A verb MUST also be DISCOVERABLE from the
  two places an agent learns the surface without documentation: the `--help` block
  for its noun, and the refusal an unknown action prints. Those two MUST name the
  same set — the refusal is what an agent reaches by guessing, so a verb omitted
  from it is a verb that agent never discovers, however well it works. `or timeline
  plan` was in the help and in the dispatch and missing from the refusal list,
  which is why an agent that typed `or timeline plans` learned a surface without
  the one verb the render-plan guides tell it to use.
- **R12** The tools are model-free except transcription: narration uses the system
  voice and music is synthesised, so quality is bounded by those local providers.
- **R11b** The same rule one level down, for nested sub-actions and for verbs that
  take no option at all. A nested group (`or motion asset`, `or assets user`,
  `or effects presets`, `or effects transitions`) MUST refuse an option none of its
  sub-actions take rather than accepting and dropping it, because a caller that
  filters a listing and receives every row has been told "there is only one row",
  which is worse than a refusal. `effects presets list` and `effects transitions
  list` never consulted the parser at all, so `presets list --query TEXT` answered
  with the whole store. A reading verb therefore MUST pass its arguments through the
  same option parser the writing verbs use, with no flags declared.

- **R13** A project-folder or chosen-folder workspace has no `project.json`
  pointer, so the CLI attach guidance applies only to the default workspace and
  those sessions fall back to the MCP tools.
- **R14** The workspace is shared by every project this app opens; there is no
  per-project workspace or per-project library.
- **R15** Installed skills are model-invocable only; there is no separate
  user-invocable workspace command list.
- **R16** No rendered production content and no container metadata ship in the
  bundle.
- **R17** The index MUST route every new session to `docs/project-context.md`,
  and that guide MUST require reading the project Agent Context before editing,
  then querying bundled sources or project sessions when relevant. It is the one
  guide for the portable bundle, source write/extract and session import.

## Data model and invariants

- The bundle is `{version, files: {path: content}}` with normalised relative paths.
- `project.json` is app-written and points at the live descriptor; it is not
  authoritative for project content.
- `work/` is user space; `docs/`, `.agents/skills/`, `tools/` and `templates/` are
  framework space.
- A skill's declared name equals its directory name and is kebab-case.

## Component responsibilities and contracts

- `tooling/or-agent-workspace/build.mjs` packs the bundle and stamps its version;
  `isRuntimeFile()` marks `tools/or` as staged rather than committed.
- `apps/or_app/lib/assistant/agent_workspace.dart` parses, validates and installs;
  it decides restore-vs-refresh from the version.
- `assistant_controller.dart` resolves the workspace mode and writes the session
  pointer.
- The workspace's own `docs/docs-maintenance.md` states the index contract for its
  maintainers.

## Errors, cancellation and recovery

- A bundle with an escaping path is refused before anything is written.
- A failed install leaves the previous workspace usable rather than half-replaced.
- A missing framework file is restored on the next connection while the version is
  unchanged.
- A stale `tools/or` is impossible by construction (R7); if the CLI cannot be
  found at any resolution step, the assistant reports the fix.

## Performance and resources

- Installation is a bounded file write into one folder on assistant
  initialisation; it must not block the first frame.
- The bundle is compiled into the app, so no network fetch is involved.
- Workspace size is bounded by the shipped tree plus whatever the person puts in
  `work/`.

## Cross-platform behaviour

- Paths are normalised and validated for all three desktops; a Windows workspace
  gets a batch wrapper (`tools/or.cmd`) the agent can run, and a POSIX workspace
  gets an executable script.
- The packaged bundle places the CLI beside the app executable on every desktop.
- Android has no assistant and therefore no workspace.

## Acceptance criteria

- **AC1** A bundle path that escapes the workspace is refused.
- **AC2** A version-unchanged install restores a missing framework file and leaves
  an edited one alone; a version bump refreshes framework files and keeps `work/`.
- **AC3** Runtime files bind the workspace to the app: `project.json`, the session
  pointer and `tools/or` carry the right paths.
- **AC4** A CLI path with spaces and quotes is shell-quoted correctly.
- **AC5** A Windows workspace gets a batch wrapper the agent can run.
- **AC6** The bundled asset carries the index, guides, skills and tools, and the
  checked-in bundle matches the workspace source.
- **AC7** The workspace index routes every guide and skill.
- **AC8** Every skill declares a kebab-case name equal to its directory.
- **AC9** The scaffold writes a scene the v1 envelope accepts; music writes a valid
  quiet stereo WAV bed and refuses an unknown mood without writing a file;
  voiceover validates a script, refuses a duplicate scene id and writes nothing on
  a plan-only run.
- **AC10** No rendered production content or container metadata ships in the
  bundle.
- **AC11** For every noun with an action list, the documented verbs and the verbs
  named in a refusal are the same set, checked in BOTH directions through the
  shipped binary: every documented verb MUST dispatch (and answer its own scoped
  `--help`), and a refusal MUST name every documented verb. The check MUST read the
  help OUTPUT rather than restating a constant in source, because a lane that read
  the same constant twice would agree with itself. It MUST cover every such noun,
  not the one that happened to break: `or project` omitted `audit` and `receipt`
  and `or effects` omitted `transitions` while both verbs dispatched. A noun that
  prints no help block of its own, and a nested noun with no scoped help, are
  OUTSIDE the check and MUST be named as such rather than silently skipped.
- **AC11a** A word `or` does not take at all MUST be refused in one screen, naming
  the word, the verb that was meant, and the words `or` DOES take. The list MUST be
  derived from the usage block the CLI already carries (`bootstrap_words()`), never
  restated beside it, because a second list is the defect this project has paid for
  twice. The refusal MUST stay small (under 1 000 bytes): the shipped answer to
  `or projet` was 18 831 bytes, because it appended the whole 18 806-byte usage
  block after one line. A word after a verb MUST be called an argument and a flag
  before one MUST be called an option, since calling both a command sends a person
  looking in the wrong place. The check MUST ask the binary whether every word its
  refusal lists is a verb that answers `--help`, so the list cannot advertise a word
  the CLI does not have.
- **AC11b** Every nested sub-action MUST refuse an option it does not take, proven
  by one unknown flag per sub-action through the shipped binary: a sub-action that
  answers anything but `unknown option: --bogus-flag-probe` is parsing nothing. The
  check MUST name every nested group (`motion asset`, `assets user`,
  `effects presets`, `effects transitions`) so a group added later joins it rather
  than being discovered by a caller whose filter was silently dropped.

- **AC12** The same two-direction rule applies one level down, to the FLAGS a verb's
  usage line prints: every flag a `--help` line prints MUST be a flag that verb
  accepts, and every flag a verb accepts SHOULD be printed on its own line. Both
  directions MUST be checked through the shipped binary, and both MUST read the help
  OUTPUT. The probe MUST name a flag ALONE rather than with a value, because a
  boolean flag's absent value is otherwise reported as the unknown token and the
  survey fills with false positives. A verb that accepts a flag only to refuse it
  with a longer sentence is a legitimate case (`follow-motion --attach` explains
  that the decoder lives in the running application) and MUST document the flag
  rather than being excepted.

- **AC15** Every code a TIMELINE or MEDIA command can return MUST have a sentence in
  the app's one table, and that sentence MUST name the move that resolves the refusal
  rather than restate the engine's fragment: "clips overlap" is a description, and a
  person holding a clip needs "move it, or trim the clip it runs into". The set MUST be
  enumerated from `operation_error_code` — the function that decides every code path
  that reaches the window — and the lane MUST assert both halves: the sentence is
  present, and the engine's text did not win. A code with no sentence is a refusal
  that reaches a person as lowercase engine prose, which is the shape this round
  found twenty of.

  The set MUST be derived from the source rather than restated: `OperationErrorCode`
  serialises with `SCREAMING_SNAKE_CASE`, so a variant's NAME is the code it publishes,
  and the lane MUST read the variant list and the app's table and compare them. A lane
  that hard-codes the twenty passes for ever while the twenty-first reaches a person as
  engine prose — which is exactly how the first twenty got there. The comparison MUST
  fail for the RIGHT reason: the count is a floor, so a new code reports
  "a person would read the engine's own words for [...]" and not a mismatch about
  arithmetic.

  The rule covers the PROJECT HOST's own refusals as well as a command's: a host that
  is closing, that lost its lock or that was replaced under an attachment is an ordinary
  desktop event, and "project host is closing" beside a save button that has already
  been pressed is not an answer. A code the project API can refuse with MUST have a
  sentence, and the lane that holds it MUST scan the API for project-level literals
  rather than model the functions that write them — the export table's first extractor
  modelled its shapes and missed half the codes.

- **AC11c** Every command id `or commands --json` publishes MUST answer
  `--help` with the usage line of the verb that implements it. An id is what the
  catalog hands to a planner, an MCP client and the agent guides; an identifier the
  program gives away that answers `no help for …` one command later is the same
  defect as printing a group path and refusing it. Where the id and the verb cannot
  be derived from each other by spelling — they collide on a word, or share none —
  the pairing MUST be written down once beside the usage block, and a lane MUST
  fail when the catalog gains an id with no pairing or a pairing names a verb with
  no line. Measured 2026-12-08: all forty-one ids were refused while their verbs
  worked — and so were all eleven ids `or queries --json` publishes, on the reading
  half of the same catalog. A query id is what a planner or an MCP client is handed,
  so the pairing table MUST cover both catalogs, and a lane MUST fail when either
  catalog gains an id with no pairing or a pairing names an id the catalog dropped.

  **An id MUST also be INVOCABLE, not merely documentable.** Measured 2026-12-08, one
  step after the help half was fixed: `or timeline.clip.insert …` answered
  `unknown command: timeline.clip.insert` while `or timeline insert-clip …` ran, so the
  identifier a planner was handed was refused the moment it was used. The CLI MUST
  rewrite a whole first argument that is a published id into the verb path that
  implements it, through the SAME pairing table `--help` reads (so an id cannot be
  invocable and undescribed, or described and inert), and MUST leave everything else
  alone: a verb path already spelled correctly is untouched, and a word that merely
  contains a dot (`version.1`) is still refused as an unknown command. A lane MUST run
  every id from both catalogs and fail on `unknown command`.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1, AC2 | `apps/or_app/test/agent_workspace_test.dart::a bundle refuses paths that escape the workspace` and the install-mode tests at `:47`, `:76`, `:96` | unit |
| AC3, AC4, AC5 | `apps/or_app/test/agent_workspace_test.dart::{runtime files bind the workspace to the app, a CLI path with spaces and quotes is shell-quoted, a Windows workspace gets a batch wrapper the agent can run, the bundled asset carries the index, guides and skills}` | unit |
| AC6 | `tooling/or-agent-workspace/test/bundle.test.mjs::{the checked-in bundle matches the workspace source, the bundle carries the index, guides, skills and tools}` | node |
| AC7 | `tooling/or-agent-workspace/test/bundle.test.mjs::AGENTS.md routes every guide and skill` | node |
| AC8 | `tooling/or-agent-workspace/test/bundle.test.mjs::every skill declares a kebab-case name equal to its directory` | node |
| AC9 | `tooling/or-agent-workspace/test/bundle.test.mjs::the scaffold writes a scene the V1 envelope accepts`; `tools.test.mjs` music/voiceover cases | node |
| AC10 | `tooling/or-agent-workspace/test/bundle.test.mjs::{no rendered production content ships in the bundle, no hidden container metadata leaks into the bundle}` | node |
| AC11 | `crates/or_cli/tests/commands.rs::the_timeline_help_and_its_refusal_name_the_same_surface` and `::every_noun_help_and_refusal_name_the_same_surface` — parse each noun's `--help`, assert every documented verb answers its own scoped help, and assert the refusal names every one, over `project`, `media`, `motion`, `workspace`, `export`, `assets`, `effects` and `composition`. **Proven red four ways**: the shipped constant missing four verbs reports `a refusal must name the whole surface; it omits ["loudness-target", "plan", "add-keyframe", "clear-animation"]`; a help line renamed to a verb that does not dispatch reports `["render-plan"]`; narrowing the project refusal reports `or project's refusal must name the whole surface; it omits ["audit", "receipt"]`; narrowing the effects one reports `["transitions"]` | cli |
| AC11a | `crates/or_cli/tests/commands.rs::a_mistyped_word_is_refused_with_the_words_or_takes` — parses the bootstrap words out of `or --help` (floor 20), runs `or <word> --help` for every one, then four typos, then separates an argument from an option. **Proven red twice, on the two halves independently**: restoring `answer.push_str(&format!("\n\n{}", usage()))` reports `a one-word typo cost 18859 bytes; the usage block is 18 830: unknown command: projet`; forcing `closest_word` to `None` reports the `did you mean` assertion at `crates/or_cli/tests/commands.rs:225` | cli |
| AC11c (invocable) | `crates/or_cli/tests/commands.rs::every_catalog_id_is_invocable_without_being_translated_by_hand` — runs all fifty-two ids from both catalogs through the shipped binary and fails on `unknown command` or an empty success, then proves a dotted non-id is still refused and that five ids dispatch to their real verb. **Proven red** by removing the rewrite: `these catalog ids are published but not invocable: ["project.rename", "history.undo", …, "project.shaders"]` (all fifty-two) | cli |
| AC11c (reading half) | `crates/or_cli/tests/commands.rs::every_query_id_answers_help_with_the_line_its_verb_prints` — the same shape over the eleven ids `or queries --json` publishes, plus five named shapes a derivation cannot survive (`project.summary` shares a word with four writing verbs, `media.list` with `tools list`, `timeline.sequence.settings`/`project.sequences`/`project.sequence.timeline` name a noun the block spells `timeline`). **Proven red** by renaming one pairing to `timeline.snapx` in `crates/or_cli/src/main.rs`: `query timeline.snap was refused: no help for `or timeline.snap`` | cli |
| AC11c (pairing cannot drift) | `crates/or_cli/tests/commands.rs::both_catalog_pairing_tables_describe_the_catalogs_they_serve` — reads `CATALOG_VERBS` and `QUERY_VERBS` out of `crates/or_cli/src/main.rs` and compares each to its catalog through the binary, both directions. **Proven red** by the same rename: `QUERY_VERBS must name exactly the ids its catalog publishes`. It takes every QUOTED string and the even ones, because one entry is laid out over three lines — matching `("` skipped `timeline.sequence.set_frame_rate` and the lane failed on its own parser first | cli |
| AC11c | `crates/or_cli/tests/commands.rs::every_catalog_id_answers_help_with_the_line_its_verb_prints` — reads the catalog through the binary, asserts forty-one ids, then per id: exit 0, a line starting `  or `, no whole-block sentinel, and every `  or ` line naming the same verb; plus five named shapes a derivation cannot survive (`media.add` collides, `shader.add` shares no word, `timeline.clip.delete` two verbs, `timeline.sequences.command` and `timeline.clip.update` none). **Proven red** by deleting the translation line: `project.rename was refused: no help for `or project.rename`` | cli |
| AC11b | `crates/or_cli/tests/commands.rs::every_nested_reading_verb_refuses_an_option_it_does_not_take` — one unknown flag per sub-action of all four nested groups, through the shipped binary. **Proven red twice**: with the guards removed it reports `or effects presets list ignores an option it does not take` AND `or effects transitions list ignores an option it does not take`; with either guard restored alone only the other is named | cli |
| AC12 | `crates/or_cli/tests/commands.rs::every_flag_a_timeline_usage_line_prints_is_a_flag_that_verb_accepts` and `::every_flag_a_timeline_verb_accepts_is_a_flag_its_usage_line_prints` — for all 48 timeline verbs, parse the usage line's flag names and probe each one alone through the binary; the second lane runs the pairs in parallel (53 s serial, 4 s at eight workers). **Proven red three ways**: the shipped text reported `or timeline tracks documents --offset and refuses it` (plus `--limit`, and `roll-clip --edge`/`--to`); a flag added back to the `tracks` line reports `documents --limit and refuses it`; the three flags `set-clip-visual` accepted but never printed report `accepts --bypass and never prints it` (plus `--clear-effects`, `--preset`) | cli |
| AC15 | `apps/or_app/test/project_error_message_test.dart::every timeline refusal a command can return reads as a sentence`, a table over the twenty codes `operation_error_code` emits for a timeline or media command, asserting both the sentence and that the engine's fragment did not win. **Proven red**: dropping the twenty clauses gives `Expected: contains 'it is locked' / Actual: 'the engine fragment'` — `TIMELINE_TRACK_LOCKED must read as a sentence a person can act on` | Dart unit |
| AC15 (self-enforcing) | `crates/or_app_bridge/tests/refusal_sentences.rs` reads `OperationErrorCode`'s variants out of `crates/or_core/src/application/types.rs`, derives each code the way serde does, and reads the codes `apps/or_app/lib/project/project_error_message.dart` answers — the two questions are one file away from each other, so the table cannot drift. **Proven red**: removing `'TIMELINE_TRACK_LOCKED' =>` from the app gives `a person would read the engine's own words for ["TIMELINE_TRACK_LOCKED"]`; ADDING a `TimelineProbeAdded` variant (with its bridge arm, so it compiles) gives `["TIMELINE_PROBE_ADDED"]` — a code that did not exist when the lane was written | Rust integration |
| AC15 (project host) | `crates/or_app_bridge/tests/project_refusal_sentences.rs` scans `crates/or_app_bridge/src/api/project.rs` for project-level codes — the six `host_error` writes plus the two the transcription path writes — and requires a sentence for each in `projectErrorMessage`. **Proven red**: deleting the `PROJECT_CLOSING` clause gives `a person would read the engine's own words for ["PROJECT_CLOSING"]` | Rust integration |

Recorded test gaps: no test drives the install into a real application-support
folder on Linux or Windows; the packaged-bundle CLI resolution (`Contents/MacOS/or`)
is verified by hand on macOS only.

## Non-goals and rejected alternatives

- No per-project workspace, no per-project motion library, no user-invocable
  workspace command list.
- No secret in the workspace and no project file written directly by the agent.
- Rejected: installing the workspace outside the app's control (a user folder would
  drift from the bundle and break the CLI binding); shipping `tools/or` as a
  committed file (it must be regenerated per connection); auto-invoking the
  production tools from the app (they are agent-driven, not app-driven).

## Open decisions

- **Non-macOS install.** The real installed workspace is verified on macOS only;
  applying the bundle to a Linux or Windows application-support folder is
  UNVERIFIED.
- **Packaged CLI resolution.** `Contents/MacOS/or` resolution is verified by hand;
  the equivalent Windows (`or.exe` beside `or_app.exe`) and Linux paths have no
  automated check.
- **Per-project workspaces.** R14 makes the workspace shared across projects. If a
  per-project workspace is ever wanted, it needs its own decision because it
  changes the binding contract.
