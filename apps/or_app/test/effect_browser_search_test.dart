import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app_bridge/src/rust/api/effect_library.dart';

import 'package:or_app/screens/effect_browser_panel.dart';

/// A search that answers out of order.
///
/// Every keystroke starts a debounced read, and the reads are not ordered by the
/// framework: `_load` awaited whichever query was typed when it started, so a
/// slower EARLIER query landing after a later one put the wrong library on screen
/// while the box still named the query the person had typed. Measured 2026-12-08
/// with a fake that answered `glow` first and `blur` second: the list drew Blur.
void main() {
  testWidgets('a slow earlier search does not win the list', (tester) async {
    final pending = <String, Completer<List<EffectCatalogEntryView>>>{};
    Future<List<EffectCatalogEntryView>> load({
      required String query,
      String? category,
    }) {
      final completer = Completer<List<EffectCatalogEntryView>>();
      pending[query] = completer;
      return completer.future;
    }

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 400,
            height: 700,
            child: EffectBrowserPanel(
              onApply: (_) async {},
              onApplyTransition: (_) async {},
              loadEntries: load,
              loadSwatch:
                  ({
                    required String id,
                    required int width,
                    required int height,
                  }) async => EffectPreviewView(
                    ok: false,
                    code: 'unsupported',
                    message: 'no swatch in this lane',
                    png: Uint8List(0),
                    width: 96,
                    height: 54,
                  ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    pending.clear();

    await tester.enterText(
      find.byKey(const ValueKey('effect-browser-search')),
      'blur',
    );
    await tester.pump(const Duration(milliseconds: 200));
    await tester.enterText(
      find.byKey(const ValueKey('effect-browser-search')),
      'glow',
    );
    await tester.pump(const Duration(milliseconds: 200));

    final blur = pending['blur'];
    final glow = pending['glow'];
    expect(blur, isNotNull, reason: 'the first query has to have been asked');
    expect(glow, isNotNull, reason: 'the second query has to have been asked');

    // The newer query answers first, the older one afterwards.
    glow!.complete([_entry('glow-1', 'Glow')]);
    await tester.pump();
    blur!.complete([_entry('blur-1', 'Blur')]);
    await tester.pump();

    expect(
      find.text('Glow'),
      findsOneWidget,
      reason: 'the list must show what the box is asking for',
    );
    expect(
      find.text('Blur'),
      findsNothing,
      reason:
          'the older read belongs to a query the panel is no longer showing; '
          'letting it write the list is the defect',
    );
  });

  testWidgets('an older read failing does not replace a newer answer', (
    tester,
  ) async {
    final pending = <String, Completer<List<EffectCatalogEntryView>>>{};
    Future<List<EffectCatalogEntryView>> load({
      required String query,
      String? category,
    }) {
      final completer = Completer<List<EffectCatalogEntryView>>();
      pending[query] = completer;
      return completer.future;
    }

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 400,
            height: 700,
            child: EffectBrowserPanel(
              onApply: (_) async {},
              onApplyTransition: (_) async {},
              loadEntries: load,
              loadSwatch:
                  ({
                    required String id,
                    required int width,
                    required int height,
                  }) async => EffectPreviewView(
                    ok: false,
                    code: 'unsupported',
                    message: 'no swatch in this lane',
                    png: Uint8List(0),
                    width: 96,
                    height: 54,
                  ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    pending.clear();

    await tester.enterText(
      find.byKey(const ValueKey('effect-browser-search')),
      'blur',
    );
    await tester.pump(const Duration(milliseconds: 200));
    await tester.enterText(
      find.byKey(const ValueKey('effect-browser-search')),
      'glow',
    );
    await tester.pump(const Duration(milliseconds: 200));

    pending['glow']!.complete([_entry('glow-1', 'Glow')]);
    await tester.pump();
    pending['blur']!.completeError(StateError('the older read failed'));
    await tester.pump();

    expect(find.text('Glow'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('effect-browser-error')),
      findsNothing,
      reason:
          'a failure belongs to the query it was raised for; a stale one must '
          'not put an error over a list that is newer than it',
    );
  });
}

EffectCatalogEntryView _entry(String id, String label) =>
    EffectCatalogEntryView(
      id: id,
      label: label,
      category: 'stylize',
      categoryLabel: 'Stylize',
      target: 'both',
      summary: label,
      tags: const [],
      parameters: const [],
    );
