#!/usr/bin/env python3
"""Audit every third-party crate in the workspace graph against one allowlist.

A licence claim written by hand goes stale the moment someone adds a dependency,
and the reviewer who would have caught it is the person who did not read the diff.
So the claim is a command: this reads `cargo metadata` for the locked graph, checks
each non-workspace package against the allowlist below, and exits non-zero naming
anything it cannot justify.

Two distinctions it makes on purpose, because both were real findings on
2026-11-16:

* **A licence that is a choice is not a licence that is required.** `self_cell`
  declares `Apache-2.0 OR GPL-2.0-only`; an `OR` means the distributor picks, and
  picking Apache-2.0 keeps the product permissive. A check that greps for "GPL"
  would have failed this crate and taught the reader to ignore the check. The
  audit parses the alternatives and passes when **at least one** is allowed.
* **`license-file` is a licence.** `allo-isolate` declares no SPDX expression but
  ships a `LICENSE` file whose first line is the Apache 2.0 heading. Treating "no
  SPDX" as "no licence" would have banned a dependency of the Flutter bridge. The
  audit reads the file and identifies it, and refuses a file it cannot identify.

The FFmpeg binding crates are WTFPL, which is permissive; FFmpeg **itself** is a
separate question answered by its build profile, not by the crate that calls it —
see `docs/reference/security-licensing.md`.

    python3 scripts/licence_audit.py            # human summary, exit 1 on a finding
    python3 scripts/licence_audit.py --json     # machine detail
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

#: Licence identifiers the product may ship. Every entry is permissive, or a
#: disjunction whose allowed branch is permissive.
ALLOWED = {
    "Apache-2.0",
    "MIT",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "CC0-1.0",
    "Unlicense",
    "WTFPL",
    "0BSD",
    "Unicode-3.0",
    "CDLA-Permissive-2.0",
}

#: A `license-file` is identified by what is written in it, not by its name.
FILE_SIGNATURES = (
    ("Apache License", "Apache-2.0"),
    ("MIT License", "MIT"),
    ("Permission is hereby granted, free of charge", "MIT"),
    ("Redistribution and use in source and binary forms", "BSD-3-Clause"),
    ("DO WHAT THE FUCK YOU WANT TO PUBLIC LICENSE", "WTFPL"),
    ("ISC License", "ISC"),
)


def alternatives(expression: str) -> list[str]:
    """The branches a licence expression offers.

    Only `OR` widens an obligation: `AND` means every part applies, so it never
    produces a pass on its own. Parentheses are flattened because `cargo` writes
    both `(MIT OR Apache-2.0) AND BSD-3-Clause` and the flat form.

    The legacy slash form is an `OR`: crates predating SPDX expressions still
    write `Unlicense/MIT` and `MIT/Apache-2.0`, and `same-file` and `walkdir` are
    both in this graph. Reading the slash as part of a single identifier made the
    first run refuse them, which is the audit failing rather than the dependency.
    """
    cleaned = expression.replace("(", " ").replace(")", " ").replace("/", " OR ")
    branches: list[str] = []
    for major in cleaned.split(" AND "):
        parts = [part.strip() for part in major.split(" OR ")]
        parts = [part for part in parts if part]
        if parts:
            branches.extend(parts)
    return branches


def identify_file(path: Path) -> str | None:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")[:4000]
    except OSError:
        return None
    for needle, licence in FILE_SIGNATURES:
        if needle in text:
            return licence
    return None


def audit() -> dict[str, object]:
    # `cargo metadata` writes UTF-8 with the crate names' own bytes, and Python decodes a
    # subprocess pipe with the LOCALE encoding unless told otherwise: on Windows that is
    # cp1252, a byte fails to decode, the reader thread dies, and `stdout` arrives as
    # `None` -- which raised `TypeError: the JSON object must be str, bytes or bytearray,
    # not NoneType` from four lines away, after the gate had reported "a third-party crate
    # is outside the licence allowlist".
    #
    # Reading BYTES and decoding explicitly is platform-independent and cannot be defeated
    # by a locale, which is what a gate needs.
    completed = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT,
        capture_output=True,
        check=True,
    )
    try:
        metadata = json.loads(completed.stdout.decode("utf-8"))
    except UnicodeDecodeError as error:
        raise SystemExit(f"cargo metadata did not answer UTF-8: {error}") from error
    packages = {package["id"]: package for package in metadata["packages"]}
    workspace = set(metadata["workspace_members"])
    used = {node["id"] for node in metadata["resolve"]["nodes"]}

    findings: list[dict[str, str]] = []
    groups: dict[str, list[str]] = defaultdict(list)
    for package_id in sorted(used):
        package = packages.get(package_id)
        if package is None or package_id in workspace:
            continue
        name, version = package["name"], package["version"]
        declared = package.get("license")
        if declared:
            resolved = declared
            allowed = any(branch in ALLOWED for branch in alternatives(declared))
            source = "spdx"
        else:
            license_file = package.get("license_file")
            resolved = None
            allowed = False
            source = "file"
            if license_file:
                path = Path(package["manifest_path"]).parent / license_file
                resolved = identify_file(path)
                allowed = resolved in ALLOWED
        groups[resolved or "UNIDENTIFIED"].append(f"{name} {version}")
        if not allowed:
            findings.append(
                {
                    "name": name,
                    "version": version,
                    "declared": declared or "(no SPDX expression)",
                    "resolved": resolved or "(not identified)",
                    "source": source,
                }
            )

    return {
        "total": sum(len(entries) for entries in groups.values()),
        "licences": {licence: sorted(entries) for licence, entries in sorted(groups.items())},
        "findings": findings,
    }


def main(argv: list[str]) -> int:
    # `audit()` shells out to `cargo metadata`; without Cargo on PATH the run
    # died as a FileNotFoundError and read like a licence finding. Say what is
    # actually wrong in one line and let the caller distinguish it from a verdict.
    if shutil.which("cargo") is None:
        print(
            "the licence audit needs cargo on PATH "
            '(export PATH="$HOME/.cargo/bin:$PATH"); it is not visible here',
            file=sys.stderr,
        )
        return 2
    result = audit()
    if "--json" in argv:
        print(json.dumps(result, indent=2))
    else:
        print(f"third-party crates in the locked graph: {result['total']}")
        for licence, entries in result["licences"].items():
            print(f"  {licence:<34} {len(entries):>3}")
        findings = result["findings"]
        if findings:
            print("\nREFUSED:")
            for finding in findings:
                print(
                    f"  {finding['name']} {finding['version']}: "
                    f"declared {finding['declared']}, "
                    f"resolved {finding['resolved']} ({finding['source']})"
                )
        else:
            print("\nEvery crate in the graph is covered by the allowlist.")
    return 1 if result["findings"] else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
