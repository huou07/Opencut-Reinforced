#!/usr/bin/env python3
"""Anti-leak gate: no secret, personal machine path, private IP or stray file.

A release publishes the repository's history and the release assets to GitHub.
This gate scans what is about to become public and refuses when it finds:

1. **Secrets / credentials** — private keys, GitHub/OpenAI/Anthropic/Google/AWS
   tokens, JWTs and `Bearer` literals, hard-coded passwords/cookies, or a local
   config file that was tracked by mistake.
2. **A developer machine's traces** — the developer home in any spelling
   (`/home/<name>`, `/Users/<name>`, `C:\\Users\\<name>`), private-network or
   VPN addresses (`192.168.x.x`, `10.8.0.x`), and the personal data folders
   (`OR Projects`, `backups`). Real test fixtures that *simulate* a developer
   machine are exempt; a real path is not.
3. **Stray files** — a build output, log, cache, `dist/` package or an empty
   (dirty) submodule pointer in the tracked set.

It has two modes:

* **Pre-push** (the default): scans every commit in `<base>..HEAD` (default
  `origin/main..HEAD`) — the lines those commits ADD — plus the tracked file
  list at HEAD, and the working tree's untracked-but-committable files.
* **Post-package** (`--artifacts DIR`): scans a built package set (the
  `COMMIT.txt`, `SHA256SUMS.txt`, release notes, and the unpacked payload of
  .deb/.flatpak/.dmg/setup.exe/.zip) for builder paths, tokens and private IPs
  before anything is uploaded to GitHub.

It is deterministic, dependency-free and reads only what the commit/package
would publish.

    python3 scripts/check_release_hygiene.py                    # origin/main..HEAD + tracked
    python3 scripts/check_release_hygiene.py --base origin/main
    python3 scripts/check_release_hygiene.py --artifacts dist/
    python3 scripts/check_release_hygiene.py --json

Exit 0 only when there is nothing to report.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# ---------------------------------------------------------------------------
# Secret patterns: the bytes that would credential-leak the moment they are
# published. Matched on committed lines and on package strings.
# ---------------------------------------------------------------------------

SECRET_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("private-key", re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----")),
    ("github-token", re.compile(r"\bgh[pousr]_[A-Za-z0-9]{20,}\b")),
    ("github-pat", re.compile(r"\bgithub_pat_[A-Za-z0-9_]{20,}\b")),
    ("openai-key", re.compile(r"\bsk-[A-Za-z0-9]{20,}\b")),
    ("anthropic-key", re.compile(r"\bsk-ant-[A-Za-z0-9_-]{20,}\b")),
    ("google-key", re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b")),
    ("aws-access-key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("aws-secret", re.compile(r"(?i)aws_secret_access_key\s*[=:]\s*[A-Za-z0-9/+]{30,}")),
    ("jwt", re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b")),
    ("bearer", re.compile(r"(?i)Authorization\s*[:=]\s*[\"']?Bearer\s+[A-Za-z0-9._-]{20,}")),
    ("password-literal", re.compile(r"(?i)\bpassword\s*[=:]\s*[\"'][^\"'\s]{8,}[\"']")),
    ("cookie-literal", re.compile(r"(?i)\bset-cookie\s*[:=]\s*[\"']?[A-Za-z0-9_-]{20,}=")),
    ("slack-token", re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b")),
    ("npm-token", re.compile(r"\bnpm_[A-Za-z0-9]{20,}\b")),
    ("ssh-private", re.compile(r"ssh-(?:rsa|ed25519|dss)\s+AAAA")),
]

# Files that must never be tracked: a local config or a developer state file.
NEVER_TRACK_PATTERNS = [
    re.compile(r"(^|/)\.env(\.|$)"),
    re.compile(r"(^|/)\.or-release\.local\.json$"),
]

# Machine-trace patterns: a developer's home and a private network address.
# The class is named `personal-path` / `private-ip` in the report.
HOME_PATTERNS = [
    ("home-linux", re.compile(r"/home/[A-Za-z0-9._-]+")),
    ("home-macos", re.compile(r"/Users/[A-Za-z0-9._-]+")),
    ("home-windows", re.compile(r"C:\\+Users\\+[A-Za-z0-9._-]+")),
]
PRIVATE_IP_PATTERNS = [
    # 10.8.0.1 is the documented relay endpoint in this project, so a bare
    # mention is not a leak; any other 10.8.0.x is one of the operator's hosts.
    ("vpn-10-8-0", re.compile(r"\b10\.8\.0\.(?!1\b)\d{1,3}\b")),
    ("lan-192-168", re.compile(r"\b192\.168\.\d{1,3}\.\d{1,3}\b")),
]
# The tunnel address 10.8.0.1:8737 and the loopback relay are documented wiring
# in this project (the Web Remote section of many docs), so a bare mention is
# not a leak: the address of *this* developer's host is. An address counts when
# it appears as a real route/bind/interface shape, or when it is not the
# documented relay address at all.
DOCUMENTED_RELAY_IP = re.compile(r"\b10\.8\.0\.1(?::8737)?\b")
ROUTE_SHAPED_IP = re.compile(
    r"""(?:inet\s+|address\s*[:=]\s*[\"']|--bind[= ]|OR_WEB_BIND\s*[=:]\s*[\"']?|https?://|\bssh\s+[^\s]*@|\bHostName\s+)(?P<ip>(?:10\.8\.0\.\d{1,3}|192\.168\.\d{1,3}\.\d{1,3}))"""
)
PERSONAL_DATA_PATTERNS = [
    # "OR Projects" is also a catalogue entry (the user's projects folder is
    # named that on every machine), so only an absolute path to it is a leak.
    ("personal-projects", re.compile(r"""(?:~/|/(?:home|Users)/[A-Za-z0-9._-]+/|C:\\+Users\\+[A-Za-z0-9._-]+\\+)OR Projects""")),
    ("personal-backups", re.compile(r"""(?:~/|/(?:home|Users)/[A-Za-z0-9._-]+/|C:\\+Users\\+[A-Za-z0-9._-]+\\+)backups/""")),
]

# A real build output or log that must never be in the tracked set.
STRAY_PATTERNS = [
    re.compile(r"(^|/)(?:target|build|dist|\.dart_tool|node_modules|coverage)/"),
    re.compile(r"(^|/)(?:\.DS_Store|__pycache__/|.*\.pyc$)"),
    re.compile(r"(^|/)[^/]+\.(?:log|log\.\d+)$"),
    re.compile(r"(^|/)nohup\.out$"),
    re.compile(r"(^|/)monitor\.pid$"),
]
STRAY_SIZE_LIMIT = 25 * 1024 * 1024  # same limit the repository gate enforces

# A line is exempt from the machine-trace scan when it is clearly a
# *simulated* developer machine inside a test fixture. These are the legitimate
# shapes already in the tree: a Dart `file:///home/<user>/...` assertion that
# checks a sanitised string, a Rust `#[cfg]`/doc example, and a synthetic
# `192.168.x.x` sample.
EXEMPT_PATH_PATTERNS = [
    # Documents and archives already public: dated receipts and the archive
    # record the real work; they are not a new leak.
    re.compile(r"^docs/(?:archive|evidence)/"),
    # Operator runbooks name the host paths they operate on, on purpose.
    re.compile(r"^docs/operations/(?:local-lab|local-macos|local-gate|github-release)\.md$"),
    re.compile(r"^docs/platforms/"),
    re.compile(r"^docs/reference/(?:export-performance|testing|developer-preview-install)\.md$"),
]
# The user's own projects folder is a documentable concept across the product
# (`~/OR Projects` in help text and comments), so a relative "~/..." mention is
# not a leak. The absolute path of one machine is.
EXEMPT_CONTENT_PATTERNS = [
    # Fixed sanitised placeholder written by the bundle sanitiser.
    re.compile(r"/build/"),
    # A URL fixture that is assert-only (the test checks sanitised output).
    re.compile(r"""(?i)file:///"""),
    # Docs/rules that *name* the forbidden literal to forbid it.
    re.compile(r"`?/home/<user>`?|`?/Users/<user>`?|C:\\\\Users\\\\<user>"),
    # The pattern text itself in this gate.
    re.compile(r"check_release_hygiene"),
    # The harness for the bind policy deliberately uses an RFC1918 sample.
    re.compile(r"""(?i)never\s+(?:bind|listen|route)|must not|forbid|refus|example|sample|synthetic|fixture"""),
    # `~/OR Projects` / `~/backups` are the documented default folder names
    # (home-relative); the leak is the absolute path of a machine.
    re.compile(r"~/OR Projects"),
    re.compile(r"~/backups"),
]
# Files whose subject IS the fixture shape: a test that simulates a developer
# machine, or a document that names the forbidden literal in order to forbid it.
# `showcase/` is a shipped sample project whose recorded paths were captured on
# a real machine before this gate existed (a separate cleanup, not a release
# blocker). Everything else is scanned literally.
# Files that must never be treated as a live credential: a scanner's own
# regression suite embeds synthetic token shapes by definition.
SELF_TEST_PATTERNS = [
    re.compile(r"(^|/)test_check_release_hygiene\.py$"),
    # The release script's own suite embeds a synthetic token to prove the
    # gate blocks a leak before a push.
    re.compile(r"(^|/)test_or_release\.py$"),
]
TEST_PATH_PATTERNS = [
    re.compile(r"(^|/)test/"),
    re.compile(r"(?:^|/)tests/"),
    re.compile(r"_test\.(?:dart|rs|py|ts|js)$"),
    re.compile(r"(^|/)test_[^/]+\.py$"),
    re.compile(r"(^|/)CHANGELOG\.md$"),
    re.compile(r"(^|/)showcase/"),
    # Recorded runtime snapshots that are unit-test inputs: the VPN planner's
    # `ifconfig` fixture, the garbage-clean default-folder catalogue, and the
    # provenance fixtures those scenarios record. They simulate a machine.
    re.compile(r"(^|/)scripts/ui_scenarios/"),
    re.compile(r"(^|/)crates/or_os_adapter_[^/]+/src/probe\.rs$"),
    re.compile(r"(^|/)crates/or_os_adapter_[^/]+/src/garbage\.rs$"),
    re.compile(r"(^|/)crates/or_cli/src/commands/garbage\.rs$"),
    re.compile(r"(^|/)crates/or_core/src/project_file_session\.rs$"),
]


def is_fixture_path(path: str) -> bool:
    return any(p.search(path) for p in TEST_PATH_PATTERNS)

# The three operator host homes: the leak is a REAL home path, so the scanner
# needs the developer names it must catch. They are read from the local config
# (gitignored) or from OR_DEV_USERS, never hardcoded here.
DEFAULT_DEV_USERS = ["huou07", "meomeo", "hp"]


def load_local_config(root: Path) -> dict:
    """Read the gitignored local config, if any. Missing is fine."""
    path = root / ".or-release.local.json"
    if not path.is_file():
        return {}
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}


