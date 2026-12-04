import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// `rust.ProjectBridgeError` is generated, implements `FrbException`, and has no
/// `toString` — so an unconverted one reaches a surface as
/// `Instance of 'ProjectBridgeError'` and both the code and the reason are gone.
///
/// `RustProjectGateway` converted that error in a hundred and thirty of its
/// methods and let it through in ten: resetting the meter holds, every step of
/// the local-caption flow, and the loudness measurement. Nobody noticed because
/// those ten are the paths that only fail when the engine is unhappy, and the
/// panels that call them pass the caught object to a string.
///
/// The table is read from source on both sides rather than restated, because a
/// restated table is the copy that falls behind: the Rust return type says which
/// calls can raise it, and the Dart body says whether the call was converted.
void main() {
  /// Bridge functions whose Rust signature answers `Result<_, ProjectBridgeError>`.
  Map<String, String> bridgeCallsThatCanRaise() {
    final calls = <String, String>{};
    for (final file in _rustFiles()) {
      final source = _withoutTests(file.readAsStringSync());
      for (final signature in RegExp(
        r'pub fn (\w+)\s*(?:<[^>]*>)?\s*\(',
      ).allMatches(source)) {
        final after = source.substring(
          signature.end,
          _clamp(signature.end + 4000, source.length),
        );
        final answer = RegExp(
          r'\)\s*->\s*(Result<[^;{]*|StreamSink[^;{]*|[^;{]+)\s*\{',
        ).firstMatch(after);
        if (answer == null) continue;
        if (!answer.group(1)!.contains('ProjectBridgeError')) continue;
        // Keyed by the Dart spelling, because that is what a gateway body calls.
        calls.putIfAbsent(
          _camel(signature.group(1)!),
          () => signature.group(1)!,
        );
      }
    }
    return calls;
  }

  test('every gateway method converts the bridge error a call can raise', () {
    final calls = bridgeCallsThatCanRaise();
    expect(
      calls.length,
      greaterThan(20),
      reason: 'the Rust scan still finds the calls that can raise',
    );
    final gateway = File(
      '../../apps/or_app/lib/project/rust_project_gateway.dart',
    ).readAsStringSync();
    final members = RegExp(
      r'\n  (?:@override\s*\n  )?(?:static )?(?:Future<[^\n]*|Stream<[^\n]*)\s+(\w+)\s*\(',
    ).allMatches(gateway).toList();
    expect(members.length, greaterThan(100), reason: 'the members still split');

    final leaks = <String>[];
    for (var index = 0; index < members.length; index += 1) {
      final member = members[index];
      final end = index + 1 < members.length
          ? members[index + 1].start
          : gateway.length;
      final body = gateway.substring(member.start, end);
      if (body.contains('on rust.ProjectBridgeError')) continue;
      if (body.contains('_converted(')) continue;
      if (body.contains('_translating<')) continue;
      for (final called in RegExp(r'\.(\w+)\s*\(').allMatches(body)) {
        if (!calls.containsKey(called.group(1)!)) continue;
        leaks.add('${member.group(1)} calls ${called.group(1)}');
        break;
      }
    }

    expect(
      leaks,
      isEmpty,
      reason:
          'these gateway methods can raise a bridge error a surface cannot read: '
          '${leaks.join(', ')}',
    );
  });

  test('the error a surface gets carries the engine code, not a type name', () {
    // The conversion the guard is about. Kept here so the guard's premise fails
    // loudly if the generated class ever grows a `toString`.
    final generated = File(
      '../../packages/or_app_bridge/lib/src/rust/api/views.dart',
    ).readAsStringSync();
    final start = generated.indexOf('class ProjectBridgeError ');
    expect(start, greaterThan(0), reason: 'the bridge still has the exception');
    final body = generated.substring(
      start,
      _clamp(start + 2000, generated.length),
    );
    expect(
      body.contains('String toString()'),
      isFalse,
      reason:
          'the generated exception now describes itself, so this guard and '
          '`failureSentence` can both be simplified',
    );
  });
}

int _clamp(int value, int limit) => value < limit ? value : limit;

/// The bridge sources, minus the generated file the guard cannot read as source.
Iterable<File> _rustFiles() sync* {
  for (final entity in Directory(
    '../../crates/or_app_bridge/src',
  ).listSync(recursive: true)) {
    if (entity is! File) continue;
    if (!entity.path.endsWith('.rs')) continue;
    if (entity.path.endsWith('frb_generated.rs')) continue;
    yield entity;
  }
}

/// A source file up to its first test module: a fixture built in a test says
/// nothing about what a caller can raise.
String _withoutTests(String source) {
  final tests = source.indexOf('#[cfg(test)]');
  return tests < 0 ? source : source.substring(0, tests);
}

String _camel(String snake) {
  final parts = snake.split('_');
  return parts.first +
      parts
          .skip(1)
          .map((part) => part[0].toUpperCase() + part.substring(1))
          .join();
}
