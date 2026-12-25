# Delete from the page asks first, and the dialog says what it does

Live host `http://127.0.0.1:8737/` serving Demo, Chromium at 1920×1200, 2026-12-14.

An earlier probe pressed Delete on a selected clip, saw nothing come of it and wrote
"Delete did nothing". What it missed was the confirmation dialog: the press opens a
modal that a scan for clip text does not reach. This run read the dialog itself.

## Measured

- Select the media clip at `700,901`, press `Delete`: a dialog appears with the
  text `Delete clip?` and two labelled buttons, `Cancel` at `1078,641` and
  `Delete` at `1156,641`.
- Press `Delete` in the dialog: the host applied `timeline.clip.delete`, session
  revision 44 → 45, `dirty:true`.
- `Control+Z` restored the clip (revision 46), and `Control+S` wrote the project;
  the sample file again holds both V1 clips (`media`, `compound`) with
  `/api/session` reporting `dirty:false`.

So the page's destructive verb is a two-step, labelled flow a keyboard and a script
can both complete — and the first probe's "nothing happened" was my scan, not the
page.