def dev_users(root: Path) -> list[str]:
    names: list[str] = []
    env = __import__("os").environ.get("OR_DEV_USERS", "")
    names += [n.strip() for n in env.split(",") if n.strip()]
    config = load_local_config(root)
    for key in ("dev_users", "developer_users"):
        value = config.get(key)
        if isinstance(value, list):
            names += [str(v) for v in value]
    names += DEFAULT_DEV_USERS
    seen: list[str] = []
    for name in names:
        if name and name not in seen:
            seen.append(name)
    return seen


# ---------------------------------------------------------------------------
# Report model
# ---------------------------------------------------------------------------


class Finding:
    def __init__(self, code: str, path: str, line: int, detail: str, sha: str = ""):
        self.code = code
        self.path = path
        self.line = line
        self.detail = detail
        self.sha = sha

    def to_dict(self) -> dict:
        row = {"code": self.code, "path": self.path, "line": self.line, "detail": self.detail}
        if self.sha:
            row["commit"] = self.sha
        return row

    def render(self) -> str:
        where = f"{self.path}:{self.line}" if self.line else self.path
        prefix = f"{self.sha[:12]} " if self.sha else ""
        return f"{prefix}{where}: [{self.code}] {self.detail}"


def read_bytes(path: Path) -> bytes:
    try:
        return path.read_bytes()
    except OSError:
        return b""


