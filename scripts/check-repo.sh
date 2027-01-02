#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(git -C "$script_dir/.." rev-parse --show-toplevel)"
cd "$repo_root"

# The repository checks use tomllib and Python 3.10+ type syntax. Prefer an
# already-installed macOS package-manager interpreter over Apple's older one.
python_executable="$(command -v python3 || true)"
if [[ -z "$python_executable" ]] || ! "$python_executable" -c 'import sys; raise SystemExit(sys.version_info < (3, 11))' 2>/dev/null; then
  for candidate in /opt/homebrew/bin/python3 /usr/local/bin/python3 /opt/local/bin/python3; do
    if [[ -x "$candidate" ]] && "$candidate" -c 'import sys; raise SystemExit(sys.version_info < (3, 11))' 2>/dev/null; then
      python_executable="$candidate"
      break
    fi
  done
fi
if [[ -z "$python_executable" ]] || ! "$python_executable" -c 'import sys; raise SystemExit(sys.version_info < (3, 11))' 2>/dev/null; then
  printf 'FAIL: repository checks require Python 3.11 or newer\n' >&2
  exit 1
fi
PATH="$(dirname "$python_executable"):$PATH"
# Cargo is installed under $HOME/.cargo/bin on the owner hosts but is not always
# inherited by a non-login shell; resolve it once here instead of failing the
# licence gate with a PATH error.
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  PATH="$HOME/.cargo/bin:$PATH"
fi
export PATH

failed=0
tracked_count=0
size_index=0
host_os="$(uname -s)"
max_bytes=$((25 * 1024 * 1024))

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  failed=1
}

# Run one hermetic suite quietly: passing suites print nothing, a failure prints
# the suite's own output so the one failing line is not buried in transcripts.
run_test() {
  local label="$1"
  shift
  local output
  if output="$("$@" 2>&1)"; then
    return 0
  fi
  printf '%s\n' "$output" >&2
  fail "$label"
}

