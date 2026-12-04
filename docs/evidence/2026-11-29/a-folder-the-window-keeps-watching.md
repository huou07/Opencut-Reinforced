# A folder the window keeps watching

Date: 2026-11-29
Commit: `perf(app): a compositions list that keeps up with its folder` (this change)

## What was wrong

The Levels panel states whether each rendered composition is still current. That answer
changes when a *file beside the project* is written — the scene's source, or one of the
images it reads — by this app, by an editor, or by a script. The panel read the list
once when it opened and again only when somebody pressed Refresh.

So a person who edited an image in another program and came back was told their render
was current, and the only way to find out otherwise was to press a button that nothing
invited them to press. The state was right on the engine's side the whole time: only the
reading was stale.

## The two mechanisms, and why not the obvious one

**A filesystem watcher is not available on one code path.** A watcher on Linux is
inotify, whose coverage differs per mount and per platform, and the window has no
platform channel for it. The engine already answers the question with a fingerprint, so
the window polls that.

**The fingerprint is `stat`, not a read.** `CompositionLink::fingerprint` folds the
recorded digest, every path, and each file's length and modification time into one
number. An unchanged folder costs a few `stat` calls; the alternative — re-reading every
scene and every image every two seconds — reads the whole folder to learn nothing.

It is deliberately **not** the state. Two pictures of the same length written inside one
clock tick share a fingerprint, which is why the row's state still reads the bytes. The
fingerprint decides *when to ask* and never answers *what is true*, and the doc comments
on all three types say so.

## The refusals that carry the design

| Behaviour | Why it is the hard part | Lane |
|---|---|---|
| A folder that did not move is not read again | otherwise the panel re-reads every two seconds forever | `a folder that did not move is not read again` |
| A folder that moved is read again | the feature does not exist without this | `a folder that moved is read again` |
| **A ledger that stays unreadable keeps being asked** | `null` means *unknown*; compressing it to "unchanged" freezes the panel on its last answer for as long as the failure lasts — exactly when somebody needs to be told | `a ledger that stays unreadable keeps being asked` |
| The fingerprint is taken **after** the reload | the panel is itself a writer (a render writes the ledger), so a number taken before would make the next poll read again for a change this poll caused | `a reload that changes the folder is seen once, not forever` |
| Starting twice is one watch | a second `start` from the shortcut door must not double the rate | `a watch started twice is one watch` |
| A list read by hand is recorded | pressing Refresh must not leave the watch comparing against the list it replaced | `a list someone else read can be recorded without a read` |
| A missing ledger is the empty ledger; a damaged one is an error | every project starts without a ledger, and a number for a damaged one would be compared against the caller's last and silently agree | `the_fingerprint_moves_only_when_a_file_beside_the_project_does` |

## Proven red

| Sabotage | Lane that failed | Observed |
|---|---|---|
| Drop the recorded digest from the fold | `a_fingerprint_notices_every_change_a_watcher_must_see` | `re-recording a link against unchanged files is a change a watcher must see`, `left: 10978533611607521709` |
| Ignore the modification time | `the_fingerprint_moves_only_when_a_file_beside_the_project_does` | `assertion left != right failed: an edited image changes the fingerprint` |
| Treat `null` as unchanged in the watch (`fingerprint == _fingerprint`) | `a ledger that stays unreadable keeps being asked` | `Expected: <3> / Actual: <0>` |
| Record the fingerprint taken *before* the reload | `a reload that changes the folder is seen once, not forever` | `Expected: <1> / Actual: <3>` |

Every one of those mutants was reverted from a copy of the file, and each re-run of the
suite was green afterwards.

## What this does NOT claim

- **No filesystem watching.** The folder is polled every two seconds while the panel is
  open, and not at all while it is closed. A file written and reverted inside one
  interval is not seen, and does not need to be.
- **No new state semantics.** `stale`, `missing`, `detached` and `current` are unchanged;
  this slice changed only *when the list is read*, plus the fingerprint underneath it.
- **The fingerprint is not a correctness boundary.** It is a cost boundary. Anything that
  needs the true answer reads the state, which reads the bytes.
