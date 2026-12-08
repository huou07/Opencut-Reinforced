import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every public member the window declares must be reachable from somewhere.
///
/// The Rust side has `crates/or_core/tests/public_doors.rs` for the same reason
/// (evidence section 120): a door nothing opens still compiles, still carries a doc
/// comment, and quietly promises behaviour nobody can reach. This session removed
/// sixteen such functions in Rust and five in Dart — `nudgeSelectedNodes`,
/// `previewDraft`, `toggleBladeMode`, `disconnect`, `labelFor`, plus a
/// `projectTransitionEasing` forwarder that a private sibling had already replaced —
/// each found by hand. The scan below is the one that should have found them.
void main() {
  test('every public member the window declares is reachable', () {
    final lib = Directory('lib');
    expect(lib.existsSync(), isTrue, reason: 'run from apps/or_app');

    final sources = lib
        .listSync(recursive: true)
        .whereType<File>()
        .where((file) => file.path.endsWith('.dart'))
        .toList();
    expect(sources.length, greaterThan(100));

    // Names the frameworks call, so a declaration of one is reachable by contract
    // rather than by a call site. Anything NOT in this list needs a caller.
    const framework = <String>{
      'build',
      'createState',
      'initState',
      'dispose',
      'didUpdateWidget',
      'didChangeDependencies',
      'deactivate',
      'activate',
      'reassemble',
      'paint',
      'shouldRepaint',
      'shouldRebuild',
      'shouldRelayout',
      'performLayout',
      'createRenderObject',
      'updateRenderObject',
      'hitTest',
      'handleEvent',
      'updateShouldNotify',
      'didChangeAppLifecycleState',
      'debugFillProperties',
      'debugDescribeKeys',
      'debugDescribeChildren',
      'noSuchMethod',
      'toString',
      'hashCode',
      'main',
    };

    final declarations = <String, List<String>>{};
    final everything = StringBuffer();
    for (final file in sources) {
      final text = file.readAsStringSync();
      everything.writeln(text);
      final lines = text.split('\n');
      // A TOP-LEVEL function is the same rule as a member: a library function
      // nothing calls is a door with no handle, and two of them were found this
      // way (`assetKindLabel`, `motionPresetByWire`). They are declared at column
      // zero, so they need their own pattern.
      for (var index = 0; index < lines.length; index++) {
        final line = lines[index];
        if (line.startsWith(' ') || line.startsWith('}')) continue;
        final top = RegExp(
          r'^(?:Future<[^;]{0,70}>|void|bool|int|double|String|[A-Z][\w<>?, ]{0,40}) +([a-z]\w*)\(',
        ).firstMatch(line);
        if (top == null) continue;
        final name = top.group(1)!;
        if (framework.contains(name) || name == 'main') continue;
        // A class's own closing brace ends the class body, and a top-level
        // function is only ever declared outside one; the column-zero test plus
        // this guard is what keeps a member from being counted twice.
        // Counted under its bare name, because that is what a caller writes.
        // A member and a top-level function may share a name; the union is fine
        // here, since either one being reachable keeps the name alive and a
        // name with neither is a door with no handle.
        declarations
            .putIfAbsent(name, () => <String>[])
            .add('${_posix(file.path)}:${index + 1}');
      }
      for (var index = 0; index < lines.length; index++) {
        final line = lines[index];
        final match = RegExp(
          r'^  (?:static\s+)?(?:Future<[^;]{0,90}>|void|bool|int|double|String'
          r'|Uint8List|List<[^;]{0,60}>|Map<[^;]{0,60}>|Set<[^;]{0,60}>'
          r'|[\w][\w<>?, ]{0,40}?) +([a-z]\w*)\(',
        ).firstMatch(line);
        if (match == null) continue;
        // A statement that CALLS a function looks like a declaration to the
        // pattern above: `  return confirmRecoveryDiscardDialog(context);` reads
        // as type `return`, name `confirmRecoveryDiscardDialog`. Counting a call
        // site as a declaration makes that name look unreachable-but-declared-
        // elsewhere, which is how this lane first reported a live dialog as a
        // dead door. A declaration's first word is a type, never a statement.
        final head = line.trimLeft().split(RegExp(r'\s+')).first;
        if (const <String>{
              'return',
              'await',
              'throw',
              'yield',
              'else',
              'case',
              'assert',
              'if',
              'for',
              'while',
              'switch',
              'super',
              'this',
            }.contains(head) ||
            head.startsWith('}')) {
          continue;
        }
        // A preceding `@override` means the framework calls it; a leading `_`
        // means the file owns it and no other file can.
        var above = index - 1;
        while (above >= 0 && lines[above].trim().isEmpty) {
          above -= 1;
        }
        if (above >= 0 && lines[above].contains('@override')) continue;
        final name = match.group(1)!;
        if (framework.contains(name)) continue;
        declarations
            .putIfAbsent(name, () => <String>[])
            .add('${_posix(file.path)}:${index + 1}');
      }
    }
    expect(
      declarations.length,
      greaterThan(300),
      reason: 'a reader that found nothing cannot judge anything',
    );

    // Count every mention a caller could be: the window, the widget lanes, the
    // integration lanes and the UI scenarios. A member only a lane opens is still
    // reachable — the Rust lane in `crates/or_core/tests/public_doors.rs` counts
    // test uses for the same reason — but a member nothing anywhere opens is not.
    final dayJob = StringBuffer(everything.toString());
    for (final directory in const <String>[
      'test',
      'integration_test',
      '../../scripts/ui_scenarios',
    ]) {
      final tree = Directory(directory);
      if (!tree.existsSync()) continue;
      for (final file in tree.listSync(recursive: true).whereType<File>()) {
        if (!file.path.endsWith('.dart') && !file.path.endsWith('.json')) {
          continue;
        }
        // This lane names the members it removed in its own doc comment, so its
        // source would count as a caller for every one of them — the trap
        // `gateway_contract_test.dart` hit twice (evidence section 75).
        if (_posix(file.path).endsWith('test/no_dead_doors_test.dart')) {
          continue;
        }
        dayJob.writeln(file.readAsStringSync());
      }
    }
    final dead = <String>[];
    for (final entry in declarations.entries) {
      final name = entry.key;
      final mentions = RegExp(
        '(?<![A-Za-z0-9_])${RegExp.escape(name)}(?![A-Za-z0-9_])',
      ).allMatches(dayJob.toString()).length;
      if (mentions <= entry.value.length) {
        dead.add('$name (${entry.value.join(', ')})');
      }
    }
    expect(
      dead,
      isEmpty,
      reason: 'these doors open nothing: ${dead.join('; ')}',
    );
  });
}

String _posix(String path) => path.replaceAll(r'\', '/');
