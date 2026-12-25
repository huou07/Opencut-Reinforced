# The acceptance gate caught two regressions the ProRes commit introduced

2026-12-14. Ran `scripts/acceptance.sh` on the committed ProRes tree
(`209f618f`). Two checks failed, both traceable to the new profile:

- **Rust core and CLI tests (exit 101)** —
  `crates/or_cli/tests/semantic_cli.rs`, test
  `export_verbs_reject_missing_or_malformed_arguments` failed with
  `assertion left == right failed: stderr: left: Some(5) right: Some(2)`.
  Reproduced by hand: `or export start --attach never.json --destination
  never.mov --json` exited 5 with `local IPC endpoint is unavailable`, where
  the test expects exit 2 and `or --profile must name the format`. Root cause:
  `.mov` became ProRes's extension in the same commit, so a `.mov` destination
  no longer had a missing format — it had one, and the case went on to the IPC
  step it was never about. Fix: the case names `never.avi`, an extension no
  profile claims (commit `8b7c2dda`).
- **Flutter widget tests (exit 1)** —
  `apps/or_app/test/export_capability_panel_test.dart`, test
  `an unavailable format is marked and explained`: `Expected: exactly 5
  matching candidates. Actual: Found 6 widgets with text "Ready"` — no, the
  first failure was `Unavailable` `too many`: the panel gained a sixth row
  (ProRes) and the fake capability object names no ProRes encoder, so it is a
  second Unavailable row. Fix: the counts and comments now say six rows, five
  Ready and two Unavailable for that object, and the test's capability object
  stays without ProRes on purpose (commit `8b7c2dda`).

Re-ran both lanes after the edits: `cargo test -p or_cli --test semantic_cli`
→ `100 passed; 0 failed`; `flutter test --no-pub --concurrency=8` in
`apps/or_app` → `1540 passed`, `6 skipped`. The other acceptance checks (source
gate, Dart format/analysis, Linux UI preflight) had already passed in the same
run.

Lesson: an enum addition that changes extension inference is a behaviour change
for callers that used the extension as an absence marker, which is exactly what
the existing CLI test did — and only the full gate surfaced it, because the
profile's own tests and the page run were green.
