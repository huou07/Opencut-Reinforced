# The lanes the remote surface broke

Scope: the checks that went red once the page gained import, export, OTIO,
transition and tracking doors, and what each failure actually was. Measured on
Debian with `scripts/acceptance.sh`; the fix is commit `81112b71`.

## What failed, and why

| Lane | Failure | Cause |
|---|---|---|
| Dart widget tests | **18 lanes**, `A Timer is still pending even after the widget tree was disposed` | the viewer's retry for a first still the host had not drawn used an awaited `Future.delayed(250ms)`; a test that disposed the panel inside that window ended with a pending timer |
| Dart widget tests | `gateway_refusal_surface_test`: 5 offenders in `remote_project_gateway.dart` | the new transfer arms (bus write, bus add, transition, tracking, export/import paths) returned `error.message`, the engine's fragment, where the app's sentence table belongs |
| Rust bridge tests | `refusal_sentences`: `WEB_IMPORT_NO_PROJECT` and `WEB_IMPORT_UNWRITABLE` (and two expression messages) | the upload route wrote lowercase, sentence-less refusals; the four import codes had no row in `project_error_message.dart` |
| Dart analysis | 10 issues (`use_null_aware_elements`, an `annotate_overrides`, a `?:` null test, three unused `show` names) | new gateway code and one older arm |
| Rust clippy `-D warnings` | `empty line after doc comment`, `private_interfaces`, `too_many_arguments`, a dead `existing` lookup | the free-function extractions returned private `FramePixels`/`TrackTarget`, an orphan doc block survived a move, and the OTIO import left an unused query behind |
| Dart widget tests | `file_name_test`: `lib/shell/app_shell.dart` | **already red at HEAD**: the export receipt stripped a name with its own separator split instead of `fileNameOf` |

## Measured after the repair

- `flutter test --no-pub --concurrency=8` in `apps/or_app`: **1515 passed, 0 failed, 6 skipped** (was 1497 passed, 18 failed).
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `flutter analyze --no-pub`: `No issues found!`
- `cargo test -p or_app_bridge --test refusal_sentences`: 15 passed.
- `scripts/check-repo.sh`: PASS.

## What this says about the earlier slices

The five remote-door commits were each verified at their own layer (route tests,
Dart transport lanes, a live curl), and none of them ran the widget or
refusal-sentence lanes, which is exactly where the product's own rules are
pinned. A route that answers and a page that shows a fragment of the engine's
error are both "working" to a curl. The lesson is the operations rule already on
the shelf: the acceptance gate belongs at the end of a slice that touches the
UI's error surfaces, not only at a phase boundary.
