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
export PATH

failed=0
tracked_count=0
host_os="$(uname -s)"
max_bytes=$((25 * 1024 * 1024))

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  failed=1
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
  docs/platforms/macos/README.md
  docs/platforms/macos/performance/profiling.md
  docs/platforms/linux/README.md
  docs/platforms/linux/performance/profiling.md
  docs/platforms/windows/README.md
  docs/platforms/windows/performance/profiling.md
  docs/evidence/claims/README.md
  scripts/stage_codec_licences.sh
  scripts/run_local_lane.sh
  scripts/run_android_lane.sh
  scripts/check_doc_routing.py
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

if ! grep -Fq 'MIT License' LICENSE 2>/dev/null; then
  fail 'LICENSE does not contain the expected MIT License text'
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

check_whitespace() {
  local revision="$1"
  local label="$2"
  local path="$3"
  local output
  local status

  if output="$(git diff --no-index --check -- /dev/null <(git show "${revision}:${path}") 2>&1)"; then
    status=0
  else
    status=$?
  fi

  if [[ -n "$output" ]]; then
    printf 'Whitespace issue in %s content for %s:\n%s\n' "$label" "$path" "$output" >&2
    failed=1
  elif (( status > 1 )); then
    fail "could not check whitespace in $label content for $path (git exit $status)"
  fi
}

while IFS= read -r -d '' path; do
  tracked_count=$((tracked_count + 1))

  if git cat-file -e ":$path" 2>/dev/null; then
    check_whitespace '' 'index' "$path"
  else
    fail "could not read the index version of tracked file: $path"
  fi

  if [[ -e "$path" || -L "$path" ]]; then
    if output="$(git diff --no-index --check -- /dev/null "$path" 2>&1)"; then
      status=0
    else
      status=$?
    fi
    if [[ -n "$output" ]]; then
      printf 'Whitespace issue in working-tree content for %s:\n%s\n' "$path" "$output" >&2
      failed=1
    elif (( status > 1 )); then
      fail "could not check working-tree whitespace for $path (git exit $status)"
    fi
  else
    fail "tracked file is missing from the working tree: $path"
  fi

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

  if size="$(git cat-file -s ":$path" 2>/dev/null)"; then
    if (( size > max_bytes )); then
      printf 'FAIL: tracked file exceeds 25 MiB: %s (%s bytes)\n' "$path" "$size" >&2
      failed=1
    fi
  else
    fail "could not determine tracked file size: $path"
  fi
done < <(git ls-files -z)



# Documentation gates. These replaced the archived execution-plan validator,
# which only checked a paused ledger. These check the surfaces that are still
# live: broken routing links, stale current-claim documents, and claim records.
if ! python3 scripts/check_doc_links.py; then
  failed=1
fi

if ! bash scripts/check_doc_freshness.sh; then
  failed=1
fi

# A routing entry is only useful if its target exists and every current document
# is actually reachable from AGENTS.md. Moving a document without fixing routing
# used to fail only the link gate, which cannot see an orphan.
if ! python3 scripts/check_doc_routing.py; then
  failed=1
fi

# The routing validator is the only gate that sees an orphaned document, so its
# reject-a-broken-tree behaviour needs its own regression guard.
if ! python3 scripts/test_check_doc_routing.py; then
  fail "the documentation routing validator regression checks failed"
fi

# The link checker's archive and skill-root exemptions are prefix tests, and a
# prefix test written against "docs/archive/" silently stops matching on Windows
# because `Path` re-spells the separator. Its regression guard pins the
# host-independent spelling.
if ! python3 scripts/test_check_doc_links.py; then
  fail "the documentation link checker regression checks failed"
fi

if ! python3 scripts/check_claims.py; then
  failed=1
fi

# The claim validator now resolves each `implementation_sha` in Git, so its
# reject-a-fabricated-receipt behaviour needs its own regression guard. It also
# needs full history, which is why repo-hygiene.yml checks out with
# `fetch-depth: 0` instead of the default shallow clone.
if ! python3 scripts/test_check_claims.py; then
  fail "the claim-evidence validator regression checks failed"
fi

# `or_core` owns canonical project state, so GPU, media, audio, text-shaping,
# scripting and AI-runtime layers must not be reachable from it. This replaces
# the boundary check that only ran as a side effect of the paused execution
# plan validator.
if ! python3 scripts/check_or_core_deps.py; then
  failed=1
fi

# The bounded Linux preflight depends on cache preparation that no compiler
# exercises: staging project-local Cargo/pub caches, probing write access, and
# mirroring a read-only Flutter SDK. A silent break there only shows up as a
# confusing permission error minutes into a native run, so its hermetic unit
# tests run with the other gates.
if [[ "$host_os" == "Linux" ]]; then
  if ! python3 scripts/test_linux_ui_preflight.py; then
    fail "the bounded Linux preflight preparation checks failed"
  fi
else
  printf 'SKIP: Linux UI preflight tests require Linux (current host: %s)\n' "$host_os"
fi

# Two hermetic Android report/runner suites existed without a runner, which made
# them dead weight: nothing could fail if they rotted. They need no device or
# network. `test_verify_android_saf_recovery.py` imports the verifier as
# `scripts.verify_android_saf_recovery`, so it runs as a module from the root.
if ! python3 -m scripts.test_verify_android_saf_recovery; then
  fail "the Android SAF recovery report checks failed"
