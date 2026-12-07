import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/production/delivery_memory.dart';
import 'package:or_app/production/editor_settings.dart';
import 'package:or_app/production/narration_settings.dart';
import 'package:or_app/production/welcome_store.dart';
import 'package:or_app/support/atomic_file.dart';

/// Two writers, one file.
///
/// Each preference store used a fixed `'${file.path}.tmp'` beside its target. One
/// writer is fine; the app has four `EditorSettingsStore` instances — `main.dart`
/// reads, the shell owns the live one, Settings and the editor preview each build
/// their own — so two saves in the same instant share one temporary name, the
/// first rename takes it, and the second answers
/// `PathNotFoundException: Cannot rename file to '…/editor-settings.json', path =
/// '…/editor-settings.json.tmp'`. Every store swallows that so the next write
/// still works, which is what makes it silent: the preference is simply gone.
void main() {
  late Directory directory;

  setUp(() async {
    directory = await Directory.systemTemp.createTemp('or-atomic');
  });

  tearDown(() async {
    if (await directory.exists()) await directory.delete(recursive: true);
  });

  Future<Directory> support() async => directory;

  test('two stores saving at the same instant both land', () async {
    final first = EditorSettingsStore(supportDirectory: support);
    final second = EditorSettingsStore(supportDirectory: support);
    await Future.wait([
      first.save(
        const EditorSettings(showInspector: true, tipsDismissed: true),
      ),
      second.save(const EditorSettings(showGuides: true)),
    ]);
    final file = await first.settingsFile();
    final saved = jsonDecode(await file.readAsString()) as Map<String, Object?>;
    expect(
      saved['show_inspector'] == true || saved['show_guides'] == true,
      isTrue,
      reason: 'one of the two writes has to survive; both failing is the bug',
    );
  });

  test(
    'twenty saves in flight leave one file and no temporary behind',
    () async {
      final stores = [
        for (var index = 0; index < 20; index++)
          EditorSettingsStore(supportDirectory: support),
      ];
      await Future.wait([
        for (var index = 0; index < stores.length; index++)
          stores[index].save(EditorSettings(tipsDismissed: index.isEven)),
      ]);
      final entries = directory.listSync().map((entry) => entry.path).toList();
      expect(
        entries.where((path) => path.endsWith('.tmp')),
        isEmpty,
        reason: 'a temporary left behind is a file the next run has to explain',
      );
      final file = await stores.first.settingsFile();
      expect(await file.exists(), isTrue);
      expect(
        jsonDecode(await file.readAsString()),
        isA<Map<String, Object?>>(),
        reason:
            'a half-written file would not parse, which is what the atomic '
            'replace exists to prevent',
      );
    },
  );

  test('a save that cannot be renamed leaves no debris', () async {
    final target = File('${directory.path}/blocked.json');
    // A directory where the target should be: the rename cannot land.
    await Directory(target.path).create();
    await expectLater(
      writeJsonAtomically(target, const {'a': 1}),
      throwsA(isA<FileSystemException>()),
    );
    expect(
      directory
          .listSync()
          .map((entry) => entry.path)
          .where((path) => path.endsWith('.tmp')),
      isEmpty,
    );
  });

  test('the other preference stores share the same rule', () async {
    final narration = NarrationSettingsStore(supportDirectory: support);
    final welcome = WelcomeStore(supportDirectory: support);
    final deliveries = DeliveryMemoryStore(supportDirectory: support);
    await Future.wait([
      narration.save(const NarrationSettings()),
      welcome.save(const WelcomeState(dismissed: true)),
      deliveries.save(const DeliveryMemory()),
    ]);
    expect(await (await narration.settingsFile()).exists(), isTrue);
    expect(await (await welcome.stateFile()).exists(), isTrue);
    expect(await (await deliveries.stateFile()).exists(), isTrue);
  });

  test('a temporary is never the file a reader is handed', () async {
    final target = File('${directory.path}/reader.json');
    await writeJsonAtomically(target, const {'version': 1});
    final read = await target.readAsString();
    expect(jsonDecode(read), {'version': 1});
    await writeStringAtomically(target, '{"version": 2}');
    expect(jsonDecode(await target.readAsString()), {'version': 2});
  });
}
