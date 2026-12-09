import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/editor_settings.dart';

void main() {
  test('the inspector starts hidden and the preference round-trips', () async {
    final directory = await Directory.systemTemp.createTemp(
      'or-editor-settings-',
    );
    addTearDown(() => directory.delete(recursive: true));
    final store = EditorSettingsStore(supportDirectory: () async => directory);

    expect((await store.load()).showInspector, isFalse);
    await store.save(const EditorSettings(showInspector: true));
    expect((await store.load()).showInspector, isTrue);
    await store.save(const EditorSettings());
    expect((await store.load()).showInspector, isFalse);
  });

  test('the browser surface is on until a person turns it off', () async {
    final directory = await Directory.systemTemp.createTemp('or-editor-web-');
    addTearDown(() => directory.delete(recursive: true));
    final store = EditorSettingsStore(supportDirectory: () async => directory);
    final file = File(
      '${directory.path}${Platform.pathSeparator}editor-settings.json',
    );

    // A file that predates the keys: a person who never opened Settings gets the
    // surface, because that is the state the release ships in.
    await file.writeAsString('{"version": 5, "simple_mode": true}');
    final upgraded = await store.load();
    expect(upgraded.remoteWebAutoStart, isTrue);
    expect(upgraded.remoteWebPort, 8737);

    // Turning the row off has to outlive the window, or the switch is a lie.
    await store.save(
      (await store.load()).copyWith(
        remoteWebAutoStart: false,
        remoteWebPort: 9050,
      ),
    );
    final reopened = await EditorSettingsStore(
      supportDirectory: () async => directory,
    ).load();
    expect(reopened.remoteWebAutoStart, isFalse);
    expect(reopened.remoteWebPort, 9050);
  });

  test('a corrupt settings file falls back to the default', () async {
    final directory = await Directory.systemTemp.createTemp('or-editor-bad-');
    addTearDown(() => directory.delete(recursive: true));
    await File('${directory.path}${Platform.pathSeparator}editor-settings.json')
        .writeAsString('not json');
    final store = EditorSettingsStore(supportDirectory: () async => directory);
    expect((await store.load()).showInspector, isFalse);
  });

  test(
    'one store is the authority, so a later change keeps an earlier pin',
    () async {
      // Three surfaces write one file. The Performance panel pins an encoder, then
      // the editor flips a guide; a caller that merged into a copy it read earlier
      // would write the file back without the pin.
      var saved = const EditorSettings();
      final store = EditorSettingsStore(
        loader: () async => saved,
        saver: (settings) async => saved = settings,
      );
      await store.load();
      await store.update(
        (current) => current.withPreferredH264Encoder('h264_vaapi'),
      );
      await store.update((current) => current.copyWith(showGuides: true));
      expect(saved.preferredH264Encoder, 'h264_vaapi');
      expect(saved.showGuides, isTrue);
      expect(store.lastKnown?.showGuides, isTrue);
    },
  );

  test('an update without a prior load reads the file first', () async {
    var saved = const EditorSettings(
      graphicsBackend: 'vulkan',
      hardwareFingerprint: 'cpu=M5',
    );
    final store = EditorSettingsStore(
      loader: () async => saved,
      saver: (settings) async => saved = settings,
    );
    final next = await store.update(
      (current) => current.copyWith(showInspector: true),
    );
    expect(next.showInspector, isTrue);
    expect(next.graphicsBackend, 'vulkan');
    expect(next.hardwareFingerprint, 'cpu=M5');
    expect(saved.graphicsBackend, 'vulkan');
  });
}