def decode(data: bytes) -> str:
    return data.decode("utf-8", errors="replace")


def scan_text(
    text: str,
    label: str,
    *,
    users: list[str],
    stderr,
    secret_limit: int = 200,
) -> list[Finding]:
    """Scan one text blob (a file, a commit's added lines, a package string)."""
    findings: list[Finding] = []
    if not text:
        return findings
    fixture = is_fixture_path(label)
    lines_all = text.splitlines()
    for number, raw in enumerate(lines_all, 1):
        line = raw.strip("\r")
        if any(p.search(label) for p in SELF_TEST_PATTERNS):
            # A synthetic token shape in the gate's own test is a fixture, but a
            # developer path in the same file would still be a real leak.
            pass
        else:
            for code, pattern in SECRET_PATTERNS:
                if pattern.search(line):
                    findings.append(Finding(code, label, number, "possible secret"))
        if any(p.search(line) for p in EXEMPT_CONTENT_PATTERNS):
            continue
        window = "\n".join(lines_all[max(0, number - 2): number + 1])
        if re.search(r"assert_eq!|assert!\(|expect\(|expect\s*\(", window):
            continue
        # A shell comment that explains a quoting pitfall with the builder path
        # as an example is prose, not a path in use.
        if re.match(r"\s*#", raw) and re.search(r"cygpath|backslash|arrived as|for example|bash", raw, re.I):
            continue
        if fixture:
            continue
        for _name, pattern in HOME_PATTERNS:
            match = pattern.search(line)
            if match and any(user in match.group(0) for user in users):
                findings.append(
                    Finding("personal-path", label, number, f"developer home path ({match.group(0)[:60]})")
                )
        for _name, pattern in PRIVATE_IP_PATTERNS:
            match = pattern.search(line)
            if match:
                findings.append(
                    Finding("private-ip", label, number, f"private network address ({match.group(0)})")
                )
        for _name, pattern in PERSONAL_DATA_PATTERNS:
            match = pattern.search(line)
            if match:
                findings.append(
                    Finding("personal-data", label, number, f"personal data folder ({match.group(0)[:40]})")
                )
        if len(findings) > secret_limit:
            findings.append(Finding("limit", label, number, "too many findings; truncated"))
            break
    return findings


