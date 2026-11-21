import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// A copy that silently drops a field is how a gesture becomes data loss.
///
/// `ProjectTimelineVisualSettings` carries 75 fields and the bridge writes the
/// ones a caller sets. Both the viewer transform gesture and the Reset button
/// used to rebuild this value by hand; each rebuild dropped whatever its author
/// did not enumerate, and dragging a clip therefore cleared its mask, its blend
/// mode, its chroma key and every extended grade while `flutter analyze` said
/// "No issues found!". `copyWith` is now the only way to derive a value from
/// another one, and this lane keeps `copyWith` complete: a field added to the
/// class without a parameter here would compile and analyze clean.
void main() {
  final source = File(
    'lib/project/project_gateway.dart',
  ).readAsStringSync();

  String classBody(String name) {
    final start = source.indexOf('class $name {');
    expect(start, greaterThan(0), reason: 'class $name is gone');
    final end = source.indexOf('\n}\n', start);
    expect(end, greaterThan(start), reason: 'class $name is not closed');
    return source.substring(start, end);
  }

  test('copyWith carries every field of the visual settings', () {
    final body = classBody('ProjectTimelineVisualSettings');
    final fields = RegExp(
      r'^  final [\w<>?, ]+ (\w+);$',
      multiLine: true,
    ).allMatches(body).map((match) => match.group(1)!).toSet();
    expect(fields, isNotEmpty);

    final copyStart = body.indexOf('ProjectTimelineVisualSettings copyWith({');
    expect(copyStart, greaterThan(0), reason: 'copyWith is gone');
    final copyEnd = body.indexOf('  );', copyStart);
    final copy = body.substring(copyStart, copyEnd);
    final assigned = RegExp(
      r'^    (\w+):',
      multiLine: true,
    ).allMatches(copy).map((match) => match.group(1)!).toSet();

    expect(
      fields.difference(assigned),
      isEmpty,
      reason:
          'these fields are in ProjectTimelineVisualSettings but not in its '
          'copyWith, so a copy silently resets them: '
          '${fields.difference(assigned)}',
    );
  });

  test('every clear flag can actually clear its field', () {
    final body = classBody('ProjectTimelineVisualSettings');
    final copyStart = body.indexOf('ProjectTimelineVisualSettings copyWith({');
    final copy = body.substring(copyStart, body.indexOf('  );', copyStart));
    final clears = RegExp(r'bool clear(\w+) = false')
        .allMatches(copy)
        .map((match) => match.group(1)!)
        .toSet();
    expect(clears, isNotEmpty);
    for (final cleared in clears) {
      final field = '${cleared[0].toLowerCase()}${cleared.substring(1)}';
      expect(
        RegExp('final [\\w<>?, ]+\\? $field;').hasMatch(body),
        isTrue,
        reason: 'clear$cleared has no nullable $field field to clear',
      );
      // The body wraps long lines, so compare with the whitespace removed.
      expect(
        copy.replaceAll(RegExp(r'\s+'), ''),
        contains('clear$cleared?null:'),
        reason: 'clear$cleared is declared but never read',
      );
    }
  });
}
