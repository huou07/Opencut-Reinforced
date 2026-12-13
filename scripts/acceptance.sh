#!/usr/bin/env bash
# OR admission gate.
#
# Scope: what this Debian workstation can prove about the product, bounded by a
# wall clock. It is deliberately stronger than scripts/check-repo.sh, which only
# checks repository hygiene and documents, and weaker than hosted CI, which owns
# native, packaged and cross-platform acceptance.
#
# Codec-fixture lanes run here when the pinned FFmpeg 8 binaries are installed
# (FFmpeg 8 is required: the proxy filter graph uses `scale=...:reset_sar=1`,
# which Debian 13's FFmpeg 7 rejects). Anything that needs a GPU, Android, macOS,
# Windows or a packaged artifact stays the authority of GitHub Actions and is NOT
# simulated here. A check that cannot run is reported as UNVERIFIED, never as a
# pass, and every unselected lane is named in the final record.
#
# Usage: bash scripts/acceptance.sh [--timeout N]
set -uo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT" || exit 1

# The pinned FFmpeg 8 prefix owns both the build (cargo links its libav) and the
# runtime (the linked `libav*.so` resolve from it). `local_gate.sh` exports this
# for the same reason; without it a freshly built `or` binary fails at load with
# `libavutil.so.60: cannot open shared object file` and every Rust lane that
# spawns the CLI reports exit 127. The media-fixture block below resolves its own
# standalone FFmpeg 8 binaries for PATH, which is a different need.
OR_FFMPEG_LIB_DIR="${OR_FFMPEG_PREFIX:-$HOME/or-build/ffmpeg-8.1.3-install}/lib"
if [[ -d "$OR_FFMPEG_LIB_DIR" ]]; then
  export LD_LIBRARY_PATH="$OR_FFMPEG_LIB_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi

CHECK_TIMEOUT=900
if [[ "${1:-}" == "--timeout" && -n "${2:-}" ]]; then CHECK_TIMEOUT=$2; fi

failed=0
unverified=()
# Machine-readable gate report for `.aeh/quality.json`. `not_run` mirrors every
# lane this run did not execute, with the reason printed on the console, and
# `covered_gates` only ever names a gate whose local checks actually ran and
# passed. The report is runtime state under `.hub/` and is gitignored.
not_run_checks=()
covered_gates=()
# Names of the lanes that failed, so the final line can say which check produced
# the FAIL instead of only that some check did.
failed_checks=()
unverified_lane() {
  local name=$1 reason=$2
  printf '\n== %s ==\n' "$name"
  printf 'RESULT: UNVERIFIED — %s\n' "$reason"
  unverified+=("$name: $reason")
  not_run_checks+=("$name"$'\t'"$reason")
}

# Exit status of the most recent `run` call, for callers that need to know
# whether a gate passed without re-running it.
run_rc=0
run() {
  local name=$1; shift
  printf '\n== %s ==\n' "$name"
  local rc=0
  timeout --signal=TERM --kill-after=30 "${CHECK_TIMEOUT}s" "$@" || rc=$?
  run_rc=$rc
  case "$rc" in
    0) printf 'RESULT: PASS — %s\n' "$name" ;;
    124|137) printf 'RESULT: FAIL (timeout %ss) — %s\n' "$CHECK_TIMEOUT" "$name"; failed=1; failed_checks+=("$name (timeout)") ;;
    *) printf 'RESULT: FAIL (exit %s) — %s\n' "$rc" "$name"; failed=1; failed_checks+=("$name (exit $rc)") ;;
  esac
}

run 'Repository hygiene, document and claim gates' \
  bash scripts/check-repo.sh
if (( run_rc == 0 )); then
  covered_gates+=("source-integrity")
fi

# Every committed lock file must resolve without a write, because a hosted job
# runs the link probe with `--locked`. A version bump in one workspace that is
# not carried into `tools/ffmpeg-link-probe/Cargo.lock` fails there and nowhere
# else, so the gate resolves each lock here instead.
run 'Lock files resolve without a write' \
  bash scripts/check-locks.sh

# The hosted Rust lane runs rustfmt and clippy with `-D warnings` before the
# tests; running neither locally is how a duplicated attribute reached CI.
run 'Rust formatting' \
  cargo fmt --all -- --check
