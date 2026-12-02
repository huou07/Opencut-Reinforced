# The boundary the owner chose, and 0.1.32

**Date:** 2026-12-03

## The boundary the owner chose, and the check behind it

The owner's decision was **GPLv3-or-later from the new commits onward, not
retroactively**: a licence attaches to the version it shipped with, so every commit
before `f887a00f` is MIT and stays usable under MIT's terms. That is now stated in
`README.md`, `AGENTS.md`, `docs/reference/security-licensing.md` and the CHANGELOG
rather than left to be inferred, because "the repository changed licence" and "every
snapshot changed licence" are different claims and only the first is true.

He also gave the reasoning for why a single party may make the change: only he, the
agents he runs, and GitHub's dependabot have ever committed. **Checked rather than
accepted**, because it is the load-bearing claim of a relicence:

```
$ git log --all --merges --format='%s' | grep -oE "from [^ ]+" | cut -d/ -f1 | sort -u
huou07                       # all 19 merged pull requests came from huou07/*
$ git log --format='%ae' | sort -u
… ten identities, all of them the owner's addresses or agent workers on his hosts
… plus 49699333+dependabot[bot]@users.noreply.github.com (8 commits)
```

Eight dependabot commits touch `Cargo.lock`, `.github/workflows` and `Cargo.toml`
version pins — dependency bumps and CI action bumps, no creative content. No trailer
in the history names a human other than the owner (`Co-Authored-By: Claude`,
`DSH`, `Isolated DSH ACP worker`, `dependabot[bot]`).

**Not claimed:** that this settles the question legally. It settles what the
repository can see, which is the only thing a repository can settle, and it is written
down so a later reader can re-run the two commands instead of trusting this paragraph.

## 0.1.32, and why the version number was not the release

The owner set the number for this version to **0.1.32**. While bumping it, two facts
came out that were worth writing down instead of acting on:

- **0.1.30 and 0.1.31 were never released.** They are version bumps with no tag — the
  number moved so a build could be told apart from the one it replaced.
  `docs/reference/release.md` said "the published line is 0.1.29", which was CORRECT,
  and a reader comparing it to `Cargo.toml` would reasonably have concluded it was
  stale. The page now says both facts in one paragraph: the manifest says 0.1.32, the
  published line is 0.1.29, a bump is not a release, and publishing 0.1.32 means
  building five assets, installing each on its target and recording SHA-256 — exactly
  what 0.1.29 did. **A first pass of mine "fixed" a defect that did not exist** by
  treating the missing 0.1.30/0.1.31 changelog entries as an oversight; they are
  absent because neither version shipped, and the CHANGELOG documents releases.
- **`cargo update` in `tools/ffmpeg-link-probe` dragged four unrelated packages**
  (`url` 2.5.8→2.5.9 and three others) along with the workspace version bump. A
  version bump should change the version. The lock was restored and only the two
  workspace crates' `version` lines were edited; `cargo metadata --locked` and
  `cargo build --workspace --locked` both accept it.

Verified after the bump: `cargo test --workspace` **2361 passed / 0 failed**, Flutter
**1123 passed / 6 skipped**, `or version` reports `Opencut Reinforced 0.1.32`,
`check-repo.sh` passes (1798 tracked files), and the three documentation gates pass.
