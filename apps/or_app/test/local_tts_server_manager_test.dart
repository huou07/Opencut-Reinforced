import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/local_tts_server_manager.dart';
import 'package:or_app/production/local_tts_service.dart';
import 'package:or_app/support/host_platform.dart';
import 'package:path/path.dart' as p;

void main() {
  test('every bundled engine is declared without a shell recipe', () {
    final vieneu = localTtsEngines.firstWhere(
      (engine) => engine.id == 'vieneu',
    );
    expect(vieneu.installable, isTrue);
    expect(vieneu.startable, isTrue);
    expect(vieneu.baseUrl, LocalTtsService.defaultBaseUrl);
    expect(vieneu.installArguments, isNotEmpty);
    expect(vieneu.startArguments, isNotEmpty);

    final custom = localTtsEngines.firstWhere(
      (engine) => engine.id == 'custom',
    );
    expect(custom.installable, isFalse);
    expect(custom.startable, isFalse);
    expect(localTtsEngines.map((engine) => engine.id).toSet(), hasLength(2));
  });

  test('engine folders live under the host application data folder', () async {
    final support = await Directory.systemTemp.createTemp('or-tts-support-');
    addTearDown(() => support.delete(recursive: true));
    final manager = LocalTtsServerManager(
      supportDirectory: () async => support,
    );
    addTearDown(manager.dispose);

    final directory = await manager.engineDirectory('vieneu');
    expect(directory.path, p.join(support.path, 'tts', 'vieneu'));
  });

  test(
    'a simulated Windows host keeps engine data under the support folder',
    () async {
      const windows = HostPlatform(
        isWindows: true,
        isMacOS: false,
        isLinux: false,
        environment: {
          'USERPROFILE': r'C:\Users\ana',
          'LOCALAPPDATA': r'C:\Users\ana\AppData\Local',
        },
        executablePath: r'C:\or\or_app.exe',
      );
      final support = await Directory.systemTemp.createTemp('or-tts-win-');
      addTearDown(() => support.delete(recursive: true));
      final manager = LocalTtsServerManager(
        platform: windows,
        supportDirectory: () async => support,
      );
      addTearDown(manager.dispose);

      final directory = await manager.engineDirectory('vieneu');
      expect(directory.path, windows.join(support.path, 'tts', 'vieneu'));
      // The shared canonical root is the application support folder (Rust's
      // `app_support_root`), not the app-data folder the older build used.
      expect(directory.path, isNot(startsWith(windows.appDataDirectory)));
    },
  );

  test(
    'a legacy engine folder is migrated into the shared support root',
    () async {
      final root = await Directory.systemTemp.createTemp('or-tts-migrate-');
      addTearDown(() => root.delete(recursive: true));
      final support = Directory(
        p.join(root.path, 'share', 'io.github.huou07.or_app'),
      );
      final dataHome = Directory(
        p.join(root.path, 'share', 'opencut-reinforced'),
      );
      await support.create(recursive: true);
      final legacy = Directory(p.join(dataHome.path, 'tts', 'vieneu'));
      await legacy.create(recursive: true);
      await File(p.join(legacy.path, 'pyproject.toml'))
          .writeAsString('[project]\n');
      await Directory(p.join(legacy.path, '.venv')).create();

      final host = HostPlatform(
        isWindows: false,
        isMacOS: false,
        isLinux: true,
        environment: {
          'HOME': root.path,
          'XDG_DATA_HOME': p.join(root.path, 'share'),
          'PATH': '/usr/bin:/bin',
        },
        executablePath: '/opt/opencut-reinforced/or_app',
      );
      final manager = LocalTtsServerManager(
        platform: host,
        supportDirectory: () async => support,
      );
      addTearDown(manager.dispose);

      final canonical = await manager.engineDirectory('vieneu');
      expect(canonical.path, p.join(support.path, 'tts', 'vieneu'));
      expect(
        File(p.join(canonical.path, 'pyproject.toml')).existsSync(),
        isTrue,
      );
      expect(Directory(p.join(canonical.path, '.venv')).existsSync(), isTrue);
      expect(legacy.existsSync(), isFalse, reason: 'moved, not duplicated');
      final engine = localTtsEngines.firstWhere(
        (engine) => engine.id == 'vieneu',
      );
      expect(await manager.isInstalled(engine), isTrue);
    },
  );

  test('the engine archive URL follows the repository ref', () {
    final vieneu = localTtsEngines.firstWhere(
      (engine) => engine.id == 'vieneu',
    );
    expect(vieneu.repositoryRef, 'main');
    expect(
      ttsEngineArchiveUrl(vieneu.repository, vieneu.repositoryRef),
      'https://github.com/pnnbao97/VieNeu-TTS/archive/refs/heads/main.tar.gz',
    );
    expect(
      ttsEngineArchiveUrl(vieneu.repository, ''),
      'https://github.com/pnnbao97/VieNeu-TTS/archive/refs/heads/main.tar.gz',
    );
    expect(ttsEngineArchiveUrl('https://example.com/x/y', 'main'), isNull);
    expect(ttsEngineArchiveUrl('', 'main'), isNull);
  });

  test(
    'a source tree without its uv virtual environment is not installed',
    () async {
      final support = await Directory.systemTemp.createTemp('or-tts-half-');
      addTearDown(() => support.delete(recursive: true));
      final manager = LocalTtsServerManager(
        supportDirectory: () async => support,
      );
      addTearDown(manager.dispose);
      final engine = localTtsEngines.firstWhere(
        (engine) => engine.id == 'vieneu',
      );
      final directory = await manager.engineDirectory('vieneu');
      await directory.create(recursive: true);
      await File(p.join(directory.path, 'pyproject.toml'))
          .writeAsString('[project]\n');
      expect(await manager.isInstalled(engine), isFalse);
      await Directory(p.join(directory.path, '.venv')).create();
      expect(await manager.isInstalled(engine), isTrue);
    },
  );

  test('selecting an engine reports the new selection', () {
    final manager = LocalTtsServerManager(
      supportDirectory: () async => Directory.systemTemp,
    );
    addTearDown(manager.dispose);
    var notifications = 0;
    manager.addListener(() => notifications++);

    manager.selectEngine('custom');
    expect(manager.engineId, 'custom');
    expect(notifications, 1);
    manager.selectEngine('custom');
    expect(notifications, 1);
  });

  test('the VieNeu recipe prunes the packages its server never imports', () {
    final vieneu = localTtsEngines.firstWhere(
      (engine) => engine.id == 'vieneu',
    );
    // The CPU inference server loads numpy/onnxruntime/sea_g2p/tokenizers/
    // fastapi/uvicorn/huggingface_hub; the gradio UI and audio-analysis stack
    // are not imported (measured 2026-12-29: 950 MB -> 291 MB .venv).
    for (final package in [
      'gradio',
      'llvmlite',
      'scipy',
      'pandas',
      'scikit-learn',
      'sympy',
    ]) {
      expect(vieneu.prunePackages, contains(package));
    }
    expect(vieneu.prunePackages, isNot(contains('numpy')));
    expect(vieneu.prunePackages, isNot(contains('onnxruntime')));
    expect(vieneu.prunePackages, isNot(contains('fastapi')));
  });

  test('a missing command is refused instead of started', () async {
    final manager = LocalTtsServerManager(
      supportDirectory: () async => Directory.systemTemp,
    );
    addTearDown(manager.dispose);
    final custom = localTtsEngines.firstWhere(
      (engine) => engine.id == 'custom',
    );

    await manager.start(custom);
    expect(manager.running, isFalse);
    expect(manager.error, isNotNull);
    expect(manager.error, contains('command'));
  });

  test('uv bootstrapped into ~/.local/bin is found without restarting', () {
    final home = Directory.systemTemp.createTempSync('or-tts-uv-home-');
    addTearDown(() => home.deleteSync(recursive: true));
    final localBin = Directory(p.join(home.path, '.local', 'bin'))
      ..createSync(recursive: true);
    final uv = File(p.join(localBin.path, 'uv'))
      ..writeAsStringSync('#!/bin/sh\n');
    // The uv installer writes into `$HOME/.local/bin`; a desktop launch's PATH
    // (typically /usr/bin:/bin) does not include it, so the lookup must fall
    // back to the per-user bin folder — and read the filesystem again, so the
    // binary is found right after the bootstrap with no restart.
    final host = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': home.path, 'PATH': '/usr/bin:/bin'},
      executablePath: '/opt/opencut-reinforced/or_app',
    );
    expect(host.findExecutable('uv'), uv.path);
    expect(
      host.searchDirectories,
      contains(p.join(home.path, '.local', 'bin')),
    );
  });

  test(
    'the shared app-support folder is where Rust keeps TTS engines',
    () async {
      // Dart and the Rust web host both keep `tts/<id>` under the application
      // support folder: `$XDG_DATA_HOME/io.github.huou07.or_app/tts/<id>` on Linux.
      final support = Directory.systemTemp.createTempSync('or-tts-shared-');
      addTearDown(() => support.deleteSync(recursive: true));
      final manager = LocalTtsServerManager(
        supportDirectory: () async => support,
      );
      addTearDown(manager.dispose);
      final directory = await manager.engineDirectory('vieneu');
      expect(directory.path, p.join(support.path, 'tts', 'vieneu'));
    },
  );
}
