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


LOCAL_CONFIG = ROOT / ".or-release.local.json"


def load_local_config() -> dict:
    """The operator's gitignored machine layout, when present.

    The repository stays generic: ssh aliases, checkout roots and toolchain
    prefixes belong to the operator's machines, not to the tree. A checkout
    without the file keeps working from flags/env. Every value may be
    overridden by the matching environment variable.
    """
    if not LOCAL_CONFIG.is_file():
        return {}
    try:
        document = json.loads(LOCAL_CONFIG.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}
    return document if isinstance(document, dict) else {}


def host_config(target: str) -> dict:
    """Per-target config with env overrides (`OR_FLEET_<TARGET>_<KEY>`)."""
    config = load_local_config()
    hosts = config.get("hosts") if isinstance(config.get("hosts"), dict) else {}
    row = hosts.get(target) if isinstance(hosts.get(target), dict) else {}
    out = {k: v for k, v in row.items() if k != "env" and isinstance(v, str)}
    if isinstance(row.get("env"), dict):
        out["env"] = {k: str(v) for k, v in row["env"].items() if isinstance(v, (str, int))}
    for key in ("root", "ssh", "env", "path"):
        env_key = f"OR_FLEET_{target.upper()}_{key.upper()}"
        if os.environ.get(env_key):
            out[key] = os.environ[env_key]
    return out


def host_offline_row(target: str, host: str, code: str, message: str) -> dict:
    return {
        "target": target,
        "host": host,
        "mode": "remote",
        "status": "offline",
        "duration_ms": 0,
        "error": {"code": code, "message": message},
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


def git_sync_local(sha: str, root: Path | None = None) -> dict:
    """Put the local checkout on exactly `sha` and prove it.

    Refuses a dirty worktree (an uncommitted change would be lost or carried
    into the package), fetches, checks out the sha detached and returns the
    verified HEAD. Every failure is a structured dict, never an exception.
    `root` is injectable so the sequence can be tested on a temporary repo.
    """
    checkout_root = root or ROOT

    def run(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(["git", "-C", str(checkout_root), *args], capture_output=True, text=True)

    head = run("rev-parse", "HEAD")
    if head.returncode != 0:
        return {"ok": False, "code": "GIT_HEAD", "message": head.stderr.strip() or "git rev-parse HEAD failed"}
    status = run("status", "--porcelain")
    if status.returncode != 0:
        return {"ok": False, "code": "GIT_STATUS", "message": status.stderr.strip()}
    if status.stdout.strip():
        return {
            "ok": False,
            "code": "DIRTY_WORKTREE",
            "message": f"local checkout has uncommitted changes: {status.stdout.strip().splitlines()[:5]}",
        }
    fetch = run("fetch", "--all", "--quiet")
    if fetch.returncode != 0:
        return {"ok": False, "code": "GIT_FETCH", "message": fetch.stderr.strip()}
    verify = run("cat-file", "-e", sha + "^{commit}")
    if verify.returncode != 0:
        return {"ok": False, "code": "SYNC_SHA_UNKNOWN", "message": f"commit {sha} does not exist locally"}
    if run("rev-parse", "HEAD").stdout.strip() == sha:
        return {"ok": True, "head": sha}
    checkout = run("checkout", "--detach", sha)
    if checkout.returncode != 0:
        return {"ok": False, "code": "GIT_CHECKOUT", "message": checkout.stderr.strip()}
    actual = run("rev-parse", "HEAD").stdout.strip()
    if actual != sha:
        return {"ok": False, "code": "SYNC_MISMATCH", "message": f"HEAD is {actual}, wanted {sha}"}
    return {"ok": True, "head": actual}


def _ssh(host: str, command: str, timeout: float) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            "ssh",
            "-o",
            "BatchMode=yes",
            "-o",
            f"ConnectTimeout={max(1, int(timeout))}",
            host,
            command,
        ],
        capture_output=True,
        text=True,
        timeout=timeout + 60,
    )


