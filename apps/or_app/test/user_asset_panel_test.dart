import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/user_asset_panel.dart';

UserAssetEntry _entry({
  String id = 'front-door-knock',
  String label = 'Front door knock',
  String state = 'intact',
  String stateMessage = '',
  bool needsCredit = true,
  bool commercialUse = true,
}) => UserAssetEntry(
  id: id,
  label: label,
  kind: 'sound_effect',
  summary: 'A single knock.',
  licence: 'MIT',
  commercialUse: commercialUse,
  needsCredit: needsCredit,
  attribution: needsCredit ? 'Knock by Sam.' : '',
  author: 'Sam',
  origin: 'recorded',
  sha256: 'a' * 64,
  bytes: 5804,
  file: '$id.wav',
  state: state,
  stateMessage: stateMessage,
);

Future<void> _pump(
  WidgetTester tester, {
  required List<UserAssetEntry> entries,
  Future<String?> Function()? pickFile,
  Future<String> Function(String path, UserAssetDraft draft)? addFile,
  Future<String> Function(UserAssetEntry entry)? onRemove,
  Future<List<String>> Function()? credits,
}) async {
  tester.view.physicalSize = const Size(1400, 1400);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: SingleChildScrollView(
          child: UserAssetPanel(
            list: () async => entries,
            pickFile: pickFile,
            addFile: addFile,
            onRemove: onRemove,
            onToggleCredit: credits,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'a file the person added is drawn with its licence and its state',
    (tester) async {
      await _pump(tester, entries: [_entry()]);
      expect(find.byKey(const ValueKey('user-asset-library')), findsOneWidget);
      expect(find.text('Front door knock'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('user-asset-row-front-door-knock')),
        findsOneWidget,
      );
      expect(find.text('Paid videos OK'), findsOneWidget);
      expect(find.text('Credit owed'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('user-asset-state-front-door-knock')),
        findsNothing,
        reason: 'an intact entry must not carry a complaint',
      );
    },
  );

  testWidgets('a phone at 200 % text keeps the add button on the panel', (
    tester,
  ) async {
    // The header's trailing group was a `Row` of a count badge and "Add a file".
    // Measured 2026-12-07 at 320 wide with a 200 % text setting: `A RenderFlex
    // overflowed by 34 pixels on the right.` from `user_asset_panel.dart:174` in
    // a 290 px box — the only way to put a file of your own into the library was
    // drawn past the panel's edge.
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SingleChildScrollView(
            child: UserAssetPanel(
              list: () async => [_entry()],
              pickFile: () async => null,
              addFile: (_, _) async => '',
              onRemove: (_) async => '',
              onToggleCredit: () async => const [],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.byKey(const ValueKey('user-asset-add')), findsOneWidget);
    expect(find.text('Add a file'), findsOneWidget);
  });

  testWidgets('a file that changed says so on its own row', (tester) async {
    await _pump(
      tester,
      entries: [
        _entry(
          id: 'client-logo',
          label: 'Client logo',
          state: 'changed',
          stateMessage:
              'The file in the library folder is not the one that was added, so '
              'the licence line may no longer describe it.',
        ),
      ],
    );
    expect(
      find.byKey(const ValueKey('user-asset-state-client-logo')),
      findsOneWidget,
      reason: 'a listing that said nothing would make silence ambiguous',
    );
    expect(find.text('File changed'), findsOneWidget);
  });

  testWidgets('an empty library says so rather than claiming a failure', (
    tester,
  ) async {
    await _pump(tester, entries: const []);
    expect(find.byKey(const ValueKey('user-asset-empty')), findsOneWidget);
    expect(find.byKey(const ValueKey('user-asset-failure')), findsNothing);
  });

  testWidgets('adding a file asks for its facts and stores nothing on cancel', (
    tester,
  ) async {
    final added = <String>[];
    await _pump(
      tester,
      entries: const [],
      pickFile: () async => '/tmp/knock.wav',
      addFile: (path, draft) async {
        added.add('${draft.name}|${draft.kind}|${draft.licence}');
        return '"${draft.name}" is in your library.';
      },
    );
    await tester.tap(find.byKey(const ValueKey('user-asset-add')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('user-asset-facts-name')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('user-asset-facts-cancel')));
    await tester.pumpAndSettle();
    expect(added, isEmpty, reason: 'cancel must not store anything');
    expect(find.byKey(const ValueKey('user-asset-library')), findsOneWidget);
  });

  testWidgets('the facts a person states are the facts that are stored', (
    tester,
  ) async {
    final added = <String>[];
    await _pump(
      tester,
      entries: const [],
      pickFile: () async => '/tmp/knock.wav',
      addFile: (path, draft) async {
        added.add(
          '${draft.name}|${draft.kind}|${draft.licence}|'
          '${draft.requiresAttribution}|${draft.allowsCommercialUse}|'
          '${draft.attribution}',
        );
        return 'ok';
      },
    );
    await tester.tap(find.byKey(const ValueKey('user-asset-add')));
    await tester.pumpAndSettle();
    // The name defaults to the file's own stem: what the person called the file.
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey('user-asset-facts-name')),
          )
          .controller!
          .text,
      'knock',
    );
    await tester.tap(find.byKey(const ValueKey('user-asset-facts-credit')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('user-asset-facts-attribution')),
      'Knock by Sam.',
    );
    await tester.tap(find.byKey(const ValueKey('user-asset-facts-commercial')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('user-asset-facts-save')));
    await tester.pumpAndSettle();
    expect(
      added,
      ['knock|sound_effect|All rights reserved|true|true|Knock by Sam.'],
      reason:
          'the licence the person stated must be the licence that is stored, '
          'including the facts a shipping decision reads',
    );
    expect(find.byKey(const ValueKey('user-asset-notice')), findsOneWidget);
  });

  // A path this build is handed did not necessarily come from this platform. The
  // defect this lane exists for was invisible on Debian and macOS and failed on
  // Windows: splitting on `Platform.pathSeparator` alone left the whole of
  // `/tmp/knock.wav` in the name, so the library entry was called `/tmp/knock` —
  // and the name is what the store keys on.
  testWidgets(
    'a name is taken from the file whatever separators the path has',
    (tester) async {
      for (final path in const [
        '/tmp/library/knock.wav',
        r'C:\Users\hp\Music\knock.wav',
        r'C:/Users/hp/Music/knock.wav',
      ]) {
        await _pump(
          tester,
          entries: const [],
          pickFile: () async => path,
          addFile: (picked, draft) async => draft.name,
        );
        await tester.tap(find.byKey(const ValueKey('user-asset-add')));
        await tester.pumpAndSettle();
        expect(
          tester
              .widget<TextField>(
                find.byKey(const ValueKey('user-asset-facts-name')),
              )
              .controller!
              .text,
          'knock',
          reason:
              'the last segment is the file, whatever separator precedes it',
        );
        await tester.tap(find.byKey(const ValueKey('user-asset-facts-cancel')));
        await tester.pumpAndSettle();
      }
    },
  );

  testWidgets('removing a row asks the library and says what happened', (
    tester,
  ) async {
    final removed = <String>[];
    await _pump(
      tester,
      entries: [_entry()],
      onRemove: (entry) async {
        removed.add(entry.id);
        return '"${entry.label}" is out of your library.';
      },
    );
    await tester.tap(
      find.byKey(const ValueKey('user-asset-remove-front-door-knock')),
    );
    await tester.pumpAndSettle();
    expect(removed, ['front-door-knock']);
    expect(find.byKey(const ValueKey('user-asset-notice')), findsOneWidget);
  });

  testWidgets(
    'the credits an entry owes can be read without leaving the panel',
    (tester) async {
      await _pump(
        tester,
        entries: [_entry()],
        credits: () async => ['Knock by Sam.'],
      );
      expect(find.byKey(const ValueKey('user-asset-credits')), findsNothing);
      await tester.tap(find.byKey(const ValueKey('user-asset-credits-toggle')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('user-asset-credits')), findsOneWidget);
      expect(find.text('Knock by Sam.'), findsOneWidget);
    },
  );

  testWidgets(
    'a library that cannot be read says so rather than looking empty',
    (tester) async {
      tester.view.physicalSize = const Size(1400, 1400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Scaffold(
            body: UserAssetPanel(
              list: () async => throw StateError('the bridge is down'),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('user-asset-failure')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('user-asset-empty')),
        findsNothing,
        reason: 'a failed read must not claim the person never added anything',
      );
    },
  );
}
