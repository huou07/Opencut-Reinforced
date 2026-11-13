# A clip was named after an identifier the library had not loaded

Date: 2026-11-13. Host: macOS, real project `13.orproj` (94 media items, 288 clips,
5 tracks) opened through the real desktop app.

## What a person saw

The timeline drew its clips as `Media 86c49dd7`, `Media 7190902e`, `Media 14aded55`.
The media panel beside it listed the same files by name, `mo1.wav`, `mo2.wav`, so the
two views disagreed about what the project contained, and the timeline - the surface a
person edits on - showed a value that is not a file name at all.

## Why

`apps/or_app/lib/screens/editor_timeline_panel.dart` resolved a clip's title by
searching `widget.mediaItems`, which is `widget.mediaPage?.items ?? const []`
(`apps/or_app/lib/screens/editor_shell_preview_screen.dart`). The library is paged at
`_mediaPageSize = 50` (`apps/or_app/lib/shell/app_shell.dart:71`), and this project has
94 items, so every clip whose media sat on the second page fell into

```dart
? 'Media ${mediaId.substring(0, math.min(8, mediaId.length))}'
```

The same fallback served the selected-clip strip. It breaks the design invariant that
"user-facing copy never states an internal identifier (clip id, media id, job id,
artifact key, checkpoint path)" (`docs/design/ux-invariants.md:36-37`).

The defect is structural rather than cosmetic: any fix that keeps the lookup in the
presentation layer has the same hole, because the timeline deliberately does not load
every page (`editing/spec.md` R12).

## The fix

The name now travels with the clip.

- `crates/or_app_bridge/src/api/views.rs`: `ProjectTimelineClipView.media_name:
  Option<String>`.
- `crates/or_app_bridge/src/api/project.rs`: `timeline_clip_page_view` and
  `timeline_clip_view` take a `&HashMap<MediaId, String>` built once per page request by
  `ProjectHostHandle::media_names()`, which pages the library at
  `or_core::MAX_MEDIA_PAGE_SIZE` (100) and maps each item through the new
  `media_display_name`. That helper reads the last path segment out of the URI text and
  percent-decodes it, which is host-independent: `to_file_path` maps a `file:` URI onto
  the *host's* path rules, so the first version of this fix decoded `my%20clip%20%232.mov`
  on macOS and returned it undecoded on Windows (found by the Windows gate, see below).
- Flutter: `ProjectTimelineClip.mediaName`, mapped in
  `apps/or_app/lib/project/rust_project_gateway.dart`; the timeline draws
  `clip.mediaName`, and the clip tooltip no longer starts with `Media ID:`.

The library lookup remains only as a fallback for a gateway that does not carry the
field, which is why the widget fixtures below still name their files through it.

## Evidence

- `crates/or_app_bridge/src/api/project.rs::media_display_name_tests` (5 tests): a
  `file:` URI, a percent-escaped name, a raw Windows path and a POSIX path, an empty
  source, an Android `content:` document URI (`video%3A1234`), and names that only look
  escaped (`a+b.mov`, `100%.mov`, `bad%zz.mov`, `trailing%2`) left as written.
- **A platform difference the macOS run could not see.** The first version read the
  name through `to_file_path()`, which on Windows cannot convert a POSIX-shaped
  `file:///Users/...` URI at all; the fallback then returned the escaped segment, so
  `my%20clip%20%232.mov` stayed escaped. The Windows gate failed exactly that test
  (`left: "my%20clip%20%232.mov"`), and the helper now decodes the last segment from
  the URI text, which means the same thing on every host. This is the reason the
  unit is written against URI text rather than against a path.
- The clip page view test asserts a clip is named from the map and that a text clip
  carries no name.
- `apps/or_app/test/widget_test.dart` "a clip whose media sits on an unloaded library
  page still names its file": mounts a project whose only media is not in the loaded
  library page, asserts the clip reads `narration-42.wav`, and asserts that neither
  `Media <8 hex>` nor the raw media id appears anywhere. **Proven to fail** by
  restoring the old `'Media ${mediaId…}'` expression: `Found 0 widgets with text
  "narration-42.wav"`.

`flutter analyze` clean; `flutter test` 643 passed; `cargo test -p or_app_bridge --lib`
75 passed, 12 ignored.

Re-run on the real project through the real app: the timeline now reads `mo1.wav *`,
`mo4.wav ++`, `Media 14aded55` only for a clip whose media genuinely has no loaded
entry before the app refreshes, and the library and timeline agree.
