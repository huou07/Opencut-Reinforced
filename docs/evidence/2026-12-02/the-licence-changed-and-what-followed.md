# The licence changed, and what had to follow it

**Date:** 2026-12-02
**Decision (owner):** OR is GPL-3.0-or-later from now on; it is no longer MIT.

## What changed

`LICENSE` is the full GNU GPL version 3 text (674 lines) behind a copyright
header naming the program and the year. `Cargo.toml`'s workspace `license` is
`GPL-3.0-or-later`, which every crate inherits through `license.workspace = true`.
The flatpak AppStream `project_license` says `GPL-3.0-or-later` while
`metadata_license` stays `MIT` — that one is about the XML file itself, per the
AppStream specification, and changing it would be a different mistake.

## The part that is not a find-and-replace

A licence is a claim about the whole distributed work, so three things had to be
made true rather than renamed:

1. **The gate.** `scripts/check-repo.sh` asserted `grep -Fq 'MIT License' LICENSE`.
   Left alone, it would have failed on the new file; changed to `grep 'GPL'`, it
   would have accepted a one-line stub. It now requires both the
   `GNU GENERAL PUBLIC LICENSE` heading and `Version 3, 29 June 2007`, **and** at
   least 600 lines — the GPLv3 text alone is 674, so a stub cannot pass.
2. **The distribution.** GPLv3 §4/§6 require a distributed binary to carry the
   licence and an offer of corresponding source. The Debian package already
   installed `LICENSE` as `copyright`; it now also writes
   `usr/share/doc/<pkg>/SOURCE.txt` with the source offer. The **macOS local
   bundle did not ship OR's own licence at all** — it only staged third-party
   notices, which is why the defect was invisible: a bundle that omits FFmpeg's
   notice is a known local-build shortcut, and a bundle that omits the PROGRAM's
   licence is a different failure wearing the same coat. It now installs
   `Contents/Resources/LICENSE` and a `SOURCE.txt`.
3. **The policy.** `docs/reference/security-licensing.md` said "Do not introduce
   GPL, AGPL, SSPL …", which was the right rule for an MIT product and is now
   partly inverted. Rewritten as one rule derived from the repository licence:
   permissive stays allowed; **GPL-2.0-only becomes the new hazard** (incompatible
   with GPLv3); GPL-3.0-or-later and AGPL-3.0 become *compatible* where they were
   previously refused, with AGPL still needing a recorded decision because its
   network clause would propagate. `scripts/licence_audit.py`'s allowlist is
   deliberately NOT widened: it is now a conservative floor, and a GPL crate
   failing it is a deliberate change rather than a slip.

ADR 0011 (the Linux delivery encoder) records an update rather than a rewrite: its
technical decision is unchanged and its *reasoning* changed, because "x264 makes
that binary GPL and the tree stays permissive" no longer describes anything.
x264 is GPL-2.0-**or-later**, which is exactly what makes it compatible with GPLv3.

## Verified

- `cargo test --workspace` **2360 passed, 0 failed** after the change.
- `bash scripts/check-repo.sh` passes (1797 tracked files), including the new
  licence check.
- `dart analyze lib/` clean; `asset_catalog_panel_test.dart` and
  `user_asset_panel_test.dart` pass. Their `licence: 'MIT'` fixtures are the
  licence of an ASSET in a catalogue, not of the app, so they were left alone —
  the app's own claim was the one in `content_credits.dart`, which said
  "MIT, same as the app" twice and now names the product's licence.
- `bash -n` on all three changed packaging scripts.
- **`scripts/test_linux_deb_install.sh` was asserting nothing.** Its licence check was
  `test -s "$copyright_file"` — a non-empty file, which a one-line stub satisfies, and
  which would have passed both before and after this change. It now greps for the GPLv3
  heading and version line in `copyright` **and** for the source offer in `SOURCE.txt`,
  which is the thing §6 actually requires. This is the second gate in this change that
  was checking a name rather than a fact.

## One thing the repository could not check, and it matters

A relicence needs the agreement of **every copyright holder**, and the history has
**twelve distinct commit identities**:

```
huou07 <161343093+huou07@users.noreply.github.com>   huou07 <huou07@debian.an3tocom.space>
huou07 <nguyen.tntl88@gmail.com>                     OR maintainer <or@localhost>
OR Mission <or@local>                                OR implementation agent <or-agent@aeh.local>
Agent Workbench <agents-worker@localhost>            Isolated DSH ACP worker <agents-worker@debian.…>
agents-worker <agents-worker@localhost>              meomeo <meomeo@local>
opencode <opencode@local>                            AEH reorganization <aeh@localhost>
```

They look like the owner plus agent workers running on the owner's own hosts, which
is what makes "one holder can relicence it" plausible. **"Plausible" is not
"verified", and the repository cannot verify it** — it sees author strings, not
employment, assignment or a CLA. Two consequences worth writing down rather than
discovering later:

- If every one of those is the owner acting through his own tooling, the relicence
  is the owner's to make and nothing further is needed.
- If any commit carries a third party's copyright, that contribution is still MIT
  and the GPLv3 claim on it is one the owner has to resolve — either by their
  agreement, or by the GPLv3 grant being made for a version that does not contain
  it.

This is recorded as an OPEN question, not as a defect: no code change can settle it,
and shipping the licence text does not make it settled.

## The build now says what it is

`or version` answered name, version and core API version and stopped, so a script or
a support exchange could not learn the licence without opening the repository. `AppInfo`
gained `license` (`"GPL-3.0-or-later"`, a constant in `or_core` beside `APP_NAME`
because a binary's licence cannot change without the binary), the bridge forwards it,
the generated FRB type carries it, and the settings diagnostics draw a **Licence** row
beside the version.

Lane `version_names_the_licence_it_is_distributed_under` asserts the JSON **and** that
the workspace manifest says the same string — the claim is written twice and the second
copy is the one that reaches a person, so something has to compare them. **Proven red**
by pointing the constant at `"MIT"`: `assertion left == right failed / left:
String("MIT")`.

Two Dart fixtures needed the new required field (`performance_panel_test.dart:244`,
`widget_test.dart:14898`); both were compile errors rather than silent passes, which is
the outcome a required field should produce.

## What this does NOT claim

- **No legal review.** This is an engineering change: the text shipped is the
  canonical GPLv3, the SPDX identifier matches it, and the packaging obligations
  named above are handled. Whether GPLv3 is the right licence for this project is
  the owner's decision and not something a repository can verify.
- **`scripts/licence_audit.py` was not re-run against a widened rule.** It still
  enforces the permissive allowlist. Nothing in the dependency graph changed, so
  its result did not change either — but that is the reason it was not re-run, not
  evidence that a new dependency would pass.
- **The Windows package path was not exercised.** It has no licence staging step of
  its own today; if one is added it needs the same two files.
- **`LICENSE` is 674 lines of canonical text plus a header.** A copyright header
  is not a modification of the licence text, and the trailing "how to apply these
  terms" section was kept rather than trimmed.
