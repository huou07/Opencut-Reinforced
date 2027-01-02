# GitHub Release — Zero-Build CI + Fresh-Machine `or test`

Last reviewed: 2027-01-05

Purpose: how a release is built at home, attached to a **Draft** GitHub
Release, verified on the three fresh GitHub runners by **installing the
finished package and running `or test`**, and only then published. This page is
the owning procedure; the asset contract is in
[reference/release.md](../reference/release.md), the three hosts in
[local-lab.md](local-lab.md), and the `or build` profile in
[architecture/os-adapter-layering.md](../architecture/os-adapter-layering.md).

**Rule: GitHub CI never builds this product.** No Rust, no Flutter, no MSVC, no
Xcode, no Vulkan SDK, no FFmpeg/Whisper build, no model download, no benchmark.
GitHub is the **fresh-machine verifier**: it installs the bytes a person will
download and runs the product's own acceptance verb (`or test <os>`) against
them. `python3 scripts/check_workflow_rules.py` enforces that as a gate over
`.github/workflows/github-release.yml` (see [check_workflow_rules.py](#the-gate)).

## Flow

```
owner machine(s)                 GitHub Actions (fresh runners)         GitHub Release
---------------                  ------------------------------         --------------
or build / or_fleet.py           github-release.yml                     Draft  ──►  Published
  → .deb + .flatpak + .dmg       ubuntu-latest  : install .deb  → or test linux
  → setup.exe + .zip               → verify SHA-256 + COMMIT.txt        (3 jobs must pass,
  → SHA256SUMS.txt              macos-15       : install .dmg  → or test macos   failed: 0,
  → COMMIT.txt                    → verify SHA-256                       overall_status pass)
        │                       windows-latest : install setup.exe
        ▼                                         → or test windows
gh release create --draft
```

## One command: `scripts/or_release.py`

```sh
python3 scripts/or_release.py --version 0.1.34 --dry-run   # preflight + plan, changes nothing
python3 scripts/or_release.py --version 0.1.34             # the real release
python3 scripts/or_release.py --version 0.1.34 --resume    # continue after a CI failure
```

It runs the four steps below in order and stops at the first failure:
preflight + anti-leak gate (`scripts/check_repo.sh`, `scripts/check_release_hygiene.py`),
version bump + PR into `main`, `scripts/or_fleet.py --sync-sha <merged>` with the
full `or test` on the three hosts, then Draft Release → `github-release.yml`
fresh CI → publish only when the three fresh jobs are green. A checkpoint in
`.or-release/<version>.state.json` (gitignored) lets `--resume` continue
without rebuilding.

### First-time local config (gitignored)

Machine names are not part of the repository: ssh aliases, checkout roots and
toolchain prefixes live in one local file that `.gitignore` keeps out of git

```sh
cp .or-release.local.example.json .or-release.local.json   # fill in your hosts
```

The template `.or-release.local.example.json` is neutral (placeholders only);
`.or-release.local.json` is per-operator and never committed. Without the file
`or_release.py` refuses with `NO_LOCAL_CONFIG`.

## Step 1 — build and verify at home (before any tag)

One command runs build + full `or test` on the reachable hosts in parallel and
merges one JSON document:

```sh
# everything, one commit, on the three owner machines (mac/win over ssh):
scripts/or_fleet.py --deb --mac-ssh <mac-host> --win-ssh <win-host> --json

# or one host at a time, the same sequence the fleet drives:
scripts/or_build_and_test.py deb
scripts/or_build_and_test.py mac
scripts/or_build_and_test.py windows
```

- Each target runs the **FULL** `or test` (no `--fast`): `overall_status:
  "pass"` and `failed: 0` with `summary.skipped_fast == 0`. A fast run is not a
  release certificate — the `mode` field says `"fast"`, and a skipped check is
  `skipped_fast`, never `pass`.
- The build half is `or build <deb|mac|windows>` — the single verb that owns the
  adapter, codec matrix and packager. Never hand-glue FFmpeg/Flutter/packager
  steps; `python3 scripts/check_workflow_rules.py` fails a documented workflow
  that does.
- Packages land in `dist/` (`.dmg`, `.deb`, `.flatpak`), the Windows lane's
  output under `apps/or_app/build/windows/`.
- Collect `SHA256SUMS.txt` covering every asset and `COMMIT.txt` with the full
  commit SHA the packages were built from. Both belong in the release; the CI
  verifier refuses a release missing either.

Write `COMMIT.txt` from the same checkout that produced the packages:

```sh
git rev-parse HEAD > COMMIT.txt
sha256sum dist/* > SHA256SUMS.txt          # macOS: shasum -a 256
```

## Step 2 — create the Draft Release (nothing is public yet)

```sh
version="$(sed -nE 's/^version:[[:space:]]*([^+[:space:]]+).*/\1/p' apps/or_app/pubspec.yaml | head -1)"
tag="v${version}"
gh release create "$tag" --draft --title "Opencut Reinforced ${version}" \
  --notes-file release-notes.md \
  dist/Opencut-Reinforced-${version}-arm64.dmg \
  dist/Opencut-Reinforced-${version}-linux-x64.deb \
  dist/Opencut-Reinforced-${version}-x86_64.flatpak \
  dist/Opencut-Reinforced-${version}-windows-x64-setup.exe \
  dist/Opencut-Reinforced-${version}-windows-x64.zip \
  dist/SHA256SUMS.txt COMMIT.txt
```

Check before moving on:

- `gh release view "$tag" --json isDraft,assets` reports `"isDraft": true` and
  every asset above, each non-empty.
- `SHA256SUMS.txt` names each asset by the same basename the release carries.
- `COMMIT.txt` is the commit the packages were built from — the same commit
  `or test` reported (`commit` in its JSON).

The draft is the input the fresh-machine jobs read. They install only what is
attached to it: `gh release download "$tag"`.

## Step 2b — the fixture

Fresh CI uses the 1-second project already in the tree,
`fixtures/ci-smoke-1s/ci-smoke-1s.orproj` (1 s, 30 frames, its media beside it
in `fixtures/ci-smoke-1s/media/`). The job checks the fixture out from the
release commit; nothing is downloaded from the network. A project that cannot
be validated in **9 s** is not a valid `or test` input — the same fixture the
Linux `.deb` smoke already validates, so the Linux and fresh-CI paths prove the
same bytes.

## Step 3 — the fresh-machine jobs

`.github/workflows/github-release.yml` has three jobs, one per target, each on
a **fresh** runner with no build toolchain:

| Job | Runner | installs | then runs |
|---|---|---|---|
| `fresh-linux` | `ubuntu-latest` | the draft's `.deb` (and `.flatpak` when shipped) | `or test linux --ci-fresh --app-dir /opt/opencut-reinforced` |
| `fresh-macos` | `macos-15` | the draft's `.dmg`, `ditto`d into `/Applications` | `or test macos --ci-fresh` |
| `fresh-windows` | `windows-latest` | the draft's `setup.exe`, silent `/VERYSILENT` | `or test windows --ci-fresh` |

Each job, in order:

1. **Download the draft's assets** — `gh release download <tag>` (the token is
   `contents: read`; the draft is visible to the job because it runs in the same
   repo).
2. **Verify SHA-256** against `SHA256SUMS.txt` before the file is trusted enough
   to run. `COMMIT.txt` is compared with the checked-out release commit; a
   mismatch stops the job.
3. **Install the package cleanly** — `sudo apt-get install -y ./….deb` (the
   package declares its own runtime dependencies; no build packages are added),
   `hdiutil attach` + `ditto` for the DMG, the Inno Setup silent install for the
   Windows installer. The installer is the user-facing one, not a rebuild.
4. **Run `or test <os> --ci-fresh --app-dir <installed>`** against the installed
   app and the 1-second fixture. The command boots the installed `or_app
   --headless-web`, drives the `or` CLI the package carries, checks the web
   routes and the security boundary (loopback/VPN bind only), and probes the
   bundled `ffprobe` for every exported file. A check that fails is `fail`:
   the job exits non-zero.

### What `--ci-fresh` is, and why it exists

The GitHub runners have no discrete GPU and must not pull the 574 MB Whisper
model. `--ci-fresh` is the honest report of that: it is the same suite as the
release certificate, but the two checks that need hardware or a large download
are reported `skipped_ci_fresh` with the reason, **not** `pass`. The JSON says
the mode and the reason:

```json
{
  "mode": "ci-fresh",
  "overall_status": "pass",
  "summary": {"failed": 0, "skipped_ci_fresh": 2, "skipped_fast": 0}
}
```

- `or test <os> --ci-fresh` sets `"mode": "ci-fresh"`; `skipped_ci_fresh` is
  counted separately and the reason is in each check's `evidence.reason`
  (`"no discrete GPU on the GitHub runner"`, `"Whisper model download is not a
  CI cost"`).
- Nothing about the core is turned off: install, paths, CLI, project
  open/save, media import, preview, export, Web Remote and its security
  boundary all run.
- A `--ci-fresh` run is **never** a release certificate by itself — Step 1 on
  the real hardware already is one. It is the fresh-machine proof that the
  *published bytes* install and work.

## Step 4 — publish only on three green jobs

The release is published **only** after all three fresh-machine jobs report
`overall_status: "pass"` and `summary.failed == 0`. The workflow's last job
`publish` (`needs: [fresh-linux, fresh-macos, fresh-windows]`) does:

1. read each job's `test-<os>.json` (uploaded as a workflow artifact),
2. assert `overall_status == "pass"` and `summary.failed == 0` for all three,
3. `gh release edit "$tag" --draft=false` — Draft → Published.

There is no path that publishes from a hand-uploaded single platform or from a
red job. If any job fails, the release stays a draft and the workflow exits
non-zero; fix the package at home and replace the draft's assets
(`gh release upload "$tag" --clobber`), which re-runs the fresh jobs.

Manual dispatch takes the tag of an existing draft:

```sh
gh workflow run github-release.yml -f tag=v0.1.33
```

## Checklist when a job fails

| Symptom | Cause | Fix at home |
|---|---|---|
| `SHA-256 mismatch` | the draft carries a stale asset | rebuild with `or build <target>`, re-upload with `--clobber` |
| `COMMIT.txt` disagrees | the asset was not built from the quoted commit | rebuild from the quote; do not edit `COMMIT.txt` |
| install step fails | package metadata or a wrong path | run `scripts/or_build_and_test.py <target>` and install the package by hand |
| `or test` fails a check | a product defect on the installed bytes | fix it, add the check to `or test`, rebuild; never mark it `not_applicable` |
| `--ci-fresh` reports a core check `fail` | the fresh machine really cannot do it | fix the product; only GPU/Whisper-download checks may be `skipped_ci_fresh` |
| `publish` refuses | one of the three JSONs has `failed > 0` or a non-`pass` status | read that job's JSON, go back to the row above |

Re-run the workflow after every change to the draft. Do not push a tag to
publish: the draft + fresh-CI gate is the only publication path.

## The gate

`python3 scripts/check_workflow_rules.py` (run inside `bash scripts/check-repo.sh`)
fails when `github-release.yml`:

- contains a build toolchain or a build step (`dtolnay/rust-toolchain`,
  `cargo test`, `flutter test`, `flutter pub get`, `setup-msys2`,
  `msvc-dev-cmd`, `xcodebuild`, any `build_*_ffmpeg.sh` / `build_*whisper*` /
  `build_*codecs.sh`, `vulkan_sdk`), or
- installs platform build tooling (`apt-get install` beyond the application
  package, `brew install`, `choco install`, `pacman -S`, `Invoke-WebRequest`), or
- drops the `draft`, `publish`, `SHA256SUMS.txt`, `COMMIT.txt` or `or test`
  markers, or the three fresh runners (`ubuntu-latest`, `macos-15`,
  `windows-latest`).

## Related

- [reference/release.md](../reference/release.md) — the asset contract and
  what each published file is
- [local-lab.md](local-lab.md) — the three build hosts and their commands
- [local-gate.md](local-gate.md) — the local gates CI no longer replaces
- [architecture/os-adapter-layering.md](../architecture/os-adapter-layering.md)
  — one build command per target and `or test` staying in step
- [verification.md](verification.md) — evidence classes and how to report a run
