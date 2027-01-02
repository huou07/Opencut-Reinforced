# Evidence — routing

Last reviewed: 2027-01-01

Scope: dated receipts, measurements, verification claims and investigation history.
Everything here is a record of what was observed at a revision, on a host, at a
time. It is not a work selector and not a contract — current requirements are in
[specs/](../specs/README.md), durable numbers are in
[reference/](../reference/README.md), and per-OS method is in
[platforms/](../platforms/README.md).

## How to read this index

**One page per month, each day below it, newest first.** Every receipt is listed
once, with the situation that makes it the right page to open; open the month page
for the day a question belongs to, not this file.

The older shape of this file was one **140 KB table of 273 rows covering only
November**. Two things were wrong with it beyond its size: a December receipt was
reachable from nowhere — 55 of them, the whole of the newest work — and every
reader paid for rows about days they were not working on. A tree that hides its
newest entries is worse than one that is merely long.

| Month | Days | What is in it |
|---|---|---|
| [2027-01](2027-01/README.md) | 1 | day 01 |
| [2026-12](2026-12/README.md) | 18 | day 24, 20, 19, 18, 17, 16, 15, 14, 13, 10, 09, 08, 06, 05, 04, 03, 02, 01 |
| [2026-11](2026-11/README.md) | 22 | day 30, 29, 28, 27, 26, 25 … |

The rule is in [operations/docs-maintenance.md](../operations/docs-maintenance.md);
the reporting vocabulary (CONFIRMED, UNVERIFIED, BLOCKED, DEFERRED, REJECTED) is in
[operations/verification.md](../operations/verification.md).

## Not receipts, but they live here

| Name and purpose | When to read | Filepath |
|---|---|---|
| Claims — the schema and rules for committed verification claim records | You are recording, auditing or superseding a hosted verification claim | `docs/evidence/claims/README.md` |
| Roadmap history — preserved run-by-run receipts moved out of the active roadmap | You need the history behind a roadmap item; read it as history, not current scope | `docs/evidence/PRODUCT_ROADMAP_HISTORY.md` |