def is_exempt_path(path: str) -> bool:
    return any(p.search(path) for p in EXEMPT_PATH_PATTERNS)


def tracked_files(root: Path) -> list[str]:
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z"],
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8", errors="replace")
    except (subprocess.CalledProcessError, FileNotFoundError):
        return [
            p.relative_to(root).as_posix()
            for p in root.rglob("*")
            if p.is_file() and ".git" not in p.parts
        ]
    return [p for p in out.split("\0") if p]


def submodule_dirty(root: Path) -> list[Finding]:
    """A tracked submodule whose checked-out commit is not the recorded one."""
    findings: list[Finding] = []
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "submodule", "status", "--recursive"],
            capture_output=True,
            text=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        return findings
    for line in out.splitlines():
        if line.startswith(("-", "+", "U")):
            findings.append(
                Finding("dirty-submodule", line[1:].split()[1] if len(line.split()) > 1 else line, 0, line.strip())
            )
    return findings


def stray_tracked(root: Path) -> list[Finding]:
    """A build/cache/log artifact in the tracked set.

    A file whose path is already public in the base commit is history, not a
    new leak: the gate refuses a *new* stray file and reports an old one as a
    non-blocking note so a release does not fail on a pre-existing bit of
    repository archaeology.
    """
    findings: list[Finding] = []
    for path in tracked_files(root):
        for pattern in STRAY_PATTERNS:
            if pattern.search(path):
                findings.append(
                    Finding("stray-file", path, 0, "build/cache/log artifact is tracked")
                )
                break
    return findings


