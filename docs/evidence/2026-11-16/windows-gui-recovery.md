# The Windows desktop runs again, and the journeys it had never run

Last reviewed: 2026-11-16

## What had been blocked, and why it mattered

For a day the Windows host accepted `schtasks /run` and then started nothing:
every task — an interactive one, one under `/ru hp`, one under `/ru SYSTEM`
running `cmd /c echo` — sat in `Queued` with `Last result: 0` and produced no log,
while `Get-Service Schedule` reported `Running` and `Restart-Service` was denied
from SSH. Running the harness directly over SSH is not a substitute: it lands in
session 0 and dies with `No Impeller context is available`, which is a different
machine from the one a person uses.

So six journeys shipped in the previous rounds were verified on macOS and Debian
only, and every evidence page said so instead of claiming a pass. That is the
right thing to write, but it is not the right place to stop.

## What changed

The service came back on its own. `(Get-ScheduledTask -TaskName OrTests4)` had
reported *"No MSFT_ScheduledTask objects found"* — the tasks had been lost along
with whatever wedged the service — and after recreation the state went to `Ready`
and then ran. Nothing was changed on the host by this work; the block was
environmental and is recorded as such rather than as something fixed.

## The journeys, run one at a time in a real interactive session

`C:\Users\hp\win_ui_many.ps1` takes a comma-separated scenario list and runs each
with `scripts/or_ui.py --target windows`, logging every step. Six scenarios:

| journey | what it proves | result |
|---|---|---|
| `lut-look.json` | a `.cube` imported into the project's own folder is applied from the inspector and survives a save | **PASS** |
| `colour-wheels.json` | a pointer drag on a wheel pad reaches the project as basis points | **PASS** |
| `track-mixer.json` | the fader and pan dialog write `gain_millidecibels`/`pan_basis_points` to the file | **PASS** |
| `chroma-key.json` | the key colour, similarity and spill reach the saved project | **PASS** |
| `blend-mode.json` | the blend chip applies and the saved project holds the named mode | **PASS** |
| `mask-shape.json` | the ellipse mask and its geometry survive a save | **PASS** |

`scopes-panel.json` had already reported **PASS** with all twenty steps in the
same session, and `curve-editor.json` passed on all three hosts in the round
before this one.

Step timings from the log are honest about the platform: a tap costs **1.6–1.8 s**
on this host against tens of milliseconds on macOS, because the harness serialises
through the desktop session. The journeys exercise behaviour, not speed, and the
performance rows in `docs/reference/quality.md` are measured on their own lane.

## What this changes in the record

The six pages that carried "Windows UNVERIFIED" now carry the pass. Nothing about
the code changed to make them pass — the platform was the missing piece, which is
exactly why the claim had to wait for it.
