# Architecture — routing

Last reviewed: 2026-11-11

Scope: where to read how the system is built. This page is an index; the contracts
that must hold are in [specs/architecture/spec.md](../specs/architecture/spec.md),
and what each capability must do is in [specs/](../specs/README.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| System overview — one core, three clients, crate map, data flow | You need the shape of the system before touching a subsystem | `docs/architecture/system-overview.md` |
| Control plane — commands, queries, revisions, history, persistence, IPC, CLI parity | You are changing project state, save/recovery, the session, the bridge or the CLI | `docs/architecture/control-plane.md` |
| Real-time plane — snapshots, frames and leases, preview pipeline, audio clock, budgets | You are changing playback, rendering, presentation or frame lifetime | `docs/architecture/realtime-plane.md` |
| Media pipeline — FFmpeg runtime, probing, import profile, cache, jobs, encoding | You are changing probing, decoding, cache, background jobs or codec support | `docs/architecture/media-pipeline.md` |
| Project format — `.orproj` envelope, versions, invariants, safe writing | You are touching the schema, migrations, codec or anything that reads project files | `docs/architecture/project-format.md` |
| Platforms — targets, storage and permissions per platform, packaging, capability matrix | Work depends on platform behaviour, SAF, packaging or native interop | `docs/architecture/platforms.md` |
| OS adapter layering — shared core vs `or_os_adapter_deb_x86` / `or_os_adapter_mac_arm`: ownership, contract invariants, no-machine-specific-hacks rule, four-label diagnosis | You are touching an OS rule, the adapter contract, a migration, the Web bind policy, or deciding where a cross-platform fix belongs | `docs/architecture/os-adapter-layering.md` |
| Security boundaries — untrusted input, secrets, IPC limits, agent surface | A change crosses a trust boundary or touches credentials or permissions | `docs/architecture/security-boundaries.md` |
| Remote web — why the browser should run the same Flutter UI against the host's core, what blocks it today and the staged plan | You are changing the remote surface, the gateway seam or the web build | `docs/architecture/remote-web-shares-the-window.md` |
| Clip writes from the browser — what a clip restatement costs, and the three ways to route a clip-level control | You are routing an inspector control or changing `timeline.clip.update` | `docs/architecture/clip-writes-from-the-browser.md` |
| Architecture decisions — recorded ADRs and their status | You are questioning or changing a subsystem boundary | `docs/adr/README.md` |
| System invariants — the normative contract every subsystem inherits | You are implementing anything that mutates state, transports data or publishes a frame | `docs/specs/architecture/spec.md` |
| Design language — tokens, visual rules, motion, copy | Any visual, layout, colour or copywriting decision | `docs/design/design-language.md` |
| UX invariants — behaviour that must not regress, and what counts as evidence | You are changing an implemented interaction or checking a UI claim | `docs/design/ux-invariants.md` |

The two `docs/design/` documents are routed here because they constrain how the
architecture is presented, not how it is built.
