# The page downloads a sequence

Date: 2026-12-17. Host: the Debian development host (Linux x86_64, Xvfb `:99`).
Code: `9277c7a7` (`Release the temporary sequence archive on every path`), on top
of `8a75148c` (`Let the browser download a PNG sequence as one ZIP`).
This receipt records exporting a PNG sequence from the Web page: the export sheet
offers the profile, the host packs the exported folder as one ZIP archive, and the
page downloads that archive. It covers the browser run, code/tests, the gate, the
final host and remaining limits.

## What changed

- The export sheet on the page now offers `ExportProfile.pngSequence` (the only
  profile whose destination is a folder). The filter that removed `writesDirectory`
  profiles on Web is gone. Simple mode offers `_ExportIntent.sequence`; the old
  folder note is replaced by: "A PNG sequence is packed as one ZIP archive on the
  host so this page can download it."
- `_showExportReceipt` receives the exported profile. For a folder destination on
  Web it names the receipt `<folder>.zip` and labels the action `Download ZIP`;
  ordinary files keep `Download`. The destination hint says the receipt offers the
  folder as one ZIP download.
- `crates/or_web/Cargo.toml` adds `zip = { version = "9.9.0", default-features =
  false }` (Cargo.lock also updates). `crates/or_web/src/http.rs` adds
  `Response::Reader { status, content_type, headers, length, body }`; the response
  writer streams that reader with Content-Length and Cache-Control headers instead
  of buffering it.
- `crates/or_web/src/server.rs` keeps the export allowlist check in
  `export_download`. If the allowed destination is a file it is served as before.
  If it is a directory, `export_directory_download` walks it and streams one ZIP:
  `archive_export_directory` uses stored entries, prefixes every name with the
  folder name, sorts entries, and answers `application/zip` with
  `Content-Disposition: attachment; filename="<folder>.zip"`. Failures answer
  `WEB_EXPORT_ARCHIVE_FAILED`. `create_temp_archive` stages the ZIP in system temp
  (`or-export-<pid>-<counter>.zip`) through a `TempCleanup` guard. The guard removes
  it on normal finish, write error and dropped reader. `TempCleanup` is listed in
  `crates/or_core/tests/temp_paths.rs` under the reviewed temp paths for
  `crates/or_web/src/server.rs`.
- Tests: the server unit test
  `server::directory_archive_tests::an_export_folder_streams_as_one_zip`; `cargo
  test -p or_web --lib --locked` passed 17 tests; `cargo test -p or_core --test
  temp_paths` passed; cargo fmt/clippy and Flutter analyze passed. The page has no
  dedicated widget test for the PNG sequence; the browser run below is its
  evidence.

## Browser run

Chromium through Playwright drove the served page at 1920 by 1080 with the
semantics placeholder enabled. The project `Engineuca Engine UI Test`
(`/home/huou07/or-demo/engine-ui-test.orproj`) had no sequence frame rate; the
export sheet showed the step `Set rate and continue`. Choosing 30 fps made the
later exports proceed.

- Exporting `Engineuca Engine UI Test` wrote 96 PNG frames at 640 by 360 into
  `/home/huou07/or-demo/Engineuca Engine UI Test-frames`. A reload then refused a
  repeat export with the message `the image sequence folder is not empty; choose
  a new folder so the frames are not mixed with an older export`.
- Fresh copies with new names and paths were used for the final browser run:
  `PNG Export Test` (`/home/huou07/or-demo/png-export-test.orproj`) and
  `PNG Probe Export 2` (`/home/huou07/or-demo/png-export-probe2.orproj`). The final
  run selected 30 fps, Image sequence, Continue, and clicked Download ZIP on the
  receipt. The browser download was `PNG Probe Export 2-frames.zip`, 3,978,550
  bytes, SHA-256
  `e73042f71318b7441457db8b7070f7519ee52c0dc76fbfb039df103ac44e843b`.
- The ZIP has 96 entries named
  `PNG Probe Export 2-frames/frame_000001.png` through
  `PNG Probe Export 2-frames/frame_000096.png`. The first PNG is 640 by 360 RGBA
  (PNG color type 6), 41,283 bytes; `unzip -t` succeeds.
- The export receipt's accessibility node merges the message and the action. In
  the 1920 by 1080 viewport that node was `[0,1099,1920,101]`; clicking the whole
  node did not trigger the download. Clicking the action at `(75,1166)` triggered it and produced the browser download event.
- A direct `GET /api/export/download?path=/home/huou07/or-demo/PNG Export Test-frames`
  returned HTTP 200 with `Content-Type: application/zip`,
  `Content-Disposition: attachment; filename="PNG Export Test-frames.zip"`, and
  3,977,974 bytes; it also unzipped to 96 entries.

