# The receipt was promised and unreachable

*2026-11-22. The export dialog told a person a receipt would be written beside their
file, and no surface in the window could open one.*

## What happened

The export dialog has said this since the receipt note shipped:

> "A receipt named after the folder is written beside it, so you can tell later
>  which project and which settings produced these frames."

`or project receipt --sidecar OUTPUT.snapshot.json [--project P.orproj]` could read
that file back and answer the question the sentence invites — *has this project moved
on since I shipped it* — in clip ids rather than in "the output looks different". The
**window** could not. `ProjectHostHandle` had no method that read a receipt, so the one
person the sentence addresses had to leave the app and run a command they would have
to know exists. That is the same gap the credits work closed a few hours earlier: a
fact recorded, an obligation stated, and nothing in the interface that could answer.

## The three answers a receipt can give

The read is one bridge call, but the interesting part is that a comparison of two
snapshots has THREE outcomes and only two of them are about differences.

| Situation | `compared` | `belongs_to_this_project` | differences |
|---|---|---|---|
| the delivery this project wrote, nothing edited since | true | true | empty |
| the delivery this project wrote, and an edit since | true | true | one row per clip that moved |
| a receipt from **another** project | true | **false** | empty, and no list invented |
| the project was closed by the time the receipt was opened | **false** | true | empty |

The third row is the defect `or project receipt` already refuses on the command line:
`RenderSnapshot::differences` returns an **empty list** when the two snapshots name
different projects, so a boolean "did anything change" would have reported agreement
between two unrelated files. The fourth row is why `compared` exists separately from
"no differences": the host can be gone by the time a person opens a receipt from an
earlier session, and an empty list there would claim a check that never happened.

## What changed

- `crates/or_ipc/src/live_host.rs`: `pub fn render_snapshot(&self) -> Result<or_core::RenderSnapshot, LiveProjectHostError>`,
  read from the **session** rather than the file — the file is the last save, and an
  edit made a minute ago would otherwise compare as unchanged, which is the answer
  that ships the old picture again.
- `crates/or_core/src/render_snapshot.rs`: `pub fn snapshot_sidecar_path(destination: &Path) -> PathBuf`,
  because the export that WRITES a receipt and the window that READS one must spell
  the file name the same way. `crates/or_app_bridge/src/preview.rs::snapshot_sidecar_path`
  now delegates to it, so the rule has one home.
- `crates/or_app_bridge/src/api/project_media.rs`: `pub fn delivery_receipt(&self, destination: String) -> Option<DeliveryReceiptView>`,
  plus a free `fn describe_receipt(destination, sidecar, receipt, current: Option<&RenderSnapshot>) -> DeliveryReceiptView`
  so the three outcomes are assertable without a live host. The path is the delivered
  FILE or sequence FOLDER, not the sidecar: a person knows what they exported, and
  `episode.mp4.snapshot.json` is a name the app chose on their behalf.
- `crates/or_app_bridge/src/api/views.rs`: `DeliveryReceiptView { path, sidecar, readable, clips, digest, current_digest, belongs_to_this_project, differences, compared }`
  and `DeliveryDifferenceView { clip_id, kind, track, clip }`.
- Dart: `DeliveryReceipt` and `DeliveryDifference` in `apps/or_app/lib/project/project_gateway.dart`,
  where `DeliveryReceipt.summary` is the sentence both surfaces show (so two surfaces
  cannot disagree about what a receipt means), and
  `Future<DeliveryReceipt?> deliveryReceipt(session, destination)` on the gateway.
- The dialog that promises the receipt now offers it: `export-open-last-receipt`, shown
  only when there IS a remembered delivery to read, because a button that opens
  nothing is worse than no button. It opens `delivery-receipt`, a sheet with the
  summary, the sidecar path as selectable text, the clip count and digest, and one row
  per moved clip.

## Proven red

| Mutant | Result |
|---|---|
| the comparison ignores the project id (`belongs_to_this_project = true`) | `a_receipt_from_another_project_is_not_agreement` fails: "the ids disagree" |
| the dialog's receipt button is never drawn (`if (false)`) | `Expected: exactly one matching candidate / Actual: Found 0 widgets with key [<'export-open-last-receipt'>]` |
| the button is gated on the reusable sequence folder instead of the last delivery | `Found 0 widgets with key [<'export-open-last-receipt'>]` in "a project that only delivered a video can open its receipt" |

