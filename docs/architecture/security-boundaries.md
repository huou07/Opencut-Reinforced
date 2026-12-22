# Security Boundaries

Last reviewed: 2026-10-27

Scope: where trust boundaries sit in the architecture. Dependency, licence and
reporting policy is in [reference/security-licensing.md](../reference/security-licensing.md).

## Untrusted input

Every imported or generated artifact is untrusted and validated at its boundary:
projects, media, subtitles, models, templates, themes, community content, plugin
output and AI output. A project file never causes code execution on open.

## Secrets

- Provider credentials live in OS secure storage.
- The application may report whether a provider is configured; CLI and agents
  never receive plaintext stored secrets, and secrets never appear in project
  data, logs, screenshots or CLI output.
- Network permissions and Offline Mode are enforced at the application/provider
  boundary — below individual UI controls — so GUI, CLI and agents cannot bypass
  them.
- Narration API keys are generic-password items in the macOS keychain, service
  `io.github.huou07.orApp.narration`, account = provider id, accessible only when
  the device is unlocked and never synced. The key crosses the Flutter/Rust
  boundary only inside the provider request that uses it; it is not written to
  `narration-settings.json`, a project, the agent workspace, logs or CLI output.

## Local IPC

Protocol v1 is local-only (Unix socket / Windows named pipe), owner-only, with a
random per-server token and no TCP/HTTP fallback. It is not a boundary against
malicious code running as the same OS user.

## Embedded web surface

The web surface (`crates/or_web`, Settings → General → Remote (web)) is a
**deliberately unauthenticated** door onto one open project, bound to
`0.0.0.0:8737` by default so a machine on the same VPN can reach it. It is off
until a person turns it on, and the host and port are theirs to choose.

It is not a weaker path than the CLI beside it, and it grants nothing the CLI does
not already grant: every route dispatches the application's own
`ApplicationRequest` into the same `SharedProjectHost`, so commands are validated,
permission-checked and revision-checked there, and a stale tab is refused with the
current revision. What it adds is reachability, not authority.

Two consequences are accepted rather than mitigated:

- Anyone who can route to the port can edit the project the window has open. There
  is no token, no login and no per-client revocation. The boundary is the network
  the person put the service on — loopback, a home LAN, or a VPN — and enabling the
  surface is the consent.
- Media is served as bytes from the project's own `MediaSourceRef` and nothing else.
  A path is never handed to the client, and no route reads an arbitrary path, so the
  door cannot be turned into a file server for the host.

Export still runs on the host and still writes where the host writes.

## Agent surface

Agents are clients of the same structured commands and queries as humans. A
generated EditPlan passes the same permission and domain validation. Agents
cannot read arbitrary paths through IPC, run shell commands through it, or
retrieve stored credentials.

The in-editor assistant adds hops, not a new trust path: an external DeepSeek
Harness process speaks ACP to the app, and the `or` CLI it runs attaches to the
same local IPC descriptor. It exposes no project files over IPC: it speaks
project commands and queries only, and has no shell tool of its own beyond the
harness's own process access. The workspace `project.json` pointer
names the descriptor but never carries its token; the CLI reads the descriptor
itself under the user's own file permissions. Provider credentials stay in the
harness's credential service, and the generated `--patch` overlay contains no
secret.

The assistant's installed agent workspace is content, not a new authority. The
app packs it (`tooling/or-agent-workspace`), validates every bundle path against
absolute and `..` traversal, and writes it only under application support. It
carries guides, skills and the `or` wrapper — never credentials — and grants no
tool the assistant did not already have. Files the agent writes stay in that
workspace; project changes still happen only through the `or` command path.

## Deterministic rendering

MotionScene validation, preview, rendering and materialisation make zero
provider or network calls, including no per-frame model call. A declarative
scene cannot fetch remote assets, run scripts, or perform hidden font lookups.
PNG assets are decoded with an encoded and pixel bound, and their paths must stay
inside the scene directory or the app-owned library.

## Enforced boundaries

| Boundary | Enforcement |
|---|---|
| `or_core` stays free of GPU/media/audio/text/AI runtime dependencies | `scripts/check_or_core_deps.py` in repository hygiene |
| No secrets in tracked files or history | `gitleaks detect` in the acceptance lane and pinned in CI |
| Project mutations only through the command path | code review plus command/revision tests |
| Local IPC cannot reach arbitrary paths or shell | protocol surface plus transport tests |
| Assistant project tools go through the command path | the `tools/or` CLI exposes only typed commands and queries over the command path |
| Assistant host can reach the harness credentials | macOS Developer Preview runs unsandboxed on purpose (ADR 0009); the harness keeps the credentials, OR never receives them |

## Related

- [system-overview.md](system-overview.md)
- [reference/security-licensing.md](../reference/security-licensing.md)
- [features/motionscene.md](../features/motionscene.md)