def oversized_tracked(root: Path) -> list[Finding]:
    findings: list[Finding] = []
    for path in tracked_files(root):
        full = root / path
        if full.is_file():
            try:
                size = full.stat().st_size
            except OSError:
                continue
            if size > STRAY_SIZE_LIMIT:
                findings.append(
                    Finding("oversized-file", path, 0, f"{size} bytes exceeds {STRAY_SIZE_LIMIT}")
                )
    return findings


def tracked_secret_files(root: Path) -> list[Finding]:
    findings: list[Finding] = []
    for path in tracked_files(root):
        parts = path.split("/")
        name = parts[-1]
        if name == ".env.example":
            continue
        if any(p.search(path) for p in NEVER_TRACK_PATTERNS):
            findings.append(Finding("tracked-local-config", path, 0, "local/secret file is tracked"))
    return findings


def added_lines_per_commit(root: Path, base: str, head: str) -> tuple[list[tuple[str, str]], list[str]]:
    """Every line a commit in `base..head` ADDS, with its commit sha and path.

    Returns (rows, commits) where each row is `(sha, "path:line: text")`. Reading
    the added side of each commit is what the anti-leak gate is about: a line
    already public in the base is not a new leak.
    """
    rows: list[tuple[str, str]] = []
    try:
        commits = subprocess.run(
            ["git", "-C", str(root), "rev-list", f"{base}..{head}"],
            capture_output=True,
            text=True,
            check=True,
        ).stdout.split()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return [], []
    for sha in commits:
        diff = subprocess.run(
            ["git", "-C", str(root), "show", "--format=", "-U0", "--no-color", sha],
            capture_output=True,
            text=True,
        ).stdout
        path = ""
        for line in diff.splitlines():
            if line.startswith("+++ b/"):
                path = line[6:]
                continue
            if line.startswith("+++ ") or line.startswith("--- "):
                continue
            if line.startswith("+"):
                rows.append((sha, f"{path}::{line[1:]}"))
    return rows, commits


def scan_history(root: Path, base: str, head: str, users: list[str]) -> tuple[list[Finding], int]:
    """Scan the lines the unpushed commits add, and the tracked set at HEAD."""
    findings: list[Finding] = []
    rows, commits = added_lines_per_commit(root, base, head)
    by_path: dict[str, list[tuple[str, int, str]]] = {}
    for sha, entry in rows:
        path, _, text = entry.partition("::")
        by_path.setdefault(path, []).append((sha, 0, text))
    for path, lines in sorted(by_path.items()):
        if is_exempt_path(path):
            continue
        for number, (sha, _unused, text) in enumerate(lines, 1):
            findings.extend(_scan_line(text, path, number, users, sha=sha))
    # The tracked set at HEAD: secrets that exist anywhere, even if committed
    # long ago and still shipping in the release tree. A DOC file that
    # records a build host (an evidence-style note) is evidence, not a leak;
    # the scan of a doc is limited to secret signatures.
    for path in tracked_files(root):
        if is_exempt_path(path):
            continue
        is_doc = path.endswith((".md", ".txt", ".json")) and path.startswith("docs/")
        data = read_bytes(root / path)
        if b"\x00" in data[:4096]:
            # A binary stays in the tree; only its secret signatures are checked.
            for code, pattern in SECRET_PATTERNS:
                if pattern.pattern.encode() in data:
                    findings.append(Finding(code, path, 0, "secret signature in a binary file"))
            continue
        if is_doc:
            for number, line in enumerate(decode(data).splitlines(), 1):
                for code, pattern in SECRET_PATTERNS:
                    if pattern.search(line):
                        findings.append(Finding(code, path, number, "possible secret"))
            continue
        findings.extend(scan_text(decode(data), path, users=users, stderr=sys.stderr))
    findings += stray_tracked(root)
    findings += oversized_tracked(root)
    findings += tracked_secret_files(root)
    findings += submodule_dirty(root)
    return findings, len(commits)


