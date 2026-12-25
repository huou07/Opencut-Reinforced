# Security, Dependencies and Licensing

Last reviewed: 2026-12-19

Scope: adoption rules for dependencies, media, fonts and models; the FFmpeg
posture; and how secrets and licences are kept out of trouble. Architecture trust
boundaries are in [architecture/security-boundaries.md](../architecture/security-boundaries.md).

This is product guidance, not legal advice. OR is pre-MVP: recheck exact versions,
build options, assets and model artifacts before any distribution.

## Repository licence

**GPL-3.0-or-later from commit `f887a00f` (2026-12-02) onward. Everything before
it is MIT, and it stays MIT.**

The boundary is a decision, not an oversight. A licence attaches to the version it
shipped with, so a snapshot of `main` from before that commit is MIT and can be used
under MIT's terms forever; nothing in the history was retroactively relicensed and no
earlier grant is withdrawn. Someone who needs the old terms can check out the parent
of `f887a00f` and have exactly what MIT promised them.

The 0.1.29 release predates the change and is MIT. **0.1.32 is the first version
distributed under GPLv3**; 0.1.30 and 0.1.31 were unpublished version bumps.

Every commit up to and including `f887a00f` was written by one human — the owner —
working through agent tooling he runs himself, plus GitHub dependabot. Every one of
the 19 pull requests ever merged came from `huou07/*`; no contribution from another
person exists in the history. That is what makes a single-party licence change
possible, and it is recorded here because it is the kind of claim a later reader should
be able to re-check rather than take on trust:

```
git log --all --merges --format='%s' | grep -oE "from [^ ]+" | cut -d/ -f1 | sort -u
# -> huou07
git log --format='%an' | sort -u     # owner, his agents, dependabot[bot]
```

Third-party dependencies, media, fonts, templates, plugins and model artifacts keep
their own terms and need individual review.

GPLv3 is a strong copyleft licence: a distributed modified version must carry
the same licence and offer its corresponding source. That is a deliberate
choice — it is what keeps a fork of the editor open — and it has consequences
for what may be linked in, which is why the adoption rules below changed at the
same time as the repository licence rather than afterwards.

## Adoption rules

Before adding a dependency or asset, inspect its source, maintenance, integration
cost and licence.

**The licence rule follows from the repository licence, so it is stated once:**
every dependency, media file, font, template and companion engine that is
DISTRIBUTED with a GPLv3 build must be compatible with GPLv3, because GPLv3
propagates to the whole distributed work. In practice:

- Permissive licences (MIT, BSD, Apache-2.0, ISC, Zlib, Unlicense,
  CDLA-Permissive-2.0) are compatible and stay allowed. The audit's `ALLOWED`
  list carries them.
- GPL-2.0-**only** and any GPL-2.0-only-linked component is NOT compatible with
  GPLv3. `x264` is GPL-2.0-or-later, so the Linux delivery encoder is fine — see
  [ADR 0011](../adr/0011-linux-delivery-encoder.md) — and the ADR now records the
  reloaded reasoning rather than the old "GPL is a risk" framing.
- GPL-3.0-or-later and AGPL-3.0 components are now *compatible* where they were
  previously refused; they still need a recorded decision, because AGPL adds a
  network-use obligation and a linked AGPL library would impose it on the whole
  product.
- SSPL, BUSL, Elastic, Commons-Clause, "personal use only" and other
  source-available-only terms remain incompatible with a GPLv3 build.
- A model weight with its own licence is not relicensed by this change. The
  existing rule stands: do not bundle weights by default.

`scripts/licence_audit.py` still checks the CRATE graph against the permissive
allowlist. That list is now narrower than what the repository licence permits —
it is a conservative floor, not the licence rule: a crate on `GPL-3.0-or-later`
would fail it while being compatible with a GPLv3 product, and a maintainer has
to make that change deliberately rather than have a dependency slip in.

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

What it settles at this revision: **425 third-party crates, every one covered by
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
