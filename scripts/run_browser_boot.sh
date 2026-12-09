#!/usr/bin/env bash
# Boot the built page in a real browser and say whether it came up.
#
# `flutter-web-build` compiles the browser target and `flutter test --platform chrome`
# runs units in it; neither mounts the application. This does: it serves
# `apps/or_app/build/web`, opens it in Chrome, and asks two questions that only a
# browser can answer — did the engine mount a view, and did the page log an uncaught
# error on the way up?
#
# It is deliberately not an assertion about pixels or about the host: a page whose host
# is not running is the honest state here, and a shell that draws its empty projects
# screen without a host is exactly what should happen.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$script_dir/.." && pwd)
cd "$root/apps/or_app"

if [[ ! -f build/web/index.html ]]; then
  echo "no build/web/index.html: run 'flutter build web' first (the gate runs it as flutter-web-build)" >&2
  exit 1
fi

if [[ -z "${CHROME_EXECUTABLE:-}" ]]; then
  for candidate in google-chrome google-chrome-stable chromium chromium-browser; do
    if command -v "$candidate" >/dev/null 2>&1; then
      found="$(command -v "$candidate")"
      export CHROME_EXECUTABLE="$found"
      break
    fi
  done
fi
if [[ -z "${CHROME_EXECUTABLE:-}" ]]; then
  echo "no browser to boot the page in: set CHROME_EXECUTABLE" >&2
  exit 1
fi

port=$(python3 - <<'PY'
import socket
with socket.socket() as probe:
    probe.bind(("127.0.0.1", 0))
    print(probe.getsockname()[1])
PY
)
probe="build/web/__boot_probe.html"
cat > "$probe" <<'HTML'
<!doctype html>
<html>
  <body>
    <div id="report">pending</div>
    <iframe id="app" src="/index.html" width="1024" height="768"></iframe>
    <script>
      // The page under test is same-origin, so its uncaught errors can be read from
      // here. Chrome's `--dump-dom` then carries the verdict in the DOM, which is the
      // only channel a headless CLI run has.
      const report = document.getElementById('report');
      const errors = [];
      const frame = document.getElementById('app');
      frame.addEventListener('load', () => {
        const view = frame.contentWindow;
        view.addEventListener('error', (event) => {
          // `event.message` is empty for a thrown non-Error; the stack on `event.error`
          // is what names the frame that threw.
          const detail = event.error && (event.error.stack || String(event.error));
          errors.push('error: ' + (event.message || '(no message)') +
            ' @ ' + (event.filename || '?') + ':' + (event.lineno || 0) +
            (detail ? ' stack=' + String(detail).slice(0, 400) : ''));
        });
        view.addEventListener('unhandledrejection', (event) => {
          errors.push('rejection: ' + String(event.reason));
        });
      });
      setTimeout(() => {
        const doc = frame.contentDocument;
        const mounted = doc && doc.querySelector('flt-glass-pane') ? 'mounted' : 'not-mounted';
        report.textContent = 'BOOT ' + mounted + ' errors=' + errors.length +
          (errors.length ? ' :: ' + errors.join(' | ') : '');
      }, 15000);
    </script>
  </body>
</html>
HTML
cleanup_probe() { rm -f "$probe"; }

dom=$(mktemp)
console=$(mktemp)
cleanup() {
  if [[ -n "${server_pid:-}" ]]; then
    kill "$server_pid" 2>/dev/null || true
  fi
  rm -f "$dom" "$console" "$probe"
}
trap cleanup EXIT

(cd build/web && exec python3 -m http.server "$port" --bind 127.0.0.1) >/dev/null 2>&1 &
server_pid=$!
for _ in $(seq 1 40); do
  if curl -sf -o /dev/null "http://127.0.0.1:$port/"; then break; fi
  sleep 0.25
done

bound="${OR_BROWSER_BOOT_TIMEOUT:-90}"
timeout "$bound" "$CHROME_EXECUTABLE" \
  --headless=new --no-sandbox --disable-gpu \
  --enable-logging=stderr --v=0 \
  --virtual-time-budget=20000 \
  --dump-dom "http://127.0.0.1:$port/__boot_probe.html" >"$dom" 2>"$console" || true

status=0
verdict=$(grep -o "BOOT mounted errors=[0-9]*\( :: .*\)\?" "$dom" | head -1)
if [[ -z "$verdict" ]]; then
  echo "the page never reported: the probe's 15 s check did not run (bound ${bound}s)" >&2
  status=1
elif [[ "$verdict" != "BOOT mounted errors=0" ]]; then
  echo "the page did not come up clean: $verdict" >&2
  status=1
fi

if [[ $status -eq 0 ]]; then
  echo "the page mounted its view with no uncaught error (${bound}s bound, port $port)"
fi
exit $status
