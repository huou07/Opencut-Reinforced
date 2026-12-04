# A memory that outlived its project

Date: 2026-11-28
Host: Debian, i5-13500T
App: `apps/or_app`

## The defect

Two rounds of hardening taught every request path to carry the search: the first page,
"Load more", and a refresh. Each reads `_mediaSearchQuery`, the filter the shell keeps
so it can repeat a request made on behalf of a field it does not own.

Nothing cleared it when the project changed. So:

1. search `clip` in project A,
2. open project B from Home,
3. project B's library is loaded filtered by `clip` — and the search field in the
   editor is **empty**, because the field belongs to a screen that was rebuilt.

The person sees a library with most of its files missing and nothing on screen saying
why. It is the worst shape this class of bug takes: not a wrong number, but an
absence with no cause.

## What shipped

In the setState that installs a new session (the project-switch path, beside
`_mediaPage = null`):

```dart
_mediaSearchQuery = null;
_mediaSearchDebounce?.cancel();
_mediaSearchDebounce = null;
```

The timer as well as the value: a debounce armed against the old project would have
fired after the switch and asked the NEW project for the OLD word, which is the same
defect arriving a moment late.

## The lane

`opening another project forgets the last search`: search `clip` in a 20-item project,
register a second project in the fake's saved map, open it through Home → Open
Project, and require the next request to carry no filter.

## The mutant

| mutant | result |
|---|---|
| leave the memory in place (the old behaviour) | `Expected: '' / Actual: 'clip'` — `a new project must not be searched with the old one's word` |

## What this does NOT establish

- The editor's own field is cleared by being rebuilt, not by this change; a future
  refactor that keeps the editor mounted across a project switch would leave the text
  visible while the filter was cleared, which is the opposite mismatch. No lane pins
  that.
- The fake gateway answers the first page synchronously; a real engine could deliver
  the old project's filtered page after the switch, and the generation guard is what
  rejects it. That path is not exercised here.
- The same "remembered on the field's behalf" shape exists nowhere else that was
  checked; nothing enumerated the shell's other memories to ask whether any of them
  also outlives its subject.
