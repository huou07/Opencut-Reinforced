// The browser copy of the editor's preferences, exercised in a browser.
//
// `@TestOn('browser')` is the point of the file: `localStorage` has no meaning on
// a VM, and a lane that cannot run where the code runs proves nothing. Run it with
// `flutter test --platform chrome test/editor_settings_web_test.dart`.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/editor_settings.dart';
import 'package:or_app/production/editor_settings_factory.dart';
import 'package:or_app/production/editor_settings_factory_web.dart';
import 'package:web/web.dart' as web;

void main() {
  setUp(() => web.window.localStorage.removeItem(editorSettingsStorageKey));
  tearDown(() => web.window.localStorage.removeItem(editorSettingsStorageKey));

  test('the browser surface is on until a person turns it off', () async {
    final store = defaultEditorSettingsStore();

    final fresh = await store.load();
    expect(fresh.remoteWebAutoStart, isTrue);
    expect(fresh.remoteWebPort, 8737);

    await store.save(
      fresh.copyWith(remoteWebAutoStart: false, remoteWebPort: 9050),
    );
    final again = await defaultEditorSettingsStore().load();
    expect(again.remoteWebAutoStart, isFalse);
    expect(again.remoteWebPort, 9050);
  });

  test('a stored value from before the keys existed is read as on', () async {
    web.window.localStorage.setItem(
      editorSettingsStorageKey,
      '{"version": 5, "simple_mode": true}',
    );
    final settings = await defaultEditorSettingsStore().load();
    expect(settings.remoteWebAutoStart, isTrue);
    expect(settings.remoteWebPort, 8737);
  });

  test('a value that cannot be read is a default, not a refusal', () async {
    web.window.localStorage.setItem(editorSettingsStorageKey, 'not json');
    expect((await defaultEditorSettingsStore().load()).showInspector, isFalse);
  });
}
