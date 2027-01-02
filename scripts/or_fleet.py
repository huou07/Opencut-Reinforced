#!/usr/bin/env python3
"""Optional parallel fleet run: `or build` + `or test` on several hosts at once.

    scripts/or_fleet.py [--deb] [--mac-ssh HOST] [--win-ssh HOST]
                        [--fast] [--json] [--ssh-timeout SECONDS]

Daily dev work stays LOCAL (Debian). This script is only for the Release /
cross-OS verification mode when the Mac and Windows machines are switched on:

- Each requested target runs on its own machine. The local `deb` target runs in
  this process; `--mac-ssh HOST` / `--win-ssh HOST` run the same build+test
  sequence over ssh (`scripts/or_build_and_test.py <target> --json` on the host).
- Before launching, every remote host gets a SHORT ssh probe (default 5 s). A
  host that does not answer is reported `offline` immediately and never stalls
  the run: the reachable hosts still run in parallel.
- Results are merged into ONE JSON document on stdout (`targets[]` with
  `status`, `duration_ms`, `build`, `test`, and a `summary` roll-up) plus a
  compact text table in non-JSON mode. Exit code is 0 only when every requested
  target ran and passed.

Host aliases are arguments, never hardcoded: the binary has no machine name.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import shlex
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_AND_TEST = ROOT / "scripts" / "or_build_and_test.py"

# target -> the `or test` target and the default checkout folder on a remote host
# (a conventional per-user path; `--*-root` overrides it).
TARGET_OS = {"deb": "linux", "mac": "macos", "windows": "windows"}
REMOTE_DEFAULT_ROOT = {
    "mac": "$HOME/Projects/OR",
    "windows": "%USERPROFILE%/src/or-mission",
}


class FleetError(Exception):
    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code
        self.message = message


def ssh_probe(host: str, timeout: float) -> bool:
    """True when `ssh host true` answers within `timeout` seconds.

    BatchMode + ConnectTimeout means a sleeping host answers quickly (refused /
    timeout) instead of hanging on a password prompt.
    """
    try:
        result = subprocess.run(
            [
                "ssh",
                "-o",
                "BatchMode=yes",
                "-o",
                f"ConnectTimeout={max(1, int(timeout))}",
                host,
                "echo or-fleet-ready",
            ],
            capture_output=True,
            text=True,
            timeout=timeout + 2,
        )
    except (OSError, subprocess.TimeoutExpired):
        return False
    return result.returncode == 0 and "or-fleet-ready" in result.stdout


def run_local(target: str, args: argparse.Namespace) -> dict:
    """Runs scripts/or_build_and_test.py <target> --json locally and parses it."""
    command = [sys.executable, str(BUILD_AND_TEST), target, "--json"]
    if args.fast:
        command.append("--fast")
    started = time.monotonic()
    result = subprocess.run(
        command,
        capture_output=True,
        text=True,
        cwd=str(ROOT),
    )
    duration_ms = int((time.monotonic() - started) * 1000)
    return summarise_target(target, "local", result.returncode, result.stdout, result.stderr, duration_ms)


def run_remote(target: str, host: str, args: argparse.Namespace) -> dict:
    """Runs the same build+test sequence on `host` over ssh (one command)."""
    root = args.mac_root if target == "mac" else args.win_root
    root = root or REMOTE_DEFAULT_ROOT[target]
    # The remote `or build_and_test` script lives in that checkout; run it with
    # the target's python3. `--fast` is passed through so a cross-OS smoke stays
    # quick; the release mode (no --fast) runs the full `or test`.
    script = f"{root}/scripts/or_build_and_test.py"
    fast_flag = " --fast" if args.fast else ""
    if target == "mac":
        env_prefix = ""
        if args.mac_env:
            # entries are NEWLINE separated so a value may contain ';' or spaces
            exports = " ".join(
                f"export {pair.split('=', 1)[0]}={shlex.quote(pair.split('=', 1)[1])}"
                for pair in args.mac_env.splitlines()
                if "=" in pair
            )
            env_prefix = exports + " && "
        remote = (
            f"cd {root} && export PATH=\"$HOME/.cargo/bin:/opt/homebrew/bin:$PATH\" && "
            f"{env_prefix}python3 {script} mac{fast_flag} --json"
        )
    else:
        env_prefix = ""
        if args.win_env:
            # entries are NEWLINE separated (a PATH value itself contains ';')
            sets = " && ".join(
                f'set "{pair}"' for pair in args.win_env.splitlines() if pair.strip()
            )
            env_prefix = sets + " && "
        remote = (
            f"cd /d {root} && {env_prefix}python {script.replace('/', chr(92))} windows{fast_flag} --json"
        )
    started = time.monotonic()
    try:
        result = subprocess.run(
            [
                "ssh",
                "-o",
                "BatchMode=yes",
                "-o",
                f"ConnectTimeout={max(1, int(args.ssh_timeout))}",
                host,
                remote,
            ],
            capture_output=True,
            text=True,
            timeout=args.remote_timeout,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        duration_ms = int((time.monotonic() - started) * 1000)
        return {
            "target": target,
            "host": host,
            "mode": "remote",
            "status": "offline" if isinstance(error, OSError) else "timeout",
            "duration_ms": duration_ms,
            "error": str(error),
        }
    duration_ms = int((time.monotonic() - started) * 1000)
    return summarise_target(target, host, result.returncode, result.stdout, result.stderr, duration_ms)


def summarise_target(
    target: str, host: str, returncode: int, stdout: str, stderr: str, duration_ms: int
) -> dict:
    """Collapse a build_and_test JSON summary into one fleet row."""
    document = None
    try:
        document = json.loads(stdout)
    except (json.JSONDecodeError, TypeError):
        # A remote ssh shell can print a login banner before the JSON; take the
        # last complete object if the whole output does not parse.
        text = stdout.strip()
        start = text.find("{")
        if start != -1:
            try:
                document = json.loads(text[start:])
            except json.JSONDecodeError:
                document = None
    if not isinstance(document, dict):
        return {
            "target": target,
            "host": host,
            "status": "fail",
            "duration_ms": duration_ms,
            "error": {
                "code": "INVALID_JSON",
                "message": f"build_and_test did not print one JSON document (exit {returncode}): "
                f"{(stderr or stdout).strip()[:400]}",
            },
        }
    build = document.get("build") or {}
    test = document.get("test") or {}
    summary = {
        "target": target,
        "host": host,
        "status": document.get("status", "fail"),
        "duration_ms": int(document.get("build", {}).get("duration_ms") or duration_ms),
        "commit": build.get("commit"),
        "artifacts": build.get("artifacts", []),
        "test": {
            "overall_status": test.get("overall_status"),
            "mode": test.get("mode"),
            "summary": test.get("summary"),
        },
    }
    if returncode != 0 and summary["status"] == "pass":
        summary["status"] = "fail"
    if document.get("error") is not None:
        summary["error"] = document.get("error")
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="or_fleet.py",
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--deb", action="store_true", help="run the local Linux (deb) target")
    parser.add_argument("--mac-ssh", metavar="HOST", help="run the macOS target on HOST over ssh")
    parser.add_argument("--win-ssh", metavar="HOST", help="run the Windows target on HOST over ssh")
    parser.add_argument("--fast", action="store_true", help="pass --fast to or test")
    parser.add_argument("--ssh-timeout", type=float, default=5.0, help="ssh probe timeout (default 5 s)")
    parser.add_argument("--remote-timeout", type=float, default=7200.0, help="remote run timeout")
    parser.add_argument("--mac-root", help="checkout path on the mac host")
    parser.add_argument("--win-root", help="checkout path on the windows host")
    parser.add_argument(
        "--mac-env",
        help='extra K=V entries (newline separated) exported on the mac host before the run (e.g. OR_WHISPER_CLI_PATH=…)',
    )
    parser.add_argument(
        "--win-env",
        help='extra K=V entries (newline separated, values may contain ;) set on the windows host (its ssh cmd shell has no toolchain PATH by default)',
    )
    parser.add_argument("--json", action="store_true", help="print the merged JSON document")
    args = parser.parse_args(argv)

    requested: list[tuple[str, str, str | None]] = []
    if args.deb:
        requested.append(("deb", "local", None))
    if args.mac_ssh:
        requested.append(("mac", args.mac_ssh, "remote"))
    if args.win_ssh:
        requested.append(("windows", args.win_ssh, "remote"))
    if not requested:
        parser.error("choose at least one of --deb, --mac-ssh HOST, --win-ssh HOST")

    started = time.monotonic()
    results: list[dict] = []
    # Probe every remote host first, in parallel, with the short timeout: a
    # sleeping host is reported `offline` at once instead of blocking the run.
    offline: list[dict] = []
    reachable: list[tuple[str, str]] = []
    if any(mode == "remote" for _, _, mode in requested):
        with concurrent.futures.ThreadPoolExecutor() as pool:
            probes = {
                future: host
                for future, host in (
                    (pool.submit(ssh_probe, host, args.ssh_timeout), host)
                    for _, host, mode in requested
                    if mode == "remote"
                )
            }
            for future, host in probes.items():
                target = next(t for t, h, m in requested if m == "remote" and h == host)
                if future.result():
                    reachable.append((target, host))
                else:
                    offline.append(
                        {
                            "target": target,
                            "host": host,
                            "mode": "remote",
                            "status": "offline",
                            "duration_ms": 0,
                            "error": {
                                "code": "HOST_OFFLINE",
                                "message": f"ssh {host} did not answer within {args.ssh_timeout} s",
                            },
                        }
                    )

    # Launch the local target and every reachable remote in parallel.
    futures: list[tuple[str, concurrent.futures.Future]] = []
    with concurrent.futures.ThreadPoolExecutor() as pool:
        if args.deb:
            futures.append(("deb", pool.submit(run_local, "deb", args)))
        for target, host in reachable:
            futures.append((target, pool.submit(run_remote, target, host, args)))
        for target, future in futures:
            try:
                results.append(future.result())
            except Exception as error:  # noqa: BLE001 - report, never crash the fleet
                results.append(
                    {
                        "target": target,
                        "status": "fail",
                        "duration_ms": 0,
                        "error": {"code": "INTERNAL", "message": str(error)},
                    }
                )
    results.extend(offline)
    # Stable order: deb, mac, windows.
    order = {"deb": 0, "mac": 1, "windows": 2}
    results.sort(key=lambda row: order.get(row.get("target", ""), 9))

    passed = sum(1 for row in results if row.get("status") == "pass")
    failed = sum(1 for row in results if row.get("status") in ("fail", "timeout", "offline"))
    document = {
        "schema_version": 1,
        "mode": "fast" if args.fast else "full",
        "status": "pass" if failed == 0 and passed == len(results) and results else "fail",
        "duration_ms": int((time.monotonic() - started) * 1000),
        "summary": {
            "requested": len(results),
            "passed": passed,
            "failed": failed,
            "offline": sum(1 for row in results if row.get("status") == "offline"),
        },
        "targets": results,
    }
    if args.json:
        print(json.dumps(document, indent=2))
    else:
        print(f"or fleet — {document['status'].upper()} ({document['mode']}, {document['duration_ms']} ms)")
        print(f"  {'target':<8} {'host':<18} {'status':<8} {'build':>8}  {'or test':<28} sha256")
        for row in results:
            test = row.get("test") or {}
            test_summary = test.get("summary") or {}
            test_text = (
                f"{test.get('overall_status')} ({test_summary.get('passed')}/"
                f"{test_summary.get('total')}, failed {test_summary.get('failed')})"
                if test
                else "-"
            )
            sha = ""
            for artifact in row.get("artifacts", []):
                path = artifact.get("path", "")
                if path.endswith((".deb", ".dmg")) or path.endswith("setup.exe"):
                    sha = artifact.get("sha256", "")[:16]
            print(
                f"  {row.get('target', ''):<8} {row.get('host', ''):<18} {row.get('status', ''):<8} "
                f"{row.get('duration_ms', 0):>8}  {test_text:<28} {sha}"
            )
    return 0 if document["status"] == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(main())
