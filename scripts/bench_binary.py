"""The release benchmark binary, rebuilt when it predates the source it would measure.

`acceptance_adjustment.py` and `acceptance_compositing.py` each carried their own copy of this
search plus the same staleness refusal, and the shell half (`acceptance_audio_export.sh`) a third —
so a stale binary produced three slightly different sentences and, in every case, an instruction to
run a compiler by hand. The refusal is right and the placement was wrong: a person running an
end-to-end builder wants the answer, not a build step.

Rebuilding is the only way to get a number that describes this tree. Cargo will not rebuild a
`--tests` binary nobody asked for, so the check has to live where the binary is CHOSEN — which is
why it is here and not in the caller's memory.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def newest_source() -> float:
    """The newest LIBRARY source under `crates/`, which is what a binary must postdate.

    Test and bench sources are excluded on purpose. `cargo test -p or_app_bridge --lib --no-run`
    builds the lib target, and a change to `crates/or_core/tests/sequence_edit_cost.rs` does not
    -- and SHOULD not -- produce a new binary. Comparing against every `.rs` file made the guard
    unsatisfiable: it demanded a rebuild, the rebuild correctly did nothing, and the check then
    reported that the tree had changed while cargo was running. It had not; the check was wrong.

    `build.rs` files stay in: they run at build time and can change the output.
    """
    newest = 0.0
    for source in (ROOT / "crates").rglob("*.rs"):
        parts = source.parts
        if "tests" in parts or "benches" in parts or "examples" in parts:
            continue
        try:
            newest = max(newest, source.stat().st_mtime)
        except OSError:
            continue
    for build in (ROOT / "crates").rglob("build.rs"):
        try:
            newest = max(newest, build.stat().st_mtime)
        except OSError:
            continue
    return newest


def _candidates() -> list[Path]:
    found = [
        path
        for path in (ROOT / "target" / "release" / "deps").glob("or_app_bridge-*")
        if path.is_file() and not path.name.endswith(".d")
    ]
    return sorted(found, key=lambda path: path.stat().st_mtime, reverse=True)


def _rebuild() -> None:
    print("-- the benchmark binary is older than the newest source; rebuilding it", file=sys.stderr)
    completed = subprocess.run(
        [
            "cargo",
            "test",
            "-p",
            "or_app_bridge",
            "--release",
            "--lib",
            "--no-run",
            "--locked",
            "--offline",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        raise SystemExit(
            "FAIL: the release or_app_bridge test binary could not be built:\n"
            + (completed.stderr or completed.stdout)
        )


def bench_binary() -> Path:
    """The newest release benchmark binary, rebuilt first if it is stale.

    Rebuilt rather than refused because the stale case is the COMMON one: any edit to any `.rs`
    under `crates/` makes every prebuilt release binary older than the source, so refusing meant
    every builder stopped working after every commit.
    """
    candidates = _candidates()
    if not candidates:
        _rebuild()
        candidates = _candidates()
        if not candidates:
            raise SystemExit("FAIL: the rebuild produced no release or_app_bridge test binary")
    newest = newest_source()
    chosen = candidates[0]
    if newest and chosen.stat().st_mtime < newest:
        _rebuild()
        candidates = _candidates()
        if not candidates:
            raise SystemExit("FAIL: the rebuild produced no release or_app_bridge test binary")
        chosen = candidates[0]
        if chosen.stat().st_mtime < newest:
            # The rebuild did not produce anything newer than the source it was asked for. That
            # is a fact about the tree rather than about the binary, so it is worth saying.
            raise SystemExit(
                "FAIL: the rebuilt release or_app_bridge test binary is still older than the "
                "newest source; the tree may have changed while cargo was running"
            )
    return chosen
