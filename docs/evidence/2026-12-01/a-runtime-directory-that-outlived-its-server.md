# A runtime directory that outlived its server

**Date:** 2026-12-01
**Defect:** a server killed with `SIGTERM` left its runtime directory and descriptor behind for
good.

## What happened

`LocalIpcServer` creates `<tmp>/or-ipc-<uuid>/` holding the socket `s`, and
`EndpointResources::drop` removes it — the descriptor, the socket and the directory. That
covers a clean `session shutdown` and covers a panic. It does not cover a signal: `SIGTERM`,
`SIGKILL` and a host that powered off all skip `Drop`, so the directory outlives the process
that owned it.

Measured on this host, before the fix:

    or session serve --file p.orproj --descriptor d.json &
    kill -TERM $!
    -> /tmp/or-ipc-df1bfc89-b261-4d83-9f9e-e88c233c272c/  still there
    -> d.json still names it
    or timeline tracks --attach d.json
    -> ENDPOINT_UNAVAILABLE: local IPC endpoint is unavailable

That last line is the part a person feels. The descriptor is a file they still have, the
sentence says the endpoint is unavailable, and nothing says the app it names is GONE rather
than busy, misconfigured or the wrong version.

## The fix, and why a sweep

A process cannot reliably run code at its own death — `SIGKILL` exists precisely to make that
impossible. So the cleanup happens where a live process still is: **a server sweeps at START**.

`fn sweep_dead_runtime_directories()` walks the temp directory, considers only entries named
`or-ipc-<uuid>`, and removes one whose socket cannot be CONNECTED to. Connecting does not
disturb a live server, because the connection is dropped without writing a frame. On Windows
the endpoint is a named pipe rather than a file in that directory, so a directory there is
judged by age instead.

Bounded on purpose: a non-directory is skipped, an unparseable id is skipped, and a failure to
remove one entry is ignored — a sweep that could itself abort a start would be worse than the
litter it collects.

Verified by hand: after `kill -TERM`, the stale directory is present; a new `session serve`
leaves ONE directory, and it is the new one (`old still there? NO`).

## The lane, and the first version of it

`a_runtime_directory_whose_server_is_gone_is_collected_at_the_next_start` builds a directory
shaped like a dead server's, starts a REAL `LocalIpcServer`, and requires the directory to be
gone — then builds a LIVE directory with a listening socket and requires it to survive.

The first version called `sweep_dead_runtime_directories()` directly, and **stayed green when
the server stopped calling it**. That is the same trap this session has hit twice before: a
lane that calls the code under test proves the code works, not that the PRODUCT reaches it. It
now starts a server, and against a server that does not sweep it fails:

    a directory whose server is gone is removed when a server starts

## What this does NOT claim

- The descriptor file beside a dead server's directory is NOT removed by the sweep; only the
  directory it points into is. A stale `--attach` therefore still answers
  `ENDPOINT_UNAVAILABLE` — now, however, because the thing it names is genuinely gone, and the
  next server start has already cleared the directory.
- `SIGKILL` mid-render leaves a partial delivery, which is the export path's own concern and
  was not touched here.
