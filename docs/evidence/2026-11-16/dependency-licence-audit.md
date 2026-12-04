# The licence posture became a command

Last reviewed: 2026-11-16
Revision: `a9800071`

The licensing page said what the product ships. That claim was written by hand,
and a hand-written claim about a dependency graph goes stale the moment somebody
adds a dependency — the reviewer who would notice is the person who did not read
the diff.

So the claim is now `scripts/licence_audit.py`, and it runs inside
`scripts/check-repo.sh`.

## What it reads

`cargo metadata --format-version 1 --locked` — the **locked** graph, so the audit
describes what a build would actually link, not what a manifest allows. Every
non-workspace package is checked against one allowlist of permissive licences.

## What it found, and what it taught

The first run reported two refusals. Both were the audit being wrong, and fixing
them is the reason it is trustworthy:

**`same-file` and `walkdir` declare `Unlicense/MIT`.** My parser split on ` OR `
and ` AND ` and treated the slash as part of a single identifier. The slash is the
legacy pre-SPDX way of writing a disjunction, so it is an `OR`; reading it
literally refused two crates the product has shipped for months. A check that
fails on a correct crate is a check people learn to ignore, which is worse than no
check.

**`allo-isolate` declares no SPDX expression at all.** It ships a `LICENSE` file
whose first line is the Apache 2.0 heading and sets `license-file = "LICENSE"`.
Treating "no SPDX" as "no licence" would have banned a dependency of the Flutter
bridge. The audit now reads the file and identifies it by its text, and refuses a
file it cannot identify — an unidentified licence is still a refusal, which is the
right default.

## The two distinctions that matter

**A choice is not a demand.** `self_cell` declares `Apache-2.0 OR GPL-2.0-only`.
An `OR` lets the distributor pick, and picking Apache-2.0 keeps the product
permissive. A grep for "GPL" would have failed a crate this product may ship.
`AND` is the other case and never passes on its own; the audit flattens the
parentheses because cargo writes both `(MIT OR Apache-2.0) AND BSD-3-Clause` and
the flat form.

**A binding crate's licence is not the library's.** `ffmpeg-the-third` and
`ffmpeg-sys-the-third` are WTFPL — permissive. FFmpeg itself is a separate
distribution whose terms follow its configuration, which is answered elsewhere:
the declared build enables no `--enable-gpl`, no `--enable-nonfree` and no
`--enable-version3`; the only GPL link is the Linux delivery build's pinned x264
(`--enable-gpl --enable-libx264` in `scripts/build_linux_ffmpeg.sh`), recorded in
ADR 0011 and described in `scripts/ffmpeg-notice.txt`. macOS and Windows do not
link it.

## The result at this revision

```
third-party crates in the locked graph: 372
  MIT OR Apache-2.0                  199
  MIT                                 56
  Apache-2.0 OR MIT                   26
  Unicode-3.0                         18
  MIT/Apache-2.0                      16
  Apache-2.0                          11
  Zlib OR Apache-2.0 OR MIT            9
  … (24 more groups)
Every crate in the graph is covered by the allowlist.
```

Nothing requires GPL, AGPL, SSPL, non-commercial or source-available-only terms.
The one `Apache-2.0 OR GPL-2.0-only` crate is satisfiable permissively.

## Proven able to fail

Removing `MIT` from the allowlist makes the run print a `REFUSED:` section naming
every MIT crate and exit **1**; restoring it exits **0**. That is exactly the
signal a person needs when a new dependency arrives, and it is what makes the
licensing page evidence rather than prose.

## Limits

- The audit covers the **Rust** graph. Dart/Flutter packages, the FFmpeg
  components, bundled fonts, and media fixtures each have their own record
  (`crates/or_media/tests/fixtures/README.md` for fixtures, `pubspec.lock` review
  for Dart, ADR 0011 and `scripts/ffmpeg-notice.txt` for FFmpeg).
- It reads declared metadata and the licence file's opening text. It does not read
  a full licence for unusual terms, and it is not legal advice — a dependency whose
  declared licence is permissive but whose code embeds something else still needs
  the reading a human gives it.
- A licence file it cannot identify is a refusal, so a new crate that ships an
  unusual notice fails the gate until the audit learns it. That is deliberate:
  failing loudly beats passing quietly.
