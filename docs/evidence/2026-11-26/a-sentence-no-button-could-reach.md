# A sentence no button could reach

Date: 2026-11-26
Host: Debian 13, `apps/or_app` at `57eb9b19` + this increment.

## The defect

The previous increment added a sentence for a save whose destination stayed
locked, in the app's one error mapper:

```dart
'DESTINATION_BUSY' =>
  'The project file stayed locked by another program for long enough that '
      'this save gave up. Close the other program, then save again.',
```

`projectErrorMessage` is called from **one** place: `_showProjectError`, which
the close path, the import path and the open path use. The save path does not go
through it. `_runProjectActionAtSnapshot` special-cases a handful of codes inline
(`REVISION_CONFLICT`, `PROBE_BACKEND_UNAVAILABLE`, `SOURCE_NOT_FOUND`,
`MEDIA_NOT_FOUND`, `PROJECT_FILE_CHANGED`, `NOTHING_TO_UNDO`, `NOTHING_TO_REDO`)
and passes **everything else** through as the gateway's raw text:

```dart
} else {
  _reportProjectActionFailure(
    result.message.isEmpty ? 'The project action failed.' : result.message,
    onFailure,
  );
}
```

So a save that spent its eight seconds and gave up showed the engine's own line
and not the sentence written for it. The unit test for the mapper passed the
whole time, because the mapper was correct — it was simply never asked.

## How it was found

By asking where a sentence would actually appear while wiring the previous
increment. The check is mechanical: for each code the app has wording for, find
the call sites of the function holding that wording. Four of the five codes had a
call site on the path that produces them; `DESTINATION_BUSY` had none.

## The fix

The fallback branch now builds a `ProjectGatewayException` from the result and
asks the mapper. It is the same function the other surfaces call, so a code
cannot have wording on one surface and none on another by construction rather
than by inspection.

## The lane

`a save whose destination stayed locked says so` mounts the shell, renames the
project so the save button is enabled, saves with the fake returning
`DESTINATION_BUSY`, and asserts the words "locked by another program" and "save
again" appear. Reverting the one-line change turns it red:

```
Expected: exactly one matching candidate
  Actual: _TextContainingWidgetFinder:<Found 0 widgets with text containing locked by another>
```

## The audit the first fix promised, and what it found

The first version of this page said auditing the seven inline branches was "a
separate question and not answered here". Answered now, by tabulating every
sentence the shell produces against every sentence the mapper produces for the
same code:

```
codes in both: {'PROJECT_FILE_CHANGED'}

PROJECT_FILE_CHANGED
  mapper: The project file changed outside OR. The save was blocked.
  inline: The project file changed outside OR. The save was blocked to protect those changes.
```

One overlap, two wordings. The mapper's is the shorter one, so the sentence a
person read depended on which button produced the failure. The full wording moved
into the mapper (it carries the reason, which is the useful half), the inline copy
is gone, and the close path — the only caller that needs a fact the mapper does
not have, that the project stays open — now composes it:

```dart
'${projectErrorMessage(ProjectGatewayException(result.errorCode, result.message))} '
'The project remains open.'
```

`one code has one sentence, whoever asks` pins the fuller wording and asserts the
shorter one is absent, so a future edit that reintroduces the copy fails.

## What this does NOT establish

- It does not prove every code reaches the mapper. The inline branches are still
  there and still take precedence; this closes the FALLBACK, which is where the
  omission was. Auditing whether any of the seven inline codes has wording that
  differs from the mapper's is a separate question and not answered here.
- It is one surface. The export dialog, the job centre and the viewer build their
  own sentences from `ProjectExportJob`, and those were not examined.
