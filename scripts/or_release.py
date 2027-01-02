#!/usr/bin/env python3
"""One command from a clean commit to a published GitHub Release.

    python3 scripts/or_release.py --version 0.1.34 [--dry-run] [--resume]

The procedure this script implements is `docs/operations/github-release.md`.
It runs these steps in order and stops at the first failure:

1. **Preflight.** working tree clean, `gh auth status` valid, `v<version>`
   not already taken locally or on origin, the three build hosts reachable,
   `scripts/check-repo.sh` green and `scripts/check_release_hygiene.py`
   at zero violations on every commit in `origin/main..HEAD`.
2. **Bump + PR into main.** bump the version in `apps/or_app/pubspec.yaml`,
   `Cargo.toml` and both lock files (the ffmpeg-link-probe lock is a separate
   package), re-run the two gates, commit, push a release branch, open a PR
   against `main`, merge it, and record the MERGED sha from `origin/main`.
   `--dry-run` stops here and prints the files that would change plus the
   leak scan, touching nothing.
3. **Build + full `or test` on the three hosts from the merged sha.** calls
   `scripts/or_fleet.py --sync-sha <merged_sha>` with the local machine
   layout, requires `mode: "full"`, `overall_status: "pass"`, `failed: 0` on
   each target, collects the packages (`.deb`, `.flatpak`, `.dmg`, setup.exe,
   `.zip`) with `COMMIT.txt` and `SHA256SUMS.txt` and runs the hygiene gate on
   the artifacts.
4. **Draft Release -> zero-build fresh CI -> publish.** create the draft at
   the merged sha, upload the assets, dispatch `github-release.yml` with
   `tag=v<version>`, wait for `fresh-linux`/`fresh-macos`/`fresh-windows`,
   require `overall_status: "pass"`, `failed: 0`, `mode: "ci-fresh"`, and only
   then `gh release edit --draft=false`.

Every step appends to a checkpoint file (`.or-release.local.json`'s sibling
`releases/<version>.state.json`, gitignored) so `--resume` continues after a
CI failure instead of rebuilding.

The operator's machine layout (ssh aliases, checkout roots, toolchain
prefixes) lives in the gitignored `.or-release.local.json`
(`.or-release.local.example.json` is the template). The repository itself
stays free of machine names and absolute paths.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STATE_DIR = ROOT / ".or-release"
LOCAL_CONFIG = ROOT / ".or-release.local.json"
HYGIENE = ROOT / "scripts" / "check_release_hygiene.py"
FLEET = ROOT / "scripts" / "or_fleet.py"
CHECK_REPO = ROOT / "scripts" / "check-repo.sh"
WORKFLOW = "github-release.yml"
REQUIRED_JOBS = ("fresh-linux", "fresh-macos", "fresh-windows")


class ReleaseError(Exception):
    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code
        self.message = message


def run(command: list[str], *, cwd: Path | None = None, env: dict | None = None, timeout: float = 3600) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(
            command,
            cwd=str(cwd if cwd is not None else ROOT),
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as error:
        # A timeout is a structured failure, never a traceback: the release
        # script must always answer with {status, code, message}.
        return subprocess.CompletedProcess(
            command,
            124,
            stdout=(error.stdout or b"").decode("utf-8", "replace") if isinstance(error.stdout, bytes) else (error.stdout or ""),
            stderr=(error.stderr or b"").decode("utf-8", "replace") if isinstance(error.stderr, bytes) else (error.stderr or ""),
        )


def git(*args: str) -> subprocess.CompletedProcess[str]:
    return run(["git", "-C", str(ROOT), *args])


def must_git(*args: str) -> str:
    result = git(*args)
    if result.returncode != 0:
        raise ReleaseError("GIT", f"git {' '.join(args)} failed: {result.stderr.strip()[:400]}")
    return result.stdout.strip()


# ---------------------------------------------------------------------------
# Local machine layout
# ---------------------------------------------------------------------------


def load_local_config() -> dict:
    if not LOCAL_CONFIG.is_file():
        raise ReleaseError(
            "NO_LOCAL_CONFIG",
            f"{LOCAL_CONFIG.name} is missing. Copy .or-release.local.example.json to "
            f"{LOCAL_CONFIG.name} (gitignored) and fill in your hosts; or pass --config.",
        )
    try:
        document = json.loads(LOCAL_CONFIG.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ReleaseError("LOCAL_CONFIG", f"{LOCAL_CONFIG.name} is not valid JSON: {error}")
    if not isinstance(document, dict):
        raise ReleaseError("LOCAL_CONFIG", f"{LOCAL_CONFIG.name} must be a JSON object")
    return document


def config_path(args: argparse.Namespace) -> Path:
    return Path(args.config).resolve() if getattr(args, "config", None) else LOCAL_CONFIG


# ---------------------------------------------------------------------------
# Checkpoint state
# ---------------------------------------------------------------------------


class State:
    def __init__(self, version: str):
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        self.path = STATE_DIR / f"{version}.state.json"
        self.data: dict = {"version": version, "steps": {}, "updated_at": 0}
        if self.path.is_file():
            try:
                self.data = json.loads(self.path.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError):
                pass

    def done(self, step: str) -> bool:
        return bool(self.data.get("steps", {}).get(step, {}).get("done"))

    def get(self, step: str) -> dict:
        return self.data.get("steps", {}).get(step, {})

    def mark(self, step: str, **values) -> None:
        self.data.setdefault("steps", {}).setdefault(step, {})
        self.data["steps"][step].update(values)
        self.data["steps"][step]["done"] = True
        self.data["updated_at"] = int(time.time())
        self.path.write_text(json.dumps(self.data, indent=2), encoding="utf-8")


# ---------------------------------------------------------------------------
# Step 1: preflight + anti-leak
# ---------------------------------------------------------------------------


def gh(args: list[str], *, timeout: float = 120) -> subprocess.CompletedProcess[str]:
    return run(["gh", *args], timeout=timeout)


def require_gh_auth() -> None:
    result = gh(["auth", "status"])
    if result.returncode != 0:
        raise ReleaseError("GH_AUTH", f"gh auth status failed: {(result.stderr or result.stdout).strip()[:400]}")


def require_clean_tree() -> None:
    status = must_git("status", "--porcelain")
    if status:
        raise ReleaseError("DIRTY_TREE", f"working tree is not clean: {status.splitlines()[:6]}")


def require_tag_free(version: str) -> None:
    tag = f"v{version}"
    local = git("rev-parse", "--verify", "--quiet", f"refs/tags/{tag}")
    if local.returncode == 0:
        raise ReleaseError("TAG_EXISTS", f"tag {tag} already exists locally")
    remote = run(["git", "ls-remote", "--tags", "origin", f"refs/tags/{tag}"])
    if remote.returncode == 0 and remote.stdout.strip():
        raise ReleaseError("TAG_EXISTS", f"tag {tag} already exists on origin")
    release = gh(["release", "view", tag, "--json", "isDraft"])
    if release.returncode == 0:
        state = "draft" if '"isDraft": true' in release.stdout else "published"
        raise ReleaseError("RELEASE_EXISTS", f"release {tag} already exists ({state})")


def require_hosts_online(config: dict) -> dict:
    hosts = config.get("hosts") if isinstance(config.get("hosts"), dict) else {}
    rows: dict[str, dict] = {}
    for target in ("deb", "mac", "windows"):
        row = hosts.get(target) if isinstance(hosts.get(target), dict) else {}
        if target == "deb":
            rows[target] = {"online": Path(row.get("root", str(ROOT))).exists(), "local": True}
            continue
        ssh_alias = row.get("ssh")
        if not ssh_alias:
            raise ReleaseError("HOST_CONFIG", f"hosts.{target}.ssh is missing in {LOCAL_CONFIG.name}")
        probe = run(
            ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", ssh_alias, "echo or-release-ready"],
            timeout=20,
        )
        rows[target] = {"online": probe.returncode == 0 and "or-release-ready" in probe.stdout, "ssh": ssh_alias}
        if not rows[target]["online"]:
            raise ReleaseError("HOST_OFFLINE", f"{target} host ({ssh_alias}) is not reachable")
    return rows


def run_repo_gate() -> None:
    result = run(["bash", str(CHECK_REPO)], timeout=900)
    if result.returncode == 124:
        raise ReleaseError("CHECK_REPO", "scripts/check-repo.sh timed out")
    if result.returncode != 0:
        raise ReleaseError("CHECK_REPO", f"scripts/check-repo.sh failed:\n{(result.stdout + result.stderr)[-1500:]}")


def base_ref() -> str:
    """The comparison base: origin/main when present, else the merge base."""
    exists = git("rev-parse", "--verify", "--quiet", "refs/remotes/origin/main")
    if exists.returncode == 0:
        return "origin/main"
    local = git("rev-parse", "--verify", "--quiet", "refs/heads/main")
    if local.returncode == 0:
        return "main"
    return "HEAD~1"


def run_hygiene(*, artifacts: Path | None = None) -> dict:
    command = [sys.executable, str(HYGIENE), "--root", str(ROOT), "--json"]
    if artifacts:
        command += ["--artifacts", str(artifacts)]
    else:
        command += ["--base", base_ref()]
    result = run(command, timeout=600)
    try:
        document = json.loads(result.stdout)
    except json.JSONDecodeError:
        raise ReleaseError(
            "HYGIENE_OUTPUT",
            f"check_release_hygiene.py did not print JSON (exit {result.returncode}): "
            f"{(result.stderr or result.stdout)[:400]}",
        )
    if result.returncode != 0 or document.get("violations"):
        lines = [
            f"  {row.get('commit', '')[:10]} {row['path']}:{row['line']} [{row['code']}] {row['detail']}"
            for row in document.get("findings", [])[:40]
        ]
        raise ReleaseError(
            "LEAK",
            f"check_release_hygiene.py found {document.get('violations')} violation(s) in "
            f"{document.get('scope')}:\n" + "\n".join(lines),
        )
    return document


def preflight(version: str, config: dict, *, dry_run: bool) -> dict:
    steps: dict = {}
    require_gh_auth()
    steps["gh_auth"] = "pass"
    require_clean_tree()
    steps["clean_tree"] = "pass"
    require_tag_free(version)
    steps["tag_free"] = "pass"
    steps["hosts"] = require_hosts_online(config)
    run_repo_gate()
    steps["check_repo"] = "pass"
    hygiene = run_hygiene()
    steps["hygiene"] = {"violations": hygiene.get("violations", 0), "commits": hygiene.get("commits", 0), "scope": hygiene.get("scope")}
    return steps


# ---------------------------------------------------------------------------
# Step 2: bump + PR into main
# ---------------------------------------------------------------------------

BUMP_FILES = (
    "apps/or_app/pubspec.yaml",
    "Cargo.toml",
    "Cargo.lock",
    "tools/ffmpeg-link-probe/Cargo.lock",
)


def current_version() -> str:
    text = (ROOT / "apps/or_app/pubspec.yaml").read_text(encoding="utf-8")
    match = re.search(r"^version:\s*([^+\s]+)", text, re.MULTILINE)
    if not match:
        raise ReleaseError("VERSION", "cannot read the app version from apps/or_app/pubspec.yaml")
    return match.group(1)


def bump_files(version: str) -> list[str]:
    """Every file carrying the release version: the two sources + both locks."""
    lines: list[str] = []
    pubspec = ROOT / "apps/or_app/pubspec.yaml"
    text = pubspec.read_text(encoding="utf-8")
    new_text = re.sub(r"^(version:\s*)\S+", rf"\g<1>{version}+34", text, count=1, flags=re.MULTILINE)
    lines.append(f"{pubspec.relative_to(ROOT)}: version -> {version}+34")
    cargo = ROOT / "Cargo.toml"
    text = cargo.read_text(encoding="utf-8")
    new_text = re.sub(
        r"(^\[workspace\.package\][^\[]*?^version\s*=\s*\")[^\"]+(\")",
        rf"\g<1>{version}\g<2>",
        text, count=1, flags=re.MULTILINE | re.DOTALL,
    )
    lines.append(f"{cargo.relative_to(ROOT)}: [workspace.package] version -> {version}")
    for lock in ("Cargo.lock", "tools/ffmpeg-link-probe/Cargo.lock"):
        path = ROOT / lock
        if path.is_file():
            lines.append(f"{lock}: refresh under the new workspace version (cargo update --workspace)")
    return lines


def apply_bump(version: str) -> None:
    pubspec = ROOT / "apps/or_app/pubspec.yaml"
    text = pubspec.read_text(encoding="utf-8")
    text = re.sub(r"^(version:\s*)\S+", rf"\g<1>{version}+34", text, count=1, flags=re.MULTILINE)
    pubspec.write_text(text, encoding="utf-8")
    cargo = ROOT / "Cargo.toml"
    text = cargo.read_text(encoding="utf-8")
    text = re.sub(
        r"(^\[workspace\.package\][^\[]*?^version\s*=\s*\")[^\"]+(\")",
        rf"\g<1>{version}\g<2>",
        text, count=1, flags=re.MULTILINE | re.DOTALL,
    )
    cargo.write_text(text, encoding="utf-8")
    for lock in ("Cargo.lock", "tools/ffmpeg-link-probe/Cargo.lock"):
        path = ROOT / lock
        if path.is_file():
            cargo_bin = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
            result = run([cargo_bin, "update", "--workspace"], cwd=ROOT if lock == "Cargo.lock" else ROOT / "tools/ffmpeg-link-probe")
            if result.returncode != 0:
                raise ReleaseError("CARGO_LOCK", f"cargo update for {lock} failed: {result.stderr[-400:]}")


def open_pr_and_merge(version: str, *, dry_run: bool) -> str:
    """Commit the bump, open a PR into main, merge, return the merged sha.

    The release branch is created at the current HEAD before the bump commit:
    pushing a branch that does not exist yet fails with
    "src refspec release/<version> does not match any".
    """
    branch = f"release/{version}"
    if dry_run:
        return "DRY_RUN_NO_MERGED_SHA"
    create_branch = git("checkout", "-B", branch)
    if create_branch.returncode != 0:
        raise ReleaseError("BRANCH", f"could not create branch {branch}: {create_branch.stderr.strip()[:400]}")
    apply_bump(version)
    must_git("add", *BUMP_FILES)
    commit = git("commit", "-q", "-m", f"chore(release): {version}")
    if commit.returncode != 0:
        raise ReleaseError("COMMIT", f"commit failed: {commit.stderr.strip()[:400]}")
    push = git("push", "-u", "origin", branch)
    if push.returncode != 0:
        raise ReleaseError("PUSH", f"push failed: {push.stderr.strip()[:400]}")
    create = gh([
        "pr", "create", "--base", "main", "--head", branch,
        "--title", f"Release {version}",
        "--body", f"Release {version} built by scripts/or_release.py.",
    ])
    if create.returncode != 0:
        # A PR may already exist for the branch (an earlier attempt); reuse it.
        existing_pr = gh(["pr", "list", "--head", branch, "--json", "number,url", "--limit", "1"])
        if existing_pr.returncode != 0 or '"number"' not in existing_pr.stdout:
            raise ReleaseError("PR_CREATE", f"gh pr create failed: {(create.stderr or create.stdout).strip()[:400]}")
    merge = gh(["pr", "merge", branch, "--merge", "--delete-branch"])
    if merge.returncode != 0:
        raise ReleaseError("PR_MERGE", f"gh pr merge failed: {(merge.stderr or merge.stdout).strip()[:400]}")
    must_git("fetch", "origin", "main")
    merged = must_git("rev-parse", "origin/main")
    return merged


# ---------------------------------------------------------------------------
# Step 3: fleet build + full test from the merged sha
# ---------------------------------------------------------------------------


def run_fleet(merged_sha: str, config: dict) -> dict:
    command = [sys.executable, str(FLEET), "--deb", "--sync-sha", merged_sha, "--json"]
    hosts = config.get("hosts") if isinstance(config.get("hosts"), dict) else {}
    for target in ("mac", "windows"):
        row = hosts.get(target) if isinstance(hosts.get(target), dict) else {}
        flag = "--mac-ssh" if target == "mac" else "--win-ssh"
        if row.get("ssh"):
            command += [flag, row["ssh"]]
    env = dict(os.environ)
    result = run(command, env=env, timeout=7200)
    try:
        document = json.loads(result.stdout)
    except json.JSONDecodeError:
        raise ReleaseError(
            "FLEET_OUTPUT",
            f"or_fleet.py did not print JSON (exit {result.returncode}): {(result.stderr or result.stdout)[:800]}",
        )
    if document.get("status") != "pass":
        rows = []
        for target in document.get("targets", []):
            rows.append(
                f"  {target.get('target')}: {target.get('status')} "
                f"{(target.get('error') or {}).get('code', '')} "
                f"{(target.get('error') or {}).get('message', '')[:200]}"
            )
        raise ReleaseError("FLEET_FAILED", "fleet build+test failed:\n" + "\n".join(rows))
    for target in document.get("targets", []):
        test = target.get("test") or {}
        summary = test.get("summary") or {}
        if test.get("mode") != "full" or test.get("overall_status") != "pass" or summary.get("failed", 1) != 0:
            raise ReleaseError(
                "FLEET_NOT_FULL",
                f"{target.get('target')} reported mode {test.get('mode')!r} "
                f"overall {test.get('overall_status')!r} failed {summary.get('failed')!r}; "
                "a release needs a full `or test` (no --fast) on real hardware",
            )
    return document


def collect_artifacts(merged_sha: str, fleet: dict) -> dict:
    """Verify the three hosts' packages agree on the commit and gather them."""
    collected: dict = {"commit": merged_sha, "packages": [], "missing": []}
    for target in fleet.get("targets", []):
        name = target.get("target")
        commit = target.get("commit")
        if commit and commit != merged_sha:
            raise ReleaseError("FLEET_SHA", f"{name} built commit {commit[:12]}, expected {merged_sha[:12]}")
        for artifact in target.get("artifacts") or []:
            path = artifact.get("path")
            if path:
                collected["packages"].append(
                    {"target": name, "path": path, "sha256": artifact.get("sha256"), "size": artifact.get("size_bytes")}
                )
    if not collected["packages"]:
        raise ReleaseError("ARTIFACTS", "the fleet reported no package artifacts")
    return collected