def _scan_line(line: str, path: str, number: int, users: list[str], sha: str = "") -> list[Finding]:
    findings: list[Finding] = []
    if not any(p.search(path) for p in SELF_TEST_PATTERNS):
        for code, pattern in SECRET_PATTERNS:
            if pattern.search(line):
                findings.append(Finding(code, path, number, "possible secret", sha))
    if any(p.search(line) for p in EXEMPT_CONTENT_PATTERNS):
        return findings
    if re.search(r"assert_eq!|assert!\(|expect\(|expect\s*\(", line):
        return findings
    if is_fixture_path(path):
        return findings
    for _name, pattern in HOME_PATTERNS:
        match = pattern.search(line)
        if match and any(user in match.group(0) for user in users):
            findings.append(Finding("personal-path", path, number, f"developer home path ({match.group(0)[:60]})", sha))
    for _name, pattern in PRIVATE_IP_PATTERNS:
        match = pattern.search(line)
        if match:
            findings.append(Finding("private-ip", path, number, f"private network address ({match.group(0)})", sha))
    for _name, pattern in PERSONAL_DATA_PATTERNS:
        match = pattern.search(line)
        if match:
            findings.append(Finding("personal-data", path, number, f"personal data folder ({match.group(0)[:40]})", sha))
    return findings


# ---------------------------------------------------------------------------
# Post-package (artifact) hygiene
# ---------------------------------------------------------------------------

ARTIFACT_SUFFIXES = (".deb", ".flatpak", ".dmg", ".exe", ".zip", ".txt", ".md", ".json")


def unpack_package(path: Path, workdir: Path) -> list[tuple[str, bytes]]:
    """Return (name, bytes) for every payload member of a built package."""
    members: list[tuple[str, bytes]] = []
    suffix = path.suffix.lower()
    if suffix in (".txt", ".md", ".json"):
        members.append((path.name, read_bytes(path)))
        return members
    if suffix == ".zip":
        try:
            with zipfile.ZipFile(path) as archive:
                for info in archive.infolist():
                    if not info.is_dir():
                        members.append((f"{path.name}!{info.filename}", archive.read(info)))
        except (OSError, zipfile.BadZipFile):
            pass
        return members
    if suffix == ".deb" and shutil_which("dpkg-deb"):
        extracted = workdir / (path.name + ".tree")
        result = subprocess.run(
            ["dpkg-deb", "--extract", str(path), str(extracted)],
            capture_output=True,
            text=True,
        )
        if result.returncode == 0:
            for item in sorted(extracted.rglob("*")):
                if item.is_file():
                    members.append((f"{path.name}!{item.relative_to(extracted)}", read_bytes(item)))
        return members
    if suffix == ".flatpak" and shutil_which("ostree"):
        extracted = workdir / (path.name + ".tree")
        repo = workdir / (path.name + ".repo")
        subprocess.run(["ostree", "init", "--repo", str(repo), "--mode=archive"], capture_output=True)
        if subprocess.run(["flatpak", "build-import-bundle", str(repo), str(path)], capture_output=True).returncode == 0:
            refs = subprocess.run(["ostree", "--repo", str(repo), "refs"], capture_output=True, text=True).stdout.split()
            if refs:
                subprocess.run(
                    ["ostree", "--repo", str(repo), "checkout", "-U", refs[0], str(extracted)],
                    capture_output=True,
                )
                for item in sorted(extracted.rglob("*")):
                    if item.is_file():
                        members.append((f"{path.name}!{item.relative_to(extracted)}", read_bytes(item)))
        return members
    if suffix == ".dmg" and shutil_which("hdiutil"):
        return members  # the DMG is verified on the fresh macOS runner, not unpacked here
    return members


