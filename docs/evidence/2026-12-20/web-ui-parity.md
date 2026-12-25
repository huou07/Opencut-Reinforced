# Web UI parity — Flutter shell restored and canonical OR branding

Last reviewed: 2026-12-20

Scope: the correction to the native web client that replaced Flutter Web on
2026-12-20 (`d28831af`, decode-budget fix `4976ce09`). It records the Flutter
reference used, the shell and responsive changes, the branding replacement, the
interactions exercised in Chromium against the live host, the transfer
measurement, and what remains different.

Status: **SUPERSEDED for presentation (2026-12-20, later same day)** by
[the restored Flutter Web receipt](restored-flutter-web.md). The native client
described here was retired; the Flutter source at `d22016c9` was rebuilt with the
installed SDK (`/home/huou07/or-build/flutter`, Flutter 3.47.5) and served again,
with the useful host/client upload, download, low-data and PWA work integrated into
the Flutter UI. This receipt's claim that Flutter was not installed was a PATH
observation, not a missing SDK; its before/after captures are of the native client,
not of the Flutter baseline. The measurements below remain a dated record of the
retired native implementation.

## Why the correction was needed

The native client was functionally complete but drew a different shell: a
permanent vertical icon rail beside the tool panel, a second timeline header
row, an always-visible menu bar and project tab strip on a phone, and a desktop
layout compressed into 390 px. The old Flutter window defines the other
arrangement, and the supplied old-UI screenshot (`shot25.png` in the repository
root) shows its proportions.

## Reference used

The source of truth is the Flutter implementation at `d22016c9`, read from
`apps/or_app/lib` (the same widget tree Flutter Web rendered), not memory:

| Reference | Value |
|---|---|
| Shell breakpoint | compact below 760 px (`OrBreakpoints.compact`) |
| Editor breakpoint | stacks below 980 px (`OrBreakpoints.editorCompact`) |
| Menu bar | in-window bar on non-macOS, omitted on compact |
| Project tabs | strip only when more than one tab; never on compact; compact opens a sheet from the top bar |
| Top bar | 58 px; brand mark 30 px; project actions collapse to one menu below 760 px |
| Desktop editor | tool panel 264 px (320 wide), viewer, right panel 280 px (320 wide), timeline below |
| Tool categories | one tab strip at the top of the tool panel; no second icon rail |
| Compact editor | 52 px vertical dock, 48 px touch buttons; panels open as 82%-height bottom sheets |
| Viewer/timeline split | 5:6 on a tall portrait screen, 4:2 otherwise |
| Timeline | one toolbar (42 px / 46 px compact), 58 px track lane, 38 px ruler in Flutter |
| Viewer | transport controls 44 px on compact; optional rows drop before controls clip |

## What changed

- `renderEditorHtml` now draws the Flutter shell: tab strip only for more than
  one project, no desktop rail, text tool tabs (icons under 1180 px where the
  labels do not fit), and one timeline toolbar. The duplicate timeline header
  row is gone.
- Compact editor: the 52 px dock carries Media, Inspector, Assistant, Text,
  Audio, Motion, 3D, Scopes and Levels. Media/text/3D/motion/scopes/levels open
  the tool sheet; Inspector and Assistant open the right sheet. Sheets are
  full-width, 82 vh, with a backdrop and Escape/close, and their internal tabs
  and controls are touch-sized.
- Compact shell: the menu bar and tab strip are not drawn below 760 px. The top
  bar keeps Home, project title, save state, project actions, search, a project
  switcher when more than one project is open, and Export. A single 60 px
  bottom navigation carries Home/Projects/Files/Settings on non-editor pages.
- Home is a dashboard again (`Home`, Quick actions, Recent Projects, Host
  connection), with the Flutter desktop navigation on wide windows.
- Timeline: marker labels are collision-guarded by measured text width, so the
  beat grid cannot paint a wall of labels over clips; marker hit areas are
  16 px with an 8 px painted diamond; trim hit areas are `min(44 px, 30%)` on
  touch with a thin painted edge.
- A short landscape window (≤560 px tall) folds the menu bar and tab strip into
  the top bar and gives the timeline a complete first track row.
- **Upload queue fix found during verification**: a finished media import
  re-rendered the Files page and the queue was recreated empty, so the host
  received the file but the page said “No uploads yet”. The queue now lives in
  the page module state and draws into the live `#upload-queue`; the input is
  bound directly, so a workspace event while the chooser is open cannot drop
  the selection.

## Branding

The canonical asset is `assets/branding/OR-logo.png` (729×496 RGBA,
SHA-256 `a2ee547d9ef36857ebc7550def4bc12fde60f7584498b9834e9803fa8a5a8328`).
`scripts/generate_brand_icons.py` generates every icon from it with FFmpeg:
web favicon 16/32, PWA 192/512 and maskable 192/512, Apple touch 180,
`apps/or_app/web`, Linux packaging 16–512, macOS 16–1024, Android 48–192,
Windows multi-frame `.ico`, Flatpak 256, and the embedded SVG (a 512 px square
inside an SVG wrapper). Maskable and Apple icons composite onto `#090909`;
the others keep the mark's alpha.

The earlier placeholder circle mark (`scripts/ui_scenarios/companion-or-logo.svg`)
was replaced, and the earlier receipt that called it canonical is corrected.
The web title, description, manifest name and About dialog now say OR.

## Verification

### Real UI runs (Chromium 1248, live host at `127.0.0.1:8737`)

The working-tree assets were served through a local gzip server on 8740 with
`/api/*` proxied to the running host, so the shipped bytes were measured without
rebuilding the Flutter app. Service workers were blocked.

