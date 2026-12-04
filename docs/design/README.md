# Design — routing

Last reviewed: 2026-11-11

Scope: how the application looks and how its interaction must behave. The visual
language and the enforced UX invariants are authorities, not suggestions; UI work
is reviewed against them.

| Name and purpose | When to read | Filepath |
|---|---|---|
| Design language — Focused Monochrome tokens, hard visual rules, motion, copy | Any visual, layout, colour or copywriting decision | `docs/design/design-language.md` |
| UX invariants — behaviour that must not regress, and what counts as evidence | You are changing an implemented interaction, or checking a UI claim | `docs/design/ux-invariants.md` |
| Workspace and UI shell — shell slots, editor layout, interaction rules | You are adding or moving a control, panel, menu, shortcut or compact layout | `docs/features/workspace-ui.md` |
| UI harness — driving the real app by semantics | You need to prove a UI behaviour rather than assert it | `docs/operations/ui-harness.md` |

The two invariants documents are also routed from
[architecture/README.md](../architecture/README.md), because they constrain how a
surface is presented as much as what it does.
