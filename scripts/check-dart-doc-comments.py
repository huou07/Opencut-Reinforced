#!/usr/bin/env python3
"""Finds a Dart doc comment that is not attached to the declaration it describes.

Dart attaches a `///` block to the NEXT declaration, and only when they are adjacent. Two
shapes lose that attachment and neither the analyzer nor the formatter says a word:

  * a `///` block, a blank line, and then the declaration — the comment is dropped;
  * a `///` block, a blank line, then ANOTHER `///` block and one declaration — the first
    block is dropped and the second attaches, so a function keeps a stranger's docs;
  * two `///` blocks concatenated with no blank line — both attach, so a function reads as
    if it were documented by two unrelated paragraphs. That is the shape a MERGE produces
    when an insertion loses its separating line, and it is the only one of the three that
    changes what a person reads rather than what `dart doc` sees.

The concatenation check looks only at a block with NO `///` blank line, because a blank
line is this tree's paragraph separator and hard-wrapped prose puts a capitalised line
after a full stop all the time. That leaves one shape it cannot see: a block that already
HAD a paragraph break, with a stray paragraph merged in above it. Two of those were found
by reading (`_editSequenceMarker` in `apps/or_app/lib/shell/app_shell.dart` carried the
title door's paragraph, and `_toggleCompositionWatch` carried the same sentence twice), so
this script narrows the search; it does not close it.

Both happened on this tree: `_setProjectSequenceOutput` carried the docs of
`_createProjectSequence` and `_renameProjectSequence` while neither had any, and
`_activateTab` lost its two paragraphs to `_subscribeTo`. Inserting a function by
anchoring on the text before another one is what produces the second shape, which makes
this the Dart twin of `scripts/check-lane-attributes.py`.

A `///` block at the top of a file, before any declaration and before the `import`s, is the
file header this tree uses (`apps/or_app/lib/screens/editor_timeline_painters.dart` opens
with one); it is left alone. `import`/`export`/`part` lines are preamble, not the boundary
that decides whether a block is a header.

Usage: python3 scripts/check-dart-doc-comments.py [paths…]   (default: apps/or_app/lib)
Exit: 0 every doc comment is attached, 1 one is not, 2 unreadable input.
"""
import sys
from pathlib import Path

DECLARATION_STARTS = (
    "class ",
    "abstract ",
    "sealed ",
    "final class ",
    "base ",
    "interface ",
    "mixin ",
    "extension ",
    "enum ",
    "typedef ",
    "get ",
    "set ",
    "operator ",
)


def is_doc(line):
    return line.lstrip().startswith("///")


PREAMBLE = ("import ", "export ", "part ", "library ")


def is_declaration(line):
    stripped = line.strip()
    if not stripped:
        return False
    if stripped.startswith(PREAMBLE):
        return False
    if stripped.startswith(DECLARATION_STARTS):
        return True
    if stripped.startswith("@"):
        return True
    # A member without a return type (`_foo() {`, `Foo({`), or one with any type
    # (`Future<void> _foo(`, `static final String _bar =`), is still a declaration.
    return "(" in stripped or stripped.endswith("=") or stripped.endswith(";") or stripped.endswith("{")


SENTENCE_END = (".", ":", "—")


def merged(path):
    """Yields (line_number, description) for a doc block that holds two summaries."""
    lines = path.read_text(encoding="utf-8").splitlines()
    index = 0
    while index < len(lines):
        if not is_doc(lines[index]):
            index += 1
            continue
        start = index
        block = []
        while index < len(lines) and is_doc(lines[index]):
            block.append(lines[index].lstrip()[3:].strip())
            index += 1
        if any(text == "" for text in block):
            continue
        for offset in range(1, len(block)):
            previous, current = block[offset - 1], block[offset]
            if previous.endswith(".") and current[:1].isupper():
                yield start + offset + 1, f"a second summary with no blank line: {current[:60]}"
                break


def find(path):
    """Yields (line_number, description) for every doc comment that lost its attachment."""
    lines = path.read_text(encoding="utf-8").splitlines()
    seen_declaration = False
    index = 0
    while index < len(lines):
        line = lines[index]
        if not is_doc(line):
            if is_declaration(line):
                seen_declaration = True
            index += 1
            continue
        start = index
        while index < len(lines) and is_doc(lines[index]):
            index += 1
        following = index
        while following < len(lines) and not lines[following].strip():
            following += 1
        detached = following > index and following < len(lines)
        # A block before the file's first declaration is a library doc comment, which
        # `dart doc` reads even when a blank line follows it.
        if detached and seen_declaration:
            what = lines[following].strip()
            if is_doc(lines[following]):
                yield start + 1, f"a second doc block and one declaration: {what[:60]}"
            elif is_declaration(lines[following]):
                yield start + 1, f"a blank line and then a declaration: {what[:60]}"
        if following < len(lines) and is_declaration(lines[following]):
            seen_declaration = True
        index = following if following > index else index


def main(argv):
    targets = argv[1:] or ["apps/or_app/lib"]
    files = []
    for target in targets:
        path = Path(target)
        if path.is_dir():
            files.extend(sorted(path.rglob("*.dart")))
        elif path.is_file():
            files.append(path)
        else:
            print(f"no such path: {target}", file=sys.stderr)
            return 2
    offenders = []
    for path in files:
        for number, description in list(find(path)) + list(merged(path)):
            offenders.append(f"{path}:{number}: {description}")
    if offenders:
        print("these doc comments are not attached to the declaration they describe:", file=sys.stderr)
        for offender in offenders:
            print(f"  {offender}", file=sys.stderr)
        return 1
    print(f"every doc comment in {len(files)} Dart file(s) is attached to its declaration")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