fi

if ! python3 scripts/test_android_preview_runner.py; then
  fail "the Android preview runner control-flow checks failed"
fi

# The licence stager decides whether the Linux package carries the x264 text.
if ! python3 scripts/test_stage_codec_licences.py; then
  fail "the codec licence stager checks failed"
fi

# Every third-party crate in the locked graph is checked against one allowlist.
# The claim in the licensing page goes stale the moment a dependency is added, and
# the audit is the only thing that notices; running it here means the page and the
# graph are the same fact.
if ! python3 scripts/licence_audit.py >/dev/null 2>&1; then
  python3 scripts/licence_audit.py || true
  fail "a third-party crate is outside the licence allowlist (see docs/reference/security-licensing.md)"
fi

# `--disable-asm` does not merely drop the hand-written assembly: FFmpeg's
# configure falls back to `arch=c` and compiles every NEON/SSE path out, which
# cost 1.59x on the WebM writer row and 1.5x on decode. The flag is now absent
# from every recipe, and a prefix that still carries it must fail verification
# instead of being reused from the build cache.
if ! python3 scripts/test_verify_ffmpeg_helpers.py; then
  fail "the FFmpeg build-configuration checks failed"
fi

# The local Android lane must keep reporting BLOCKED for a host precondition and
# DIRTY for a dirty tree, and must never claim acceptance. Those rules are what
# stop a local guest run from being mistaken for Android acceptance, so they are
# checked without a device.
if [[ "$host_os" == "Linux" ]]; then
  if ! python3 scripts/test_android_lane.py; then
    fail "the local Android lane control-flow checks failed"
  fi
else
  printf 'SKIP: Android lane shell tests require Linux (current host: %s)\n' "$host_os"
fi

# The emulator start script must bind the serial the lane reserved. When it did
# not, the lane waited 120 s for a serial nothing listened on and left a guest
# running; these checks pin the port, the named port conflict and the guest size
# without a device, an emulator or /dev/kvm.
if [[ "$host_os" == "Linux" ]]; then
  if ! python3 scripts/test_android_emulator_start.py; then
    fail "the Android emulator start checks failed"
  fi
else
  printf 'SKIP: Android emulator-start shell tests require Linux (current host: %s)\n' "$host_os"
fi

# A native method is declared in Kotlin, wrapped in C++ and implemented in Rust. It can
# be declared and never implemented, which crashed the app with UnsatisfiedLinkError the
# first time a preview source set changed.
if ! python3 scripts/test_android_jni_bridge.py; then
  fail "the Android JNI bridge checks failed"
fi

# The Android plugin's epoch counters must stay scoped to the state each guards: a
# preview request cancelling an in-flight source registration dropped selected files from
# an import, which no local test can exercise without a device.
if ! python3 scripts/test_android_registration_epoch.py; then
  fail "the Android registration epoch checks failed"
fi

# The shared native UI lock is per UID and outside any one project, so a sibling
# build can hold it; a lane that then died with a bare errno cost an afternoon.
# These checks pin the exclusion, release and named-refusal behaviour hermetically.
if ! python3 scripts/test_ui_native_lock.py; then
  fail "the shared native UI lock checks failed"
fi

# The performance budget is only meaningful if a breach fails and every row
# declares where its threshold came from. Those properties are checked without a
# compiler or a GPU; the injected-regression command that proves a real slowdown
# trips the CLI row is documented in docs/reference/quality.md and run at phase boundaries.
if ! python3 scripts/test_bench_quality.py; then
  fail "the performance budget checks failed"
fi

# The UI harness is the instrument behind every interface claim. Its scenario
# contract (semantic selectors only, validated before anything runs, the negative
# control that must fail loudly) is checked without Xvfb or a device.
if ! python3 scripts/test_or_ui.py; then
  fail "the UI harness contract checks failed"
fi

# A packaged desktop bundle must carry the application entrypoint, not the
# integration-test listener that `flutter test -d <device>` builds into the same
# directory. The 2026-10-19 preview shipped that test build and opened to a black
# screen; this guard is checked hermetically on fake bundles.
if ! python3 scripts/test_check_app_bundle.py; then
  fail "the packaged app-bundle entrypoint checks failed"
fi

# The aggregate release gate is the only check meant to block a merge, so its
# logic must reject `skipped`/`neutral`/`cancelled` as well as `failure`. If this
# logic rots, the gate silently becomes a rubber stamp.
if ! python3 scripts/test_release_gate.py; then
  fail "the aggregate release-gate logic checks failed"
fi

# Lint the repository's own shell gates. A gate that fails to parse is worse
# than no gate: it looks like a passing check.
if command -v shellcheck >/dev/null 2>&1; then
  # Every shell script the repository ships, not a hand-picked list. A gate that
  # lints only the files someone remembered to add is how an unlinted script
  # reaches CI and fails there instead.
  while IFS= read -r shell_script; do
    if ! shellcheck -S warning "$shell_script"; then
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

printf 'Repository hygiene checks passed (%s tracked files; whitespace, paths, size, license, key-file, docs, claims, dependency boundary and host-appropriate hermetic checks).\n' "$tracked_count"
