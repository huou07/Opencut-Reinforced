#!/usr/bin/env python3
"""A stand-in local speech server for the voiceover-local journey.

The product speaks to an OpenAI-compatible local server at /health,
/v1/voices and /v1/audio/speech. `docs/reference/quality.md` records that the
throwaway fake used to verify this path is not committed, so the journey in
`scripts/ui_scenarios/voiceover-local.json` fails on a machine that does not
happen to have such a server running. This is that server, committed: it answers
the three endpoints, returns a real 16-bit mono WAV, and refuses a voice it does
not know the way a restarted server would.

Usage: fake_local_tts.py --port 8000 [--log PATH]
"""
from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse

SAMPLE_RATE = 24000
VOICES = [{"id": "fake-linh", "name": "Linh (fake)", "description": "stand-in voice"}]


def wav(seconds: float, frequency: float = 220.0) -> bytes:
    """A real PCM WAV: the dialog rejects anything whose header is not RIFF/WAVE."""
    frames = int(SAMPLE_RATE * seconds)
    samples = bytearray()
    for index in range(frames):
        # A quiet fade so the clip has a beginning and an end, not a click.
        envelope = min(1.0, index / 480.0, (frames - index) / 480.0)
        value = int(8000 * envelope * math.sin(2 * math.pi * frequency * index / SAMPLE_RATE))
        samples += struct.pack("<h", value)
    header = b"RIFF" + struct.pack("<I", 36 + len(samples)) + b"WAVE"
    fmt = b"fmt " + struct.pack("<IHHIIHH", 16, 1, 1, SAMPLE_RATE, SAMPLE_RATE * 2, 2, 16)
    data = b"data" + struct.pack("<I", len(samples)) + bytes(samples)
    return header + fmt + data


def read_body(handler: BaseHTTPRequestHandler) -> bytes:
    """The dialog writes its JSON body chunked (Dart adds no Content-Length).

    Reading only ``Content-Length`` saw an empty body and answered "unknown
    voice", which looked like a client that forgot to send one.
    """
    if (handler.headers.get("Transfer-Encoding") or "").lower() == "chunked":
        chunks = bytearray()
        while True:
            size_line = handler.rfile.readline().strip()
            if not size_line:
                break
            size = int(size_line.split(b";")[0], 16)
            if size == 0:
                # Consume the trailer, which a chunked body always ends with.
                while handler.rfile.readline().strip():
                    pass
                break
            chunks += handler.rfile.read(size)
            handler.rfile.read(2)  # the CRLF after each chunk
        return bytes(chunks)
    length = int(handler.headers.get("Content-Length") or 0)
    return handler.rfile.read(length) if length else b""


class Handler(BaseHTTPRequestHandler):
    log_path: str | None = None
    voices: list[dict] = []

    def _log(self, line: str) -> None:
        if not Handler.log_path:
            return
        with open(Handler.log_path, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")

    def _send(self, status: int, body: bytes, content_type: str) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler's name
        path = urlparse(self.path).path
        if path == "/health":
            self._log("GET /health")
            self._send(200, json.dumps({
                "backend": "fake", "sample_rate": SAMPLE_RATE,
                "max_streams": 1, "active": 0, "waiting": 0,
            }).encode(), "application/json")
            return
        if path == "/v1/voices":
            self._log("GET /v1/voices")
            self._send(200, json.dumps({"data": Handler.voices}).encode(), "application/json")
            return
        self._send(404, b"{}", "application/json")

    def do_POST(self) -> None:  # noqa: N802
        path = urlparse(self.path).path
        raw = read_body(self)
        if path == "/v1/audio/speech":
            try:
                payload = json.loads(raw or b"{}")
            except json.JSONDecodeError:
                payload = {}
            voice = payload.get("voice")
            self._log(f"POST /v1/audio/speech voice={voice}")
            if not any(entry["id"] == voice for entry in Handler.voices):
                self._send(404, b'{"error":"Voice not found"}', "application/json")
                return
            self._send(200, wav(0.4), "audio/wav")
            return
        if path == "/v1/voices":
            self._log(f"POST /v1/voices bytes={len(raw)}")
            entry = {"id": "fake-cloned", "name": "Cloned (fake)", "description": "enrolled"}
            if not any(item["id"] == entry["id"] for item in Handler.voices):
                Handler.voices.append(entry)
            self._send(200, json.dumps(entry).encode(), "application/json")
            return
        self._send(404, b"{}", "application/json")

    def log_message(self, *_args) -> None:
        return


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--log", default=None)
    parser.add_argument("--voice", action="append", default=[])
    arguments = parser.parse_args()
    Handler.log_path = arguments.log
    Handler.voices = list(VOICES)
    for voice in arguments.voice:
        Handler.voices.append({"id": voice, "name": voice, "description": "seeded"})
    server = ThreadingHTTPServer(("127.0.0.1", arguments.port), Handler)
    print(f"fake local speech server on http://127.0.0.1:{arguments.port}", flush=True)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        thread.join()
    except KeyboardInterrupt:
        server.shutdown()
    return 0


if __name__ == "__main__":
    sys.exit(main())
