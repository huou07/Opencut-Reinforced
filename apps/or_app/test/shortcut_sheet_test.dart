import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/shell/app_shell.dart';
import 'package:or_app/shell/or_shortcuts.dart';
import 'package:or_app/shell/shortcut_sheet.dart';

/// Reads the key names bound in `lib/shell/app_shell.dart`.
Set<String> _boundKeys() {
  final source = File('lib/shell/app_shell.dart').readAsStringSync();
  final keys = <String>{};
  for (final marker in const [
    '_alwaysShortcuts = {',
    '_editingShortcuts = {',
  ]) {
    final start = source.indexOf(marker);
    expect(
      start,
      greaterThan(0),
      reason: '$marker is gone from app_shell.dart',
    );
    final end = source.indexOf('\n};', start);
    expect(end, greaterThan(start), reason: '$marker is not closed');
    final block = source.substring(start, end);
    for (final match in RegExp(
      r'LogicalKeyboardKey\.(\w+)',
    ).allMatches(block)) {
      keys.add(match.group(1)!);
    }
  }
  return keys;
}

/// How a bound key is printed in the sheet.
const Map<String, String> _printed = {
  'keyN': 'N',
  'keyO': 'O',
  'keyK': 'K',
  'keyS': 'S',
  'keyE': 'E',
  'keyA': 'A',
  'keyI': 'I',
  'keyZ': 'Z',
  'keyD': 'D',
  'keyB': 'B',
  'keyC': 'C',
  'keyV': 'V',
  'keyM': 'M',
  'keyP': 'P',
  'keyG': 'G',
  'space': 'Space',
  'arrowLeft': '←',
  'arrowRight': '→',
  'arrowUp': '↑',
  'arrowDown': '↓',
  'bracketLeft': '[',
  'bracketRight': ']',
  'comma': ',',
  'period': '.',
  'equal': '+',
  'minus': '−',
  'numpadAdd': '+',
  'numpadSubtract': '−',
  'f5': 'F5',
  'delete': 'Delete',
  'backspace': 'Delete',
  'escape': 'Esc',
  'digit1': '1',
  'digit2': '2',
  'digit3': '3',
  'digit4': '4',
  'slash': '/',
};

/// One chord written in the sheet, resolved into what a hand would press.
class _Chord {
  _Chord(this.modifiers, this.key, this.text);

  final List<LogicalKeyboardKey> modifiers;
  final LogicalKeyboardKey key;

  /// The row this chord came from, so a failure names the promise.
  final String text;
}

/// The rows in the sheet that are not a single keystroke.
///
/// Everything else must resolve to a chord the app dispatches; a row lands here
/// only when it describes something a keyboard cannot press.
const Set<String> _notAKeystroke = {'Shift + scroll'};

/// The key names the sheet prints, in the order a user presses them.
const Map<String, LogicalKeyboardKey> _namedKeys = {
  'N': LogicalKeyboardKey.keyN,
  'O': LogicalKeyboardKey.keyO,
  'K': LogicalKeyboardKey.keyK,
  'S': LogicalKeyboardKey.keyS,
  'E': LogicalKeyboardKey.keyE,
  'I': LogicalKeyboardKey.keyI,
  'Z': LogicalKeyboardKey.keyZ,
  'D': LogicalKeyboardKey.keyD,
  'B': LogicalKeyboardKey.keyB,
  'C': LogicalKeyboardKey.keyC,
  'V': LogicalKeyboardKey.keyV,
  'M': LogicalKeyboardKey.keyM,
  'P': LogicalKeyboardKey.keyP,
  'G': LogicalKeyboardKey.keyG,
  'A': LogicalKeyboardKey.keyA,
  '?': LogicalKeyboardKey.slash,
  ',': LogicalKeyboardKey.comma,
  '.': LogicalKeyboardKey.period,
  '[': LogicalKeyboardKey.bracketLeft,
  ']': LogicalKeyboardKey.bracketRight,
  '+': LogicalKeyboardKey.equal,
  '−': LogicalKeyboardKey.minus,
  '/': LogicalKeyboardKey.slash,
  'F5': LogicalKeyboardKey.f5,
  'Space': LogicalKeyboardKey.space,
  'Delete': LogicalKeyboardKey.delete,
  'Esc': LogicalKeyboardKey.escape,
  '1': LogicalKeyboardKey.digit1,
  '2': LogicalKeyboardKey.digit2,
  '3': LogicalKeyboardKey.digit3,
  '4': LogicalKeyboardKey.digit4,
  '←': LogicalKeyboardKey.arrowLeft,
  '→': LogicalKeyboardKey.arrowRight,
  '↑': LogicalKeyboardKey.arrowUp,
  '↓': LogicalKeyboardKey.arrowDown,
};

