#!/usr/bin/env python3
"""Regression checks for the Dart doc-comment guard.

The guard exists because three shapes of misplaced doc comment cost real time on this
tree and the analyzer is silent about all three: a block followed by a blank line and its
declaration, two blocks with one declaration, and two summaries concatenated with no
blank line. Each is fed here as a temporary file so the reader is checked without
touching the tree. Run directly or from scripts/check-repo.sh:

    python3 scripts/test_check_dart_doc_comments.py
"""
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check-dart-doc-comments.py")
spec = importlib.util.spec_from_file_location("check_dart_doc_comments", SCRIPT)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


def problems(source: str) -> list[str]:
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "sample.dart"
        path.write_text(source, encoding="utf-8")
        return [f"{number}: {description}" for number, description in
                list(guard.find(path)) + list(guard.merged(path))]


class Find(unittest.TestCase):
    def test_an_attached_comment_is_not_reported(self):
        self.assertEqual(problems("/// What it draws.\nvoid draw() {}\n"), [])

    def test_a_blank_line_between_comment_and_declaration_is_reported(self):
        found = problems("class A {}\n\n/// Written for something else.\n\nvoid draw() {}\n")
        self.assertEqual(len(found), 1)
        self.assertIn("a blank line and then a declaration", found[0])

    def test_two_blocks_and_one_declaration_is_reported(self):
        found = problems("class A {}\n\n/// Left behind.\n\n/// The real one.\nclass B {}\n")
        self.assertEqual(len(found), 1)
        self.assertIn("a second doc block and one declaration", found[0])

    def test_a_file_header_is_left_alone(self):
        source = (
            "import 'package:flutter/widgets.dart';\n"
            "\n"
            "/// Ruler and grid painting for the timeline.\n"
            "///\n"
            "/// These have no project state.\n"
            "\n"
            "String label(double seconds) => '';\n"
        )
        self.assertEqual(problems(source), [])

    def test_a_member_after_a_blank_line_is_reported(self):
        source = (
            "class A {\n"
            "  final int kept;\n"
            "\n"
            "  /// Belongs to the getter below.\n"
            "\n"
            "  int get value => kept;\n"
            "}\n"
        )
        found = problems(source)
        self.assertEqual(len(found), 1)
        self.assertIn("a blank line and then a declaration", found[0])


class Merged(unittest.TestCase):
    def test_two_summaries_with_no_blank_line_are_reported(self):
        source = (
            "class A {}\n"
            "\n"
            "/// The programme's loudness, as a delivery spec means it.\n"
            "/// The level a correction aims at.\n"
            "enum B { x }\n"
        )
        found = problems(source)
        self.assertEqual(len(found), 1)
        self.assertIn("a second summary with no blank line", found[0])

    def test_a_continuation_that_starts_lowercase_is_not_reported(self):
        source = (
            "class A {}\n"
            "\n"
            "/// A corner position in percent.\n"
            "/// `-40` means forty percent of a layer width, left of the layer.\n"
            "void pin() {}\n"
        )
        self.assertEqual(problems(source), [])

    def test_a_capitalised_line_after_a_period_is_reported_as_two_summaries(self):
        # The rule is deliberately strict: a paragraph that continues after a full
        # stop needs the `///` blank line, which is the tree's own style. Without it
        # a reader cannot tell a second summary from a continuation, and a guard that
        # guessed would either cry wolf or miss the merge it exists to catch.
        source = (
            "class A {}\n"
            "\n"
            "/// A corner position in percent.\n"
            "/// The bound is the core's `CornerPin::MAX_BASIS_POINTS`.\n"
            "void pin() {}\n"
        )
        found = problems(source)
        self.assertEqual(len(found), 1)
        self.assertIn("a second summary with no blank line", found[0])

    def test_a_properly_separated_second_paragraph_is_not_reported(self):
        source = (
            "class A {}\n"
            "\n"
            "/// What this reads.\n"
            "///\n"
            "/// Why it reads that way.\n"
            "void read() {}\n"
        )
        self.assertEqual(problems(source), [])


class Main(unittest.TestCase):
    def test_a_clean_file_exits_zero(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "clean.dart"
            path.write_text("/// What it draws.\nvoid draw() {}\n", encoding="utf-8")
            self.assertEqual(guard.main(["prog", str(path)]), 0)

    def test_a_misplaced_comment_exits_one(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "bad.dart"
            path.write_text("class A {}\n\n/// Orphan.\n\nvoid draw() {}\n", encoding="utf-8")
            self.assertEqual(guard.main(["prog", str(path)]), 1)

    def test_a_missing_path_exits_two(self):
        self.assertEqual(guard.main(["prog", "/nonexistent/folder"]), 2)


if __name__ == "__main__":
    unittest.main(verbosity=2)
