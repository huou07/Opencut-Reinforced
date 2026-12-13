# The installed skills can be listed and read from the CLI

Date: 2026-12-14. Host: local Debian.

The workspace's `.agents/skills/<name>/SKILL.md` files were model-invocable only:
a person or a harness that wanted to know what was installed had to walk the tree,
and there was no verb that named one skill file. Two verbs close that:

```
$ or workspace skills --root /home/huou07/or-verify/tooling/or-agent-workspace
or-motion-scene — Author, validate and materialise a deterministic MotionScene …
or-project-safety — Protect the open OR project while editing — check revision …
or-script-production — Plan and produce a narrated OR edit offline — write an …
or-timeline-edit — Make one timeline change in the open OR project through the …
or-video-production — Produce a complete multi-scene video — beat sheet, …
```

- `--json` answers `{root, skills_dir, skill_count, skills: [{name, description,
  path}]}`, sorted by name.
- `or workspace skill --root DIR --name or-timeline-edit` prints the whole file, so
  loading a skill is one command instead of a directory walk; `--json` carries
  `{root, name, text}`.
- The list of a folder with no skills answers "No skills installed under …" rather
  than an error, because a workspace that predates the bundle is still a workspace.
- A name that is not installed answers exit 4 with code `SKILL_NOT_FOUND` and the
  list command in the message; a path-shaped name (`../../etc`) matches no folder,
  so no file outside the workspace can be read through this verb.

Measured: the five-skill list above is the real install at
`/home/huou07/or-verify/tooling/or-agent-workspace`; `--json` printed
`skill_count: 5`; the not-found run printed exit 4 and the JSON refusal; a folder
under `/tmp` answered the empty-list sentence. `cargo test -p or_core --lib
the_installed_skills` passes (sorted names, quoted front matter, a file without
front matter, an empty description, the traversal refusal and the empty name), and
`cargo test -p or_cli --test semantic_cli the_installed_skills` passes (the JSON
list, the whole file, the exit-4 `SKILL_NOT_FOUND` refusal naming the listing verb
and the path-shaped name finding nothing).

The code is `crates/or_core/src/workspace.rs` (`AGENT_SKILLS_DIR`, `AgentSkill`,
`agent_skills`, `agent_skill_text`, `skill_description`), re-exported from
`or_core`; the verbs are `crates/or_cli/src/commands.rs` (`workspace skills`,
`workspace skill`) and the help line is in `crates/or_cli/src/main.rs`.