run 'Rust clippy' \
  cargo clippy --workspace --all-targets --locked -- -D warnings

# The documented local Rust lanes.
run 'Rust core and CLI tests' \
  cargo test -p or_core -p or_cli --locked
run 'Rust bridge, IPC and runtime tests' \
  cargo test -p or_app_bridge -p or_ipc -p or_runtime --locked

# The media lanes and the eight tests the media crates mark `#[ignore]` were
# previously omitted entirely, so a green gate said nothing about them. They are
# runnable here once the pinned FFmpeg 8 binaries are on PATH: the proxy filter
# graph uses `scale=...:reset_sar=1`, an FFmpeg 8 option, so Debian 13's FFmpeg 7
# fails it. Widen to them when FFmpeg 8 is installed; otherwise name every
# omitted lane as UNVERIFIED instead of silently dropping it.
FFMPEG8_DIR="${HOME}/.local/ffmpeg8"
if [[ -x "$FFMPEG8_DIR/ffmpeg" && -x "$FFMPEG8_DIR/ffprobe" ]]; then
  export PATH="$FFMPEG8_DIR:$PATH"
  printf '\n== Media codec toolchain ==\n'
  printf 'using FFmpeg 8 from %s (%s)\n' "$FFMPEG8_DIR" "$("$FFMPEG8_DIR/ffmpeg" -version | head -n1)"
  # Two lanes generate their own fixtures with `-f lavfi`. A trimmed runtime
  # build can carry every decoder and encoder and still omit that input device,
  # so the fixture lanes are reported as UNVERIFIED with that reason rather than
  # failing as if the product were broken.
  if "$FFMPEG8_DIR/ffmpeg" -hide_banner -f lavfi -i testsrc=size=16x16:rate=2 \
      -frames:v 1 -c:v ffv1 -f matroska -y /dev/null >/dev/null 2>&1; then
    run 'Media probe integration tests (real FFmpeg 8)' \
      cargo test -p or_core --test media_probe_integration --locked -- --ignored
    run 'Media artifact integration tests (real FFmpeg 8)' \
      cargo test -p or_core --test media_artifacts_integration --locked -- --ignored
  else
    printf 'note: this FFmpeg 8 build has no lavfi input device, so the fixture-generating lanes are listed as UNVERIFIED\n'
    unverified_lane 'Media probe integration tests (synthetic fixtures)' \
      "the FFmpeg 8 build on this host has no lavfi input device, and the lane generates its own fixtures"
    unverified_lane 'Media artifact integration tests (synthetic fixtures)' \
      "the FFmpeg 8 build on this host has no lavfi input device, and the lane generates its own fixtures"
  fi
  run 'Media crate tests' \
    cargo test -p or_media --locked
  run 'Media crate codec-enabled export writer' \
    cargo test -p or_media --test software_export --locked -- --ignored
else
  unverified_lane 'Media probe integration tests (5 ignored tests)' \
    "FFmpeg 8 is not installed at $FFMPEG8_DIR, and the proxy filter graph needs its reset_sar option"
  unverified_lane 'Media artifact integration tests (2 ignored tests)' \
    "FFmpeg 8 is not installed at $FFMPEG8_DIR, and the proxy filter graph needs its reset_sar option"
  unverified_lane 'or_media crate tests and the codec-enabled export writer' \
    "or_media was not selected because the pinned FFmpeg 8 binaries are not installed at $FFMPEG8_DIR"
fi

# One bounded performance budget, measured on this named host class. A breach
# fails the gate; a host that cannot produce an honest number is UNVERIFIED with
# the exact command that would settle it, never a fabricated threshold. Scope,
# baselines and limits are in `scripts/bench_quality.py` and `docs/reference/quality.md`.
printf '\n== Performance budget (local, Debian OptiPlex-class host) ==\n'
# A bench row is only measurable when its prebuilt release binary is FRESH, and a gate
# that runs after any source edit is otherwise guaranteed to answer UNVERIFIED — which
# reads as "cannot measure on this host" when the truth is "nobody rebuilt this yet".
# Building the lanes' binaries is not a measurement, so the gate does it and then asks.
# `--no-run` compiles and stops; `|| true` is deliberate, because a host that cannot
# build one is a real UNVERIFIED that `bench_quality.py` reports with its own reason
# rather than a `set -e` exit that would look like a budget breach.
for lane in "or_core:command_latency" "or_render:render_frame_time" \
            "or_render:motion_raster_time" "or_media:software_export" \
            "or_render:queue_priority"; do
  timeout --signal=TERM --kill-after=30 "${CHECK_TIMEOUT}s" \
    cargo test -p "${lane%%:*}" --test "${lane##*:}" --no-run --locked --offline \
    >/dev/null 2>&1 || true
