import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import '../support/host_platform.dart';
import 'local_tts_service.dart';

/// One local speech server the app can install and run without a terminal.
///
/// An engine is a *recipe*, not a shell script: a repository to clone plus the
/// argument list that installs and starts it. The manager turns those steps
/// into a real process on every host, so a Windows, Linux or macOS user gets the
/// same feature from the same declaration instead of a per-platform command
/// string that only one shell understands.
class LocalTtsEngine {
  const LocalTtsEngine({
    required this.id,
    required this.label,
    required this.description,
    required this.baseUrl,
    this.repository = '',
    this.repositoryRef = '',
    this.installArguments = const ['sync'],
    this.prunePackages = const [],
    this.startArguments = const [],
    this.homepage = '',
  });

  final String id;
  final String label;
  final String description;
  final String baseUrl;

  /// Git URL of the engine. Empty means the engine is already installed and
  /// only [startArguments] are needed, which is the custom-server case.
  final String repository;

  /// Optional branch or tag, cloned shallowly.
  final String repositoryRef;

  /// Arguments for `uv` that prepare the checkout, e.g. `sync`.
  final List<String> installArguments;

  /// Packages the engine's `uv sync` installs that its inference server never
  /// imports (a Gradio web UI, audio-analysis stacks, plotting/ML extras).
  ///
  /// They are uninstalled from the engine's `.venv` right after install: the
  /// VieNeu server (`apps/openai_speech.py`) on CPU loads only numpy,
  /// onnxruntime, sea_g2p, tokenizers, fastapi/uvicorn and huggingface_hub
  /// (measured 2026-12-29: 950 MB `.venv` -> 291 MB with these removed, and
  /// synthesis still answers 200). Optional paths fall back gracefully (for
  /// example librosa is imported inside a try/except with a soundfile+soxr
  /// fallback).
  final List<String> prunePackages;

  /// Arguments for `uv` that start the server, e.g.
  /// `['run', 'python', 'apps/openai_speech.py']`.
  final List<String> startArguments;

  final String homepage;

  /// Whether the app can install this engine. A custom server cannot be
  /// downloaded but can still be started from a command the user provides.
  bool get installable => repository.isNotEmpty;

  /// Whether the engine has a built-in start command.
  bool get startable => startArguments.isNotEmpty;
}

const localTtsEngines = <LocalTtsEngine>[
  LocalTtsEngine(
    id: 'vieneu',
    label: 'VieNeu-TTS (Vietnamese)',
    description:
        'OpenAI-compatible Vietnamese speech with voice cloning. Downloads the '
        'engine on first use; no account or key.',
    baseUrl: LocalTtsService.defaultBaseUrl,
    homepage: 'https://github.com/pnnbao97/VieNeu-TTS',
    repository: 'https://github.com/pnnbao97/VieNeu-TTS.git',
    repositoryRef: 'main',
    installArguments: ['sync'],
    prunePackages: [
      'gradio',
      'gradio_client',
      'llvmlite',
      'numba',
      'scipy',
      'pandas',
      'scikit-learn',
      'sympy',
      'mpmath',
      'pillow',
      'librosa',
      'audioread',
      'joblib',
      'threadpoolctl',
      'pooch',
      'lazy_loader',
      'pydub',
      'ffmpy',
      'groovy',
    ],
    startArguments: ['run', 'python', 'apps/openai_speech.py'],
  ),
  LocalTtsEngine(
    id: 'custom',
    label: 'Custom OpenAI-compatible server',
    description:
        'Any loopback server that answers GET /health and POST /v1/audio/speech. '
        'Choose this for Kokoro, Chatterbox, Piper wrappers or your own engine.',
    baseUrl: LocalTtsService.defaultBaseUrl,
  ),
];

/// Starts, stops and installs the local speech servers OR talks to.
///
/// The engine remains a separate process on loopback, exactly like a server the
/// user started by hand. The manager only removes the terminal step: it runs
/// the engine's documented steps, streams their output into the settings
/// surface, and keeps the child process so Stop really stops it.
/// The GitHub source-archive URL for an engine repository at [repositoryRef].
///
/// Used when the host has no `git`: GitHub's `archive/refs/heads/<ref>.tar.gz`
/// endpoint redirects to codeload and unpacks with one top-level folder that
/// `tar --strip-components=1` removes. Returns null for a repository that is
/// not a GitHub HTTPS URL (the custom server has none).
String? ttsEngineArchiveUrl(String repository, String repositoryRef) {
  var base = repository.trim();
  while (base.endsWith('/')) {
    base = base.substring(0, base.length - 1);
  }
  if (base.endsWith('.git')) {
    base = base.substring(0, base.length - 4);
  }
  const prefix = 'https://github.com/';
  if (!base.startsWith(prefix)) return null;
  final rest = base.substring(prefix.length);
  final parts = rest.split('/');
  if (parts.length != 2 || parts.any((part) => part.isEmpty)) return null;
  final reference = repositoryRef.trim().isEmpty
      ? 'main'
      : repositoryRef.trim();
  return 'https://github.com/${parts[0]}/${parts[1]}/archive/refs/heads/'
      '$reference.tar.gz';
}