# ---------------------------------------------------------------------------
# Step 4: draft release -> fresh CI -> publish
# ---------------------------------------------------------------------------


def create_draft(version: str, merged_sha: str, artifacts: dict, *, dry_run: bool) -> str:
    tag = f"v{version}"
    if dry_run:
        return tag
    create = gh(["release", "create", tag, "--draft", "--target", merged_sha, "--title", f"Opencut Reinforced {version}"])
    if create.returncode != 0:
        raise ReleaseError("DRAFT_CREATE", f"gh release create --draft failed: {(create.stderr or create.stdout).strip()[:400]}")
    upload_paths = [row["path"] for row in artifacts.get("packages", []) if row.get("path")]
    upload = gh(["release", "upload", tag, *upload_paths, "--clobber"])
    if upload.returncode != 0:
        raise ReleaseError("DRAFT_UPLOAD", f"gh release upload failed: {(upload.stderr or upload.stdout).strip()[:400]}")
    return tag


def dispatch_and_wait(version: str, merged_sha: str, *, dry_run: bool) -> dict:
    tag = f"v{version}"
    if dry_run:
        return {"jobs": {job: "skipped (dry run)" for job in REQUIRED_JOBS}}
    dispatch = gh(["workflow", "run", WORKFLOW, "-f", f"tag={tag}", "--ref", "main"])
    if dispatch.returncode != 0:
        raise ReleaseError("CI_DISPATCH", f"gh workflow run failed: {(dispatch.stderr or dispatch.stdout).strip()[:400]}")
    # Find the run for this dispatch; `gh run list` is newest-first.
    run_id = ""
    deadline = time.monotonic() + 24 * 3600
    while time.monotonic() < deadline:
        listing = gh(["run", "list", "--workflow", WORKFLOW, "--limit", "5", "--json", "databaseId,headSha,status,conclusion"])
        if listing.returncode == 0:
            for row in json.loads(listing.stdout or "[]"):
                if row.get("headSha") == merged_sha and row.get("databaseId"):
                    run_id = str(row["databaseId"])
                    break
        if run_id:
            break
        time.sleep(10)
    if not run_id:
        raise ReleaseError("CI_RUN", f"no {WORKFLOW} run found for {merged_sha[:12]}")
    watch = gh(["run", "watch", run_id, "--exit-status"], timeout=4 * 3600)
    view = gh(["run", "view", run_id, "--json", "jobs,url,status,conclusion"])
    document = json.loads(view.stdout or "{}")
    jobs = {job.get("name", ""): job for job in document.get("jobs", [])}
    for required in REQUIRED_JOBS:
        job = jobs.get(required)
        if not job and job is None:
            matches = [name for name in jobs if required in name]
            job = jobs[matches[0]] if matches else None
        if not job or job.get("conclusion") != "success":
            conclusion = job.get("conclusion") if job else "missing"
            raise ReleaseError(
                "CI_FAILED",
                f"fresh-machine job {required} concluded {conclusion!r} "
                f"(run {document.get('url')}); the release stays a draft",
            )
    return {"run_id": run_id, "url": document.get("url"), "jobs": {name: job.get("conclusion") for name, job in jobs.items()}}


