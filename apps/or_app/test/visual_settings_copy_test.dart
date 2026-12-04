import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// A copy that silently drops a field is how a gesture becomes data loss.
///
/// `ProjectTimelineVisualSettings` carries 78 fields and the bridge writes the
/// ones a caller sets. Both the viewer transform gesture and the Reset button
/// used to rebuild this value by hand; each rebuild dropped whatever its author
/// did not enumerate, and dragging a clip therefore cleared its mask, its blend
/// mode, its chroma key and every extended grade while `flutter analyze` said
/// "No issues found!". The audio value was then found with the same defect in
/// its only caller: the volume slider rebuilt it from five fields and cleared
/// the clip's room, doubled voices and shift.
///
/// The same defect appeared a third time in a preference rather than an edit:
/// `EditorSettings` has nine fields, the editor screen rebuilt it from the four
/// booleans it drew with, and toggling a guide therefore erased the H.264
/// encoder the Performance panel had pinned, the graphics backend and the
/// recorded hardware fingerprint. `EditorSettings.copyWith` itself dropped the
/// encoder too, so the Performance panel's own backend choice cleared it.
///
/// So the rule is checked wherever a value type offers a copy, across `lib`
/// rather than in one model file: a field a class declares and its `copyWith`
/// does not state compiles, analyzes clean, and loses data.
void main() {
  /// Every class under `lib` that has a `copyWith`, with its body.
  ///
  /// Scanned rather than hand-listed so a new value type joins the rule without
  /// anyone remembering to add it.
  Map<String, String> classesWithCopyWith() {
    final found = <String, String>{};
    final declaration = RegExp(r'^class (\w+)[^{]*\{', multiLine: true);
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is! File || !entity.path.endsWith('.dart')) continue;
      final source = entity.readAsStringSync();
      for (final match in declaration.allMatches(source)) {
        final open = source.indexOf('{', match.end - 1);
        final end = closingBrace(source, open);
        if (end < 0) continue;
        final body = source.substring(open + 1, end);
        // A value type, not a widget: a widget's `copyWith` refills the
        // arguments it was built with, which is how Flutter itself writes them,
        // and dropping a callback there is not data loss.
        if (body.contains('Widget build(')) continue;
        if (!RegExp(r'\n  [\w<>?]+ copyWith\(').hasMatch(body)) continue;
        found[match.group(1)!] = body;
      }
    }
    return found;
  }

  test('every copyWith states every field of its class', () {
    final classes = classesWithCopyWith();
    expect(classes.length, greaterThan(20));
    final missing = <String, Set<String>>{};
    for (final entry in classes.entries) {
      final fields = RegExp(
        r'^  final [\w<>?, ]+ (\w+);$',
        multiLine: true,
      ).allMatches(entry.value).map((match) => match.group(1)!).toSet();
      if (fields.isEmpty) continue;
      final stated = statedNames(copyValue(entry.value));
      final dropped = fields.difference(stated);
      if (dropped.isNotEmpty) missing[entry.key] = dropped;
    }
    expect(
      missing,
      isEmpty,
      reason:
          'these classes have fields their copyWith does not state, so a copy '
          'silently resets them: $missing',
    );
  });

  test('every clear flag names a field it can actually clear', () {
    for (final entry in classesWithCopyWith().entries) {
      final body = entry.value;
      final copy = copyValue(body);
      final clears = RegExp(r'bool clear(\w+) = false')
          .allMatches(copy)
          .map((match) => match.group(1)!)
          .toSet();
      for (final cleared in clears) {
        final stem = '${cleared[0].toLowerCase()}${cleared.substring(1)}';
        // A cleared field is either nullable or a value with a companion
        // `present` flag: an empty string and "no curve" are different states,
        // and the flag is what tells them apart on the wire. The field may also
        // carry a suffix — `clearGroup` clears `groupId` — so the stem is a
        // prefix rather than the whole name.
        final candidates = RegExp(
          r'^  final ([\w<>?, ]+) (\w+);$',
          multiLine: true,
        ).allMatches(body).where((match) => match.group(2)!.startsWith(stem));
        expect(
          candidates.where(
            (match) =>
                match.group(1)!.endsWith('?') ||
                RegExp('final bool ${match.group(2)}Present;').hasMatch(body),
          ),
          isNotEmpty,
          reason:
              'clear$cleared in ${entry.key} names no nullable or '
              '<field>Present field that starts with `$stem`',
        );
        // The body wraps long lines, so compare with the whitespace removed. The
        // ternary's "cleared" arm differs by type — `null` for an optional stage,
        // `false` and `''` for a curve that has its own `present` flag — so the
        // rule is that the flag is read, not which literal it yields.
        expect(
          RegExp('clear$cleared\\?')
              .hasMatch(copy.replaceAll(RegExp(r'\s+'), '')),
          isTrue,
          reason: 'clear$cleared in ${entry.key} is declared but never read',
        );
      }
    }
  });
}

/// The index of the brace that closes the one at [open], or -1.
int closingBrace(String source, int open) {
  var depth = 0;
  for (var index = open; index < source.length; index++) {
    if (source[index] == '{') depth++;
    if (source[index] == '}' && --depth == 0) return index;
  }
  return -1;
}

/// What a class's `copyWith` accepts and builds, as text.
///
/// The parameter list is included on purpose: a parameter is not a field the
/// copy states, but `statedNames` only counts `name:` and `name,` forms, and
/// those appear in the parameter list too. Both spellings of the body — `=>` and
/// a block — are covered, and neither reaches into the methods that follow.
String copyValue(String body) {
  // Matched with its return type, because several of these classes mention
  // `copyWith(...)` inside a doc comment: the declaration is the one with a type
  // in front of it.
  final declaration = RegExp(r'\w+ copyWith\(').firstMatch(body);
  if (declaration == null) return '';
  var index = declaration.end - 1;
  var depth = 0;
  for (; index < body.length; index++) {
    if (body[index] == '(') depth++;
    if (body[index] == ')' && --depth == 0) break;
  }
  // The parameters are dropped: `String? encoder,` accepts a field, it does not
  // carry one, and counting it is what makes this check vacuous.
  final rest = body.substring(index + 1);
  final arrow = RegExp(r'^\s*=>').firstMatch(rest);
  if (arrow != null) {
    final value = rest.substring(arrow.end);
    return _statement(value);
  }
  final block = RegExp(r'^\s*\{').firstMatch(rest);
  if (block != null) {
    final end = closingBrace(rest, block.end - 1);
    return rest.substring(block.end, end < 0 ? rest.length : end);
  }
  return '';
}

/// One expression, stopping at the first statement boundary.
///
/// An arrow body is a single expression, so this keeps the constructor call and
/// drops whatever the next method states.
String _statement(String value) {
  var depth = 0;
  var quote = '';
  for (var index = 0; index < value.length; index++) {
    final character = value[index];
    if (quote.isNotEmpty) {
      if (character == quote && value[index - 1] != r'\') quote = '';
      continue;
    }
    if (character == "'" || character == '"') {
      quote = character;
      continue;
    }
    if (character == '(' || character == '[') depth++;
    if (character == ')' || character == ']') depth--;
    if (character == ';' && depth == 0) return value.substring(0, index);
  }
  return value;
}

/// The names a `copyWith` body states as assignments or shorthands.
Set<String> statedNames(String copy) =>
    RegExp(r'(\w+)\s*[:,]')
        .allMatches(copy)
        .map((match) => match.group(1)!)
        .toSet();
