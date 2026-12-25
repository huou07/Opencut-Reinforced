#!/usr/bin/env bash
# The lanes that only mean something in a browser.
#
# `flutter test --platform chrome <file>` compiles the file to JavaScript and runs it
# in Chrome, which is the only way to exercise code whose platform is the browser:
# `localStorage`, `window`, `kIsWeb`, and the `BigInt` spelling of a Rust `i64`. A
# lane that cannot run where the code runs proves nothing, so those files carry
# `@TestOn('browser')` and are collected here rather than listed twice.
#
# Why this exists at all: on 2026-12-09 `flutter build web` went from "not configured
# for the web" to compiling, and a compile is not a test. The first browser run of
# `test/editor_settings_test.dart` failed three of five lanes with
# "Unsupported operation: _Namespace" — the settings store asking `path_provider` for
# a directory the browser does not have. This lane is what notices that class of
# mistake, and what will notice it again.
#
# Kept out of `scripts/local_gate.sh`'s light set on purpose: it needs a browser on
# every host, and a host without one must say so rather than pass.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$script_dir/.." && pwd)
cd "$root/apps/or_app"

if [[ -z "${CHROME_EXECUTABLE:-}" ]]; then
  # macOS and Windows are found by the Flutter tool itself; a Linux host usually is
  # not, because Chromium is installed as `chromium` rather than `google-chrome`.
  for candidate in google-chrome google-chrome-stable chromium chromium-browser; do
    if command -v "$candidate" >/dev/null 2>&1; then
      found="$(command -v "$candidate")"
      export CHROME_EXECUTABLE="$found"
      break
    fi
  done
fi

files=()
while IFS= read -r file; do
  files+=("$file")
done < <(grep -rl --include='*_test.dart' "@TestOn('browser')" test | sort)

if [[ ${#files[@]} -eq 0 ]]; then
  echo "no browser lanes found: nothing under apps/or_app/test declares @TestOn('browser')" >&2
  exit 1
fi

# The canary: one lane that asserts `1 == 1`. If this one cannot load, nothing below it
# can, and the reason is the host rather than the product — so the caller is told apart
# from a real failure by exit status 78 (a capability gap) instead of 1.
canary="test/browser_canary_test.dart"
if [[ "${1:-}" == "--canary" ]]; then
  files=("$canary")
fi

echo "== browser lanes: ${files[*]} (CHROME_EXECUTABLE=${CHROME_EXECUTABLE:-<discovered by flutter>})"

# One file at a time, each with a bound. A page that waits for a browser connection
# that never comes must fail in minutes and name its file, not hold the gate open:
# measured 2026-12-09, the three-file run sat in `flutter-browser` for twelve minutes
# on the Windows host with nothing in the lane log to say which file it was on.
# `timeout` is coreutils and is absent on a stock macOS, so the bound is used when it
# exists and the plain invocation is not made to depend on it.
bound="${OR_BROWSER_LANE_TIMEOUT:-300}"
for file in "${files[@]}"; do
  if command -v timeout >/dev/null 2>&1; then
    if ! timeout "$bound" flutter test --platform chrome --no-pub "$file"; then
      if [[ "$file" == "$canary" ]]; then
        # ANY failure of a lane that only asserts `1 == 1` is a statement about the host,
        # including the one measured on the Windows host 2026-12-09: it printed
        # `File modified during build. Build must be rerun.` and then hung until the bound
        # killed it (`timeout` exit 124). Reporting that as a product failure made the gate
        # red for five revisions over a lane whose only assertion is a constant.
        echo "this host cannot load a browser suite at all: $canary" >&2
        exit 78
      fi
      echo "browser lane failed or exceeded ${bound}s: $file" >&2
      exit 1
    fi
  else
    flutter test --platform chrome --no-pub "$file"
  fi
done