| Viewport | Result |
|---|---|
| 1440×900 | editor, Home, new-project dialog, export; no document or body overflow |
| 1280×800 | editor; 320 px tool panel + viewer + 320 px inspector; no overflow |
| 412×915 | editor; dock + sheets; no overflow |
| 390×844 | editor, Home, Media/Inspector/Assistant/tab sheets, project menu, export; sheets 390×692 at 82 vh, tab sheet 390×208; no overflow |
| 360×800 | editor; no overflow |
| 844×390 | editor; menu/tab strip folded; viewer + complete V1 row; no overflow |

Interactions driven through the page:

- Added a title clip, split it (`Ctrl+B`), undid the split (`Ctrl+Z`), saved
  (`Ctrl+S`): scratch project revisions 13→15, one clip back after undo.
- Opened the Inspector sheet on the selected text clip and read its clip fields.
- Uploaded `parity-upload.png` (199 B) from the device through the real file
  chooser: the host imported it to `imports/` and the queue showed
  “Uploaded and imported on host” and 199 B after the page re-render.
- Browsed host exports and started a download of `Web Dual Showcase A.mp4`
  (the browser received the download event).
- Home → project switch → editor, panel switching, dialog open/close, and
  orientation changes were exercised at the sizes above.

The scratch project and uploaded fixtures were removed afterwards; the
workspace was restored to the two showcase tabs with B active.

### Automated checks

- `cargo test -p or_web --locked`: **66 passed**, including new
  `the_native_client_keeps_the_compact_shell` and
  `every_embedded_icon_is_the_canonical_or_mark`.
- `cargo clippy -p or_web --all-targets --locked -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
- `bash scripts/check-repo.sh`: **PASS** (2,213 tracked files; whitespace, paths,
  size, script modes, licence, key files, docs, claims and the dependency
  boundary).
- `bash scripts/acceptance.sh`: **PROJECT_ACCEPTANCE=PASS** with 9 UNVERIFIED
  lanes — `or_render`, `or_audio`, `or_ai`, `or_whisper_provider`, Flutter
  widget tests (Flutter is not installed), the bounded Linux UI preflight (its
  clean-tree precondition was not met while this receipt was uncommitted),
  `platform-verification`, `release-gate` and `packaging` (hosted-CI authority).
  Every selected lane passed, including the repository gate, Rust fmt, clippy,
  workspace tests, the performance budget, the Dart formatter and the pinned
  secret scan.

### Transfer measurement (same small fixture project, CDP `encodedDataLength`)

| Visit | Requests | Bytes | Notes |
|---|---|---|---|
| First | 15 | 70,093 | app.js 44,350 (gzip), app.css 9,849, favicon 2,123, API 12,994 |
| Repeat | 14 | 4,224 | shell assets served from cache; API revalidated |

The earlier native baseline on a larger project recorded 136,407 B first and
8,785 B repeat, so the totals are not apples to apples. Comparing the shell
itself: prior app.js 175,874 → 36,990 Brotli (39,789 gzip); now 197,303 →
44,350 gzip, and CSS 9,849 gzip. That is about +6 KB on the compressed shell
(~4% of the first visit above), from the added responsive rules, sheets, the
dock and the marker guard. No upload, download, caching, low-data or preview
path was replaced; the only behavioural change there is the queue persistence
fix above. The boot screen now fetches the 2 KB favicon instead of the 24 KB
192 px icon.

## Screenshots

`docs/evidence/2026-12-20/web-ui-parity/`:

- `before-desktop-1440x900.jpg`, `before-portrait-390x844.jpg`,
  `before-landscape-844x390.jpg` — the client at `4976ce09`.
- `after-desktop-1440x900.jpg`, `after-desktop-1280x800.jpg`,
  `after-portrait-412x915.jpg`, `after-portrait-390x844.jpg`,
  `after-portrait-360x800.jpg`, `after-landscape-844x390.jpg`.
- `after-home-desktop.jpg`, `after-home-portrait.jpg`.
- `after-sheet-media-portrait.jpg`, `after-sheet-inspector-portrait.jpg`,
  `after-sheet-assistant-portrait.jpg`, `after-sheet-tabs-portrait.jpg`,
  `after-export-portrait.jpg`.
- `after-tool-motion-desktop.jpg`, `after-edit-timeline-portrait.jpg`,
  `after-upload-done-portrait.jpg`, `after-host-exports-portrait.jpg`.
- `first-visit.json`, `repeat-visit.json`, `shell-sizes.json`.

## Limits and remaining differences

- **The old Flutter Web binary was not run.** Flutter is not installed on this
  host; the comparison used the Flutter source at `d22016c9` and the supplied
  old screenshot `shot25.png`, plus the native client's own before/after runs.
  A live old-version capture remains UNVERIFIED.
- The running packaged app still serves the previous embedded assets until it is
  rebuilt; this increment was verified by serving the working-tree assets with
  the real host API, and `cargo test -p or_web` compiles the embedded copies.
- The desktop app UI is unchanged; only its icon resources were regenerated.
- Chrome viewports stand in for physical phones; no physical device was used.
- The web client has no Library page, so the compact bottom navigation carries
  Files where Flutter carries Library, and Home links to Files & devices.
- The desktop track header is 168 px and the narrow one 136 px, chosen from the
  old screenshot's proportions and the usable lane width; the current Flutter
  source constant is 368/272/136. The ruler is 34 px rather than Flutter's 38 so
  the guarded marker labels and ticks can share it.
- A short landscape window folds the menu/tab strip at any width under 560 px
  high, including 844 px wide; Flutter's compact test is width-only, but the
  390 px-high phone otherwise spends 72 px on chrome.
- The logo's white negative space is preserved exactly as supplied; it is part
  of the mark, not a background plate.
