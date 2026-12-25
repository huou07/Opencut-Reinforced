import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every refusal the gateway raises has to reach a person as a sentence.
///
/// Two files hold the sentences (`project_error_message.dart` for command codes,
/// `export_flow.dart` for export codes) and `crates/or_app_bridge/tests/
/// refusal_sentences.rs` proves every code has one. Neither can see the surface
/// that never asks: eleven of them printed `error.message`, so the engine's own
/// fragment — "a shutter of 12000 basis points is past the … basis points this
/// build accepts" — went on screen while a sentence for the code sat unused in
/// the table. This lane reads the app's own source and refuses an arm that prints
/// the message instead of asking for the sentence.
void main() {
  test('a caught gateway refusal is asked for a sentence', () {
    final offenders = <String>[];
    for (final file in _dartFiles()) {
      final lines = file.readAsLinesSync();
      for (var index = 0; index < lines.length; index += 1) {
        if (!lines[index].contains('on ProjectGatewayException catch')) {
          continue;
        }
        final body = _arm(lines, index);
        if (!body.contains('.message')) continue;
        if (body.contains('projectErrorMessage(')) continue;
        if (body.contains('_showProjectError(')) continue;
        if (body.contains('failureSentence(')) continue;
        offenders.add('${file.path}:${index + 1}');
      }
    }
    expect(
      offenders,
      isEmpty,
      reason:
          'these arms show the engine message where a sentence belongs: '
          '${offenders.join(', ')}',
    );
  });

  test('the scan still finds the arms it is about', () {
    // A scan that silently stops matching would pass forever.
    var arms = 0;
    for (final file in _dartFiles()) {
      final lines = file.readAsLinesSync();
      for (var index = 0; index < lines.length; index += 1) {
        if (lines[index].contains('on ProjectGatewayException catch')) {
          arms += 1;
        }
      }
    }
    expect(arms, greaterThan(35), reason: 'the gateway arms are still found');
    // And the arm reader must actually read a body, not just a header.
    final sample = [
      '    } on ProjectGatewayException catch (error) {',
      '      _error = error.message;',
      '    }',
    ];
    expect(_arm(sample, 0), contains('.message'));
  });
}

/// The body of the catch arm introduced by `lines[start]`, brace-matched.
///
/// The depth starts at ONE and is counted only after the arm's opening brace,
/// because the arm's own line begins with the `}` that closed the previous one:
/// counting the whole line nets zero, and the scan then reads nothing but the
/// arm's header and stops matching without saying so.
String _arm(List<String> lines, int start) {
  final opening = lines[start].indexOf('{');
  if (opening < 0) return StringBuffer(lines[start]).toString();
  final body = StringBuffer(lines[start]);
  var depth = 1 + _braces(lines[start].substring(opening + 1));
  var index = start;
  while (depth > 0 && index + 1 < lines.length) {
    index += 1;
    body.writeln(lines[index]);
    depth += _braces(lines[index]);
  }
  return body.toString();
}

int _braces(String line) {
  var depth = 0;
  for (final unit in line.codeUnits) {
    if (unit == 0x7b) depth += 1;
    if (unit == 0x7d) depth -= 1;
  }
  return depth;
}

Iterable<File> _dartFiles() sync* {
  for (final entity in Directory('lib').listSync(recursive: true)) {
    if (entity is! File) continue;
    if (!entity.path.endsWith('.dart')) continue;
    yield entity;
  }
}