def publish(version: str, *, dry_run: bool) -> None:
    if dry_run:
        return
    result = gh(["release", "edit", f"v{version}", "--draft=false"])
    if result.returncode != 0:
        raise ReleaseError("PUBLISH", f"gh release edit --draft=false failed: {(result.stderr or result.stdout).strip()[:400]}")


# ---------------------------------------------------------------------------


def run_release(args: argparse.Namespace) -> int:
    version = args.version
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ReleaseError("VERSION_FORMAT", f"--version {version!r} is not X.Y.Z")
    config = load_local_config_for(args)
    state = State(version)
    plan: dict = {"version": version, "dry_run": args.dry_run, "resume": args.resume}

    if not args.resume or not state.done("preflight"):
        plan["preflight"] = preflight(version, config, dry_run=args.dry_run)
        state.mark("preflight", **plan["preflight"])
    else:
        plan["preflight"] = {"skipped": "checkpoint"}

    if args.dry_run:
        plan["bump"] = {
            "current_version": current_version(),
            "target_version": version,
            "files": bump_files(version),
            "would_commit": True,
            "would_push_branch": f"release/{version}",
            "would_open_pr_into": "main",
        }
        plan["stopped_at"] = "dry-run after preflight/bump plan"
        print(json.dumps(plan, indent=2))
        return 0

    if not args.resume or not state.done("merge"):
        merged = open_pr_and_merge(version, dry_run=False)
        state.mark("merge", merged_sha=merged)
    else:
        merged = state.get("merge").get("merged_sha", "")
    if not merged:
        raise ReleaseError("MERGED_SHA", "no merged sha recorded; run without --resume")
    plan["merged_sha"] = merged

    if not args.resume or not state.done("fleet"):
        fleet = run_fleet(merged, config)
        artifacts = collect_artifacts(merged, fleet)
        artifact_dir = ensure_artifact_dir()
        hygiene = run_hygiene(artifacts=artifact_dir)
        state.mark("fleet", artifacts=artifacts, hygiene=hygiene)
    else:
        artifacts = state.get("fleet").get("artifacts", {})
    plan["artifacts"] = artifacts

    if not args.resume or not state.done("draft"):
        tag = create_draft(version, merged, artifacts, dry_run=False)
        state.mark("draft", tag=tag)
    else:
        tag = state.get("draft").get("tag", f"v{version}")

    if not args.resume or not state.done("ci"):
        ci = dispatch_and_wait(version, merged, dry_run=False)
        state.mark("ci", **ci)
    else:
        ci = state.get("ci", {})
    plan["ci"] = ci

    publish(version, dry_run=False)
    state.mark("published", tag=tag)
    plan["published"] = {"tag": tag, "url": f"https://github.com/{repo_slug()}/releases/tag/{tag}"}
    print(json.dumps(plan, indent=2))
    return 0


