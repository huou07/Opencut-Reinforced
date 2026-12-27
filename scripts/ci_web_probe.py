#!/usr/bin/env python3
"""Boot the live Web UI in headless Chrome and assert no startup errors.

Runs a tiny same-origin proxy that injects an error listener into the host's
index.html, then asks Chrome to dump the DOM after the app mounts. The probe
fails on any uncaught startup error (including `_Namespace`) or when the
Flutter app never mounts. No Playwright/Node dependency is downloaded.
"""
from __future__ import annotations

import http.server
import socketserver
import subprocess
import sys
import threading
import urllib.request
from pathlib import Path

LIVE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8737"
CHROME = sys.argv[2] if len(sys.argv) > 2 else "google-chrome"
LIVE = LIVE.rstrip("/")
INJECT = r"""
<script>
window.__orBootErrors = [];
window.addEventListener('error', function (e) {
  var err = e.error || {};
  window.__orBootErrors.push(String((err.name || 'Error') + ': ' + (err.message || e.message || '') + ' ' + (err.stack || '')));
});
window.addEventListener('unhandledrejection', function (e) {
  window.__orBootErrors.push('rejection: ' + String(e.reason));
});
setTimeout(function () {
  var mounted = !!document.querySelector('flt-glass-pane, flutter-view, flt-scene-host, canvas');
  var out = document.createElement('pre');
  out.id = 'or-probe-result';
  out.textContent = 'OR_PROBE ' + JSON.stringify({errors: window.__orBootErrors, mounted: mounted});
  document.documentElement.appendChild(out);
}, 12000);
</script>
"""


class Proxy(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_args):  # quiet server log
        pass

    def _proxy(self, method: str) -> None:
        if self.path.split("?", 1)[0] in ("/api/events", "/api/workspace/events", "/api/assistant/events"):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        target = LIVE + self.path
        length = int(self.headers.get("Content-Length", "0") or 0)
        payload = self.rfile.read(length) if length else None
        headers = {}
        if self.headers.get("Content-Type"):
            headers["Content-Type"] = self.headers["Content-Type"]
        request = urllib.request.Request(target, data=payload, headers=headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=30) as answer:
                body = answer.read()
                status = answer.status
                content_type = answer.headers.get("Content-Type", "application/octet-stream")
        except Exception as error:  # pragma: no cover - reported by probe
            self.send_response(502)
            self.end_headers()
            self.wfile.write(str(error).encode())
            return
        if self.path.split("?", 1)[0] in ("/", "/index.html"):
            text = body.decode("utf-8", errors="replace")
            if "</head>" in text:
                text = text.replace("</head>", INJECT + "</head>", 1)
            else:
                text = INJECT + text
            body = text.encode("utf-8")
            content_type = "text/html; charset=utf-8"
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):  # noqa: N802
        self._proxy("GET")

    def do_POST(self):  # noqa: N802
        self._proxy("POST")

    def do_PUT(self):  # noqa: N802
        self._proxy("PUT")

    def do_DELETE(self):  # noqa: N802
        self._proxy("DELETE")

def main() -> int:
    socketserver.TCPServer.allow_reuse_address = True
    with socketserver.TCPServer(("127.0.0.1", 0), Proxy) as server:
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        command = [
            CHROME,
            "--headless=new",
            "--no-sandbox",
            "--disable-gpu",
            "--disable-dev-shm-usage",
            "--window-size=1280,720",
            "--virtual-time-budget=16000",
            "--dump-dom",
            f"http://127.0.0.1:{port}/",
        ]
        completed = subprocess.run(command, capture_output=True, text=True, timeout=90)
        server.shutdown()
    output = completed.stdout
    import html
    import json
    import re
    match = re.search(r'<pre id="or-probe-result">([^<]*)</pre>', output)
    if not match:
        print(completed.stderr[-4000:], file=sys.stderr)
        print("browser probe produced no result", file=sys.stderr)
        return 1
    marker = html.unescape(match.group(1)).removeprefix("OR_PROBE ")
    report = json.loads(marker)
    print("web probe:", report)
    if not report.get("mounted"):
        print("Flutter app did not mount", file=sys.stderr)
        return 1
    if report.get("errors"):
        print("Web UI logged startup errors: " + "; ".join(map(str, report["errors"])), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