def git_sync_remote(target: str, host: str, root: str, sha: str, timeout: float) -> dict:
    """The same proof on a remote host over ssh, one small step at a time.

    `cmd.exe` over ssh from a POSIX `ssh` client splits a long `&&` chain at
    parentheses and quotes (`for %A`, `set /p`), so each step is its own ssh
    call: status clean, fetch, checkout detached, verify HEAD. Every failure
    returns a structured dict with the step that failed.
    """
    # The checkout's own `origin` may be a local bundle on one host and GitHub
    # on another; the commit must come from somewhere that has it. Fetch the
    # checkout's origin first and then the GitHub remote (when the tree has a
    # `github`/`origin` URL), so a host whose origin is a stale bundle still
    # lands the exact commit.
    if target == "mac":
        cd = f"cd {root} && "
    else:
        cd = f"cd /d {root} && "
    steps: list[tuple[str, str]] = [
        ("status", cd + "git status --porcelain"),
        ("fetch", cd + "git fetch --all --quiet"),
        (
            "fetch-github",
            cd + "git fetch https://github.com/huou07/Opencut-Reinforced.git main --quiet",
        ),
        ("checkout", cd + f"git checkout --detach {sha}"),
        ("verify", cd + "git rev-parse HEAD"),
    ]
    for name, command in steps:
        try:
            result = _ssh(host, command, timeout)
        except (OSError, subprocess.TimeoutExpired) as error:
            return {"ok": False, "code": "SYNC_SSH", "message": f"{name}: {error}"}
        if result.returncode != 0:
            if name == "fetch-github":
                # Optional: a host without network access to GitHub still syncs
                # from its own origin; the checkout below is the real gate.
                continue
            message = (result.stdout + result.stderr).strip()[:400]
            return {
                "ok": False,
                "code": "SYNC_FAILED",
                "message": f"{name} on {host} failed: {message}",
            }
        if name == "status" and result.stdout.strip():
            return {
                "ok": False,
                "code": "SYNC_DIRTY",
                "message": f"{host} worktree is dirty: {result.stdout.strip().splitlines()[:5]}",
            }
        if name == "verify":
            head = result.stdout.strip().splitlines()[-1] if result.stdout.strip() else ""
            if head != sha:
                return {
                    "ok": False,
                    "code": "SYNC_MISMATCH",
                    "message": f"{host} HEAD is {head}, wanted {sha}",
                }
    return {"ok": True, "head": sha}


def sync_all(requested: list[tuple[str, str, str | None]], args: argparse.Namespace) -> list[dict]:
    """Bring every requested host to `args.sync_sha`; one failure fails all."""
    sha = args.sync_sha
    rows: list[dict] = []
    for target, host, mode in requested:
        if target == "deb" or mode is None:
            result = git_sync_local(sha)
            rows.append({"target": target, "host": "local", "status": "pass" if result["ok"] else "fail", **result})
        else:
            root = args.mac_root if target == "mac" else args.win_root
            root = root or (host_config(target).get("root") or REMOTE_DEFAULT_ROOT[target])
            result = git_sync_remote(target, host, root, sha, args.ssh_timeout)
            rows.append({"target": target, "host": host, "status": "pass" if result["ok"] else "fail", **result})
    return rows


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
        env={**os.environ, **env_config(target, args)},
    )
    duration_ms = int((time.monotonic() - started) * 1000)
    return summarise_target(target, "local", result.returncode, result.stdout, result.stderr, duration_ms)


def env_config(target: str, args: argparse.Namespace) -> dict:
    """The operator's toolchain environment, loaded from the gitignored config."""
    config = host_config(target)
    extra: dict[str, str] = {}
    if isinstance(config.get("env"), dict):
        extra.update({k: str(v) for k, v in config["env"].items() if isinstance(v, (str, int))})
    explicit = getattr(args, "mac_env" if target == "mac" else "win_env", None)
    if explicit:
        for line in explicit.splitlines():
            if "=" in line:
                key, value = line.split("=", 1)
                extra[key] = value
    return extra