bool _isTrustedArchiveHost(String host) =>
    host == 'github.com' ||
    host == 'codeload.github.com' ||
    host == 'objects.githubusercontent.com' ||
    host == 'release-assets.githubusercontent.com' ||
    host.endsWith('.githubusercontent.com');

class LocalTtsServerManager extends ChangeNotifier {
  /// One server per app session: closing the voiceover dialog must not kill a
  /// server the user started, and reopening it must still be able to stop it.
  static final LocalTtsServerManager instance = LocalTtsServerManager();

  LocalTtsServerManager({
    Future<Directory> Function()? supportDirectory,
    HostPlatform? platform,
    this.logLimit = 120,
  }) : _host = platform ?? HostPlatform.current(),
       // ignore: prefer_initializing_formals
       _supportDirectory = supportDirectory;

  final Future<Directory> Function()? _supportDirectory;
  final HostPlatform _host;
  final int logLimit;

  Process? _process;
  StreamSubscription<String>? _stdout;
  StreamSubscription<String>? _stderr;
  final List<String> _log = [];
  bool _running = false;
  bool _busy = false;
  String? _error;
  String _engineId = 'vieneu';

  bool get running => _running;
  bool get busy => _busy;
  String? get error => _error;
  String get engineId => _engineId;
  List<String> get log => List.unmodifiable(_log);
  String get logTail =>
      _log.skip(_log.length > 20 ? _log.length - 20 : 0).join('\n');

  void selectEngine(String id) {
    if (_engineId == id) return;
    _engineId = id;
    _error = null;
    notifyListeners();
  }

  /// The app-data folder for one engine.
  ///
  /// The engine lives under the application **support** folder
  /// (`getApplicationSupportDirectory()/tts/<id>` — on Linux
  /// `$XDG_DATA_HOME/io.github.huou07.or_app/tts/<id>`), the same root the Rust
  /// web host uses (`or_web::tts`). Older builds kept it under the app-data
  /// folder (`opencut-reinforced/tts/<id>`); [`_migrateLegacyEngine`] moves an
  /// already-installed engine into the shared folder once so nothing is lost.
  Future<Directory> engineDirectory(String id) async {
    final custom = _supportDirectory;
    final support = custom != null
        ? await custom()
        : await getApplicationSupportDirectory();
    final canonical = Directory(_host.join(support.path, 'tts', id));
    await _migrateLegacyEngine(id, canonical);
    return canonical;
  }

  Future<void> _migrateLegacyEngine(String id, Directory canonical) async {
    if (await canonical.exists()) return;
    final legacyPath = _host.appDataDirectory.isEmpty
        ? ''
        : _host.join(_host.appDataDirectory, 'tts', id);
    if (legacyPath.isEmpty) return;
    final legacy = Directory(legacyPath);
    if (!await legacy.exists()) return;
    try {
      await canonical.parent.create(recursive: true);
      await legacy.rename(canonical.path);
    } on FileSystemException {
      // Different filesystems: copy first, remove the legacy copy only after
      // the whole tree landed.
      try {
        await _copyTree(legacy, canonical);
        await legacy.delete(recursive: true);
      } on FileSystemException {
        // Leave both copies; the canonical one is what the app reads now.
      }
    }
  }

  Future<void> _copyTree(Directory source, Directory target) async {
    await target.create(recursive: true);
    await for (final entry in source.list(followLinks: false)) {
      final name = entry.uri.pathSegments.where((part) => part.isNotEmpty).last;
      final to = '${target.path}${Platform.pathSeparator}$name';
      if (entry is Directory) {
        await _copyTree(entry, Directory(to));
      } else if (entry is Link) {
        try {
          await Link(to).create(await entry.target());
        } on FileSystemException {
          await File(await entry.resolveSymbolicLinks()).copy(to);
        }
      } else if (entry is File) {
        await entry.copy(to);
      }
    }
  }

  Future<Directory> _ensureEngineDirectory(String id) async {
    final directory = await engineDirectory(id);
    await directory.create(recursive: true);
    return directory;
  }