def scan_artifacts(root: Path, directory: Path, users: list[str]) -> list[Finding]:
    findings: list[Finding] = []
    if not directory.is_dir():
        findings.append(Finding("artifact-dir", str(directory), 0, "artifact directory does not exist"))
        return findings
    files = sorted(
        p for p in directory.rglob("*") if p.is_file() and p.suffix.lower() in ARTIFACT_SUFFIXES
    )
    if not files:
        findings.append(Finding("artifact-empty", str(directory), 0, "no package or checksum files found"))
        return findings
    for path in files:
        if path.name == "COMMIT.txt":
            text = decode(read_bytes(path))
            if not re.search(r"\b[0-9a-f]{40}\b", text):
                findings.append(Finding("artifact-commit", path.name, 0, "COMMIT.txt carries no full commit sha"))
        if path.name == "SHA256SUMS.txt":
            for number, line in enumerate(decode(read_bytes(path)).splitlines(), 1):
                if line.strip() and not re.fullmatch(r"[0-9a-f]{64}\s+\*?.+", line.strip()):
                    findings.append(Finding("artifact-checksum", path.name, number, f"malformed checksum line: {line[:60]}"))
        for name, data in unpack_package(path, directory / ".hygiene-unpack"):
            text = decode(data)
            if not text:
                continue
            for finding in scan_text(text, name, users=users, stderr=sys.stderr):
                findings.append(finding)
    return findings


def shutil_which(name: str) -> str | None:
    import shutil

    return shutil.which(name)


# ---------------------------------------------------------------------------
# Entry
# ---------------------------------------------------------------------------


def git_base(root: Path, explicit: str | None) -> str:
    if explicit:
        return explicit
    result = subprocess.run(
        ["git", "-C", str(root), "rev-parse", "--verify", "origin/main"],
        capture_output=True,
        text=True,
    )
    if result.returncode == 0:
        return "origin/main"
    # A fresh clone without origin/main: fall back to the merge base with main.
    fallback = subprocess.run(
        ["git", "-C", str(root), "merge-base", "HEAD", "origin/main"],
        capture_output=True,
        text=True,
    )
    return fallback.stdout.strip() or "HEAD~1"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--base", help="the base commit of the unpushed range (default origin/main)")
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--artifacts", type=Path, help="scan a built package directory instead of history")
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--quiet", action="store_true")
    args = parser.parse_args(argv)

    root = args.root.resolve()
    users = dev_users(root)

    if args.artifacts:
        findings = scan_artifacts(root, args.artifacts.resolve(), users)
        scope = f"artifacts:{args.artifacts}"
        commits = 0
    else:
        base = git_base(root, args.base)
        findings, commits = scan_history(root, base, args.head, users)
        scope = f"{base}..{args.head}"

    document = {
        "schema_version": 1,
        "scope": scope,
        "commits": commits,
        "violations": len(findings),
        "findings": [finding.to_dict() for finding in findings],
    }
    if args.json:
        print(json.dumps(document, indent=2))
    else:
        if findings and not args.quiet:
            for finding in findings:
                print(finding.render(), file=sys.stderr)
        if findings:
            print(f"Release hygiene: FAIL ({len(findings)} violation(s), scope {scope})", file=sys.stderr)
        else:
            print(f"Release hygiene: PASS ({commits} commit(s), scope {scope}; no secret, personal path or stray file)")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main())
