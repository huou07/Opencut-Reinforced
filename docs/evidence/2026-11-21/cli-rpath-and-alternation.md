# Two things the CLI lost when it started linking the app's runtimes

Both were found by the same action: running the advertised verbs WITHOUT
`DYLD_LIBRARY_PATH` set, which is how a person runs a program.

## 1. The binary could not start

```
$ ./target/debug/or tools list
dyld[7040]: Library not loaded: @rpath/libavutil.60.dylib
  Referenced from: …/target/debug/or
  Reason: no LC_RPATH's found
```

`or` used to link no media library. After `2471b8ed` it links `or_media` through the
bridge (the headless host attaches the app's export runtime), and the binary inherits the
`@rpath/libavutil.60.dylib` dependency the app has — with no `LC_RPATH`, because only the
macOS app bundle's packager adds one.

Requiring `DYLD_LIBRARY_PATH` on every invocation is not a fix: the environment becomes
part of the program, and a shell that never exported it gets a binary that looks broken.
The Linux host already solved this (`[build] rustflags = ["-C", "link-arg=-Wl,-rpath,$ORIGIN"]`);
macOS had no equivalent because nothing needed one.

NEW `crates/or_cli/build.rs` prints `cargo:rustc-link-arg=-Wl,-rpath,<FFMPEG_DIR>/lib` on
macOS when `FFMPEG_DIR` names an existing prefix, and does nothing otherwise. Verified:

```
$ otool -l target/debug/or | grep -A2 LC_RPATH
  cmd LC_RPATH
  path /Users/meomeo/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib
$ env -u DYLD_LIBRARY_PATH ./target/debug/or tools list   → {"tools": […"FFmpeg answered."…]}
```

`cargo:rerun-if-env-changed=FFMPEG_DIR` keeps it honest when the prefix moves. The
packaging script's `install_name_tool` pass rewrites the rpath exactly as it does for the
app, so a bundle does not keep a path from this machine.

## 2. A verb advertised with `|` could not answer for help

```
$ or timeline insert-caption --help
no help for `or timeline insert-caption`
```

The usage block writes `or timeline insert-text|insert-caption …`, and the matcher looked
for `or ` + the joined path as a SUBSTRING of a line. Neither spelling appears literally.
The same was true of the group form the block uses for verbs with actions:
`or motion asset <list|validate|…>` and `or effects presets <list|save|delete>`.

This is the third time in this mission that an identifier the program PRINTS cannot be
used back at it — the first was a workspace group path, the second a set of required
flags. The matcher now walks the path word by word and treats a word as a set of
spellings: `insert-text|insert-caption` matches either, and `<list|…>` drops its angle
brackets and its `>`.

Lane `a_verb_advertised_with_an_alternation_answers_to_both_spellings` asks for help on
BOTH spellings and requires each to describe the line, and that neither prints the whole
block. **Proven red** by restoring the substring comparison: `insert-text was refused: no
help for or timeline insert-text`.

## What this is not

- No change to the usage block's wording. Six alternating lines exist and all six now
  answer; a seventh would too, because the rule is about the shape rather than a list.
- The rpath is added for the CLI only. The library crates keep whatever the app's
  packaging gives them, so a `cargo test` run still needs `DYLD_LIBRARY_PATH` — that is a
  test-harness environment, not a program a person runs.
