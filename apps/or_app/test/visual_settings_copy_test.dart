import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// A copy that silently drops a field is how a gesture becomes data loss.
///
/// `ProjectTimelineVisualSettings` carries 78 fields and the bridge writes the
/// ones a caller sets. Both the viewer transform gesture and the Reset button
/// used to rebuild this value by hand; each rebuild dropped whatever its author
/// did not enumerate, and dragging a clip therefore cleared its mask, its blend
/// mode, its chroma key and every extended grade while `flutter analyze` said
/// "No issues found!". The audio value was then found with the same defect in its
/// only caller: the volume slider rebuilt it from five fields and cleared the
/// clip's room, doubled voices and shift.
///
/// So the rule is checked wherever a value type offers a copy, not at the one
/// place a rebuild was found: a field added to one of these classes without a
/// parameter in its `copyWith` compiles, analyzes clean, and loses data.
void main() {
  final source = File(
    'lib/project/project_gateway.dart',
  ).readAsStringSync();

  /// Every class in the file that has a `copyWith`, with its body.
  Map<String, String> classesWithCopyWith() {
    final found = <String, String>{};
    final pattern = RegExp(r'^class (\w+) \{', multiLine: true);
    for (final match in pattern.allMatches(source)) {
      final start = match.start;
      final end = source.indexOf('\n}\n', start);
      if (end < 0) continue;
      final body = source.substring(start, end);
      if (body.contains(' copyWith(')) found[match.group(1)!] = body;
    }
    return found;
  }

  test('every copyWith carries every field of its class', () {
    // Not just the visual settings: the same shape of defect appeared in the
    // audio value's only caller on 2026-11-21, so the rule is checked wherever a
    // value type offers a copy rather than at the one place it was found.
    final classes = classesWithCopyWith();
    expect(classes, isNotEmpty);
    final missing = <String, Set<String>>{};
    for (final entry in classes.entries) {
      final body = entry.value;
      final fields = RegExp(
        r'^  final [\w<>?, ]+ (\w+);$',
        multiLine: true,
      ).allMatches(body).map((match) => match.group(1)!).toSet();
      if (fields.isEmpty) continue;
      final copyStart = body.indexOf(' copyWith(');
      final copy = body.substring(copyStart, body.indexOf('  );', copyStart));
      final assigned = RegExp(
        r'^    (\w+):',
        multiLine: true,
      ).allMatches(copy).map((match) => match.group(1)!).toSet();
      final dropped = fields.difference(assigned);
      if (dropped.isNotEmpty) missing[entry.key] = dropped;
    }
    expect(
      missing,
      isEmpty,
      reason:
          'these classes have fields their copyWith does not carry, so a copy '
          'silently resets them: $missing',
    );
  });

  test('every clear flag can actually clear its field', () {
    for (final body in classesWithCopyWith().values) {
      final copyStart = body.indexOf(' copyWith(');
      final copy = body.substring(copyStart, body.indexOf('  );', copyStart));
      final clears = RegExp(r'bool clear(\w+) = false')
          .allMatches(copy)
          .map((match) => match.group(1)!)
          .toSet();
      for (final cleared in clears) {
        final field = '${cleared[0].toLowerCase()}${cleared.substring(1)}';
        // A cleared field is either nullable or a value with a companion
        // `present` flag: an empty string and "no curve" are different states,
        // and the flag is what tells them apart on the wire.
        final nullable = RegExp('final [\\w<>?, ]+\\? $field;').hasMatch(body);
        final flagged = RegExp(
          'final bool ${field}Present;',
        ).hasMatch(body);
        expect(
          nullable || flagged,
          isTrue,
          reason:
              'clear$cleared has no nullable $field field and no '
              '${field}Present flag to clear',
        );
        // The body wraps long lines, so compare with the whitespace removed. The
        // ternary's "cleared" arm differs by type — `null` for an optional stage,
        // `false` and `''` for a curve that has its own `present` flag — so the
        // rule is that the flag reads, not which literal it yields.
        expect(
          RegExp('clear$cleared\\?').hasMatch(copy.replaceAll(RegExp(r'\s+'), '')),
          isTrue,
          reason: 'clear$cleared is declared but never read',
        );
      }
    }
  });
}