## Gate

The first clean-tree gate at `8a75148c` (log `/tmp/or-acceptance-pngseq.log`)
passed every selected lane except the Rust core and CLI tests. The test
`every_temp_path_in_shipping_code_is_one_of_the_reviewed_places` failed because
`crates/or_web/src/server.rs` was missing from the reviewed temp paths. Commit
`9277c7a7` added the `TempCleanup` guard and that reviewed entry. The re-run at
`9277c7a7` (log `/tmp/or-acceptance-pngseq2.log`, report `.hub/gate-report.json`)
answered `PROJECT_ACCEPTANCE=PASS with 7 UNVERIFIED lane(s)`.
Selected lanes passed: repository hygiene (2,109 files), Rust fmt/clippy/tests,
media probes, performance budget, Dart formatting (444 files, 0 changed), Dart
analysis, Flutter widget tests, bounded Linux UI preflight and the pinned secret
scan. The seven UNVERIFIED lanes remain or_render, or_audio, or_ai,
or_whisper_provider, platform-verification, release-gate and packaging.

## Final rebuild and smoke

After the gate, Linux and Web were built from `9277c7a7`; Web built in 22.1 s and
`scripts/stage_web_bundle.sh` staged 43 M. The final host is PID `2411069` (started
01:05:50, ready 01:06:41), serving OpenCut Reinforced Showcase (`ef0f79b0-54f4-4cec-8860-3f210c7663ef`,
instance `184f3327-03d6-406d-8b00-03661e20b14e`, revision 169, clean). Staged and served
`main.dart.js` are 4527048 bytes with SHA-1 `91c0250f79892f02f3e7fbd52ef0db7bb97888ed`.
The host route lives in `lib/libor_app_bridge.so` (SHA-256 `f8c89f18fe670a3658265d8a673d1b84ceb7c62191927a91f934a7d5d4df453f`); the `or_app` launcher is SHA-256 `483f42218160e395e66c5d8ad0366744055b496375cc04316e47f38d4d3deac9`.
The final Web smoke saw 449 semantics and the 6 tracks / 123 clips label, no page errors and only the expected 409 preview; log `/tmp/or-smoke-pngseq-final.log`, screenshot `/tmp/or-final-smoke.png`.
## Addendum later on 2026-12-17: a fresh destination for every browser sequence

Commit `64aef1cc` (`Give browser PNG sequences a fresh destination`) changes
`apps/or_app/lib/project/web_export_picker.dart`: for a `writesDirectory` profile
the Web picker returns `$directory$separator$suggestedName-<UTC milliseconds>`
instead of the bare suggested name. Ordinary file profiles keep their previous
path. The browser has no folder chooser and loses the previous delivery memory on
reload; a fresh folder cannot collide with a filled one. This does not restore
frame reuse on Web.

The browser test re-opened `PNG Probe Export 2`, whose folder
`/home/huou07/or-demo/PNG Probe Export 2-frames` already held frames from the
earlier receipt, set 30 fps and exported again. The sheet wrote 96 PNG frames at
640x360 into `/home/huou07/or-demo/PNG Probe Export 2-frames-1797449502879` and
offered `PNG Probe Export 2-frames-1797449502879.zip`; the downloaded archive had
96 PNG entries under that folder name. Log `/tmp/or-ui-png-rerun.log`; the
project was then closed discarding changes and the Showcase re-opened clean.

Clean-tree acceptance at `64aef1cc`: `PROJECT_ACCEPTANCE=PASS` with seven
UNVERIFIED lanes (log `/tmp/or-acceptance-pngdest.log`); repository hygiene (2 111
tracked files), Rust fmt/clippy/tests, media probes, performance budget, Dart
format 444 files/0 changed, analysis, Flutter widget tests, bounded Linux UI
preflight and pinned secret scan passed. The rebuilt page assets are staged and
served with matching SHA-1 `327f0c3b2bc534c3451b1710a522b56c898abab3`; host PID
2489313 remains on OpenCut Reinforced Showcase rev 169.

## Limits
- The Web sequence sheet has no folder chooser and does not remember the previous
  sequence folder after reload. Since `64aef1cc` each export gets its own fresh sibling
  folder, `<suggestedName>-<UTC milliseconds>`, so a rerun no longer collides with an
  earlier delivery; frame reuse from that earlier folder remains unavailable.
- The ZIP is produced only for a folder an export registered; the page downloads one
  archive, not a directory. Sequence frame-reuse choices stay behind the desktop sheet.
- Only Debian with Chromium under Xvfb was tested; no other browsers, no human visual
  review, and the seven hosted lanes remain UNVERIFIED.
