import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/updates/github_release.dart';
import 'package:or_app/updates/resource_center.dart';
import 'package:or_app/updates/update_installer.dart';
import 'package:or_app/updates/resource_center_panel.dart';

class _FakeResourceService extends ResourceCenterService {
  _FakeResourceService({this.release});

  final GithubRelease? release;
  final RuntimeSnapshot snapshot = const RuntimeSnapshot(
    packaged: true,
    ffmpeg: true,
    speechRuntime: true,
    orCli: true,
    assistantPath: '/Applications/DeepSeek Harness.app',
    bundlePath: '/Applications/Opencut Reinforced.app',
  );
  final openedFiles = <File>[];
  final openedUrls = <String>[];
  int checks = 0;

  @override
  Future<RuntimeSnapshot> inspectRuntime() async => snapshot;

  @override
  Future<GithubRelease?> checkForUpdate(String currentVersion) async {
    checks++;
    return release;
  }

  @override
  Future<GithubReleaseAsset?> updateAsset(GithubRelease release) async =>
      release.macDmg;

  @override
  Future<UpdateInstallResult> installUpdate(File artifact) async =>
      const UpdateInstallResult(message: 'installed', installed: true);

  @override
  Future<Directory> downloadDirectory() async => Directory.systemTemp;

  @override
  Future<File> downloadUpdate(
    GithubRelease release, {
    required Directory directory,
    void Function(int received, int total)? onProgress,
  }) async {
    onProgress?.call(10, 10);
    return File('${directory.path}/Opencut-Reinforced-test.dmg');
  }

  @override
  Future<void> openFile(File file) async => openedFiles.add(file);

  @override
  Future<void> openUrl(String url) async => openedUrls.add(url);
}

const _release = GithubRelease(
  tagName: 'v0.1.2',
  title: 'Opencut Reinforced 0.1.2',
  pageUrl: 'https://github.com/huou07/Opencut-Reinforced/releases/tag/v0.1.2',
  notes: 'A newer build.',
  assets: [
    GithubReleaseAsset(
      name: 'Opencut-Reinforced-0.1.2-arm64.dmg',
      url: 'https://github.com/huou07/Opencut-Reinforced/releases/download/v0.1.2/Opencut-Reinforced-0.1.2-arm64.dmg',
      sizeBytes: 10,
      digest: 'sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
    ),
  ],
);

