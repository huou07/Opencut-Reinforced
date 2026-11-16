# Security, Dependencies and Licensing

Last reviewed: 2026-11-16

Scope: adoption rules for dependencies, media, fonts and models; the FFmpeg
posture; and how secrets and licences are kept out of trouble. Architecture trust
boundaries are in [architecture/security-boundaries.md](../architecture/security-boundaries.md).

This is product guidance, not legal advice. OR is pre-MVP: recheck exact versions,
build options, assets and model artifacts before any distribution.

## Repository licence

MIT. Third-party dependencies, media, fonts, templates, plugins and model
artifacts keep their own terms and need individual review.

## Adoption rules

Before adding a dependency or asset, inspect its source, maintenance, integration
cost and licence. Do not introduce GPL, AGPL, SSPL, non-commercial or
source-available-only components into the distributed product without explicit
owner approval and a recorded licensing decision. One such decision is recorded:
the Linux FFmpeg build links x264 (GPL-2.0-or-later) so MP4 delivery works there,
and no other platform links it — see
[ADR 0011](../adr/0011-linux-delivery-encoder.md).

Do not bundle model weights by default; any future inclusion needs a size,
licence and distribution strategy. Keep secrets, model weights, generated media,
caches and build output out of tracked source.

Local speech engines (for example VieNeu-TTS, Apache-2.0) are user-installed
servers the app reaches only over loopback with no credential; the app ships no
weights and no server.

A download the app performs must name one URL, one byte count and one SHA-256,
and the client refuses anything that is not a trusted HTTPS GitHub host, exceeds
the advertised size, arrives short, or hashes differently. The speech engine is
that path: `scripts/verify_pinned_assets.py` re-checks every pinned archive
against the release it names, and `apps/or_app/test/speech_runtime_install_test.dart`
drives the same code with a fixture over a faked HTTPS transport, so a broken
checksum fails a check rather than a user's install.

When the app does install an optional component itself, it records exactly what
it wrote in an install manifest inside that component's folder. Removal reads
that manifest and deletes only those entries, refusing paths that escape the
folder; a folder with no manifest is reported as "nothing this app can safely
remove" rather than emptied. Model weights the user downloaded are never in the
manifest, so removing the engine cannot delete them.

## The dependency graph is checked, not described

`scripts/licence_audit.py` reads the locked graph through `cargo metadata` and
checks every non-workspace crate against one allowlist of permissive licences. It
runs inside `scripts/check-repo.sh`, so a dependency added without thinking about
its licence fails the repository gate rather than drifting past it.

Two distinctions the audit makes on purpose, because both were live findings on
2026-11-16:

- **A licence that offers a choice is not one that demands a branch.** `self_cell`
  declares `Apache-2.0 OR GPL-2.0-only`; an `OR` lets the distributor pick, and
  picking Apache-2.0 keeps the product permissive. A check that grepped for "GPL"
  would have failed a crate this product may ship, and a check that fails on a
  correct crate is a check people learn to ignore. `AND` is different and never
  passes on its own. The same reading covers the legacy slash form
  (`Unlicense/MIT`, `MIT/Apache-2.0`), which predates SPDX expressions and is also
  a disjunction — `same-file` and `walkdir` are both in the graph, and the first
  run of the audit refused them because the parser was wrong, not the crates.
- **`license-file` is a licence.** `allo-isolate`, a dependency of the Flutter
  bridge, declares no SPDX expression and ships a `LICENSE` file whose first line
  is the Apache 2.0 heading. Treating "no SPDX" as "no licence" would have banned a
  dependency the product depends on; the audit reads the text and identifies it,
  and refuses a file it cannot identify.

What it settles at this revision: **372 third-party crates, every one covered by
the allowlist, nothing requiring GPL, AGPL, SSPL, non-commercial or
source-available-only terms.** Proven able to fail by removing `MIT` from the
allowlist — the run exits 1 and names every MIT crate — and restoring it, which
returns 0.

**The FFmpeg binding crates are WTFPL, and that is not the FFmpeg question.**
`ffmpeg-the-third` and `ffmpeg-sys-the-third` are the Rust bindings; FFmpeg itself
is a separate distribution whose terms follow its build configuration. The declared
build in `.github/workflows/platform-verification.yml` enables no `--enable-gpl`,
no `--enable-nonfree` and no `--enable-version3`; the one GPL link is the **Linux
delivery** build's pinned x264 (`scripts/build_linux_ffmpeg.sh` passes
`--enable-gpl --enable-libx264`), recorded in
[ADR 0011](../adr/0011-linux-delivery-encoder.md) and described in
`scripts/ffmpeg-notice.txt`. macOS and Windows do not link it.

## Current dependency posture

| Dependency | Purpose | Licence |
|---|---|---|
| `serde`, `serde_json` | DTO serialization, strict project codec | MIT OR Apache-2.0 |
| `uuid`, `url`, `sha2` | typed IDs, file-URI validation, cache keys | Apache-2.0 OR MIT |
| `rusqlite` (bundled) | private disposable cache index only | MIT |
| `windows-sys` | Windows atomic replace, named pipes, DACLs | MIT OR Apache-2.0 |
| `cosmic-text` | bundled-font shaping and rasterisation in `or_render` | MIT OR Apache-2.0 |
| `subtitler` (srt, vtt) | bounded SRT/WebVTT codec | Apache-2.0 |
| FFmpeg 8.1.3 | media runtime, LGPL-only build profile | LGPL (per configured components) |
| Inter (bundled, `or_render/assets/fonts/inter`) | default text face | SIL OFL 1.1 |
| Be Vietnam Pro (bundled, `or_render/assets/fonts/bevietnampro`) | Vietnamese display text face | SIL OFL 1.1 |

Cargo and pub lockfiles record the resolved graph. Recheck transitive licences
before distribution.

## FFmpeg and codecs

FFmpeg is built from the official source archive under an LGPL-only profile and
ships with the app bundles together with its notices. The Linux build is the one
exception: it links the pinned x264 static library and is therefore GPL-2.0-or-
later, with `licenses/x264/COPYING` staged beside the FFmpeg notice. H.264/AAC and VP9/Opus
carry separate patent and distribution obligations that must be reviewed for each
market before relying on a delivery profile. Bundled FFmpeg is a
media-interchange build (limited muxers and filters); do not depend on
statistics-printing filters in shipped builds.

## Secrets and scanning

- Provider credentials live in OS secure storage and never reach CLI or agents.
- `gitleaks detect` runs in the acceptance lane when installed and is pinned in
  CI. `scripts/check-repo.sh` alone does not scan for secrets.
- Secret scanning and push protection are enabled on GitHub as a hosting control;
  that is not a local proof.

## Claim records

Hosted claim records live in `docs/evidence/claims/` and must resolve to a real
commit. Never fabricate or edit one to represent local evidence; see
[testing.md](testing.md) and [operations/verification.md](../operations/verification.md).
