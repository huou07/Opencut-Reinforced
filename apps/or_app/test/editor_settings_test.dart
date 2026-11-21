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