done
# The motion-scene profile is a RELEASE lane: a debug build of it would be measured
# against a release budget and fail for the wrong reason.
timeout --signal=TERM --kill-after=30 "${CHECK_TIMEOUT}s" \
  cargo test -p or_render --release --test motion_scene_profile --no-run --locked --offline \
  >/dev/null 2>&1 || true
bench_rc=0
timeout --signal=TERM --kill-after=30 "${CHECK_TIMEOUT}s" \
  python3 scripts/bench_quality.py || bench_rc=$?
case "$bench_rc" in
  0) printf 'RESULT: PASS — Performance budget\n' ;;
  3)
    printf 'RESULT: UNVERIFIED — the benchmark could not measure a row on this host; see the reason above.\n'
    unverified+=("Performance budget: a benchmark row could not be measured on this host")
    not_run_checks+=("Performance budget"$'\t'"a benchmark row could not be measured on this host; the exact command to settle it is: cargo test -p or_media --test software_export --no-run --locked && python3 scripts/bench_quality.py")
    ;;
  124|137) printf 'RESULT: FAIL (timeout %ss) — Performance budget\n' "$CHECK_TIMEOUT"; failed=1; failed_checks+=("Performance budget (timeout)") ;;
  *) printf 'RESULT: FAIL (exit %s) — Performance budget\n' "$bench_rc"; failed=1; failed_checks+=("Performance budget (exit $bench_rc)") ;;
esac

# Crates the bounded local gate deliberately does not select. They stay named so
# the record never reads as broader coverage than it has.
unverified_lane 'or_render tests' \
  'not selected by this bounded local gate; GPU/offscreen-render behaviour is hosted-CI authority'
unverified_lane 'or_audio tests' \
  'not selected by this bounded local gate because the mixer tests need a real device; the device path itself is verified on Debian (see docs/evidence/2026-11-13/debian-audio-device-verification.md) and hosted CI is the authority for the crate'
unverified_lane 'or_ai tests' \
  'not selected by this bounded local gate; provider credentials and hosted model runtimes are owner/hosted-CI authority'
unverified_lane 'or_whisper_provider tests' \
  'not selected by this bounded local gate; the model download and runtime are owner/hosted-CI authority'