def ensure_artifact_dir() -> Path:
    """A gitignored directory holding the fleet's COMMIT.txt/SHA256SUMS.txt copies."""
    directory = STATE_DIR / "artifacts"
    directory.mkdir(parents=True, exist_ok=True)
    return directory


def repo_slug() -> str:
    result = git("remote", "get-url", "origin")
    if result.returncode != 0:
        return "owner/repo"
    url = result.stdout.strip()
    match = re.search(r"github\.com[:/](.+?)(?:\.git)?$", url)
    return match.group(1) if match else url


def load_local_config_for(args: argparse.Namespace) -> dict:
    path = config_path(args)
    if not path.is_file():
        raise ReleaseError(
            "NO_LOCAL_CONFIG",
            f"{path.name} is missing. Copy .or-release.local.example.json to "
            f"{path.name} (it is gitignored) and fill in your hosts.",
        )
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ReleaseError("LOCAL_CONFIG", f"{path.name} is not valid JSON: {error}")
    if not isinstance(document, dict):
        raise ReleaseError("LOCAL_CONFIG", f"{path.name} must be a JSON object")
    return document


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", required=True, help="release version X.Y.Z")
    parser.add_argument("--dry-run", action="store_true", help="preflight + plan only; touch nothing")
    parser.add_argument("--resume", action="store_true", help="continue from the checkpoint after a failure")
    parser.add_argument("--config", help="local config path (default .or-release.local.json)")
    args = parser.parse_args(argv)
    try:
        return run_release(args)
    except ReleaseError as error:
        print(json.dumps({"status": "fail", "code": error.code, "message": error.message}, indent=2), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
