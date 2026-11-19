import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/asset_catalog_panel.dart';

AssetEntry _entry({
  String id = 'or-sfx-tick',
  String label = 'Tick',
  String kind = 'sound_effect',
  String summary = 'A very short high blip.',
  bool commercial = true,
}) {
  return AssetEntry(
    id: id,
    label: label,
    kind: kind,
    summary: summary,
    tags: const ['tick'],
    licence: 'MIT',
    commercialUse: commercial,
    needsCredit: true,
    attribution: 'A credit line.',
    generated: true,
  );
}

/// A catalogue that filters the way the Rust one does: the query narrows, and the
/// kind keeps one section. Written as a real filter rather than a recording stub
/// so a panel that ignored its arguments would return everything.
Future<List<AssetEntry>> Function(String, String) _catalogue(
  List<AssetEntry> entries,
) {
  return (text, kind) async {
    final needle = text.trim().toLowerCase();
    return entries
        .where((entry) => kind.isEmpty || entry.kind == kind)
        .where(
          (entry) =>
              needle.isEmpty ||
              entry.label.toLowerCase().contains(needle) ||
              entry.id.toLowerCase().contains(needle),
        )
        .toList();
  };
}

Future<void> _mount(
  WidgetTester tester, {
  required List<AssetEntry> entries,
  Future<String> Function(String id)? licence,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: AssetCatalogPanel(
            search: _catalogue(entries),
            onShowLicence: licence,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('the panel lists what the catalogue returns', (tester) async {
    await _mount(
      tester,
      entries: [
        _entry(id: 'or-sfx-tick', label: 'Tick'),
        _entry(id: 'or-sfx-whoosh', label: 'Whoosh'),
      ],
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-tick')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-whoosh')),
      findsOneWidget,
    );
    expect(find.text('2'), findsOneWidget);
  });

  testWidgets('a search narrows the list, and clearing it restores every row', (
    tester,
  ) async {
    await _mount(
      tester,
      entries: [
        _entry(id: 'or-sfx-tick', label: 'Tick'),
        _entry(id: 'or-sfx-whoosh', label: 'Whoosh'),
      ],
    );
    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      'whoosh',
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-whoosh')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-tick')),
      findsNothing,
      reason: 'a query must narrow the list, not decorate it',
    );
    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      '',
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-tick')),
      findsOneWidget,
    );
  });

  testWidgets('a kind chip asks the engine for that kind', (tester) async {
    await _mount(
      tester,
      entries: [
        _entry(id: 'or-sfx-tick', label: 'Tick', kind: 'sound_effect'),
        _entry(id: 'or-template-title', label: 'Title', kind: 'template'),
      ],
    );
    await tester.tap(find.byKey(const ValueKey('asset-catalog-kind-template')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-template-title')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-tick')),
      findsNothing,
    );
  });

  testWidgets('an empty result says what to do rather than drawing nothing', (
    tester,
  ) async {
    await _mount(tester, entries: [_entry()]);
    await tester.enterText(
      find.byKey(const ValueKey('asset-catalog-query')),
      'nothing matches this',
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('asset-catalog-empty')), findsOneWidget);
  });

  testWidgets('a failed read is reported, not drawn as an empty catalogue', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AssetCatalogPanel(
            search: (_, _) async => throw StateError('the bridge is down'),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('asset-catalog-failure')), findsOneWidget);
    expect(
      find.byKey(const ValueKey('asset-catalog-empty')),
      findsNothing,
      reason: 'a failure must not look like "this build ships nothing"',
    );
  });

  testWidgets('a licence answer is shown in words a decision can use', (
    tester,
  ) async {
    await _mount(
      tester,
      entries: [_entry()],
      licence: (id) async => 'MIT: credit it · paid videos allowed',
    );
    await tester.tap(
      find.byKey(const ValueKey('asset-catalog-row-or-sfx-tick')),
    );
    await tester.pumpAndSettle();
    final answer = tester.widget<Text>(
      find.byKey(const ValueKey('asset-licence-answer')),
    );
    expect(answer.data, 'MIT: credit it · paid videos allowed');
  });

  testWidgets('an entry that may not be used in a paid video says so', (
    tester,
  ) async {
    await _mount(tester, entries: [_entry(commercial: false)]);
    expect(find.text('Not for paid videos'), findsOneWidget);
    expect(find.text('Paid videos OK'), findsNothing);
  });
}
