import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/local_tts_server_manager.dart';
import 'package:or_app/support/host_platform.dart';
import 'package:path/path.dart' as p;

/// A Linux host whose PATH has no `git` (the Flatpak / clean-machine case) but
/// has the real `tar` and a fake `uv` that records its calls.
class _NoGitHost extends HostPlatform {
  _NoGitHost({required super.environment, required super.executablePath})
    : super(isWindows: false, isMacOS: false, isLinux: true);

  @override
  String? findExecutable(
    String name, {
    Iterable<String> extraDirectories = const [],
  }) {
    if (name == 'git') return null;
    return super.findExecutable(name, extraDirectories: extraDirectories);
  }
}

class _CannedResponse extends Stream<List<int>> implements HttpClientResponse {
  _CannedResponse(this.bytes);
  final List<int> bytes;
  @override
  int get statusCode => HttpStatus.ok;
  @override
  StreamSubscription<List<int>> listen(
    void Function(List<int> event)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) => Stream<List<int>>.value(bytes).listen(
    onData,
    onError: onError,
    onDone: onDone,
    cancelOnError: cancelOnError,
  );
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _CannedClient implements HttpClient {
  _CannedClient(this.bytes, {this.expectUrl});
  final List<int> bytes;
  final String? expectUrl;
  int requests = 0;
  @override
  Future<HttpClientRequest> getUrl(Uri url) async {
    requests++;
    if (expectUrl != null) expect(url.toString(), expectUrl);
    return _CannedRequest(bytes);
  }

  @override
  void close({bool force = false}) {}
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _CannedRequest implements HttpClientRequest {
  _CannedRequest(this.bytes);
  final List<int> bytes;
  @override
  bool followRedirects = false;
  @override
  final HttpHeaders headers = _CannedHeaders();
  @override
  Future<HttpClientResponse> close() async => _CannedResponse(bytes);
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _CannedHeaders implements HttpHeaders {
  @override
  void set(String name, Object value, {bool preserveHeaderCase = false}) {}
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  late Directory root;
  late Directory home;
  late Directory support;
  late Directory bin;
  late File archive;

  setUp(() async {
    root = await Directory.systemTemp.createTemp('or-tts-tarball-');
    home = Directory(p.join(root.path, 'home'))..createSync(recursive: true);
    support = Directory(p.join(root.path, 'support'))
      ..createSync(recursive: true);
    bin = Directory(p.join(root.path, 'bin'))..createSync(recursive: true);
    // A fake `uv` that behaves like a successful `uv sync` (creates `.venv`)
    // and records the calls so the test can see the step ran.
    final uv = File(p.join(bin.path, 'uv'));
    uv.writeAsStringSync(
      '#!/bin/sh\n'
      'echo "\$@" >> "${p.join(root.path, 'uv-calls.log')}"\n'
      'if [ "\$1" = "sync" ]; then mkdir -p .venv; fi\n'
      'exit 0\n',
    );
    await Process.run('chmod', ['+x', uv.path]);

    final stage = Directory(p.join(root.path, 'stage', 'VieNeu-TTS-main'))
      ..createSync(recursive: true);
    File(p.join(stage.path, 'pyproject.toml')).writeAsStringSync('[project]\n');
    File(p.join(stage.path, 'app.py')).writeAsStringSync('print(1)\n');
    archive = File(p.join(root.path, 'VieNeu-TTS-main.tar.gz'));
    final tar = await Process.run('tar', [
      '-czf',
      archive.path,
      '-C',
      p.join(root.path, 'stage'),
      'VieNeu-TTS-main',
    ]);
    expect(tar.exitCode, 0, reason: '${tar.stderr}');
  });

  tearDown(() async {
    if (root.existsSync()) await root.delete(recursive: true);
  });

  test(
    'a tarball installs the engine with no git on PATH and cleans staging',
    () async {
      final host = _NoGitHost(
        environment: {'HOME': home.path, 'PATH': '${bin.path}:/usr/bin:/bin'},
        executablePath: '/opt/opencut-reinforced/or_app',
      );
      final manager = LocalTtsServerManager(
        platform: host,
        supportDirectory: () async => support,
      );
      addTearDown(manager.dispose);
      final engine = localTtsEngines.firstWhere((e) => e.id == 'vieneu');
      final bytes = await archive.readAsBytes();
      final client = _CannedClient(
        bytes,
        expectUrl: 'https://github.com/pnnbao97/VieNeu-TTS/archive/refs/heads/main.tar.gz',
      );
      await HttpOverrides.runZoned(
        () => manager.install(engine),
        createHttpClient: (_) => client,
      );

      expect(
        manager.error,
        isNull,
        reason: 'install must succeed without git: ${manager.error}',
      );
      expect(client.requests, 1);
      final directory = await manager.engineDirectory('vieneu');
      expect(
        File(p.join(directory.path, 'pyproject.toml')).existsSync(),
        isTrue,
      );
      expect(File(p.join(directory.path, 'app.py')).existsSync(), isTrue);
      expect(await manager.isInstalled(engine), isTrue, reason: 'uv sync ran');
      // No `or-engine-*` staging folder or archive survives the install.
      final leftovers = Directory.systemTemp
          .listSync()
          .whereType<Directory>()
          .where((d) => p.basename(d.path).startsWith('or-engine-'))
          .map((d) => d.path)
          .toList();
      expect(leftovers, isEmpty, reason: 'staging left: $leftovers');
    },
  );

  test(
    'a broken archive leaves no engine tree and no staging folder',
    () async {
      final host = _NoGitHost(
        environment: {'HOME': home.path, 'PATH': '${bin.path}:/usr/bin:/bin'},
        executablePath: '/opt/opencut-reinforced/or_app',
      );
      final manager = LocalTtsServerManager(
        platform: host,
        supportDirectory: () async => support,
      );
      addTearDown(manager.dispose);
      final engine = localTtsEngines.firstWhere((e) => e.id == 'vieneu');
      final bad = <int>[0x6e, 0x6f, 0x74, 0x2d, 0x74, 0x61, 0x72];
      await HttpOverrides.runZoned(
        () => manager.install(engine),
        createHttpClient: (_) => _CannedClient(bad),
      );
      expect(manager.error, isNotNull);
      final directory = await manager.engineDirectory('vieneu');
      expect(
        File(p.join(directory.path, 'pyproject.toml')).existsSync(),
        isFalse,
        reason: 'a failed unpack must not publish a half-extracted tree',
      );
      expect(await manager.isInstalled(engine), isFalse);
      final leftovers = Directory.systemTemp
          .listSync()
          .whereType<Directory>()
          .where((d) => p.basename(d.path).startsWith('or-engine-'))
          .map((d) => d.path)
          .toList();
      expect(leftovers, isEmpty, reason: 'staging left: $leftovers');
    },
  );
}
