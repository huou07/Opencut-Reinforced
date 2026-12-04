#!/usr/bin/env python3
"""Finds a test lane that lost its `#[test]` attribute.

Inserting a function by anchoring on the text before another function consumes the
attribute of the lane BELOW the insertion point: the body stays, the attribute is gone,
the function becomes dead code, and `cargo test` reports every remaining lane green
while one has silently stopped running. That happened eleven times in one session.

`cargo clippy --all-targets` catches it (`duplicated attribute`, then `function … is
never used`), but clippy is not what a person runs while iterating. This checks the
property directly and names the lane.

A LANE is a function whose body asserts something and returns nothing; a HELPER returns a
value or takes no assertion. That distinction is the whole reason a naive scan cannot
work: most functions in a test module are helpers.

Usage: python3 scripts/check-lane-attributes.py [paths…]   (default: crates)
Exit: 0 every lane carries its attribute, 1 one does not, 2 unreadable input.
"""
import re
import sys
from pathlib import Path

ATTRIBUTE = re.compile(r"^\s*#\[(test|rstest|test_case)")
SIGNATURE = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?fn\s+([a-z0-9_]+)\s*\(")
ASSERTS = re.compile(r"\b(assert|assert_eq|assert_ne|panic!|expect_err|unwrap_err)\b")


def functions(lines):
    """Yields (name, leading_lines, body_lines, line_number) for every `fn`."""
    index = 0
    while index < len(lines):
        match = SIGNATURE.match(lines[index])
        if not match:
            index += 1
            continue
        # The attribute block is the run of attribute/comment/blank lines above it.
        start = index
        while start > 0 and (
            lines[start - 1].strip().startswith("#[")
            or lines[start - 1].strip().startswith("///")
            or lines[start - 1].strip() == ""
        ):
            start -= 1
        depth = 0
        body = []
        cursor = index
        opened = False
        while cursor < len(lines):
            line = lines[cursor]
            depth += line.count("{") - line.count("}")
            if "{" in line:
                opened = True
            if cursor > index or opened:
                body.append(line)
            if opened and depth <= 0:
                break
            cursor += 1
        yield match.group(1), lines[start:index], body, index + 1
        index = cursor + 1


CALL = re.compile(r"\b([a-z0-9_]+)\s*\(")


def called_elsewhere(name, lines, definition_line):
    """True when another line of the file calls `name`.

    The definition line is skipped by number, so a recursive helper is still a helper and
    a lane whose name appears in a comment is still a lane.
    """
    for index, line in enumerate(lines, start=1):
        if index == definition_line:
            continue
        stripped = line.strip()
        if stripped.startswith("//") or stripped.startswith("///"):
            continue
        for match in CALL.finditer(line):
            if match.group(1) == name:
                return True
    # A function declared INSIDE an `impl` block is called through the type, so this
    # file never shows the call: a trait impl (`impl TranscriptionRequestHandler for …`)
    # or an inherent method. The first version tested every line for the word `impl`
    # and returned true for the WHOLE file, so the guard reported nothing, ever — a
    # checker that cannot fail is the same defect as a lane that cannot go red.
    return inside_impl(lines, definition_line)


def inside_impl(lines, definition_line):
    """True when the function at `definition_line` sits inside an `impl` block.

    Tracked by DEPTH, not by "did an impl appear earlier": the first version answered
    true for every function in any file that contained one `impl` anywhere above it,
    which is most files — a checker that cannot fail is the same defect as a lane that
    cannot go red.
    """
    depth = 0
    impl_depths = []
    for index, line in enumerate(lines[: definition_line - 1], start=1):
        stripped = line.strip()
        opens_impl = stripped.startswith("impl ") or stripped.startswith("impl<")
        if opens_impl:
            impl_depths.append(depth + line.count("{"))
        depth += line.count("{") - line.count("}")
        # Whatever opened at a depth we have now fallen below is closed.
        impl_depths = [opened for opened in impl_depths if opened <= depth]
    return bool(impl_depths)


def main(argv):
    roots = [Path(argument) for argument in argv[1:]] or [Path("crates")]
    offenders = []
    scanned = 0
    for root in roots:
        files = [root] if root.is_file() else sorted(root.rglob("*.rs"))
        for path in files:
            try:
                text = path.read_text(encoding="utf-8")
            except OSError as error:
                print(f"{path}: {error}", file=sys.stderr)
                return 2
            if "#[cfg(test)]" not in text and not path.name.startswith("test") and "/tests/" not in str(path):
                continue
            scanned += 1
            lines = text.split("\n")
            for name, leading, body, number in functions(lines):
                joined = "\n".join(body)
                if not ASSERTS.search(joined):
                    continue
                # A helper that returns a value asserts nothing about the product.
                signature = lines[number - 1]
                if re.search(r"->\s*[^\{]+\{", signature):
                    continue
                if any(ATTRIBUTE.match(line) for line in leading):
                    continue
                # A HELPER that asserts is still a helper: the difference is that
                # something else in the file calls it. A lane is called by the harness
                # and by nothing here. Without this clause the guard reported four
                # ordinary helpers — `timeline_command`, `client_application_error`,
                # `drain_video`, `close` — and a checker that cries wolf is one nobody
                # reads.
                if called_elsewhere(name, lines, number):
                    continue
                offenders.append(f"{path}:{number}: {name} asserts but has no #[test]")
    if offenders:
        print("these functions assert but have no #[test], so they are not run:", file=sys.stderr)
        for offender in offenders:
            print(f"  {offender}", file=sys.stderr)
        return 1
    print(f"every asserting lane in {scanned} file(s) carries its test attribute")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