if command -v flutter >/dev/null 2>&1; then
  # The Flutter test runner can fail to start for host reasons: the native-assets
  # hook may need to download Rust components, and the `flutter` wrapper rewrites
  # `bin/cache/engine.stamp` beside its own script, which a read-only shared SDK
  # cache denies. Both are host capability gaps, not test failures: report
  # UNVERIFIED with the reason instead of leaving a permanently red gate. The
  # classification is deliberately narrow. It applies only when the run produced
  # no test progress at all, so a suite that starts and then fails is still FAIL.
  # The hosted Flutter lane fails on a formatting diff before it runs a single
  # test, and an editor that reformats on save hides that locally.
  run 'Dart formatting' \
    bash -c 'cd apps/or_app && dart format --output=none --set-exit-if-changed .'

  # `flutter analyze` covers lib/, test/ AND integration_test/, which is exactly the set
  # the hosted lane gates a merge on. Running it here costs ~2 s and catches what the
  # tests cannot: a fake that stops being concrete. A fixture overriding 31 of 201 gateway
  # members was left without `noSuchMethod` for three commits and only CI saw it, because
  # this script had no analyze step at all and `flutter test` does not analyse
  # integration_test/.
  run 'Dart analysis (lib, test, integration_test)' \
    bash -c 'cd apps/or_app && flutter analyze --no-pub'

  printf '\n== Flutter widget tests (fake gateway) ==\n'
  out=$(mktemp)
  rc=0
  # `--concurrency` is pinned because the DEFAULT is one engine per core, and each engine
  # is a whole Flutter runner: on a 20-core host with 15 GB that is 20 JVMs against a
  # suite whose working set does not fit, and the run HANGS rather than failing — the tool
  # sat in `futex_do_wait` with a `flutter_tester` that never started, and three such runs
  # from two days earlier were still holding the cache lock when I found them. Eight
  # completes the same 1 123 lanes in 78 s against 152 s at one, so the pin costs nothing.
  timeout --signal=TERM --kill-after=30 "${CHECK_TIMEOUT}s" \
    bash -c 'cd apps/or_app && flutter test --no-pub --concurrency=8' >"$out" 2>&1 || rc=$?
  host_gap=''
  if ! grep -qE '^[0-9]{2}:[0-9]{2} \+[0-9]+' "$out"; then
    if grep -qE 'Building native assets failed|component download failed' "$out"; then
      host_gap='the Flutter native-assets hook could not download its Rust components on this host, so no test ran'
    elif grep -qE 'update_engine_version\.sh.*Permission denied' "$out"; then
      host_gap='the shared Flutter SDK cache is not writable by this user, so the flutter wrapper could not start and no test ran'
    fi
  fi
  if [[ -n "$host_gap" ]]; then
    printf 'RESULT: UNVERIFIED — %s.\n' "$host_gap"
    printf '        Hosted CI owns this lane; this is not a pass.\n'
    unverified+=("Flutter widget tests: $host_gap")
    not_run_checks+=("Flutter widget tests"$'\t'"$host_gap")
  else
    case "$rc" in
      0) printf 'RESULT: PASS — Flutter widget tests (fake gateway)\n' ;;
      124|137) printf 'RESULT: FAIL (timeout %ss) — Flutter widget tests\n' "$CHECK_TIMEOUT"; failed=1; failed_checks+=("Flutter widget tests (timeout)") ;;
      *) printf 'RESULT: FAIL (exit %s) — Flutter widget tests\n' "$rc"; failed=1; failed_checks+=("Flutter widget tests (exit $rc)") ;;
    esac
  fi
  rm -f "$out"
else
  printf '\nRESULT: UNVERIFIED — flutter is not installed; UI behaviour was not exercised\n'
  unverified+=("Flutter widget tests: flutter is not installed")
  not_run_checks+=("Flutter widget tests"$'\t'"flutter is not installed")
fi

# The bounded Linux UI preflight is the one runtime lane this workstation can
# execute end to end: a native Flutter debug app under Xvfb with real Rust state,
# canonical screenshots and a semantics dump. It refuses to run on a dirty tree
# and on insufficient RAM/disk so its temporary toolchain rewrite stays
# attributable; those preconditions are UNVERIFIED, not failures.
printf '\n== Bounded Linux UI preflight (native editor journey under Xvfb) ==\n'
if [ "$(uname -s)" != "Linux" ]; then
  # The lane builds and drives a Linux bundle; on any other host it can only
  # report a precondition, so it is not evidence and must not read as a failure.
  printf 'RESULT: UNVERIFIED — this lane builds a Linux app, so it runs on the Linux host only\n'
  unverified+=("Bounded Linux UI preflight: run it on the Debian host")
  not_run_checks+=("Bounded Linux UI preflight"$'\t'"Linux host lane; run it on Debian")
else
  preflight_rc=0
  timeout --signal=TERM --kill-after=30 "${CHECK_TIMEOUT}s" \
    python3 scripts/run_linux_ui_preflight.py || preflight_rc=$?
  case "$preflight_rc" in
    0) printf 'RESULT: PASS — Bounded Linux UI preflight\n' ;;
    3)
      printf 'RESULT: UNVERIFIED — the bounded preflight reported a host precondition (clean tree, RAM, disk or tool availability)\n'
      unverified+=("Bounded Linux UI preflight: host precondition not met; see its report")
      not_run_checks+=("Bounded Linux UI preflight"$'\t'"host precondition not met (clean tree, RAM, disk or tool availability); see its report")
      ;;
    124|137) printf 'RESULT: FAIL (timeout %ss) — Bounded Linux UI preflight\n' "$CHECK_TIMEOUT"; failed=1; failed_checks+=("Bounded Linux UI preflight (timeout)") ;;
    *) printf 'RESULT: FAIL (exit %s) — Bounded Linux UI preflight\n' "$preflight_rc"; failed=1; failed_checks+=("Bounded Linux UI preflight (exit $preflight_rc)") ;;
  esac
