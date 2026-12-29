"""Reads the JSON document of a `.orproj` file in either wire layout.

Schema <= 21 is one UTF-8 JSON document. Schema 22 is a compact JSON header line
followed by a binary blob store (`<json bytes>\\n<store bytes>`), so reading the
whole file as text and handing it to `json.loads` fails on the store's bytes.

A tool that only inspects the document's JSON (acceptance checks, reports) asks
this module for the parsed document instead of parsing the file itself, so the
same script reads a version 21 file and a version 22 file.

The authoritative decoder is `or_core::project_wire` + `load_project_file`; this
is the read-only JSON view for the Python gates, the same split the CLI's
`project_json_text` makes.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any


def project_json(project: Path | str) -> dict[str, Any]:
    """Returns the parsed JSON document of a `.orproj` file (schema 21 or 22)."""
    raw = Path(project).read_bytes()
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        text = ""
    if text:
        try:
            value = json.loads(text)
        except json.JSONDecodeError:
            value = None
        if isinstance(value, dict):
            return value
    # Schema 22: the compact JSON header ends at the first newline; the bytes
    # after it are the binary blob store (not text, so not decoded).
    separator = raw.find(b"\n")
    if separator == -1:
        raise ValueError(f"{project}: not a JSON document and has no blob-store header")
    header = raw[:separator].decode("utf-8")
    value = json.loads(header)
    if not isinstance(value, dict):
        raise ValueError(f"{project}: the JSON header is not an object")
    return value


def project_body(project: Path | str) -> dict[str, Any]:
    """Returns the `project` object of a `.orproj` file (schema 21 or 22)."""
    value = project_json(project)
    project_value = value.get("project")
    if not isinstance(project_value, dict):
        raise ValueError(f"{project}: the document has no `project` object")
    return project_value