def run_remote(target: str, host: str, args: argparse.Namespace) -> dict:
    """Runs the same build+test sequence on `host` over ssh (one command)."""
    config = host_config(target)
    root = args.mac_root if target == "mac" else args.win_root
    root = root or config.get("root") or REMOTE_DEFAULT_ROOT[target]
    # The remote `or build_and_test` script lives in that checkout; run it with
    # the target's python3. `--fast` is passed through so a cross-OS smoke stays
    # quick; the release mode (no --fast) runs the full `or test`.
    script = f"{root}/scripts/or_build_and_test.py"
    fast_flag = " --fast" if args.fast else ""
    env = env_config(target, args)
    if target == "mac":
        env_prefix = ""
        if env:
            # entries are NEWLINE separated so a value may contain ';' or spaces
            exports = " ".join(
                f"export {key}={shlex.quote(value)}" for key, value in env.items()
            )
            env_prefix = exports + " && "
        path_extra = config.get("path")
        path_prefix = (
            f"export PATH={shlex.quote(path_extra)}:\"$PATH\" && " if path_extra else ""
        )
        remote = (
            f"cd {root} && export PATH=\"$HOME/.cargo/bin:/opt/homebrew/bin:$PATH\" && "
            f"{path_prefix}{env_prefix}python3 {script} mac{fast_flag} --json"
        )
    else:
        env_prefix = ""
        if env:
            # entries are NEWLINE separated (a PATH value itself contains ';')
            sets = " && ".join(
                f'set "{key}={value}"' for key, value in env.items()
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
    # A document that is valid JSON but does not carry the shape this script
    # expects (an early error object, a wrapper, a truncated nested value) is
    # reported as a row with its own error instead of raising: a crash in
    # `summarise_target` used to surface as `'NoneType' object has no attribute
    # 'get'` and hide the real cause.
    if not isinstance(document, dict):
        return {
            "target": target,
            "host": host,
            "status": "fail",
            "duration_ms": duration_ms,
            "error": {
                "code": "INVALID_SHAPE",
                "message": f"build_and_test JSON is {type(document).__name__}, expected an object",
            },
        }
    build = document.get("build")
    build = build if isinstance(build, dict) else {}
    test = document.get("test")
    test = test if isinstance(test, dict) else {}
    artifacts = build.get("artifacts")
    artifacts = artifacts if isinstance(artifacts, list) else []
    test_summary = test.get("summary")
    test_summary = test_summary if isinstance(test_summary, dict) else None
    try:
        duration = int(build.get("duration_ms") or duration_ms)
    except (TypeError, ValueError):
        duration = duration_ms
    summary = {
        "target": target,
        "host": host,
        "status": document.get("status") if isinstance(document.get("status"), str) else "fail",
        "duration_ms": duration,
        "commit": build.get("commit"),
        "artifacts": artifacts,
        "test": {
            "overall_status": test.get("overall_status"),
            "mode": test.get("mode"),
            "summary": test_summary,
        },
    }
    if returncode != 0 and summary["status"] == "pass":
        summary["status"] = "fail"
    error = document.get("error")
    if error is not None:
        summary["error"] = error
    elif summary["status"] != "pass":
        # A non-pass status must always name something; a build_and_test
        # failure that only set `status: fail` still explains itself.
        summary["error"] = {
            "code": "TARGET_FAILED",
            "message": f"build_and_test exited {returncode} with status {summary['status']!r}",
        }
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
    parser.add_argument("--mac-root", help="checkout path on the mac host (or hosts.mac.root in .or-release.local.json)")
    parser.add_argument("--win-root", help="checkout path on the windows host (or hosts.windows.root in .or-release.local.json)")
    parser.add_argument(
        "--sync-sha",
        metavar="SHA",
        help="must equal one commit sha on every requested host before building: check the worktree is clean, "
        "fetch and check out SHA, fail the whole run when any host's HEAD differs",
    )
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
    sync_rows: list[dict] | None = None
    if args.sync_sha:
        sync_rows = sync_all(requested, args)
        failed_sync = [row for row in sync_rows if row["status"] != "pass"]
        if failed_sync:
            document = {
                "schema_version": 1,
                "mode": "fast" if args.fast else "full",
                "status": "fail",
                "duration_ms": int((time.monotonic() - started) * 1000),
                "summary": {
                    "requested": len(results) or len(sync_rows),
                    "passed": 0,
                    "failed": len(failed_sync),
                    "offline": 0,
                },
                "sync": sync_rows,
                # Only the hosts whose sync failed are failure rows; the others
                # are reported as they are (pass) and never turned into a fail
                # by a sibling's problem.
                "targets": [
                    {
                        "target": row["target"],
                        "host": row["host"],
                        "status": "fail" if row["status"] != "pass" else "pass",
                        "duration_ms": 0,
                        "commit": args.sync_sha,
                        "artifacts": [],
                        "test": {"overall_status": None, "mode": None, "summary": None},
                        "error": (
                            {"code": row.get("code", "SYNC_FAILED"), "message": row.get("message", "")}
                            if row["status"] != "pass"
                            else None
                        ),
                    }
                    for row in sync_rows
                ],
            }
            if args.json:
                print(json.dumps(document, indent=2))
            else:
                print(f"or fleet — FAIL (sync {args.sync_sha} did not land on every host)")
                for row in failed_sync:
                    print(f"  {row['target']}: {row.get('code')} {row.get('message')}")
            return 1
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
    if sync_rows is not None:
        document["sync"] = sync_rows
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
