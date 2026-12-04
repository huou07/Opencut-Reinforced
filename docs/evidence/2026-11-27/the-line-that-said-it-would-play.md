# The line that said it would play

Date: 2026-11-27
Lanes: `crates/or_core/src/media.rs::a_source_is_available_exactly_when_this_host_can_see_it`,
`crates/or_cli/tests/commands.rs::a_media_line_says_when_its_source_is_gone`
Criterion: R19 in `docs/specs/features/media-import/spec.md`

## What the person saw

A project whose media file was deleted, listed from a terminal:

```
Media at revision 5 (showing 1-1 of 1):
f1020420-… | file:///tmp/definitely-not-here.mp4 | mov, mp4, m4a, 3gp, 3g2, mj2 |
6 s | video 1280x720 h264 | audio 48000 Hz 1 ch aac
```

Every fact on that line is true and the line is a lie. The file is gone; the
format, the duration and the codecs came from the import probe and describe a
file that no longer exists. Read by itself — which is how `or media list` is read —
it says: here is a clip that will play.

The app knew. The library row draws, in warning colour, `Source file is missing —
Relink Source to point at it again`, keyed `media-missing-<id>`. That sentence has
existed since R19 was written and has a journey behind it.

## Why the CLI did not know

`source_is_available` was a private function in the app bridge
(`crates/or_app_bridge/src/api/project.rs:2519`). The rule lived in the
presentation layer that happened to need it first. The CLI has its own renderer for
the same item (`render_media_item`) and no way to ask the question, so it did not
ask.

This is the same shape as the other rounds of this work: one rule, implemented in
the one place that noticed it. The fix is not "add the sentence to the CLI" — that
would leave two copies of the availability rule, and the next surface would make a
third.

## What shipped

- `MediaSourceRef::is_available()` in `crates/or_core/src/media.rs`, with the
  policy stated: a `file:` URI this platform cannot resolve is MISSING (it names a
  file this host cannot see), and an Android SAF document is AVAILABLE (this
  process cannot describe the document without asking the provider, and a false
  missing is worse than silence).
- `crates/or_app_bridge/src/api/project.rs::source_is_available` is now a
  one-line delegation, kept so the view construction reads the same.
- `render_media_item` ends the line with
  `MISSING SOURCE: relink it to point at the file again` when the source is gone,
  and with nothing when it is there.
- Three lanes: the rule itself in the core (including the SAF half), a CLI lane
  that lists a present item then deletes the file and lists it again, and the
  existing app-bridge lanes unchanged.

## The matrix had no row for any of this

While looking for where to record the change: `docs/reference/capability-matrix.md`
has 103 rows and none of them is media import. A capability with a written
requirement (R19), a journey, a panel, four CLI verbs and a probe pipeline was
absent from the table that is supposed to be the inventory. That is a gap in the
table, not in the product, and it is now row one of section 7 with R19 cited.

The tally moved with it: **93 EXISTING_GOOD, 6 PARTIAL, 5 MISSING of 104**.

## Proven red

| mutant | result |
|---|---|
| `missing` left empty in the renderer | `a source that is gone must say so: Media at revision 1 (showing 1-1 of 1):` |
| a SAF document reported missing | `assertion failed: saf.is_available()` |

## What this does NOT establish

- The CLI note is a note, not an action: there is no `or media relink --all`, so a
  project with forty missing files is forty commands. That is a declared gap in
  `docs/features/media-library.md` ("a broad offline/bulk-relink workflow") and this
  round did not close it.
- It reports a missing source; it does not report a source that exists but cannot
  be decoded. A file that is present and truncated still passes `is_available`.
