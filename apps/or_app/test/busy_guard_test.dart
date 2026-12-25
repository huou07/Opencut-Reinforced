import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every surface the shell refuses while another action runs has to say so.
///
/// `_busy` is the shell's one-action-at-a-time flag, and the sentence it answers
/// with — "Another project action is still running. Wait for it to finish, then
/// try again." — exists because a silent no-op reads as a broken button: three
/// doors (`New Project`, `Open Project`, `Close Project`) returned in silence for
/// as long as the guard existed, and ten more (the media library's remove, relink,
/// relink-missing, clean-up, captions import, captions export, generate captions,
/// manage speech model, clip volume, and the rendered-motion insert) did too, since
/// their controls are drawn by callers that do not know about `_busy`.
///
/// A lane that presses one door would say nothing about the other twelve, so this
/// reads the source: every `_busy` guard must refuse with words, return a sentence
/// to its caller, or throw the one deliberate `REVISION_CONFLICT`.
void main() {
  test('every guard that refuses while an action runs says why', () {
    final source = _source('lib/shell/app_shell.dart');
    final lines = source.split('\n');
    final silent = <String>[];
    var guards = 0;
    for (var index = 0; index < lines.length; index++) {
      final line = lines[index];
      if (!line.contains('_busy')) continue;
      if (line.contains('setState') ||
          line.contains('busy: _busy') ||
          line.contains('bool _busy') ||
          line.contains('isBusy:') ||
          line.contains('!_busy')) {
        continue;
      }
      final opensBlock = line.contains('_busy) {');
      // A one-line guard either returns words or returns nothing, and there is no
      // block to search, so its silence is visible on the line itself.
      final silentReturn = RegExp(r'_busy\)\s*return\s*;\s*$').hasMatch(line);
      if (!opensBlock && !silentReturn) continue;
      guards++;
      final indent = line.length - line.trimLeft().length;
      final body = opensBlock ? _block(lines, index, indent) : line;
      if (body.contains('_refuseWhileRunning(') ||
          body.contains('_showUnavailable(') ||
          body.contains("return '") ||
          body.contains('REVISION_CONFLICT')) {
        continue;
      }
      silent.add('lib/shell/app_shell.dart:${index + 1}: ${line.trim()}');
    }
    expect(
      silent,
      isEmpty,
      reason:
          'these guards refuse in silence, so a press during an action moves '
          'nothing and says nothing',
    );
    expect(
      guards,
      greaterThan(12),
      reason: 'the scan must still find the guards it is about',
    );
  });

  test('the sentence the guards answer with is one sentence', () {
    final source = _source('lib/shell/app_shell.dart');
    final phrases =
        RegExp(r'Another project action is still running\.[^;]*?try again\.')
            .allMatches(source)
            .map((match) => match.group(0)!.replaceAll(RegExp(r'\s+'), ' '))
            .toSet();
    // Two spellings existed: the media importer said "…then import again." because
    // the sentence was retyped at each site. The helper is one string now, and the
    // importer's variant has to go through it too.
    expect(
      phrases.where((phrase) => !phrase.endsWith('then try again.')),
      isEmpty,
      reason: 'a retyped sentence is a sentence that will drift',
    );
  });
}

/// The statements inside the guard that opens at [start], by indentation.
///
/// A fixed window read too much and too little: it found `_showUnavailable(` twelve
/// lines further down the function for a guard whose own block was empty, so a
/// silent `return` inside a guard stayed invisible to it. The block ends at the
/// first line that closes at the guard's own indentation.
String _block(List<String> lines, int start, int indent) {
  final body = StringBuffer(lines[start]);
  for (var index = start + 1; index < lines.length; index++) {
    final line = lines[index];
    body.writeln(line);
    if (line.trim() == '}' && line.length - line.trimLeft().length == indent) {
      break;
    }
  }
  return body.toString();
}

/// Reads [path] out of the app package, so the lane works from either directory.
String _source(String path) => File(path).readAsStringSync();
