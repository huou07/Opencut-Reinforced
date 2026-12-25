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
  int bytes = 5804,
  String sha256 =
      '9d57e1a1cbd23656a6177b609c1c3431ab5974633c896de5463b0a091ef7cb8a',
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
    sha256: sha256,
    bytes: bytes,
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
  Future<String> Function(AssetEntry entry)? add,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: AssetCatalogPanel(
            search: _catalogue(entries),
            onShowLicence: licence,
            onAdd: add,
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

  testWidgets('a phone at 200 % text keeps the licence and the add button', (
    tester,
  ) async {
    // Each row put the licence badge and "Add to project" beside the name, the
    // summary and the digest. Measured 2026-12-07 at 320 wide with a 200 % text
    // setting: `A RenderFlex overflowed by 496 pixels on the right.` from
    // `asset_catalog_panel.dart:251` — the two controls that let a person act on
    // an entry were drawn five hundred pixels off their own panel. They now move
    // UNDER the words below 520 px of row.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await _mount(
      tester,
      entries: [_entry()],
      licence: (_) async => 'MIT',
      add: (_) async => 'added',
    );
    expect(tester.takeException(), isNull);
    // Both controls are still drawn, with their whole words.
    expect(find.text('Paid videos OK'), findsOneWidget);
    expect(
      find.byKey(
        const ValueKey('asset-catalog-add-or-sfx-tick'),
        skipOffstage: false,
      ),
      findsOneWidget,
    );
    expect(find.text('Add to project'), findsOneWidget);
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
  testWidgets('a row names the file the catalogue vouches for', (tester) async {
    await _mount(
      tester,
      entries: [
        _entry(id: 'or-sfx-whoosh', label: 'Whoosh', bytes: 67244),
        _entry(
          id: 'or-template-title-card',
          label: 'Title card',
          kind: 'template',
          bytes: 0,
          sha256: '',
        ),
      ],
      add: (_) async => 'added',
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('asset-catalog-file-or-sfx-whoosh')),
          )
          .data,
      startsWith('66 kB · sha256 '),
      reason: 'the size and the digest are what make the row a file',
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(
              const ValueKey('asset-catalog-file-or-template-title-card'),
            ),
          )
          .data,
      'No file: a recipe the editor applies',
    );
    // A recipe has nothing to write, so it offers no button rather than one
    // that fails.
    expect(
      find.byKey(const ValueKey('asset-catalog-add-or-sfx-whoosh')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('asset-catalog-add-or-template-title-card')),
      findsNothing,
    );
  });

  testWidgets('adding an entry says where its bytes went', (tester) async {
    final added = <AssetEntry>[];
    await _mount(
      tester,
      entries: [_entry(id: 'or-sfx-tick', label: 'Tick')],
      add: (entry) async {
        added.add(entry);
        return 'Tick added to the media library. Drag it onto an audio track.';
      },
    );
    await tester.tap(
      find.byKey(const ValueKey('asset-catalog-add-or-sfx-tick')),
    );
    await tester.pumpAndSettle();
    expect(added.map((entry) => entry.id), ['or-sfx-tick']);
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('asset-catalog-notice')))
          .data,
      contains('Drag it onto an audio track'),
    );
  });

  testWidgets('a failed add is reported instead of nothing happening', (
    tester,
  ) async {
    await _mount(
      tester,
      entries: [_entry()],
      add: (_) async => throw StateError('the file could not be written'),
    );
    await tester.tap(
      find.byKey(
        const ValueKey('asset-catalog-add-or-sfx-tick'),
        skipOffstage: false,
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('asset-catalog-notice')))
          .data,
      contains('the file could not be written'),
    );
  });

  testWidgets('a panel without an add action offers no button', (tester) async {
    // The library is also opened by hosts that cannot write a file (no project,
    // no bridge), and a button that cannot work is worse than no button.
    await _mount(tester, entries: [_entry()]);
    expect(
      find.byKey(
        const ValueKey('asset-catalog-add-or-sfx-tick'),
        skipOffstage: false,
      ),
      findsNothing,
    );
  });
}
