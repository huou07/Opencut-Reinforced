---
name: or-rust
description: Write, change or review Rust in the OR workspace — domain code in `crates/or_core`, the bridge, CLI, IPC, render, media and audio crates, their Cargo manifests, lints and test lanes. Pair with rust-best-practices for generic craft; this skill owns the OR decisions and where the guide does not bind here. Do NOT use for Flutter presentation (or-ui-ux), for choosing which host command runs a check (or-dev-loop), for media/export behaviour (or-media-render), or for the command-path contract itself (or-edit-feature).
---

# OR Rust

Two layers, one decision. `rust-best-practices` carries generic craft — API
shape, ownership, iterators, docs, async, unsafe rules, the final checklist. This
skill carries the OR decisions, including the places OR deliberately departs from
that guide. Read the guide, then apply this. Do not restate a generic checklist
here, and do not let a guide default override a decision recorded below.

## Where OR has already decided

| Question | OR decision | Why |
|---|---|---|
| App error crates | No `anyhow`, no `thiserror`. None is a direct dependency anywhere. | The failure has to cross the Flutter bridge, the CLI and the IPC wire as data, not as prose. |
| Error shape | Per-area enum or struct with `code()` returning a stable `SCREAMING_SNAKE_CASE` string and `message()` returning an English sentence; `Display`/`Error` only where the type escapes. Commands return `OperationError` + `OperationErrorCode`. | `code` is the machine contract a client switches on; `message` is for a person. The guide's "one app-level error type" is the wrong shape for a protocol. |
| Suppressions | New code uses `#[expect(lint, reason = "...")]`. The existing `#[allow(clippy::too_many_arguments)]` sites stay until their file is touched. `#![allow(...)]` is generated code only. | `expect` warns once the lint stops firing, so a stale suppression cannot hide. |
| Dependencies | The manifests pin what they pin (`=0.40.1`, `=2.9.0`) beside caret ranges; follow the file you are in. A new dependency needs a licence and maintenance review first, and one added to `or_core` must keep `python3 scripts/check_or_core_deps.py` green. | `or_core` owns canonical project state, so it stays free of GPU, media, audio, AI and platform crates. |
| serde strictness | Canonical documents use `deny_unknown_fields`; tagged unions use `rename_all = "snake_case"`; identity newtypes are `serde(transparent)` with a validating `Deserialize`. | The project file and the command schema are the public contract, not the crate API. An unknown field is a defect, not a forward-compatibility courtesy. |
| `unsafe` | Every block carries `// SAFETY:`; the workspace lint `undocumented_unsafe_blocks = "warn"` makes clippy `-D warnings` fail without one. | The rule only holds while it is a gate. The generated bridge file opts out through a header that `crates/or_app_bridge/tests/generated_bindings_header.rs` pins. |
| Test fixtures | `or_scratch::Scratch` writes and removes the directory, including on a panic. Never `tempfile` — it is not a dependency. A fixture that must outlive a lane lives under `target/or-test-tmp/`. | A leak here filled this host's tmpfs once, and the error named the wrong thing. |
| Test lanes | An asserting lane keeps its `#[test]`; `scripts/check-lane-attributes.py` fails a lane that silently lost it. An expensive lane is `#[ignore]` and named in the report, never deleted. | A lane that stopped running still reports green. |
| MSRV and edition | Edition 2024, `rust-version = "1.89"`. Use `let ... else`; adopt nothing above the MSRV. | The hosted lanes build the MSRV, so a newer feature is a CI failure, not a local one. |
| Formatting | No `rustfmt.toml`: default style is the contract. | A style file nobody diffs invites a reformat commit that hides the real change. |
| Semver, preludes, `non_exhaustive` | Not binding: these crates are one product, not a published library. What binds instead is the document schema and the `code()` strings. | The guide's library rules assume external users this workspace does not have. |

## Authorities

- `docs/reference/testing.md` — layers, fixture rules, what to run.
- `docs/reference/security-licensing.md` — dependency, licence and asset adoption.
- `docs/operations/verification.md` — what a Rust result does and does not prove.
- `scripts/check_or_core_deps.py` — the `or_core` boundary, as code.

## Craft baseline that still applies here

Generic, and true in this tree — keep them without asking the guide again:

- No `unwrap()` outside a test or `main`; every `expect`, `assert!` and `panic!`
  carries the value that explains it.
- Pattern-match instead of check-then-unwrap; `let ... else` for the early return.
- Iterators for a short top-down pipeline, an explicit loop when it stops reading.
- `&str` / `&[T]` / `impl AsRef<_>` on a public input, never `&String` / `&Vec<T>`.
- A public item gets `///` with a one-line summary; `# Errors`, `# Panics`,
  `# Safety` where they apply.
- Import individually, never with a glob; no crate-wide `#![deny(warnings)]`.
- There is no async runtime crate. The only `async fn`s are wgpu's, driven by the
  local `block_on` in `crates/or_render/src/shader.rs`; do not add `tokio`, and do
  not turn a blocking call into a future to look modern.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p <crate>              # focused first
python3 scripts/check_or_core_deps.py
```

`cargo fmt` and clippy are the hosted lane's own commands, not an optional tidy-up
(`scripts/acceptance.sh`). When a lint is genuinely wrong for one item, silence it
with `#[expect(..., reason = "...")]` on the narrowest item, never by lowering the
lint for a crate.

Report which lane ran and which did not; a missing toolchain is
`LOCAL ENVIRONMENT BLOCKED`, never a source failure.
