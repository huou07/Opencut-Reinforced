import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every field the inspector reads must be a field it registered.
///
/// The panel keeps a `Map<String, TextEditingController>` of ~45 controls and
/// reaches into it with `_fields['name']!`. Dart cannot check that key against a
/// list, so a control added to the widget tree without a matching key in
/// `_visualFieldKeys` compiles, analyzes clean, and then **throws a null-check
/// error on every build of the panel**. That happened: adding a shadow/highlight
/// pair to the effects block without registering the keys crashed 28 widget
/// tests with `Null check operator used on a null value`, and `flutter analyze`
/// said "No issues found!".
///
/// This lane reads the source and holds the two sets together, which is the only
/// check available while the keys are strings.
void main() {
  final source = File('lib/screens/editor_inspector_panel.dart')
      .readAsStringSync();

  /// The keys listed in one `const _...FieldKeys = [ ... ];` block.
  Set<String> declared(String name) {
    final start = source.indexOf('const $name = [');
    expect(start, greaterThan(0), reason: 'const $name is gone');
    final end = source.indexOf('];', start);
    expect(end, greaterThan(start), reason: 'const $name is not closed');
    return RegExp(r"'([a-z0-9_]+)'")
        .allMatches(source.substring(start, end))
        .map((m) => m.group(1)!)
        .toSet();
  }

  test('a field the panel reads was declared in one of its key lists', () {
    final keys = {
      ...declared('_visualFieldKeys'),
      ...declared('_visualTimeFieldKeys'),
      ...declared('_curveFieldKeys'),
    };
    final read = RegExp(r"_fields\['([a-z0-9_]+)'\]")
        .allMatches(source)
        .map((m) => m.group(1)!)
        .toSet();
    final missing = read.difference(keys);
    expect(
      missing,
      isEmpty,
      reason:
          'these keys are read through `_fields[...]!` but are not in any key '
          'list, so the panel throws a null-check error on build: $missing',
    );
  });

  test('every documented range names a field the panel actually declares', () {
    // The numeric ranges map is what validation reads; a key there with no
    // controller means a control whose text is never created, and a key in the
    // widget tree with no range means a value nobody validates.
    final keys = {
      ...declared('_visualFieldKeys'),
      ...declared('_visualTimeFieldKeys'),
      ...declared('_curveFieldKeys'),
    };
    final ranged = RegExp(
      r"^\s*'([a-z0-9_]+)' => \(",
      multiLine: true,
    ).allMatches(source).map((m) => m.group(1)!).toSet();
    final orphaned = ranged.difference(keys);
    expect(orphaned, isEmpty, reason: 'ranges with no field: $orphaned');
  });
}
