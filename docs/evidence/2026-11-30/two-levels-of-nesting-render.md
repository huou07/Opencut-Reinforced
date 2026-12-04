# Two levels of nesting render

Date: 2026-11-30
Host: Debian 13, pinned FFmpeg 8.1.3.

## What was asked

Row 85 (nested/compound sequences) had said for weeks that its remaining gap was "no drill-in
editor — the panel's 52 mutation callbacks all address the ROOT timeline". That was true when
written. By this date every one of those callbacks was routed by scope, so the row's stated gap was
stale: the question was no longer whether the panel could draw a sequence, but whether the whole
path — scope, engine, renderer, encoder — actually carried two levels of nesting to a file.

## The walk

Every step through the public verbs, on a fresh project in `/tmp/di`:

1. `project create`, then `timeline add-track --kind video`.
2. `timeline add-sequence --name "Shot A" --id 1111…`.
3. `timeline in-sequence --do timeline.track.add` — a text track INSIDE the shot, and a video track.
4. `timeline in-sequence --do timeline.clip.insert_content` — the title "In the shot".
5. `timeline add-sequence --name "Inner" --id 7777…`, then `timeline in-sequence --do
   timeline.clip.insert_content` with `{"type":"compound","sequence":"7777…"}` — a sequence inside
   the shot.
6. `timeline insert-compound` on the root video track, naming `1111…`.
7. `timeline set-frame-rate --rate 30/1`, `session serve`, `export start --profile png`.

Result: **600 PNG frames at 1920×1080**, and decoding frame 1 gives **893 pixels with non-zero
alpha** — the title, drawn two levels down, reaching the file.

## Two real findings

**A settings envelope spelled by hand is a second definition of the shape.** The first attempt at
step 4 answered `operation arguments are invalid`, which names no field. Reading a clip the CLI had
written itself showed why: `VisualSettings::default()` serialises `crop` as `right_basis_points:
10 000`, while the file on disk held `0`. My guess used the serialiser's spelling and the engine
wanted the stored one. The working approach is to copy a settings block the program itself wrote —
and the same lesson is already recorded twice in this repo (`ClipSettings` for a scoped insert, and
`TextFormatting::DEFAULT`).

**Three matrix rows had lost their closing pipe.** Rows 85, 175 and 225 ended without a `|`, so a
strict parser saw a four-cell row become three cells and silently dropped them. The tally was
unaffected (the class cell is the second field and parses either way) but any tool that counted
cells would have been wrong about the row. Restored, and a check now asserts every classification
row ends with a pipe.

## The lanes that carry this

The claims above are pinned by the lanes named in the row: the scoped verb's own five, the routing
lanes per control, `a_sequence_inside_a_sequence_is_drawn_two_levels_deep`, and the export lane that
compares a compound's frame with the sequence drawn alone byte for byte. This page records the
END-TO-END walk, which is the part no single lane owns.

## What is NOT claimed

A sequence holds no buses and no master, and the engine refuses a file that states one — that is
R16a1's other half and unchanged. Removing a sequence nobody draws still works; removing one a
compound clip draws is refused by name.