fi

# The scanner CI pins, not whatever `gitleaks` happens to be on this host.
#
# A distribution gitleaks (Debian ships 8.16.0) reads the old `[allowlist]` table
# and silently ignores the `[[allowlists]]` form this repository's `.gitleaks.toml`
# uses, so it reported the recorded `design_authority_sha` false positive as a leak
# while the pinned scanner reports none: a local run that disagrees with CI in the
# unsafe direction proves nothing and wastes the reader's time. The version and
# digest are read out of the workflow that runs the scan, so there is one pin, and
# the binary is cached by version and verified against that digest before it runs.
secret_scan_step="$(awk '/Scan history for secrets with a pinned gitleaks/{found=1} found && /- name:/{if (seen) exit; seen=1} found' .github/workflows/repo-hygiene.yml)"
gitleaks_version="$(printf '%s\n' "$secret_scan_step" | sed -n 's/^ *version=\([0-9][0-9.]*\)$/\1/p' | head -n 1)"
gitleaks_sha256="$(printf '%s\n' "$secret_scan_step" | sed -n 's/^ *sha256=\([0-9a-f]\{64\}\)$/\1/p' | head -n 1)"
if [[ -z "$gitleaks_version" || -z "$gitleaks_sha256" ]]; then
  printf '\n== Secret scan (pinned gitleaks) ==\n'
  printf 'RESULT: UNVERIFIED — the pinned scanner is not readable from repo-hygiene.yml.\n'
  unverified+=("Secret scan: the pinned gitleaks version and digest could not be read from repo-hygiene.yml")
  not_run_checks+=("Secret scan (pinned gitleaks)"$'\t'"the pin could not be read from repo-hygiene.yml, so no secret scan backed this gate")
else
  gitleaks_bin="${OR_TOOLS_CACHE:-$HOME/.cache/or-tools}/gitleaks-$gitleaks_version/gitleaks"
  if [[ ! -x "$gitleaks_bin" ]] && command -v curl >/dev/null 2>&1; then
    fetch_dir="$(dirname "$gitleaks_bin")"
    mkdir -p "$fetch_dir"
    if curl -sSfL -o "$fetch_dir/gitleaks.tar.gz" \
      "https://github.com/gitleaks/gitleaks/releases/download/v${gitleaks_version}/gitleaks_${gitleaks_version}_linux_x64.tar.gz" \
      && printf '%s  %s\n' "$gitleaks_sha256" "$fetch_dir/gitleaks.tar.gz" | sha256sum -c - >/dev/null 2>&1 \
      && tar -xzf "$fetch_dir/gitleaks.tar.gz" -C "$fetch_dir" gitleaks; then
      :
    else
      rm -rf "$fetch_dir"
    fi
  fi
  if [[ -x "$gitleaks_bin" ]]; then
    run "Secret scan (pinned gitleaks $gitleaks_version, digest verified)" \
      "$gitleaks_bin" detect --source . --redact --no-banner --exit-code 1
  else
    printf '\n== Secret scan (pinned gitleaks) ==\n'
    printf 'RESULT: UNVERIFIED — pinned gitleaks %s is not cached and could not be fetched.\n' "$gitleaks_version"
    printf '        Fetch it once with network access, or rely on the pinned scan in repo-hygiene.yml.\n'
    unverified+=("Secret scan: pinned gitleaks $gitleaks_version is unavailable on this host")
    not_run_checks+=("Secret scan (pinned gitleaks $gitleaks_version)"$'\t'"the pinned scanner is neither cached nor fetchable, so no secret scan backed this gate; repo-hygiene.yml owns it")
  fi
fi

# The hosted release lanes are the authority for native, packaged and
# cross-platform claims; this local gate never simulates them. They are named so
# the gate report and the console agree about what this run did not cover.
unverified_lane 'platform-verification' \
  'GitHub Actions authority: the hosted Android, macOS, Windows and Linux platform matrix was not run on this host'
unverified_lane 'release-gate' \
  'the aggregate hosted release-gate check that gates merges runs only in GitHub Actions'
