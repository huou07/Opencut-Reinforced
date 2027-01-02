# Operations — routing

Last reviewed: 2026-11-26

Scope: how to do work in this repository — the loop, the evidence ladder, host
commands, permissions and documentation maintenance. This is procedure, not
contract; the contract is in [specs/](../specs/README.md).

## Doing the work

| Name and purpose | When to read | Filepath |
|---|---|---|
| Change workflow — the work loop from request to verified local increment, spec-first rules | You are starting any non-trivial change | `docs/operations/workflow.md` |
| Verification — evidence classes, check ladder, how to report a result | You are deciding which check answers your question or reporting a result | `docs/operations/verification.md` |
| Permissions — what a mission authorises and what it forbids | Any build, launch, install, network or repository action needs a boundary check | `docs/operations/permissions.md` |
| Git — commit and history rules, actions that are out of bounds | You are committing, or unsure whether an external action is allowed | `docs/operations/git.md` |
| Pull request template — the summary, verification, documentation and risk sections a hosted change answers | You are opening or reviewing a pull request, which a local-only mission excludes | `.github/PULL_REQUEST_TEMPLATE.md` |

## Running and measuring

| Name and purpose | When to read | Filepath |
|---|---|---|
| Local gate — the checks that run on the owner's machines, what CI no longer replaces, and the bundle transport that puts three hosts on one commit | You are deciding what to run before pushing, or comparing the three hosts at one commit | `docs/operations/local-gate.md` |
| GitHub Release — zero-build CI: build at home, verify the draft on fresh GitHub runners with `or test`, publish on three green jobs | You are cutting or verifying a release | `docs/operations/github-release.md` |
| Local macOS — build, run, check, measure commands and host traps | You are building or running the app on this Mac, or measuring performance here | `docs/operations/local-macos.md` |
| Local lab — per-host access, GPU GUI sessions, benchmark, build, package and install commands for the three machines | You are working on Debian or Windows, or repeating a host workflow a receipt records | `docs/operations/local-lab.md` |
| UI harness — driving the real app by semantics and reading artifacts | You are proving a user-visible behaviour or debugging an interaction | `docs/operations/ui-harness.md` |
| Platform notes — per-OS build, packaging, graphics, media and profiling knowledge | A task is specific to one operating system | `docs/platforms/README.md` |

## Documentation and skills

| Name and purpose | When to read | Filepath |
|---|---|---|
| Docs maintenance — documentation shape, routing template, change procedure and the language rule for replies, files and commits | You are adding, moving, renaming or reviewing documentation, or unsure which language a reply, a file or a commit message takes | `docs/operations/docs-maintenance.md` |
| OR skills — how OR development skills are packaged, installed and edited | You are editing a skill or its routing | `docs/operations/skills.md` |
| Specifications — spec rules, template, workflow and status catalogue | You are writing or reviewing a spec, or checking whether a capability is specified | `docs/specs/README.md` |