/// Reads every chord a row prints.
///
/// A row may offer alternatives (`X  /  Y`, `X  or  Y`) and one modifier may
/// cover several keys (`Alt ← ↑ → ↓`), so one row can hold up to eight chords.
List<_Chord> _chordsOf(OrShortcut row) {
  if (_notAKeystroke.contains(row.keys)) return const [];
  final chords = <_Chord>[];
  final alternatives = row.keys
      .split('  or  ')
      .expand((part) => part.split('  /  '));
  for (final alternative in alternatives) {
    final modifiers = <LogicalKeyboardKey>[];
    final keys = <LogicalKeyboardKey>[];
    var questionMark = false;
    for (final token in alternative.trim().split(' ')) {
      if (token.isEmpty || token == 'or') continue;
      switch (token) {
        case 'Ctrl/⌘':
          modifiers.add(LogicalKeyboardKey.controlLeft);
        case '⇧':
        case 'Shift':
          modifiers.add(LogicalKeyboardKey.shiftLeft);
        case 'Alt':
          modifiers.add(LogicalKeyboardKey.altLeft);
        default:
          final key = _namedKeys[token];
          expect(
            key,
            isNotNull,
            reason:
                'the sheet prints "$token" in "${row.keys}" and this lane does '
                'not know that key name; add it to _namedKeys',
          );
          if (token == '?') questionMark = true;
          keys.add(key!);
      }
    }
    expect(keys, isNotEmpty, reason: '"${row.keys}" resolved to no key at all');
    for (final key in keys) {
      final pressed = questionMark
          ? <LogicalKeyboardKey>{...modifiers, LogicalKeyboardKey.shiftLeft}
          : <LogicalKeyboardKey>{...modifiers};
      chords.add(_Chord(pressed.toList(), key, row.keys));
    }
  }
  return chords;
}

