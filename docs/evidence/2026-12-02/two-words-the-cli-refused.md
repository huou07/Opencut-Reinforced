# Two words the CLI refused

**Date:** 2026-12-02
**Defects, both in `or export start`'s parser:**
1. `--profile mkv` and `--profile matroska` answered "unknown", although the export writes `.mkv`
   files and calls the format **Matroska** in its own refusals.
2. `--quality high` answered "`--quality` must be quality or speed" — a sentence that reads as a
   tautology, because the two legal values really are spelled `quality` and `speed`.

## Measured

    $ or export start --profile mkv ...
    INVALID_ARGUMENTS: --profile must be mp4, webm, ffv1, wav, or png

    $ or export start --profile webm --quality high ...
    INVALID_ARGUMENTS: --quality must be quality or speed

The first is the product refusing its own vocabulary. The bridge states the mapping in one place:

    ExportProfile::MatroskaFfv1PcmS16le => ("mkv", "Matroska"),

and the encoder-open refusal this session fixed says "Matroska could not be encoded here". So a person
who reads either sentence and types the word they were shown is told it is unknown.

The second is a sentence that cannot be read. `--quality must be quality or speed` parses as "the flag
must be the flag". A person who typed `high` — a plausible guess — learns nothing about what to type.

## Fixed

    "ffv1" | "matroska_ffv1_pcm_s16le" | "mkv" | "matroska" => MatroskaFfv1PcmS16le
    _ => "--profile must be mp4, webm, ffv1 (mkv), wav, or png"

    _ => "--quality must be `quality` or `speed`"

The backticks are the fix for the tautology: they mark the words as VALUES to type rather than as words
being defined. The refusal also lists `mkv`, so a person reading it can act on it.

Measured after: `--profile mkv`, `--profile matroska` and `--profile ffv1` all `STARTED`, and all three
files probe as `matroska,webm`. `--quality high` answers
`` --quality must be `quality` or `speed` ``.

## The lane

`a_container_is_spelled_the_way_the_product_spells_it` in
`crates/or_cli/src/commands.rs::export_profile_choice_tests` — a module that already existed, which is
why it was extended rather than a new one opened (the insertion lesson of this session). It requires all
four spellings to parse and the refusal to mention `mkv`.

**Proven red** by removing `mkv`/`matroska` from the arm:
`` `--profile mkv` must name the container the export writes ``.

## What this does NOT claim

- That the parser is now complete. It is still a HAND-WRITTEN list next to
  `ExportProfile::wire_name()`, which derives the same names from serde. The CLI could read the wire
  name instead of spelling the variants again — I did not do that, because the CLI also wants short
  aliases (`mkv`, `audio`, `sequence`) that are not wire names, and mixing the two would need a rule
  about precedence rather than one more arm.
- That every `--flag must be …` sentence in this file reads. I fixed the one that named its own flag;
  the others were not audited.
- That `high`/`medium`/`low` should be accepted. They are not this build's vocabulary, and inventing
  them would be a second naming for two values. The refusal now says what to type instead.
