import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/asset_catalog_panel.dart';

/// A catalogue that answers out of order.
///
/// The search box reads on every keystroke with no debounce, so two reads are in
/// flight the moment a person types a second letter, and nothing orders them. A
/// slower earlier query landing last draws the wrong entries under the text the
/// box is showing — the same defect the Effects panel had
/// (`apps/or_app/test/effect_browser_search_test.dart`, evidence §105).
void main() {
  testWidgets('a slow earlier catalogue search does not win', (tester) async {
    final pending = <String, Completer<List<AssetEntry>>>{};
    Future<List<AssetEntry>> search(String text, String kind) {
      final completer = Completer<List<AssetEntry>>();
      pending[text] = completer;
      return completer.future;
    }

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(child: AssetCatalogPanel(search: search)),
        ),
      ),
    );
    await tester.pump();
    pending.clear();

    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      'tick',
    );
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      'click',
    );
    await tester.pump();

    final tick = pending['tick'];
    final click = pending['click'];
    expect(tick, isNotNull, reason: 'the first query has to have been asked');
    expect(click, isNotNull, reason: 'the second query has to have been asked');

    click!.complete([_entry('or-sfx-click', 'Click')]);
    await tester.pump();
    tick!.complete([_entry('or-sfx-tick', 'Tick')]);
    await tester.pump();

    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-click')),
      findsOneWidget,
      reason: 'the list must show what the box is asking for',
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-tick')),
      findsNothing,
      reason:
          'the older read belongs to a query the box has moved past; letting it '
          'write the list is the defect',
    );
  });

  testWidgets('an older read failing does not blank a newer answer', (
    tester,
  ) async {
    final pending = <String, Completer<List<AssetEntry>>>{};
    Future<List<AssetEntry>> search(String text, String kind) {
      final completer = Completer<List<AssetEntry>>();
      pending[text] = completer;
      return completer.future;
    }

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(child: AssetCatalogPanel(search: search)),
        ),
      ),
    );
    await tester.pump();
    pending.clear();

    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      'tick',
    );
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      'click',
    );
    await tester.pump();

    pending['click']!.complete([_entry('or-sfx-click', 'Click')]);
    await tester.pump();
    pending['tick']!.completeError(StateError('the older read failed'));
    await tester.pump();

    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-click')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-failure')),
      findsNothing,
      reason:
          'the failure belongs to a query the box has moved past; reporting it '
          'would tell the person the catalogue is broken when it is not',
    );
  });
}

AssetEntry _entry(String id, String label) => AssetEntry(
  id: id,
  label: label,
  kind: 'sound_effect',
  summary: label,
  tags: const [],
  licence: 'MIT',
  commercialUse: true,
  needsCredit: true,
  attribution: 'A credit line.',
  generated: true,
  sha256: '',
  bytes: 0,
);
