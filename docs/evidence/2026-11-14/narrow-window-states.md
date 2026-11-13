# 2026-11-14 — two facts a narrow window stopped stating

Last reviewed: 2026-11-14

Scope: the real app on macOS (M5), driven through `scripts/or_ui.py` at a
1024×700 viewport, plus the widget suite. Both defects are *responsive* ones:
the same code renders correctly at 1280 and 1440 px, so a gate at the default
viewport never saw them.

They were found by running the committed first-video journey
(`scripts/ui_scenarios/fresh-user-first-video.json`) at a smaller window rather
than by reading the top bar.

## Defect 1 — the save state was a coloured dot

**What a person saw.** At 1024 px the bar drew a 7 px circle, grey for a saved
project and amber for a modified one, with no word and no semantics label. The
tooltip held the sentence, so a mouse could find it and a screen reader could
not. That is the workspace's most important fact — is my work on disk — carried
by a hue.

**Why it existed.** `apps/or_app/lib/shell/app_top_bar.dart` gated the word on
`constraints.maxWidth >= 1100`:

```dart
final showSaveStateText = constraints.maxWidth >= 1100;
...
if (!compact && showSaveStateText && statusLabel == null) ...[
  Text(dirty ? 'Unsaved' : 'Saved', ...)
```

Below that width the dot rendered alone. Nothing replaced the text, and
`docs/design/design-language.md` already says status "not communicated by colour
alone" is a requirement rather than an enhancement — so the bar had been
violating a written invariant since the width was chosen.

**Fix.** The dot now carries the word as a semantics label whenever the word is
not drawn:

```dart
Semantics(
  label: showsSaveStateWord ? null : (dirty ? 'Unsaved' : 'Saved'),
  child: Container(key: const ValueKey('project-save-dot'), ...),
)
```

**Test.** `apps/or_app/test/widget_test.dart`, "a narrow top bar still states
whether the project is saved": at 1024×700 it asserts no visible `Saved` text,
`saved` and then `unsaved` on the dot's semantics. Proven red by stashing
`app_top_bar.dart`: the label reads empty.

## Defect 2 — the export status was a tooltip

**What a person saw.** Pressing Export at 1024 px produced no visible
completion. `Export complete` was set by
`apps/or_app/lib/shell/export_flow.dart:288` and rendered only when
`!compact && showSaveStateText` — the same 1100 px gate — so at 1024 the bar
showed a grey save-ish icon whose tooltip held the sentence. The journey timed
out on `wait "Export complete"` after 240 s with the export long finished, which
is exactly what a person would experience as "did it work?".

**Fix.** The transient line keeps its text at every desktop width; only a
phone-width (`compact`) bar folds it into the tooltip, where there is genuinely
no room:

```dart
if (!compact) ...[
  Flexible(child: Text(statusLabel!, maxLines: 1, overflow: TextOverflow.ellipsis, ...))
]
```

**Test.** "a narrow top bar still says what the export is doing" checks 1024 and
1280 px. Proven red by stashing the bar: `Found 0 widgets with text "Export
complete"`.

## The journey that now guards both

`scripts/ui_scenarios/first-video-1024.json` is the whole create → import →
insert → trim → save → export journey at 1024×700, declaring
`hosts: [macos, linux, windows]`. It **PASSES** on macOS (45 steps). Before the
two fixes it failed twice in a row, at the save assertion and then at the export
assertion, which is why it is committed rather than kept in `/tmp`.

Both assertions are also reachable without a window change, so the widget tests
are the primary pin and the journey is the end-to-end one.

## The journey on all three hosts

| Host | Result | Steps |
|---|---|---|
| macOS M5 | **PASS** | 45 |
| Debian i5-13500T, headless Weston on the UHD 770 | **PASS** | 45 |
| Windows Core 5 120U, interactive desktop session via `schtasks /IT` (`Or1024`) | **PASS** | 45 |

Three for three, so the responsive gate is not one host's window manager
inventing a width the others do not honour.

## Limits
- The 900×620 window used while investigating is smaller than the shortest
  supported desktop layout: its bottom rail and the timeline's empty-state import
  button do not both fit, and the harness tap then lands on nothing while
  reporting `ok`. That is a harness honesty gap — a tap that hits no hit-testable
  widget should fail — and it is recorded here rather than fixed in this pass.