required_files=(
  README.md
  LICENSE
  AGENTS.md
  CONTRIBUTING.md
  SECURITY.md
  docs/design/design-language.md
  docs/design/ux-invariants.md
  docs/architecture/system-overview.md
  docs/architecture/control-plane.md
  docs/architecture/realtime-plane.md
  docs/architecture/media-pipeline.md
  docs/architecture/project-format.md
  docs/architecture/platforms.md
  docs/architecture/security-boundaries.md
  docs/features/project-lifecycle.md
  docs/features/editing.md
  docs/features/media-library.md
  docs/features/preview-playback.md
  docs/features/text-captions.md
  docs/features/effects-audio.md
  docs/features/export.md
  docs/features/motionscene.md
  docs/features/motion-assets.md
  docs/features/workspace-ui.md
  docs/features/assistant.md
  docs/features/templates.md
  docs/features/agent-workspace.md
  docs/features/external-tools.md docs/features/assistant-plans.md
  docs/operations/workflow.md
  docs/operations/verification.md
  docs/operations/local-macos.md
  docs/operations/local-lab.md
  docs/operations/github-release.md
  docs/operations/ui-harness.md
  docs/operations/git.md
  docs/operations/permissions.md
  docs/operations/docs-maintenance.md
  docs/operations/skills.md
  docs/reference/product.md
  docs/reference/roadmap.md
  docs/reference/quality.md
  docs/reference/testing.md
  docs/reference/tooling.md
  docs/reference/security-licensing.md
  docs/reference/technology-review.md
  docs/reference/media-capability-matrix.md
  docs/reference/platform-capabilities.md
  docs/reference/release.md
  docs/reference/developer-preview-install.md
  docs/specs/README.md
  docs/specs/architecture/spec.md
  docs/specs/features/editing/spec.md
  docs/specs/features/preview-playback/spec.md
  docs/specs/features/export/spec.md
  docs/specs/features/media-import/spec.md
  docs/specs/features/project-lifecycle/spec.md
  docs/specs/features/text-captions/spec.md
  docs/specs/features/effects-audio/spec.md
  docs/specs/features/assistant/spec.md
  docs/specs/features/assistant-plans/spec.md
  docs/specs/features/workspace-ui/spec.md
  docs/specs/features/motionscene/spec.md
  docs/specs/features/templates/spec.md
  docs/specs/features/external-tools/spec.md
  docs/specs/features/agent-workspace/spec.md
  docs/specs/components/renderer/spec.md
  docs/specs/components/decoder/spec.md
  docs/specs/components/encoder/spec.md
  docs/specs/components/audio-mixer/spec.md
  docs/architecture/README.md
  docs/features/README.md
  docs/operations/README.md
  docs/reference/README.md
  docs/design/README.md
  docs/evidence/README.md
  docs/platforms/README.md
  docs/platforms/macos.md
  docs/platforms/linux.md
  docs/platforms/windows.md
  docs/evidence/claims/README.md
  scripts/stage_codec_licences.sh
  scripts/run_local_lane.sh
  scripts/run_android_lane.sh
  scripts/check_doc_routing.py
  scripts/check_workflow_rules.py
  scripts/test_check_workflow_rules.py
  scripts/check_release_hygiene.py
  scripts/test_check_release_hygiene.py
  scripts/test_or_release.py
  scripts/check_os_boundary.py
  scripts/test_check_doc_routing.py
  scripts/test_check_doc_links.py
  docs/reference/performance/2026-11-06-compositing-and-stages.md
  docs/reference/performance/2026-11-07-conversion-and-matrix.md
  docs/reference/performance/2026-11-08-stage-trace-and-profiles.md
  docs/reference/performance/2026-11-10-owner-project.md
  docs/reference/performance/2026-11-10-preview-and-audio.md
  docs/reference/performance/2026-11-11-webm-writer.md
  docs/reference/performance/rejected-experiments.md
  docs/adr/README.md
  docs/adr/0001-control-and-realtime-planes.md
  docs/adr/0002-wgpu-render-spine-and-native-interop.md
  docs/adr/0003-frame-memory-domain-and-ownership.md
  docs/adr/0004-runtime-capabilities-and-provider-selection.md
  docs/adr/0005-ai-provider-boundary.md
  docs/adr/0006-autonomous-agent-execution-contract.md
  docs/adr/0007-declarative-motion-scenes-and-procedural-isolation.md
  docs/adr/0008-product-acceptance-and-execution-quality.md
)

for path in "${required_files[@]}"; do
  if [[ ! -f "$path" ]]; then
    fail "required file is missing: $path"
  fi
done

# The licence gate names the licence the repository actually ships under. It was
# `MIT License` until 2026-12-02; the check exists so that a LICENSE file replaced
# by boilerplate, truncated, or left behind by a template is caught, so it has to
# move whenever the repository licence moves.
if ! grep -Fq 'GNU GENERAL PUBLIC LICENSE' LICENSE 2>/dev/null \
  || ! grep -Fq 'Version 3, 29 June 2007' LICENSE 2>/dev/null; then
  fail 'LICENSE does not contain the expected GNU GPL version 3 text'
fi
# The full text is 674 lines; a stub that only says "GPLv3" would satisfy a grep
# and not a distributor's obligation to ship the licence.
licence_lines="$(wc -l < LICENSE)"
if [[ "$licence_lines" -lt 600 ]]; then
  fail "LICENSE is $licence_lines lines; the GPLv3 text alone is 674, so this is not it"
fi

