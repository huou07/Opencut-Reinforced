import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// User-facing copy never states an internal identifier.
///
/// `docs/design/ux-invariants.md` says it in one line: "User-facing copy never
/// states an internal identifier (clip id, media id, job id, artifact key,
/// checkpoint path); it names the consequence instead." The rule has been
/// applied one surface at a time — the Advanced clip actions dialog in
/// 2026-10-29, then the sequence contents panel, then the media library, then
/// the delivery receipt — and each time something else still said
/// `Clip ID: 0f20de2b-…`. A rule only a reader can enforce is a rule that keeps
/// coming back, so this lane reads the shipped sources and names any sentence
/// that interpolates one.
///
/// It looks at the literals a person can READ — the argument of `Text(`, a
/// tooltip or hint message, a label — and never at a `ValueKey`, which exists so
/// that a lane can name a control rather than a person.
void main() {
  final sources =
      Directory('lib')
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.endsWith('.dart'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));

  /// Files whose strings an assistant or the engine reads, not a person: the plan
  /// format's own field names, the brief that tells an assistant which ids it may
  /// use, and the prompt appendix naming the selected clip. An id there IS the
  /// contract — an assistant that cannot see one cannot act on it.
  const assistantFacing = {
    'lib/library/agent_edit_plan.dart',
    'lib/assistant/assistant_models.dart',
  };

  /// Copy that names an identifier deliberately, with the reason. Keeping the
  /// list asserted in both directions means a sentence that stops being copy has
  /// to leave the list too.
  const allowed = <String>{
    // The plan format a person edits by hand has a `mediaId` field, so the
    // refusal has to name the field they can see in the box.
    'lib/shell/app_shell.dart: Use the mediaId from the brief',
    // The style planner keys its shots by media id and carries no name, so an
    // unmapped shot is named by its place in the cut.
    'lib/screens/edit_style_plan_dialog.dart: Shot ',
  };

  final sink = RegExp(
    r'(Text\(|message:\s*|label:\s*|hint:\s*|helperText:\s*|errorText:\s*'
    r'|_showUnavailable\(|_showNotice\(|_showError\(|title:\s*)',
  );
  final identifier = RegExp(
    r'\$[A-Za-z_][A-Za-z0-9_]*[?!]?\.[A-Za-z]*'
    r'(clipId|mediaId|trackId|jobId|assetId|sceneId|artifactId|checkpoint)\b'
    r'|\b(Clip|Media|Track|Job|Asset|Scene|Sequence|Artifact)\s+ID\b',
  );

  var scanned = 0;
  final offenders = <String>[];
  for (final file in sources) {
    final path = file.path.replaceAll(r'\', '/');
    if (assistantFacing.contains(path)) continue;
    final source = file.readAsStringSync();
    for (final match in sink.allMatches(source)) {
      final text = _literalAt(source, match.end);
      if (text == null) continue;
      scanned++;
      if (!identifier.hasMatch(text)) continue;
      final line = '\n'.allMatches(source.substring(0, match.end)).length + 1;
      offenders.add('$path:$line ${text.trim()}');
    }
  }

  test('the sources were found', () {
    expect(sources.length, greaterThan(80));
  });

  test('the scan actually reads copy, not only keys', () {
    // A floor so a broken scanner cannot pass by seeing nothing: the app had well
    // over a thousand readable literals when this lane was written.
    expect(
      scanned,
      greaterThan(800),
      reason:
          'the scan stopped seeing copy, so its silence would prove nothing',
    );
  });

  test('no sentence names an identifier a person cannot act on', () {
    final unexplained = [
      for (final offender in offenders)
        if (!allowed.any((entry) => offender.contains(entry))) offender,
    ];
    expect(
      unexplained,
      isEmpty,
      reason:
          'Name the consequence instead of the id '
          '(docs/design/ux-invariants.md):\n${unexplained.join('\n')}',
    );
  });

  test('every allowance still describes a sentence that exists', () {
    final present = <String>{};
    for (final entry in allowed) {
      final split = entry.indexOf(': ');
      final path = entry.substring(0, split);
      final text = entry.substring(split + 2);
      final file = File(path);
      if (!file.existsSync()) continue;
      if (file.readAsStringSync().contains(text)) present.add(entry);
    }
    expect(
      present,
      allowed,
      reason:
          'an allowance that no longer describes a sentence must be deleted, or '
          'the next reader trusts a rule nothing is applying',
    );
  });
}

/// The string literal that starts at or after [start], skipping whitespace and
/// the `const` keyword. `null` when the argument is not a plain literal, which is
/// how a `Text(variable)` is skipped: the variable is checked where it is built.
String? _literalAt(String source, int start) {
  var index = start;
  while (index < source.length) {
    final character = source[index];
    if (character == ' ' || character == '\n' || character == '\t') {
      index++;
      continue;
    }
    if (source.startsWith('const ', index)) {
      index += 6;
      continue;
    }
    break;
  }
  if (index >= source.length) return null;
  final quote = source[index];
  if (quote != "'" && quote != '"') return null;
  final buffer = StringBuffer();
  index++;
  while (index < source.length) {
    final character = source[index];
    if (character == r'\') {
      buffer.write(source.substring(index, index + 2));
      index += 2;
      continue;
    }
    if (character == quote) return buffer.toString();
    if (character == '\n') return null;
    buffer.write(character);
    index++;
  }
  return null;
}