  /// Whether the engine's source and its `uv` virtual environment are in place.
  ///
  /// The same rule the Rust host applies: `pyproject.toml` plus `.venv`. A
  /// `.git` folder alone (a clone whose `uv sync` never finished, or a
  /// half-extracted archive) is not an installed engine.
  Future<bool> isInstalled(LocalTtsEngine engine) async {
    if (!engine.installable) return true;
    final directory = await engineDirectory(engine.id);
    return await File(_host.join(directory.path, 'pyproject.toml')).exists() &&
        await Directory(_host.join(directory.path, '.venv')).exists();
  }

  /// Clones or downloads the engine and prepares it with `uv`, streaming every
  /// step into the log.
  Future<void> install(LocalTtsEngine engine) async {
    if (_busy || !engine.installable) return;
    _begin();
    try {
      final directory = await _ensureEngineDirectory(engine.id);
      final hasSource =
          await File(_host.join(directory.path, 'pyproject.toml')).exists() ||
          await Directory(_host.join(directory.path, '.git')).exists();
      if (!hasSource) {
        final git = _host.findExecutable('git');
        if (git != null) {
          await _runStep(
            _step(git, [
              'clone',
              '--depth',
              '1',
              if (engine.repositoryRef.isNotEmpty) ...[
                '--branch',
                engine.repositoryRef,
              ],
              engine.repository,
              '.',
            ]),
            workingDirectory: directory,
            timeout: const Duration(minutes: 20),
          );
        } else {
          await _fetchEngineArchive(engine, directory);
        }
      }
      final uv = await _ensureUv();
      if (engine.installArguments.isNotEmpty) {
        await _runStep(
          _step(uv, engine.installArguments),
          workingDirectory: directory,
          timeout: const Duration(minutes: 30),
        );
      }
      if (engine.prunePackages.isNotEmpty) {
        // Best-effort slimming: the engine stays usable when this step fails
        // (the packages are simply still there).
        final python = _host.isWindows
            ? '${directory.path}${Platform.pathSeparator}.venv'
                  '${Platform.pathSeparator}Scripts${Platform.pathSeparator}python.exe'
            : '${directory.path}${Platform.pathSeparator}.venv'
                  '${Platform.pathSeparator}bin${Platform.pathSeparator}python';
        try {
          await _runStep(
            _step(uv, [
              'pip',
              'uninstall',
              '--python',
              python,
              ...engine.prunePackages,
            ]),
            workingDirectory: directory,
            timeout: const Duration(minutes: 5),
          );
        } on Object {
          // Keep whatever was installed; slimming is an optimisation.
        }
      }
    } on LocalTtsException catch (error) {
      _error = error.message;
    } on ProcessException catch (error) {
      _error = error.message;
    } on TimeoutException {
      _error = 'The install did not finish in time.';
    } on Object catch (error) {
      _error = '$error';
    } finally {
      _finish();
    }
  }

  /// Starts the engine, or a shell command the user typed for a custom server.
  /// Downloads the engine's source archive and unpacks it into [directory].
  ///
  /// Used when the host has no `git` (a clean Linux desktop or the Flatpak
  /// sandbox). The archive comes from the repository's GitHub tarball endpoint
  /// (a redirect to codeload, no `git` needed) and is unpacked by the system
  /// `tar` with `--strip-components=1` so the contents land directly in the
  /// engine folder — the same layout `git clone` produces.
  Future<void> _fetchEngineArchive(
    LocalTtsEngine engine,
    Directory directory,
  ) async {
    final url = ttsEngineArchiveUrl(engine.repository, engine.repositoryRef);
    if (url == null) {
      throw LocalTtsException(
        'archive-missing',
        '${engine.label} has no downloadable source archive and Git is not '
            'available on this machine.',
      );
    }
    final tar = _host.findExecutable('tar') ?? (_host.isWindows ? 'tar' : null);
    if (tar == null) {
      throw const LocalTtsException(
        'tar-missing',
        'Installing the speech engine needs tar to unpack its source archive.',
      );
    }
    final temporary = await Directory.systemTemp.createTemp('or-engine-');
    final staging = Directory(
      '${temporary.path}${Platform.pathSeparator}source',
    );
    try {
      await staging.create(recursive: true);
      final archive = File(
        '${temporary.path}${Platform.pathSeparator}${engine.id}.tar.gz',
      );
      _append('downloading $url');
      await _downloadArchive(url, archive);
      await _runStep(
        _step(tar, [
          '-xzf',
          archive.path,
          '--strip-components=1',
          '-C',
          staging.path,
        ]),
        workingDirectory: staging,
        timeout: const Duration(minutes: 5),
      );
      if (!await File(_host.join(staging.path, 'pyproject.toml')).exists()) {
        throw const LocalTtsException(
          'archive-unpack',
          'The speech engine source archive had no pyproject.toml.',
        );
      }
      // Only a complete, checked tree reaches the engine folder: a truncated
      // archive or a failed unpack leaves the engine folder as it was (the
      // staging folder and archive are removed in `finally`).
      await _moveTree(staging, directory);
    } finally {
      try {
        await temporary.delete(recursive: true);
      } on FileSystemException {
        // A leftover temp folder must not hide the real result.
      }
    }
  }