# The app and the crates ship as one product, and `or version` prints the
# crate version, so a release that bumps only the pubspec would report a
# different version from the one on the download page.
app_version="$(sed -n 's/^version: *\([\.0-9]*\)+.*/\1/p' apps/or_app/pubspec.yaml | head -n 1)"
crate_version="$(grep -A 6 '^\[workspace.package\]' Cargo.toml | sed -n 's/^version *= *"\([^"]*\)"/\1/p' | head -n 1)"
if [[ -z "$app_version" || -z "$crate_version" ]]; then
  fail 'could not read the app version from apps/or_app/pubspec.yaml or Cargo.toml'
fi
if [[ "$app_version" != "$crate_version" ]]; then
  fail "apps/or_app/pubspec.yaml is $app_version but Cargo.toml [workspace.package] is $crate_version; bump both"
fi

# A command the documentation tells a person to type must be executable in the
# index. `scripts/acceptance.sh` was tracked as 100644 while every sibling was
# 100755, so a fresh clone answered "Permission denied" to the very command
# AGENTS.md names. Every tracked shell script under `scripts/` is executable,
# without an exceptions list to keep true.
while IFS=$'\t' read -r record path; do
  mode="${record%% *}"
  if [[ "$mode" != "100755" ]]; then
    fail "tracked shell script is not executable in the index: $path"
  fi
done < <(git ls-files -s -- 'scripts/*.sh')

# One pass over the tracked set, using git's own plumbing instead of two
# subprocesses per file. The previous form ran `git cat-file -e`, `git show` and
# `git diff --no-index --check` once per tracked file per side (in index and in
# the working tree), i.e. roughly 5,700 processes over 1,425 files, and measured
# 40 s of this gate's 71 s on the 2026-11-21 audit host. Reading the same facts
# from three batched git calls costs ~0.1 s and checks exactly the same things:
#
#   * whitespace: `git diff --cached --check <empty tree>` covers the index and
#     `git diff --check` covers the working tree against it, both with git's own
#     rules (trailing whitespace, space-before-tab, CR at end of line). The old
#     `--no-index` form reported CRLF as trailing whitespace, which is the same
#     verdict `eol=lf` already forces on every tracked file.
#   * size and object type: `git cat-file --batch-check` over `:path` specs.
#   * missing, generated and secret paths: a name loop with no git calls.
# A schema-22 `.orproj` is a compact JSON header line followed by a binary blob
# store (`docs/architecture/project-format.md`). `git diff --check` reads the
# store as text and reports its bytes as trailing whitespace, a false positive:
# the file IS binary after its first newline by design. Those files are left
# out of `git diff --check` and their JSON header line is checked instead, under
# the same rules (trailing whitespace, space-before-tab, CR at end of line).
# The detection reads the working tree because the gate judges what is about
# to be committed.
is_binary_orproj() {  # path -> 0 when the file has a binary store
  python3 - "$1" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()
if b"\x00" in data:
    raise SystemExit(0)
cut = data.find(b"\n")
if cut == -1:
    raise SystemExit(1)
try:
    data[cut + 1 :].decode("utf-8")
except UnicodeDecodeError:
    raise SystemExit(0)
raise SystemExit(1)
PY
}

check_orproj_header_whitespace() {  # path... -> 0 when every header is clean
  python3 - "$@" <<'PY'
import re
import sys

bad = False
for path in sys.argv[1:]:
    data = open(path, "rb").read()
    cut = data.find(b"\n")
    header = data if cut == -1 else data[:cut]
    for number, line in enumerate(header.split(b"\n"), 1):
        body = line[:-1] if line.endswith(b"\r") else line
        if line.endswith(b"\r"):
            print(f"{path}:{number}: CR at end of line.")
            bad = True
        if body.rstrip(b" \t") != body:
            print(f"{path}:{number}: trailing whitespace.")
            bad = True
        if re.search(rb" \t", body):
            print(f"{path}:{number}: space before tab in indent.")
            bad = True
raise SystemExit(1 if bad else 0)
PY
}

binary_orproj_paths=()
diff_excludes=()
while IFS= read -r -d '' orproj_path; do
  [[ -f "$orproj_path" ]] || continue
  if is_binary_orproj "$orproj_path"; then
    binary_orproj_paths+=("$orproj_path")
    diff_excludes+=(":(exclude)$orproj_path")
  fi
done < <(git ls-files -z -- ':(icase)*.orproj')

empty_tree="$(git hash-object -t tree /dev/null)"

index_whitespace="$(git diff --cached --check --no-color "$empty_tree" -- . "${diff_excludes[@]}" 2>&1)" || {
  status=$?
  if [[ -n "$index_whitespace" ]]; then
    printf 'Whitespace issue in index content:\n%s\n' "$index_whitespace" >&2
    failed=1
  elif (( status > 1 )); then
    fail "could not check index whitespace (git diff exit $status)"
  fi
}

worktree_whitespace="$(git diff --check --no-color -- . "${diff_excludes[@]}" 2>&1)" || {
  status=$?
  if [[ -n "$worktree_whitespace" ]]; then
    printf 'Whitespace issue in working-tree content:\n%s\n' "$worktree_whitespace" >&2
    failed=1
  elif (( status > 1 )); then
    fail "could not check working-tree whitespace (git diff exit $status)"
  fi
}

if (( ${#binary_orproj_paths[@]} > 0 )); then
  if ! header_whitespace="$(check_orproj_header_whitespace "${binary_orproj_paths[@]}" 2>&1)"; then
    printf 'Whitespace issue in .orproj JSON header:\n%s\n' "$header_whitespace" >&2
    failed=1
  fi
fi

# A tracked path whose working-tree file is gone would otherwise be invisible to
# `git diff --check` (it reports deletions, not missing files).
while IFS= read -r -d '' path; do
  fail "tracked file is missing from the working tree: $path"
done < <(git ls-files -d -z)

# Object sizes in one call: `:path` resolves the index entry, so this reads the
# staged content the gate is judging rather than whatever the working tree holds.
# `git cat-file --batch-check` answers one line per input line, so the sizes are
# paired back with the paths by position.
tracked_sizes=()
while IFS= read -r size_record; do
  tracked_sizes+=("$size_record")
done < <(
  git ls-files -z |
    while IFS= read -r -d '' path; do printf ':%s\n' "$path"; done |
    git cat-file --batch-check='%(objecttype) %(objectsize)' 2>/dev/null || true
)

while IFS= read -r -d '' path; do
  tracked_count=$((tracked_count + 1))

  case "/$path/" in
    */.codegraph/*|*/.DS_Store/*|*/node_modules/*|*/target/*|*/build/*|*/dist/*|*/.dart_tool/*|*/.gradle/*|*/coverage/*)
      fail "generated or local path is tracked: $path"
      ;;
  esac

  case "$path" in
    .env.example)
      # An explicitly named root template is allowed; do not put secrets in it.
      ;;
    .env|.env.*|*/.env|*/.env.*)
      fail "environment file is tracked: $path"
      ;;
  esac

  basename="${path##*/}"
  case "$basename" in
    id_rsa|id_ed25519|*.p12|*.P12|*.pfx|*.PFX)
      fail "private-key or certificate file type is tracked: $path"
      ;;
  esac

  # Positional pairing with the batched `--batch-check` output above: both lists
  # come from the same `git ls-files -z` order, so entry n here is entry n there.
  size_record="${tracked_sizes[$size_index]:-}"
  size_index=$((size_index + 1))
  object_type="${size_record%% *}"
  object_size="${size_record##* }"
  if [[ "$object_type" != blob ]]; then
    fail "could not read the index version of tracked file: $path"
  elif (( object_size > max_bytes )); then
    printf 'FAIL: tracked file exceeds 25 MiB: %s (%s bytes)\n' "$path" "$object_size" >&2
    failed=1
  fi
done < <(git ls-files -z)



# The bindings are generated, and the generator WIPES the clippy exemption that
# keeps ~165 `unsafe` blocks from being reported as missing a SAFETY comment. The
# lane that asserts it (`crates/or_app_bridge/tests/generated_bindings_header.rs`)
# only runs under `cargo test --workspace`, so a per-crate run -- which is what a
# normal work loop does -- cannot see the loss. Four commits on 2026-11-22 carried
# a generated file without it for exactly that reason.
if ! bash scripts/regenerate_bindings.sh --check; then
  failed=1
fi

# Documentation gates. These replaced the archived execution-plan validator,
# which only checked a paused ledger. These check the surfaces that are still
# live: broken routing links, stale current-claim documents, and claim records.
if ! python3 scripts/check_doc_links.py; then
  failed=1
fi

if ! bash scripts/check_doc_freshness.sh --quiet; then
  failed=1
fi

# A routing entry is only useful if its target exists and every current document
# is actually reachable from AGENTS.md. Moving a document without fixing routing
# used to fail only the link gate, which cannot see an orphan.
if ! python3 scripts/check_doc_routing.py; then
  failed=1
fi

# The rules that used to be prose in AGENTS.md and docs/ (the three original
# rules, the version sync, the OS-boundary allowlist cap, one build command per
# target, `or test` adapter coverage, zero-build GitHub Release lane) are
# mechanical now. A rule that cannot fail is a rule that drifts.
if ! python3 scripts/check_workflow_rules.py; then
  failed=1
fi
run_test "the workflow-rule validator regression checks failed" python3 scripts/test_check_workflow_rules.py

# The anti-leak gate and the one-command release script are the last checks
# before something becomes public. Their fail-closed behaviour is checked
# hermetically: a token in a commit, a taken tag and a dirty tree each block.
run_test "the release hygiene gate checks failed" python3 scripts/test_check_release_hygiene.py
run_test "the one-command release script checks failed" python3 scripts/test_or_release.py
run_test "the fleet runner checks failed" python3 scripts/test_or_fleet.py

# The routing validator is the only gate that sees an orphaned document, so its
# reject-a-broken-tree behaviour needs its own regression guard.
run_test "the documentation routing validator regression checks failed" python3 scripts/test_check_doc_routing.py

# The link checker's archive and skill-root exemptions are prefix tests, and a
# prefix test written against "docs/archive/" silently stops matching on Windows
# because `Path` re-spells the separator. Its regression guard pins the
# host-independent spelling.
run_test "the documentation link checker regression checks failed" python3 scripts/test_check_doc_links.py

if ! python3 scripts/check_claims.py; then
  failed=1
fi

# The claim validator now resolves each `implementation_sha` in Git, so its
# reject-a-fabricated-receipt behaviour needs its own regression guard. It also
# needs full history, which is why repo-hygiene.yml checks out with
# `fetch-depth: 0` instead of the default shallow clone.
run_test "the claim-evidence validator regression checks failed" python3 scripts/test_check_claims.py

# `or_core` owns canonical project state, so GPU, media, audio, text-shaping,
# scripting and AI-runtime layers must not be reachable from it. This replaces
# the boundary check that only ran as a side effect of the paused execution
# plan validator.
if ! python3 scripts/check_or_core_deps.py; then
  failed=1
fi

# OS adapter boundary: new target_os cfg or loader-search-path env sites
# belong in or_os_adapter_* or the composition root; legacy sites stay frozen
# in an only-shrinking allowlist.
if ! python3 scripts/check_os_boundary.py; then
  failed=1
fi

# A test lane that lost its `#[test]` attribute still compiles, still has a body, and
# still asserts — it simply never runs, and `cargo test` reports every OTHER lane green.
# Inserting a function above one by text is what does it, and that happened eleven times
# in one session. Only `cargo clippy --all-targets` notices (`duplicated attribute`, then
# `function … is never used`) and clippy is not what a person runs while iterating.
if ! python3 scripts/check-lane-attributes.py; then
  failed=1
fi

# A Dart doc comment attaches to the next declaration only when they are adjacent, and
# nothing says a word when they are not. Three shapes have cost time on this tree: a block
# followed by a blank line (its declaration reads as undocumented), two blocks above one
# function (the first is dropped silently), and two summaries concatenated with no `///`
# blank line (a function reads as documented by two strangers). Inserting a member by
# anchoring on the text before another one produces the second and third. `flutter analyze`
# and `dart format` both accept all three.
if ! python3 scripts/check-dart-doc-comments.py; then
  failed=1
fi
run_test "the Dart doc-comment guard's own checks failed" python3 scripts/test_check_dart_doc_comments.py

# The acceptance gate's own reporting has to be checkable without running it.
# It once printed `PROJECT_ACCEPTANCE=FAIL — 0 check(s) failed:` while a lane had
# just failed, because three hand-written arms set the flag without naming the
# lane; the summary and the machine-readable report then both read as green.
run_test "the acceptance gate reporting checks failed" python3 scripts/test_acceptance_report.py

# The bounded Linux preflight depends on cache preparation that no compiler
# exercises: staging project-local Cargo/pub caches, probing write access, and
# mirroring a read-only Flutter SDK. A silent break there only shows up as a
# confusing permission error minutes into a native run, so its hermetic unit
# tests run with the other gates.
if [[ "$host_os" == "Linux" ]]; then
  run_test "the bounded Linux preflight preparation checks failed" python3 scripts/test_linux_ui_preflight.py
else
  printf 'SKIP: Linux UI preflight tests require Linux (current host: %s)\n' "$host_os"
fi

# Android work is paused on this project, so the Android-specific hermetic
# suites are behind one switch instead of being deleted: they are still the
# checks that stop a broken SAF report, JNI bridge or registration epoch from
# reaching a device, and CI keeps running them. Set OR_SKIP_ANDROID=1 to skip
# them locally; the default stays "run", so a hosted lane cannot lose coverage
# by forgetting a flag. The non-Android suites below are never skipped.
if [[ "${OR_SKIP_ANDROID:-0}" == "1" ]]; then
  printf 'SKIP: Android hermetic checks (OR_SKIP_ANDROID=1); SAF, JNI, registration epoch, emulator start and preview runner are unverified here\n'
else
  # Two hermetic Android report/runner suites existed without a runner, which made
  # them dead weight: nothing could fail if they rotted. They need no device or
  # network. `test_verify_android_saf_recovery.py` imports the verifier as
  # `scripts.verify_android_saf_recovery`, so it runs as a module from the root.
  run_test "the Android SAF recovery report checks failed" python3 -m scripts.test_verify_android_saf_recovery

  run_test "the Android preview runner control-flow checks failed" python3 scripts/test_android_preview_runner.py

  # The licence stager decides whether the Linux package carries the x264 text.
  run_test "the codec licence stager checks failed" python3 scripts/test_stage_codec_licences.py

  # Every third-party crate in the locked graph is checked against one allowlist.
  # The claim in the licensing page goes stale the moment a dependency is added, and
  # the audit is the only thing that notices; running it here means the page and the
  # graph are the same fact.
  if ! command -v cargo >/dev/null 2>&1; then
    # `audit()` shells out to `cargo metadata`, and a FileNotFoundError used to
    # exit through the same branch as a licence finding, so a PATH without
    # Cargo reported "a third-party crate is outside the licence allowlist".
    fail "the licence audit needs cargo on PATH (export PATH=\"$HOME/.cargo/bin:$PATH\"); it is not installed or not visible here"
  else
    run_test "a third-party crate is outside the licence allowlist (see docs/reference/security-licensing.md)" python3 scripts/licence_audit.py
  fi

  # `--disable-asm` does not merely drop the hand-written assembly: FFmpeg's
  # configure falls back to `arch=c` and compiles every NEON/SSE path out, which
  # cost 1.59x on the WebM writer row and 1.5x on decode. The flag is now absent
  # from every recipe, and a prefix that still carries it must fail verification
  # instead of being reused from the build cache.
  run_test "the FFmpeg build-configuration checks failed" python3 scripts/test_verify_ffmpeg_helpers.py

  # The local Android lane must keep reporting BLOCKED for a host precondition and
  # DIRTY for a dirty tree, and must never claim acceptance. Those rules are what
  # stop a local guest run from being mistaken for Android acceptance, so they are
  # checked without a device.
  if [[ "$host_os" == "Linux" ]]; then
    run_test "the local Android lane control-flow checks failed" python3 scripts/test_android_lane.py
  else
    printf 'SKIP: Android lane shell tests require Linux (current host: %s)\n' "$host_os"
  fi

  # The emulator start script must bind the serial the lane reserved. When it did
  # not, the lane waited 120 s for a serial nothing listened on and left a guest
  # running; these checks pin the port, the named port conflict and the guest size
  # without a device, an emulator or /dev/kvm.
  if [[ "$host_os" == "Linux" ]]; then
    run_test "the Android emulator start checks failed" python3 scripts/test_android_emulator_start.py
  else
    printf 'SKIP: Android emulator-start shell tests require Linux (current host: %s)\n' "$host_os"
  fi

  # A native method is declared in Kotlin, wrapped in C++ and implemented in Rust. It can
  # be declared and never implemented, which crashed the app with UnsatisfiedLinkError the
  # first time a preview source set changed.
  run_test "the Android JNI bridge checks failed" python3 scripts/test_android_jni_bridge.py

  # The Android plugin's epoch counters must stay scoped to the state each guards: a
  # preview request cancelling an in-flight source registration dropped selected files from
  # an import, which no local test can exercise without a device.
  run_test "the Android registration epoch checks failed" python3 scripts/test_android_registration_epoch.py

fi

# The shared native UI lock is per UID and outside any one project, so a sibling
# build can hold it; a lane that then died with a bare errno cost an afternoon.
# These checks pin the exclusion, release and named-refusal behaviour hermetically.
run_test "the shared native UI lock checks failed" python3 scripts/test_ui_native_lock.py

# The performance budget is only meaningful if a breach fails and every row
# declares where its threshold came from. Those properties are checked without a
# compiler or a GPU; the injected-regression command that proves a real slowdown
# trips the CLI row is documented in docs/reference/quality.md and run at phase boundaries.
run_test "the performance budget checks failed" python3 scripts/test_bench_quality.py

# The UI harness is the instrument behind every interface claim. Its scenario
# contract (semantic selectors only, validated before anything runs, the negative
# control that must fail loudly) is checked without Xvfb or a device.
run_test "the UI harness contract checks failed" python3 scripts/test_or_ui.py

# A packaged desktop bundle must carry the application entrypoint, not the
# integration-test listener that `flutter test -d <device>` builds into the same
# directory. The 2026-10-19 preview shipped that test build and opened to a black
# screen; this guard is checked hermetically on fake bundles.
run_test "the packaged app-bundle entrypoint checks failed" python3 scripts/test_check_app_bundle.py

# A packaged bundle must not carry the builder's home path or an ELF RUNPATH
# that leaves the install layout: the 2026-12-30 clean-machine audit found an
# `.deb` with `/home/<builder>` in eleven files and three ELFs resolving from
# the build tree or a dev JDK. The sanitiser and its normaliser are checked
# hermetically here, on fake files and one compiled ELF.
run_test "the bundle path sanitiser checks failed" python3 scripts/test_sanitize_bundle_paths.py

# The aggregate release gate is the only check meant to block a merge, so its
# logic must reject `skipped`/`neutral`/`cancelled` as well as `failure`. If this
# logic rots, the gate silently becomes a rubber stamp.
run_test "the aggregate release-gate logic checks failed" python3 scripts/test_release_gate.py

# `or-garbage-clean` deletes files by an allowlist, so the allowlist itself is
# the thing under test: verified OR checkouts only, build paths only, source /
# .git / project / backup paths never, --dry-run removes nothing, and a live
# IPC socket or assistant pointer is kept.
run_test "the garbage-cleaner safety checks failed" python3 scripts/test_or_garbage_clean.py

# The two satellite catalogues ship code and prose, and each has its own test
# suite. Until 2026-12-08 nothing in this gate ran them, so the checked-in agent
# bundle sat THREE releases behind its source: `tooling/or-agent-workspace` gained
# `set-shutter` in `docs/timeline-editing.md`, `docs/cli-first.md` and
# `or-timeline-edit/SKILL.md`, while `apps/or_app/assets/agent_workspace/bundle.json`
# — the copy the installed assistant reads — still described the surface without it.
# `bundle.test.mjs::the checked-in bundle matches the workspace source` failed the
# whole time and nothing asked. A gate that does not run a suite cannot notice.
if command -v node >/dev/null 2>&1; then
  for catalogue in tooling/or-agent-workspace tooling/dsh-or-skills; do
    [[ -d "$catalogue/test" ]] || continue
    # Bare `node --test` discovers every `*.test.mjs` under the catalogue, so a
    # new test file is picked up without anyone editing this gate. Passing the
    # directory instead (`node --test test`) does NOT work: Node 24 resolves the
    # path as a module and fails with MODULE_NOT_FOUND, which is how this block
    # first broke the Windows gate while Debian's older Node accepted it.
    if ! (cd "$catalogue" && node --test >/dev/null 2>&1); then
      fail "$catalogue: its own test suite failed (cd $catalogue && node --test)"
    fi
  done
else
  if [[ -n "${OR_REQUIRE_NODE:-}" ]]; then
    fail "node is required by OR_REQUIRE_NODE but not installed; the satellite catalogues' suites would not run"
  fi
  printf 'WARN: node not available; the satellite catalogues suites were NOT run\n' >&2
fi

# Lint the repository's own shell gates. A gate that fails to parse is worse
# than no gate: it looks like a passing check.
if command -v shellcheck >/dev/null 2>&1; then
  # Every shell script the repository ships, not a hand-picked list. A gate that
  # lints only the files someone remembered to add is how an unlinted script
  # reaches CI and fails there instead.
  # `-x` follows `source` directives. The acceptance builders share one prologue
  # (`scripts/acceptance-common.sh`); without `-x` their variables read as
  # unassigned and the shared file itself was never linted at all.
  while IFS= read -r shell_script; do
    if ! shellcheck -S warning -x "$shell_script"; then
      fail "shellcheck reported problems in $shell_script"
    fi
  done < <(find scripts -name '*.sh' -not -path 'scripts/archive/*' | sort)
else
  # A gate that silently shrinks its own scope is the same defect as a gate that
  # checks nothing: two hosts reporting "check-repo.sh passed" while one of them
  # linted 34 scripts and the other linted none is not the same result. This is a
  # hard failure under OR_REQUIRE_SHELLCHECK (set by the hosted lanes, where the
  # tool is installed) and a loud warning everywhere else, so a local run on a host
  # without the tool is possible but can never be mistaken for a linted run.
  if [[ -n "${OR_REQUIRE_SHELLCHECK:-}" ]]; then
    fail "shellcheck is required by OR_REQUIRE_SHELLCHECK but not installed; $(find scripts -name '*.sh' -not -path 'scripts/archive/*' | wc -l | tr -d ' ') shell scripts would go unlinted"
  fi
  printf 'WARN: shellcheck not available; %s shell scripts were NOT linted\n' \
    "$(find scripts -name '*.sh' -not -path 'scripts/archive/*' | wc -l | tr -d ' ')" >&2
fi

if (( failed != 0 )); then
  printf 'Repository hygiene checks failed.\n' >&2
  exit 1
fi

printf 'Repository hygiene checks passed (%s tracked files; whitespace, paths, size, script modes, license, key-file, docs, claims, dependency boundary and host-appropriate hermetic checks).\n' "$tracked_count"