The first draft of the widget lane tapped the button without asserting it was there,
so under the mutant it failed with `Bad state: No element` from
`WidgetController.element` — a crash rather than a statement about the product. The
lane now asserts the button EXISTS before touching it, which is what turns a missing
affordance into the failure it is.


## One button that was gated on the wrong fact

The first version of `export-open-last-receipt` was shown only when
`reuseFor(selected) != null` — the reusable PNG **sequence** folder. The dialog's
receipt sentence, though, is drawn for every profile, so a project whose deliveries
were all MP4s read "a receipt named after the file is written beside it, so you can
tell later which project and which settings produced this" and had no way to open
one. The sentence and the affordance were about different things.

`DeliveryMemory` now keeps two maps, because it answers two questions that only
look alike:

| map | written by | means |
|---|---|---|
| `deliveries` | a PNG sequence delivery | a FOLDER a later export may copy unchanged frames from |
| `files` | any delivery | where that delivery's receipt sits — a folder or a file |

Recording an MP4 in `deliveries` would make the reuse pointer name a video, and the
previous increment exists precisely because that happened. Recording nothing for an
MP4 leaves the promised receipt unreachable. So `record` writes both and
`recordFile` writes only the second. The file version moved 1 → 2, and a version 1
record is read as "this folder was also the last delivery", which is true: before
this change only sequences were remembered at all, so upgrading loses nothing.

Proven red: gating the button on `reuseFor(selected)` again fails "a project that
only delivered a video can open its receipt" with
`Found 0 widgets with key [<'export-open-last-receipt'>]`.

A seam bug fell out of the same lane, and it is worth recording because it is the
kind a green suite hides: `InMemoryDeliveryMemoryStore` overrides `load()`, so
`lastKnown` never becomes non-null and a shell that read `_deliveryMemory.lastKnown`
saw nothing in every test while working in the real app. The shell now mirrors both
maps into its own state at load time, which is what the widget tree rebuilds from —
the store is the file, the fields are the frame.

## Measured

- `cargo test -p or_app_bridge --lib receipt` → `3 passed` (the three outcomes above).
- `cargo test -p or_app_bridge --test generated_bindings_header` → `2 passed`.
- `flutter analyze --no-pub` → `No issues found! (ran in 1.7s)`.
- `flutter test` in `apps/or_app` → **907 passed, EXIT=0** (901 before: four
  `delivery_memory_test.dart` lanes for the two maps and their version, and two
  widget lanes for the receipt button).
- `cargo test --workspace` on macOS → **1688 passed, 0 failed** across 66 result lines.
- `OR_SKIP_ANDROID=1 ./scripts/check-repo.sh` → PASS.

## A trap that bit twice today, now mechanised

`flutter_rust_bridge_codegen generate` rewrites `crates/or_app_bridge/src/frb_generated.rs`
from scratch and the generated file carries no exemption from
`clippy::undocumented_unsafe_blocks`, so all ~165 `unsafe` blocks in it are reported as
missing a SAFETY comment. The lane that asserts the exemption is
`crates/or_app_bridge/tests/generated_bindings_header.rs`, which only
`cargo test --workspace` runs — a per-crate run, which is what a work loop does, sees
nothing. Four commits on 2026-11-22 carried the file without it, and it happened again
twice while this increment was being written.

`docs/operations/local-macos.md` already documented the trap. Remembering is not a
mechanism, so `scripts/regenerate_bindings.sh` now runs the generator and then restores
the header, `--check` verifies it without regenerating, and `scripts/check-repo.sh` calls
`--check`, which makes the gate fail on the loss rather than a lane nobody runs.

## What this is not

- Not a check on the delivered BYTES. The snapshot digests the settings a render
  *resolves*; a decoder or hardware-encoder difference is invisible to it, and the
  comparison says "would render the same settings", never "is the same picture".
- Not a history. One receipt per delivery, at one path; nothing lists past deliveries,
  and a second export to the same folder overwrites the first receipt exactly as it
  overwrites the frames.
- Not read from a background tab. The receipt is compared against the project the
  **active session** holds, because a snapshot of a different project would compare as
  agreement (see above); opening a receipt for another project's delivery is answered
  as "written for a different project" rather than silently mis-compared.
- Not offered after a file export's snackbar. The snackbar has one action, which is
  Reveal; the receipt button lives in the dialog that promised the receipt.
