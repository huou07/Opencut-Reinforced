# The page follows its host

`http://127.0.0.1:8737/`, 2026-12-14.

A page is a view of the project the window has open. When the window closes that
project, restarts, or (in future) attaches another, the event stream the page reads
simply stops: it does not report an error, so a page with a dead stream sat on a
stale project until someone refreshed it by hand. Restarting the window under an
open page was the measurement that showed it.

## What the page does now

`apps/or_app/lib/support/page_follow_web.dart` holds two small pieces: a heartbeat
that asks `/api/session` every five seconds and treats a failed answer as "the host
went away", and a poll that asks the same route every half second until it names a
project, then reloads the page. The shell starts the heartbeat on web only
(`AppShell.initState`), and both the `session_closing` event and the stream's
`onError` hand off to the same poll. On a window both arms are the stub in
`page_follow_stub.dart`, so the desktop behaviour is unchanged.

## Measured

- The heartbeat detected the restart: `or-heartbeat-failed: TypeError: Failed to
  fetch` appeared in the page's console about five seconds after the window process
  was killed (temporary instrumentation, since removed).
- The first bound was 40 seconds, and the window answers `/api/session` about 50
  seconds after the process starts (measured repeatedly on this host: the surface's
  session endpoint is ready ~46–60 s after launch). The page therefore gave up
  before the host could answer: `loads=1` after a 115-second wait.
- With the bound raised to two minutes, the same probe reported `loads=2` — one
  document load at open, one when the reloaded page attached — and the reloaded
  page was an editor again: `Timeline 5 tracks · 3 clips`, marking the same project
  it had before the restart.