  /// Moves the entries of [source] into [target], replacing same-named entries.
  Future<void> _moveTree(Directory source, Directory target) async {
    await target.create(recursive: true);
    await for (final entry in source.list(followLinks: false)) {
      final name = entry.uri.pathSegments.where((part) => part.isNotEmpty).last;
      final to = _host.join(target.path, name);
      if (entry is Directory) {
        final destination = Directory(to);
        if (await destination.exists()) {
          await _moveTree(entry, destination);
          continue;
        }
        try {
          await entry.rename(to);
        } on FileSystemException {
          await _moveTree(entry, destination);
        }
      } else {
        try {
          await entry.rename(to);
        } on FileSystemException {
          if (entry is File) {
            await entry.copy(to);
            await entry.delete();
          }
        }
      }
    }
  }

  Future<void> _downloadArchive(String url, File destination) async {
    var uri = Uri.parse(url);
    final client = HttpClient();
    IOSink? sink;
    try {
      HttpClientResponse? response;
      for (var redirect = 0; redirect <= 6; redirect++) {
        if (uri.scheme != 'https' || !_isTrustedArchiveHost(uri.host)) {
          throw const LocalTtsException(
            'archive-host',
            'The engine download URL is not a trusted GitHub HTTPS address.',
          );
        }
        final request = await client
            .getUrl(uri)
            .timeout(const Duration(seconds: 20));
        request.followRedirects = false;
        request.headers.set(HttpHeaders.userAgentHeader, 'Opencut-Reinforced');
        response = await request.close().timeout(const Duration(seconds: 30));
        if (response.statusCode >= 300 && response.statusCode < 400) {
          final location = response.headers.value(HttpHeaders.locationHeader);
          if (location == null || redirect == 6) {
            throw const LocalTtsException(
              'archive-redirect',
              'The engine download redirected incorrectly.',
            );
          }
          await response.drain<void>();
          uri = uri.resolve(location);
          continue;
        }
        break;
      }
      if (response == null || response.statusCode != HttpStatus.ok) {
        throw LocalTtsException(
          'archive-http',
          'The engine source download failed with HTTP ${response?.statusCode ?? 0}.',
        );
      }
      sink = destination.openWrite(mode: FileMode.write);
      await for (final chunk in response) {
        sink.add(chunk);
      }
      await sink.flush();
      await sink.close();
      sink = null;
    } finally {
      await sink?.close();
      client.close(force: true);
    }
  }

  Future<void> start(LocalTtsEngine engine, {String command = ''}) async {
    if (_busy || _running) return;
    final custom = command.trim();
    _engineId = engine.id;
    _begin();
    try {
      final directory = await _ensureEngineDirectory(engine.id);
      final Process process;
      if (custom.isNotEmpty) {
        // A user-supplied command is theirs to write, so it keeps the host's
        // own shell. Everything the app generates never needs a shell.
        _append(r'$ $custom');
        final (shell, arguments) = _host.isWindows
            ? ('cmd.exe', ['/c', custom])
            : ('/bin/sh', ['-lc', custom]);
        process = await Process.start(
          shell,
          arguments,
          workingDirectory: directory.path,
          environment: _childEnvironment,
        );
      } else {
        if (engine.startArguments.isEmpty) {
          throw const LocalTtsException(
            'start-command',
            'Enter the command that starts this server.',
          );
        }
        final uv = await _ensureUv();
        _append('\$ ${_format(_step(uv, engine.startArguments))}');
        process = await Process.start(
          uv,
          engine.startArguments,
          workingDirectory: directory.path,
          environment: _childEnvironment,
        );
      }
      _process = process;
      _running = true;
      _stdout = process.stdout
          .transform(utf8.decoder)
          .transform(const LineSplitter())
          .listen(_append);
      _stderr = process.stderr
          .transform(utf8.decoder)
          .transform(const LineSplitter())
          .listen(_append);
      _busy = false;
      notifyListeners();
      unawaited(
        process.exitCode.then((code) {
          if (_process == process) {
            _process = null;
            _running = false;
            _append('[server exited with code $code]');
            notifyListeners();
          }
        }),
      );
    } on LocalTtsException catch (error) {
      _error = error.message;
      _finish();
    } on ProcessException catch (error) {
      _error = error.message;
      _finish();
    } on Object catch (error) {
      _error = '$error';
      _finish();
    }
  }

