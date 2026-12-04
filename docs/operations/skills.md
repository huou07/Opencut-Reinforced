# OR Skills

Last reviewed: 2026-12-04

Scope: how OR-specific agent skills are packaged, installed and edited. The skill
catalogue itself is routed from [AGENTS.md](../../AGENTS.md).

## Packaging

OR skills are not project-local files. They ship as the local DeepSeek Harness
plugin [`tooling/dsh-or-skills`](../../tooling/dsh-or-skills/README.md), which
registers a `SkillProvider` over its `skills/` directory at rank 20 — ahead of
filesystem roots — so every session in this repository receives them.

These are **development** skills: they carry how to change OR. The assistant's
installed agent workspace ships a separate, narrower set for **operating** OR
through the `or` CLI, with the `or mcp` tools as the fallback (see
[agent-workspace.md](../features/agent-workspace.md)); do not merge the two
catalogues.

| Skill | Contract it carries |
|---|---|
| `or-edit-feature` | canonical editing: timeline, media/project commands, clips, undo, save/reopen, recovery |
| `or-ui-ux` | layout, information architecture, pointer/keyboard interaction, accessibility, visual review; pairs with the shared `ui-ux-pro-max` library for generic craft and keeps the OR decision |
| `or-media-render` | import, decode/playback, audio, compositing, FFmpeg, export, media performance |
| `or-motionscene` | deterministic code-to-video scenes: authoring, preview, render, insertion |
| `or-dev-loop` | local builds, focused checks, real macOS runs, semantic UI driving, evidence classes |
| `or-claim-evidence` | exact-SHA hosted claim records (future work only) |
| `or-release` | packaging, publishing, distribution (future work only) |

## Install and refresh

Bundles compose at boot, so changes need an application restart. The install
hard-links files, so an in-place edit does not propagate by itself:

```sh
dsh plugin --profile desktop remove dsh-or-skills
dsh plugin --profile desktop add "file:$PWD/tooling/dsh-or-skills"
```

## Editing a skill

- Edit `tooling/dsh-or-skills/skills/<name>/SKILL.md`; keep the frontmatter `name`
  equal to the directory name.
- Skills contain only OR-specific contracts and paths. General planning, coding
  and UI-review procedure comes from the session's shared skills; do not copy it
  here. One exception is a craft baseline a shared library supplies and an OR
  skill has already reconciled with OR's own numbers — that belongs where the
  decision is made, and it must say which library it came from.
- Keep a skill short: what it owns, the paths it needs, and the checks it
  requires. Link to the owning document instead of restating it.
- After editing, refresh the installed copy and run
  `cd tooling/dsh-or-skills && node --test test/provider.test.mjs`.

## Sharing a skill with the host catalogue

Some OR work needs a craft library the host owns, not another OR contract.
`ui-ux-pro-max` is the current case: it carries 89 styles, palettes, typefaces,
141 UX rules and per-stack guidance, and `or-ui-ux` queries it through
`design_recommend` / `design_review` / `design_search` instead of restating a
generic checklist. Pairing rule: the shared skill supplies craft, the OR skill
supplies the decision. Anything the design language forbids — decorative
gradients, glassmorphism, landing-page patterns, a new icon or font dependency —
is rejected at the boundary, and the OR numbers win over a library default.

Do not copy a shared skill into `skills/`. Register both names in the session's
project selection; the host keeps the shared skill's own update path.

## Related

- [docs-maintenance.md](docs-maintenance.md)
- [reference/tooling.md](../reference/tooling.md)