void main() {
  test('every key the app binds is printed in the sheet', () {
    final printed = orShortcutGroups
        .expand((group) => group.rows)
        .map((row) => row.keys)
        .join(' ');
    final missing = <String>[];
    for (final key in _boundKeys()) {
      final label = _printed[key];
      expect(
        label,
        isNotNull,
        reason:
            'LogicalKeyboardKey.$key is bound but the sheet has no label '
            'for it yet; add one to _printed and to orShortcutGroups',
      );
      if (!printed.contains(label!)) missing.add('$key → $label');
    }
    expect(missing, isEmpty, reason: 'bound but not listed: $missing');
  });

  testWidgets('the sheet lists the groups and closes on its button', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () => showOrShortcutSheet(context),
              child: const Text('shortcuts'),
            ),
          ),
        ),
      ),
    );

    await tester.tap(find.text('shortcuts'));
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('shortcut-sheet')), findsOneWidget);
    expect(find.text('Keyboard shortcuts'), findsOneWidget);
    // The sheet scrolls, so each group is built only when it comes into view.
    for (final group in orShortcutGroups) {
      await tester.scrollUntilVisible(
        find.text(group.title),
        120,
        scrollable: find.byType(Scrollable),
      );
      expect(
        find.text(group.title),
        findsOneWidget,
        reason: 'the ${group.title} group is missing',
      );
    }
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('shortcut-sheet-row-Split at the playhead')),
      -120,
      scrollable: find.byType(Scrollable),
    );
    expect(
      find.byKey(const ValueKey('shortcut-sheet-row-Split at the playhead')),
      findsOneWidget,
    );

    await tester.tap(find.byKey(const ValueKey('shortcut-sheet-close')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('shortcut-sheet')), findsNothing);
  });
  testWidgets('the sheet fits a phone at a large text setting', (tester) async {
    // The sheet was a fixed 520x460 box. Measured 2026-12-07 at 320x440 with a
    // 200 % text setting: `A RenderFlex overflowed by 8.0 pixels on the bottom.`
    // — the dialog's own column, `constraints: BoxConstraints(w=240.0,
    // 0.0<=h<=392.0)` — so the last rows were cut off AND the Close button was
    // drawn over them. The sheet is the only place a person can learn the
    // chords, so losing its last rows is losing the reference.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 440);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () => showOrShortcutSheet(context),
              child: const Text('shortcuts'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('shortcuts'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.byKey(const ValueKey('shortcut-sheet')), findsOneWidget);
    // Both groups are drawn, and the way out is reachable without scrolling the
    // dialog away from them.
    final handle = tester.ensureSemantics();
    for (final group in orShortcutGroups) {
      expect(
        find.text(group.title, skipOffstage: false),
        findsOneWidget,
        reason: 'the ${group.title} group must be in the sheet',
      );
    }
    handle.dispose();
    await tester.tap(find.byKey(const ValueKey('shortcut-sheet-close')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('shortcut-sheet')), findsNothing);
  });

  testWidgets('two bindings for one action both keep their own row', (
    tester,
  ) async {
    // `⇧ ←/→` and `,/.` both step one frame, and the sheet prints both. Keying a
    // row by its action alone therefore gave two rows the same key, which
    // Flutter reports as `Duplicate keys found.` the moment both are built.
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () => showOrShortcutSheet(context),
              child: const Text('shortcuts'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('shortcuts'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(
      find.byKey(const ValueKey('shortcut-sheet-row-Step one frame')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('shortcut-sheet-row-Step one frame #2')),
      findsOneWidget,
    );
  });

  testWidgets('every chord the sheet prints actually dispatches', (
    tester,
  ) async {
    // The sheet listed "Ctrl/⌘ N", "Ctrl/⌘ O" and "Ctrl/⌘ ⇧ I" for as long as
    // it existed and none of them worked: New and Open lived only as a menu's
    // shortcut label, which Flutter renders as a picture and does not handle,
    // and the folder import was bound as a bare Shift+I. The other direction of
    // this test — every bound key is printed — cannot see any of that, because
    // a chord that is printed and not bound is invisible to it.
    final fired = <String>[];
    final map = orShellShortcuts(textInputFocused: false);
    final actions = <Type, Action<Intent>>{};
    for (final intent in map.values) {
      actions[intent.runtimeType] = CallbackAction<Intent>(
        onInvoke: (invoked) {
          fired.add(invoked.runtimeType.toString());
          return null;
        },
      );
    }
    await tester.pumpWidget(
      MaterialApp(
        home: Shortcuts(
          shortcuts: map,
          child: Actions(
            actions: actions,
            child: const Focus(autofocus: true, child: SizedBox.expand()),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final broken = <String>[];
    for (final group in orShortcutGroups) {
      for (final row in group.rows) {
        for (final chord in _chordsOf(row)) {
          for (final modifier in chord.modifiers) {
            await tester.sendKeyDownEvent(modifier);
          }
          final typed =
              chord.key == LogicalKeyboardKey.slash &&
                  chord.modifiers.contains(LogicalKeyboardKey.shiftLeft)
              ? '?'
              : null;
          await tester.sendKeyEvent(chord.key, character: typed);
          for (final modifier in chord.modifiers.reversed) {
            await tester.sendKeyUpEvent(modifier);
          }
          await tester.pumpAndSettle();
          if (fired.isEmpty) broken.add('${chord.text} (${row.action})');
          fired.clear();
        }
      }
    }
    expect(
      broken,
      isEmpty,
      reason:
          'the sheet prints these chords and pressing them does nothing: '
          '$broken',
    );
  });

  test('every command chord the app binds is printed with its modifier', () {
    // `every key the app binds is printed in the sheet` compares key NAMES, so a
    // chord that differs only by its modifier is invisible to it: `C` was
    // printed ("Blade mode on / off") and `Ctrl/⌘ C` was not, although both are
    // bound and both do something different. This lane compares key AND
    // modifier, which is the only spelling that tells the two apart.
    final source = File('lib/shell/app_shell.dart').readAsStringSync();
    final bound = <String>{
      for (final match in RegExp(
        r'OrCommandActivator\(\s*LogicalKeyboardKey\.(\w+)(,\s*shift: true)?',
      ).allMatches(source))
        '${match.group(1)}${match.group(2) == null ? '' : '+shift'}',
    };
    expect(
      bound,
      isNotEmpty,
      reason: 'the shell no longer binds any command chord',
    );
    // The rows print a label ("C"), so the comparison runs through `_namedKeys`
    // in the other direction to recover the name `app_shell.dart` uses.
    final printed = <String>{
      for (final group in orShortcutGroups)
        for (final row in group.rows)
          for (final chord in _chordsOf(row))
            if (chord.modifiers.contains(LogicalKeyboardKey.controlLeft))
              for (final entry in _namedKeys.entries)
                if (entry.value == chord.key)
                  '${_printed.entries.firstWhere((printed) => printed.value == entry.key, orElse: () => const MapEntry('', '')).key}${chord.modifiers.contains(LogicalKeyboardKey.shiftLeft) ? '+shift' : ''}',
    };
    final missing = bound.difference(printed);
    expect(
      missing,
      isEmpty,
      reason:
          'the app binds these command chords and no printed row carries them, '
          'so a person can only find them by guessing: $missing',
    );
  });

  test('no command chord lives only in a menu label', () {
    // A menu's `shortcut:` is display-only, so a chord that exists nowhere but
    // in `platform_menus.dart` is a picture of a key. The map is the source of
    // truth: every command chord the menus print must be bound in it.
    final map = orShellShortcuts(textInputFocused: false);
    final menus = File('lib/shell/platform_menus.dart').readAsStringSync();
    final printed = RegExp(
      r'SingleActivator\(\s*LogicalKeyboardKey\.(\w+),\s*meta: true',
    ).allMatches(menus).map((match) => match.group(1)!).toSet();
    expect(
      printed,
      isNotEmpty,
      reason: 'the menu bar no longer prints any command chord',
    );
    // `LogicalKeyboardKey.debugName` is null for the static keys, so the two
    // sides are compared by key id rather than by name.
    const menuKeys = <String, LogicalKeyboardKey>{
      'keyN': LogicalKeyboardKey.keyN,
      'keyO': LogicalKeyboardKey.keyO,
      'keyS': LogicalKeyboardKey.keyS,
      'keyE': LogicalKeyboardKey.keyE,
      'keyK': LogicalKeyboardKey.keyK,
      'keyI': LogicalKeyboardKey.keyI,
      'comma': LogicalKeyboardKey.comma,
    };
    final bound = <int>{};
    for (final activator in map.keys) {
      if (activator is OrCommandActivator) bound.add(activator.key.keyId);
    }
    final unbound = <String>[
      for (final name in printed)
        if (!bound.contains(menuKeys[name]?.keyId)) name,
    ];
    expect(
      unbound,
      isEmpty,
      reason:
          'the menu bar prints these chords and nothing binds them: $unbound',
    );
  });
}