unverified_lane 'packaging' \
  'packaged installers and their independent decode checks are built and installed only in hosted CI'

# Emit the gate report the project-owned quality contract declares. It is written
# on both outcomes: a failed gate still has to say which lanes ran. A lane that
# ran is never in `not_run`, and a gate is never `covered` unless its checks
# passed, so the report can only understate coverage, never overstate it.
write_gate_report() {
  local report_dir="$ROOT/.hub"
  local report_path="$report_dir/gate-report.json"
  local not_run_file covered_file failed_file
  not_run_file="$(mktemp)"
  covered_file="$(mktemp)"
  failed_file="$(mktemp)"
  if (( ${#not_run_checks[@]} )); then
    printf '%s\n' "${not_run_checks[@]}" >"$not_run_file"
  fi
  if (( ${#covered_gates[@]} )); then
    printf '%s\n' "${covered_gates[@]}" >"$covered_file"
  fi
  # The report said `covered_gates: ["source-integrity"]` while a lane had just
  # failed, because a failure was only ever a console line. A reader of the file
  # could not tell a clean run from a red one, so the names travel with it.
  if (( ${#failed_checks[@]} )); then
    printf '%s\n' "${failed_checks[@]}" >"$failed_file"
  fi
  mkdir -p "$report_dir"
  if python3 - "$report_path" "$not_run_file" "$covered_file" "$failed_file" "$(uname -s)" "$(uname -m)" <<'PY'
import json
import pathlib
import sys

report_path, not_run_path, covered_path, failed_path, os_name, arch = sys.argv[1:7]


def lines(path):
    try:
        text = pathlib.Path(path).read_text(encoding="utf-8")
    except OSError:
        return []
    return [line for line in text.splitlines() if line]


not_run = []
for line in lines(not_run_path):
    check, _, reason = line.partition("\t")
    not_run.append({"check": check, "reason": reason})

payload = {
    "skipped": [],
    "failed": lines(failed_path),
    "not_run": not_run,
    "covered_gates": lines(covered_path),
    "artifacts": [],
    "runner": {
        "kind": "local",
        "os": os_name.lower(),
        "arch": arch,
        "label": "debian-optiplex-class",
    },
    "evidence_class": "local-source",
    "limitations": [
        "This report is local Debian evidence only; the hosted release gates (platform-verification, release-gate and packaging) were not executed here.",
        "Every lane this gate did not run is named in not_run with the reason it printed; covered_gates names only gates whose local checks passed.",
        "The bounded performance budget is a coarse best-of-N regression guard for the named Debian OptiPlex-class host, not a frame-time or latency budget.",
    ],
}
pathlib.Path(report_path).write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
PY
  then
    printf '\ngate report: %s\n' "$report_path"
  else
    printf '\nWARN: could not write the gate report at %s\n' "$report_path" >&2
  fi
  rm -f "$not_run_file" "$covered_file" "$failed_file"
}

printf '\nNOTE: Android, macOS, Windows and packaged-acceptance lanes remain hosted-CI authority and are UNVERIFIED here.\n'
if (( failed == 0 )); then
  covered_gates+=("product-build")
fi
write_gate_report
if (( failed )); then
  # A lane that sets `failed` without naming itself would make this line say
  # "0 check(s) failed", which is how a red run once read as a green one. Every
  # arm records its name now, and this keeps a future arm from regressing it.
  if (( ${#failed_checks[@]} == 0 )); then
    printf '\nPROJECT_ACCEPTANCE=FAIL — a lane failed without naming itself; read the RESULT lines above.\n'
    exit 1
  fi
  printf '\nPROJECT_ACCEPTANCE=FAIL — %d check(s) failed:\n' "${#failed_checks[@]}"
  for check_name in "${failed_checks[@]}"; do
    printf '  - %s\n' "$check_name"
  done
  exit 1
fi
if (( ${#unverified[@]} )); then
  printf '\nPROJECT_ACCEPTANCE=PASS with %d UNVERIFIED lane(s):\n' "${#unverified[@]}"
  for lane in "${unverified[@]}"; do
    printf '  - %s\n' "$lane"
  done
else
  printf '\nPROJECT_ACCEPTANCE=PASS\n'
fi