  Future<void> stop() async {
    final process = _process;
    _process = null;
    _running = false;
    _busy = true;
    notifyListeners();
    try {
      if (process != null) {
        process.kill(ProcessSignal.sigterm);
        await process.exitCode.timeout(
          const Duration(seconds: 4),
          onTimeout: () {
            process.kill(ProcessSignal.sigkill);
            return process.exitCode;
          },
        );
      }
    } finally {
      await _cancelStreams();
      _busy = false;
      notifyListeners();
    }
  }

  void _begin() {
    _busy = true;
    _error = null;
    _log.clear();
    notifyListeners();
  }

  void _finish() {
    _busy = false;
    notifyListeners();
  }

  Map<String, String> get _childEnvironment => {
    ..._host.environment,
    'PYTHONUNBUFFERED': '1',
  };

  /// Resolves `uv`, bootstrapping it through its own installer when the user's
  /// machine has never run it. Both installers place the binary in
  /// `~/.local/bin`, which [HostPlatform] already searches.
  Future<String> _ensureUv() async {
    final existing = _host.findExecutable('uv');
    if (existing != null) return existing;
    _append('uv was not found; installing it for ${_host.name}.');
    if (_host.isWindows) {
      final powershell =
          _host.findExecutable('powershell') ?? _host.findExecutable('pwsh');
      if (powershell == null) {
        throw const LocalTtsException(
          'uv-bootstrap',
          'PowerShell is required to install the speech engine automatically. '
              'Install uv from https://docs.astral.sh/uv and try again.',
        );
      }
      await _runStep(
        _step(powershell, [
          '-NoProfile',
          '-ExecutionPolicy',
          'Bypass',
          '-Command',
          'irm https://astral.sh/uv/install.ps1 | iex',
        ]),
        workingDirectory: await _ensureEngineDirectory(_engineId),
        timeout: const Duration(minutes: 10),
      );
    } else {
      final shell = File('/bin/sh');
      if (!shell.existsSync()) {
        throw const LocalTtsException(
          'uv-bootstrap',
          'Installing the speech engine needs a POSIX shell at /bin/sh.',
        );
      }
      await _runStep(
        _step('/bin/sh', [
          '-c',
          'curl -LsSf https://astral.sh/uv/install.sh | sh',
        ]),
        workingDirectory: await _ensureEngineDirectory(_engineId),
        timeout: const Duration(minutes: 10),
      );
    }
    final installed = _host.findExecutable('uv');
    if (installed == null) {
      throw const LocalTtsException(
        'uv-missing',
        'uv was installed but could not be found. Restart the app and try '
            'again, or install uv manually from https://docs.astral.sh/uv.',
      );
    }
    return installed;
  }

  Future<void> _runStep(
    _Step step, {
    required Directory workingDirectory,
    required Duration timeout,
  }) async {
    await _cancelStreams();
    _append('\$ ${_format(step)}');
    final process = await Process.start(
      step.program,
      step.arguments,
      workingDirectory: workingDirectory.path,
      environment: _childEnvironment,
    );
    _stdout = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(_append);
    _stderr = process.stderr
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(_append);
    final int code;
    try {
      code = await process.exitCode.timeout(timeout);
    } on TimeoutException {
      process.kill(ProcessSignal.sigkill);
      rethrow;
    }
    if (code != 0) {
      throw LocalTtsException(
        'install-failed',
        'The install step exited with code $code.',
      );
    }
  }

  _Step _step(String program, List<String> arguments) =>
      _Step(program, arguments);

  String _format(_Step step) => step.arguments.isEmpty
      ? step.program
      : '${step.program} ${step.arguments.join(' ')}';

  void _append(String line) {
    if (line.isEmpty) return;
    _log.add(line);
    while (_log.length > logLimit) {
      _log.removeAt(0);
    }
    notifyListeners();
  }

  Future<void> _cancelStreams() async {
    await _stdout?.cancel();
    await _stderr?.cancel();
    _stdout = null;
    _stderr = null;
  }

  @override
  void dispose() {
    unawaited(_cancelStreams());
    _process?.kill(ProcessSignal.sigterm);
    super.dispose();
  }
}

class _Step {
  const _Step(this.program, this.arguments);

  final String program;
  final List<String> arguments;
}
