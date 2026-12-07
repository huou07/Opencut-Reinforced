import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/screens/workspace_panel.dart';
import 'package:or_app/support/file_name.dart';

/// One name for a file, on every path and on every platform.
///
/// The app asked "what is this file called" in five places and answered it three
/// ways: `WorkspaceProjectItem.fileName` split on `[/\\]` and answered `''` for a
/// path ending in a separator; the assistant filtered empty pieces and then took
/// `.last`, which throws `StateError` on `/` or `''`; the update installer looked
/// for the platform's own separator, so a Windows path read on a Linux host came
/// back whole. Every one of them is a name a person reads — the clip tooltip, the
/// import status line, the workspace list — so three answers is three names for
/// one file.
void main() {
  test('a path answers the last name it holds', () {
    expect(fileNameOf('/a/b/c.mp4'), 'c.mp4');
    expect(fileNameOf('c.mp4'), 'c.mp4');
    expect(fileNameOf(r'C:\a\b\c.mp4'), 'c.mp4', reason: 'a Windows path');
    expect(
      fileNameOf(r'C:\a\b\c.mp4'),
      'c.mp4',
      reason: 'a Windows path read on any host, not only on Windows',
    );
  });

  test('a trailing separator names the piece before it', () {
    expect(fileNameOf('/a/b/'), 'b');
    expect(fileNameOf(r'C:\a\b\'), 'b');
    expect(fileNameOf('/a/b//'), 'b');
  });

  test('a path with no name answers itself instead of throwing', () {
    expect(fileNameOf(''), '');
    expect(fileNameOf('/'), '/');
    expect(fileNameOf('..'), '..');
  });

  test('the workspace list and this rule agree', () {
    for (final path in const [
      '/a/b/c.orproj',
      r'C:\a\b\c.orproj',
      '/a/b/',
      'relative.orproj',
    ]) {
      expect(WorkspaceProjectItem.fileName(path), fileNameOf(path));
    }
  });

  test('no third copy of the rule is left in the app', () {
    // The scan is narrow: it looks for the three shapes the copies took — a
    // split on both separators taking `.last`, and a `lastIndexOf` of the
    // platform separator. A fourth copy would be found by one of them.
    final patterns = <RegExp>[
      RegExp(r"replaceAll\('\\\\', '/'\)\.split\('/'\)\.last"),
      RegExp(r"split\(RegExp\(r'\[\\\\/\]'\)\)\.last"),
      RegExp(r'lastIndexOf\(Platform\.pathSeparator\)'),
    ];
    final offenders = <String>[];
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is! File || !entity.path.endsWith('.dart')) continue;
      // The path separator belongs to the host: on Windows `Directory.listSync`
      // answers `lib\\support\\file_name.dart`, and a lane that only knew the
      // POSIX spelling then accused the file it exists to allow (measured on the
      // Windows gate for e81d7901).
      final path = entity.path.replaceAll(r'\', '/');
      if (path.endsWith('support/file_name.dart')) continue;
      final source = entity.readAsStringSync();
      for (final pattern in patterns) {
        if (pattern.hasMatch(source)) offenders.add(path);
      }
    }
    expect(offenders, isEmpty, reason: 'use fileNameOf from support/');
  });

  test('the exclusion reads a Windows path as the file it is', () {
    // The reason this lane exists separately: the Windows gate for `e81d7901`
    // failed here with `Actual: ['lib\\support\\timeline_labels.dart']`, i.e. the
    // scanner accused the file it excludes. `Directory.listSync` answers the
    // host's separator, so the comparison has to normalise first.
    expect(
      _isRuleFile(r'C:\repo\apps\or_app\lib\support\file_name.dart'),
      isTrue,
    );
    expect(
      _isRuleFile(r'C:\repo\apps\or_app\lib\screens\widget.dart'),
      isFalse,
    );
  });
}

bool _isRuleFile(String path) =>
    path.replaceAll(r'\', '/').endsWith('support/file_name.dart');
