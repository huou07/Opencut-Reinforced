# Reference — routing

Last reviewed: 2026-11-11

Scope: look-up material — product inventory, measured rows, capability matrices,
quality bar, tooling, release. Facts and numbers, not contracts.

| Name and purpose | When to read | Filepath |
|---|---|---|
| Product requirements — the requirement inventory and maturity labels | You need to know what the product is meant to do, not what is implemented | `docs/reference/product.md` |
| Roadmap — current owner-selected focus, acceptance target, deferred work | You are choosing what to work on next or checking whether work is in scope | `docs/reference/roadmap.md` |
| Quality bar — attributes, measurements, known gaps | You are making or checking a quality, performance or reliability claim | `docs/reference/quality.md` |
| Export performance — measured export and render rows per host, stage ladders, ceilings | You are measuring export or render throughput, or comparing one workload across hosts | `docs/reference/export-performance.md` |
| Media capability matrix — measured import/decode/encode rows per host | You are claiming a container, codec or export capability, or diagnosing an import refusal | `docs/reference/media-capability-matrix.md` |
| Hardware profiles — what each host detects and which plan an export takes | You are explaining an encoder choice, a fallback, or a hardware claim | `docs/reference/hardware-profiles.md` |
| Testing — test layers, determinism rules, what to run | You are adding or choosing a regression check | `docs/reference/testing.md` |
| Tooling — repository scripts, machine-local tools, hosted jobs | You need an existing script or tool instead of writing a new one | `docs/reference/tooling.md` |
| Install — installing, permissions, graphics, uninstall and troubleshooting per platform | You are installing a build, explaining a permission, or diagnosing a failed launch | `docs/reference/install.md` |
| Release — Developer Preview pipeline and stable-release requirements | Packaging or distribution work is explicitly in scope | `docs/reference/release.md` |
| Developer Preview install — installing and dogfooding a preview build | A tester needs to install or exercise a preview build | `docs/reference/developer-preview-install.md` |
| Security and licensing — adoption rules, dependency posture, FFmpeg, secrets | You are adding a dependency, asset, codec, font or model | `docs/reference/security-licensing.md` |
| Technology review — dated adoption verdicts for animation, 3D, video and codec candidates | You are considering a library the review already covered | `docs/reference/technology-review.md` |
| Mission report — what the 2026-11-07 mission shipped, and what is PASS, UNVERIFIED or blocked | You are checking the evidence behind a 2026-11-07 performance or keyframe claim | `docs/reference/mission-report.md` |
| Platform notes — per-OS knowledge and limits | A claim depends on one operating system's behaviour | `docs/platforms/README.md` |
