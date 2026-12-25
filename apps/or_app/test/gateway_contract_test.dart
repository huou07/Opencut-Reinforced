import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// A door on the app's own contract has to be a door the app can reach.
///
/// `ProjectGateway` is the window's description of what the engine can do — 141 methods
/// when this lane was written, of which three were reached by nothing: an
/// `importTimelineCaptions` superseded by the reviewed import that replaced it, a
/// `refreshComposition` superseded by the job form a render row can watch and stop, and
/// a `runSequenceCommand` escape hatch superseded by a named verb per inner edit. None
/// of them was wrong; each was a second way to do something the app already did, and a
/// second way is what a reader has to check before believing the first.
///
/// A dead door is not harmless in a contract: it says the app can do something, a
/// contributor implements against it, and the surface that would call it does not exist.
/// It also hides the real question — whether a capability the ENGINE publishes has no
/// way into the window at all — behind a method that looks like the way in.
///
/// What this lane is NOT: it does not say every reachable method is reachable from a
/// button. A method called only by a test double is still counted here, because a double
/// is what a lane presses; the tables in `docs/reference/capability-matrix.md` are where
/// "a person can get to it" is answered.
void main() {
  test('every door on the gateway contract is reached by something', () {
    final contract = File('lib/project/project_gateway.dart')
        .readAsStringSync();
    final names = _declaredMethods(contract);
    expect(
      names.length,
      greaterThan(100),
      reason:
          'the reader stopped finding declarations, so it would pass for ever',
    );

    final unreached = <String>[];
    for (final name in names) {
      if (!_isReached(name)) unreached.add(name);
    }

    expect(
      unreached,
      isEmpty,
      reason:
          'these declarations are reached by nothing but themselves, so the contract '
          'promises a door the app does not have: ${unreached.join(', ')}',
    );
  });

  test('the gateway is the only place a declaration may live', () {
    // The reader above must not be able to pass by finding a name in the very file it
    // was declared in — otherwise deleting a caller would be invisible.
    expect(
      _isReached('relinkCatalogueAsset'),
      isTrue,
      reason: 'a door the app really does call must read as reached',
    );
    expect(
      _isReached('aDoorThatWasNeverWritten'),
      isFalse,
      reason: 'a name nothing mentions must read as unreached',
    );
  });

  test('the exclusion reads a Windows path as the file it is', () {
    // The suffix test compared raw paths, so on Windows — where the walk answers
    // `…\\test\\gateway_contract_test.dart` — this lane was NOT excluded from its own
    // search, its `aDoorThatWasNeverWritten` string counted as a mention, and the
    // negative control above failed on the only host that spells a path that way. The
    // lane was green on Linux and macOS for five days of work before a Windows gate
    // found it, which is what a host-dependent guard costs.
    expect(
      _isContractFile(
        r'C:\Users\hp\or-verify\apps\or_app\test\gateway_contract_test.dart',
      ),
      isTrue,
      reason: 'a Windows path to this lane must be excluded like a POSIX one',
    );
    expect(
      _isContractFile(
        r'C:\Users\hp\or-verify\apps\or_app\lib\project\project_gateway.dart',
      ),
      isTrue,
      reason: 'the contract itself is excluded on both spellings',
    );
    expect(
      _isContractFile('/repo/apps/or_app/test/widget_test.dart'),
      isFalse,
      reason: 'an ordinary lane is a caller, so it must not be excluded',
    );
  });
}

/// Every method the abstract contract declares, in source order.
List<String> _declaredMethods(String source) {
  final start = source.indexOf('abstract interface class ProjectGateway');
  expect(start, greaterThan(0), reason: 'the contract is still an interface');
  final body = source.substring(start);
  final pattern = RegExp(
    r'^\s{2}(?:Future<[^;{]*?>|Stream<[^;{]*?>|void|[A-Z][A-Za-z0-9_<>, ?]*)'
    r'\s+([a-zA-Z][A-Za-z0-9_]*)\(',
    multiLine: true,
  );
  return [
    for (final match in pattern.allMatches(body))
      if (match.group(1) != null) match.group(1)!,
  ];
}

/// Whether anything other than the two files that spell the contract mentions [name].
///
/// Both spellings are read — the contract and the Rust-backed implementation — because a
/// method that only the implementation mentions is a method with no caller, which is the
/// defect this lane exists for. The whole `lib` tree, the two test trees and the UI
/// scenarios count as callers; the generated bridge package does not, since a generated
/// binding is not a use.
bool _isReached(String name) {
  final pattern = RegExp('(?<![A-Za-z0-9_])$name\\b');
  for (final root in const ['lib', 'test', 'integration_test']) {
    final directory = Directory(root);
    if (!directory.existsSync()) continue;
    for (final entity in directory.listSync(recursive: true)) {
      if (entity is! File || !entity.path.endsWith('.dart')) continue;
      if (_isContractFile(entity.path)) continue;
      if (pattern.hasMatch(entity.readAsStringSync())) return true;
    }
  }
  // `flutter test` runs from the app directory, so the scenarios sit two levels up.
  final scenarios = Directory('../../scripts/ui_scenarios');
  if (scenarios.existsSync()) {
    for (final entity in scenarios.listSync()) {
      if (entity is! File || !entity.path.endsWith('.json')) continue;
      if (pattern.hasMatch(entity.readAsStringSync())) return true;
    }
  }
  return false;
}

/// The two files that SPELL the contract, plus this lane.
///
/// This lane has to be excluded or it would find every name in its own search strings:
/// the negative control below would report a name nothing mentions as reached, which is
/// exactly the failure that makes a guard worthless.
///
/// The comparison is against a `/`-separated suffix, so the path is normalised first. It
/// was not, and the lane passed on Linux and macOS and failed on Windows — where
/// `Directory.listSync` answers `…\test\gateway_contract_test.dart`, the exclusion
/// missed this file, and its own `aDoorThatWasNeverWritten` string made the negative
/// control read as reached. A guard that only works on the host it was written on is the
/// same shape of worthless check it exists to prevent.
bool _isContractFile(String path) {
  final normalised = path.replaceAll(r'\', '/');
  return normalised.endsWith('lib/project/project_gateway.dart') ||
      normalised.endsWith('lib/project/rust_project_gateway.dart') ||
      normalised.endsWith('test/gateway_contract_test.dart');
}