void main() {
  test('versions compare numerically and ignore tags and build metadata', () {
    expect(compareVersions('v0.1.2', '0.1.1'), greaterThan(0));
    expect(compareVersions('0.1.1+2', '0.1.1'), 0);
    expect(compareVersions('0.1.10', '0.1.9'), greaterThan(0));
    expect(compareVersions('1.0', '0.9.9'), greaterThan(0));
    expect(compareVersions('0.1.1', '0.1.1'), 0);
    expect(isNewerRelease('v0.1.2', '0.1.1'), isTrue);
    expect(isNewerRelease('v0.1.1', '0.1.1+2'), isFalse);
  });

  test('a packaged executable resolves to its Contents directory', () async {
    final root = await Directory.systemTemp.createTemp('or-bundle-test-');
    addTearDown(() => root.delete(recursive: true));
    final macos = Directory(
      '${root.path}/Opencut Reinforced.app/Contents/MacOS',
    );
    await macos.create(recursive: true);
    final executable = File('${macos.path}/or_app');
    await executable.writeAsBytes(const [0]);

    final contents = bundleContentsFor(executable.path);
    expect(contents?.path, endsWith('/Contents'));
    expect(bundleContentsFor('/tmp/not-an-app/or_app'), isNull);
  });

  test('release JSON exposes the macOS asset and its checksum', () {
    final release = GithubRelease.fromJson({
      'tag_name': 'v0.1.2',
      'name': 'Opencut Reinforced 0.1.2',
      'html_url':
          'https://github.com/huou07/Opencut-Reinforced/releases/tag/v0.1.2',
      'body': 'Notes',
      'published_at': '2026-11-01T12:00:00Z',
      'assets': [
        {
          'name': 'Opencut-Reinforced-0.1.2-arm64.dmg',
          'browser_download_url': 'https://github.com/huou07/Opencut-Reinforced/releases/download/v0.1.2/Opencut-Reinforced-0.1.2-arm64.dmg',
          'size': 1234,
          'digest': 'sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
        },
      ],
    });
    expect(release.macDmg?.name, 'Opencut-Reinforced-0.1.2-arm64.dmg');
    expect(release.macDmg?.sizeBytes, 1234);
    expect(release.publishedAt, isNotNull);
  });

  testWidgets('the panel checks for a newer build and downloads it', (
    tester,
  ) async {
    final service = _FakeResourceService(release: _release);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ResourceCenterPanel(
              currentVersion: '0.1.1',
              service: service,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('resource-runtime-status')),
      findsOneWidget,
    );
    expect(find.text('FFmpeg runtime and codecs'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('resource-update-check')));
    await tester.pumpAndSettle();

    expect(service.checks, 1);
    expect(
      find.byKey(const ValueKey('resource-update-status')),
      findsOneWidget,
    );
    expect(find.textContaining('v0.1.2'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('resource-update-download')),
      findsOneWidget,
    );

    await tester.ensureVisible(
      find.byKey(const ValueKey('resource-update-download')),
    );
    await tester.tap(find.byKey(const ValueKey('resource-update-download')));
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('resource-update-open')), findsOneWidget);
    expect(
      find.byKey(const ValueKey('resource-update-downloaded')),
      findsOneWidget,
    );
  });

  testWidgets('a phone at 200 % text keeps every action beside its words', (
    tester,
  ) async {
    // The panel is a column of rows, and each row put a button beside a
    // paragraph. Measured 2026-12-07 at a 320-wide window with a 200 % text
    // setting: `A RenderFlex overflowed by 446 pixels on the right.` on the
    // runtime line, 242 px on the update row and 116 px on the speech-model row
    // — an `OutlinedButton.icon` around two words is 300+ px at that scale, so
    // the words beside it were squeezed to nothing and the button ran off the
    // edge. The action now goes UNDER the words rather than dropping either.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final service = _FakeResourceService(release: _release);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ResourceCenterPanel(
              currentVersion: '0.1.1',
              service: service,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    // Every action is still drawn with its full label.
    expect(find.byKey(const ValueKey('resource-update-check')), findsOneWidget);
    expect(find.text('Check for updates'), findsOneWidget);
    // And the row that carried the longest sentence still says it.
    expect(find.textContaining('public GitHub releases'), findsOneWidget);
  });

  testWidgets('the panel says an installation is current', (tester) async {
    final service = _FakeResourceService(release: _release);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ResourceCenterPanel(
              currentVersion: '0.1.2',
              service: service,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('resource-update-check')));
    await tester.pumpAndSettle();

    expect(find.textContaining('up to date'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('resource-update-download')),
      findsOneWidget,
    );
  });

  test(
    'a desktop package reports the runtime it carries beside its binary',
    () async {
      final directory = await Directory.systemTemp.createTemp('or-runtime-');
      addTearDown(() => directory.delete(recursive: true));
      final suffix = Platform.isWindows ? '.exe' : '';
      for (final name in [
        'ffmpeg',
        'ffprobe',
        'or',
        'whisper-cli',
        'or-whisper-provider',
      ]) {
        await File('${directory.path}/$name$suffix').writeAsBytes(const []);
      }

      final snapshot = await describeRuntime(
        runtimeDirectory: directory,
        bundlePath: '/opt/opencut-reinforced',
        assistantPath: null,
      );

      expect(snapshot.packaged, isTrue);
      expect(snapshot.ffmpeg, isTrue);
      expect(snapshot.orCli, isTrue);
      expect(snapshot.speechRuntime, isTrue);
    },
  );

  test('a runtime install keeps the library links the engine asks for', () async {
    // The whisper archive ships `libwhisper.so.1` as a link to
    // `libwhisper.so.1.9.5`. Copying only regular files installed a runtime that
    // looked complete and could not start: the loader looked for a name that was
    // never written, and the app blamed the media instead.
    final root = await Directory.systemTemp.createTemp('or-runtime-links-');
    addTearDown(() => root.delete(recursive: true));
    final source = Directory('${root.path}/engine')
      ..createSync(recursive: true);
    File('${source.path}/libwhisper.so.1.9.5').writeAsStringSync('engine');
    try {
      await Link('${source.path}/libwhisper.so.1')
          .create('libwhisper.so.1.9.5');
    } on FileSystemException {
      // A Windows account without Developer Mode cannot create a link, so there
      // is no link here to carry across; that host takes the copy-under-the-name
      // branch instead, which the same rule covers.
      markTestSkipped('this host cannot create a symbolic link');
      return;
    }
    final target = Directory('${root.path}/runtime');

    await const ResourceCenterService().addRuntimeTree(source, target);

    final loaded = File('${target.path}/libwhisper.so.1');
    final link = Link('${target.path}/libwhisper.so.1');
    expect(
      loaded.existsSync() || link.existsSync(),
      isTrue,
      reason: 'the linker name must exist in the runtime folder',
    );
    expect(loaded.readAsStringSync(), 'engine');
  });

  test('engine tools the app never runs are not installed', () async {
    // whisper.cpp ships its test, benchmark and quantise binaries in the same
    // archive as `whisper-cli`; the app runs only whisper-cli, the provider and
    // the shared libraries (2026-12-28 survey). They are skipped on copy.
    final root = await Directory.systemTemp.createTemp('or-runtime-trim-');
    addTearDown(() => root.delete(recursive: true));
    final source = Directory('${root.path}/engine')
      ..createSync(recursive: true);
    for (final name in [
      'whisper-cli',
      'or-whisper-provider',
      'libwhisper.so.1.9.5',
      'test-parakeet',
      'test-vad-full',
      'whisper-bench',
      'whisper-quantize',
      'parakeet-quantize',
      'bench',
      'main',
    ]) {
      File('${source.path}/$name').writeAsStringSync('engine');
    }
    final target = Directory('${root.path}/runtime');

    await const ResourceCenterService().addRuntimeTree(source, target);

    final installed = target
        .listSync()
        .map((entry) => entry.uri.pathSegments.last)
        .toSet();
    expect(installed, contains('whisper-cli'));
    expect(installed, contains('or-whisper-provider'));
    expect(installed, contains('libwhisper.so.1.9.5'));
    for (final skipped in [
      'test-parakeet',
      'test-vad-full',
      'whisper-bench',
      'whisper-quantize',
      'parakeet-quantize',
      'bench',
      'main',
    ]) {
      expect(installed, isNot(contains(skipped)), reason: skipped);
    }
  });

  test('a package without the speech runtime says so instead of claiming it', () async {
    final directory = await Directory.systemTemp.createTemp('or-runtime-');
    addTearDown(() => directory.delete(recursive: true));
    final suffix = Platform.isWindows ? '.exe' : '';
    for (final name in ['ffmpeg', 'ffprobe']) {
      await File('${directory.path}/$name$suffix').writeAsBytes(const []);
    }

    final snapshot = await describeRuntime(
      runtimeDirectory: directory,
      bundlePath: '/opt/opencut-reinforced',
      assistantPath: null,
    );

    expect(snapshot.ffmpeg, isTrue);
    expect(
      snapshot.speechRuntime,
      isFalse,
      reason:
          'the package carries no whisper-cli, so the panel must not claim it',
    );
    expect(snapshot.orCli, isFalse, reason: 'the package carries no or CLI');
  });
}
