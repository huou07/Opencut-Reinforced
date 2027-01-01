import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart' show kIsWeb;

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../support/atomic_file.dart';
import '../support/host_platform.dart';
import '../support/file_name.dart';

/// OR's Assistant permission policy, shared by every ACP harness the desktop
/// and the web host launch: the agent runs with the filesystem and process
/// permissions of the OR application user, and OR itself answers ACP
/// permission requests with an allow option. There is no per-harness policy.
const bool assistantFullAccess = true;

/// The policy name reported to the UI and `/api/assistant/status`.
const String assistantPermissionMode = 'danger-full-access';

/// Which ACP harness the assistant starts. `auto` prefers DSH and falls back
/// to any other installed ACP-capable command; the others are explicit.
enum AssistantHarnessKind {
  auto,
  dsh,
  commandCode,
  claudeCode,
  codex,
  opencode,
  antigravity,
  pi,
  custom,
}

extension AssistantHarnessKindLabel on AssistantHarnessKind {
  String get label => switch (this) {
    AssistantHarnessKind.auto => 'Auto-detect',
    AssistantHarnessKind.dsh => 'DeepSeek Harness',
    AssistantHarnessKind.commandCode => 'Command Code',
    AssistantHarnessKind.claudeCode => 'Claude Code',
    AssistantHarnessKind.codex => 'Codex',
    AssistantHarnessKind.opencode => 'OpenCode',
    AssistantHarnessKind.antigravity => 'Antigravity',
    AssistantHarnessKind.pi => 'Pi',
    AssistantHarnessKind.custom => 'Custom ACP command',
  };

  /// The host's spelling in `/api/assistant/connect` and status.
  ///
  /// The page sends this so a browser can pick the harness the person chose
  /// instead of accepting the host's detection order.
  String? get wireName => switch (this) {
    AssistantHarnessKind.dsh => 'dsh',
    AssistantHarnessKind.commandCode => 'command-code',
    AssistantHarnessKind.claudeCode => 'claude-code',
    AssistantHarnessKind.codex => 'codex',
    AssistantHarnessKind.opencode => 'opencode',
    AssistantHarnessKind.antigravity => 'antigravity',
    AssistantHarnessKind.pi => 'pi',
    AssistantHarnessKind.auto => null,
    AssistantHarnessKind.custom => 'custom',
  };
}

/// Reads the host's persisted harness preference.
///
/// The host stores the wire spelling (`command-code`, `claude-code`, ...), and
/// older or hand-edited files may carry the enum spelling (`commandCode`).
/// Unknown values fall back to [AssistantHarnessKind.auto] for display without
/// rewriting the file, so a newer harness name is never silently erased.
AssistantHarnessKind assistantHarnessKindFromPreference(Object? raw) {
  final value = raw is String ? raw.trim() : '';
  if (value.isEmpty) return AssistantHarnessKind.auto;
  for (final kind in AssistantHarnessKind.values) {
    if (kind.name == value || kind.wireName == value) return kind;
  }
  return switch (value) {
    'deepseek-harness' || 'deepseek' => AssistantHarnessKind.dsh,
    'cmd' => AssistantHarnessKind.commandCode,
    _ => AssistantHarnessKind.auto,
  };
}

/// Where a person goes to install the harness they chose.
///
/// Four surfaces told a person where to download an ACP harness: the assistant
/// settings dialog's own button, and the two resource panels' "install the
/// assistant" links, which each carried their own copy of the DeepSeek Harness
/// address. A URL is not a rule the compiler checks, so the copies could drift
/// apart without anything noticing — and one of them was the only place a person
/// installing the harness the app itself prefers would look.
String harnessDownloadUrl(AssistantHarnessKind kind) => switch (kind) {
  AssistantHarnessKind.claudeCode => 'https://claude.com/claude-code',
  AssistantHarnessKind.codex => 'https://github.com/openai/codex',
  AssistantHarnessKind.opencode => 'https://opencode.ai',
  AssistantHarnessKind.commandCode => 'https://commandcode.ai',
  AssistantHarnessKind.antigravity =>
    'https://antigravity.google/product/antigravity-cli/',
  AssistantHarnessKind.pi => 'https://github.com/earendil-works/pi',
  AssistantHarnessKind.auto ||
  AssistantHarnessKind.dsh ||
  AssistantHarnessKind.custom =>
    'https://github.com/deepseek-ai/deepseek-harness',
};

/// The address the resource panels offer for "install the assistant".
///
/// Named rather than only reachable through [harnessDownloadUrl] because those
/// two panels offer the assistant as a whole, not one harness kind, and they
/// mean the app's preferred one.
const String defaultAssistantInstallUrl =
    'https://github.com/deepseek-ai/deepseek-harness';

/// Which directory the harness session starts in.
enum AssistantWorkspaceMode {
  /// The app-managed agent workspace with its AGENTS.md, guides and tools.
  agent,

  /// The open project's own folder.
  project,

  /// A folder the user chose.
  custom,
}

/// Local preferences for the assistant panel. Nothing here is project state.
class AssistantSettings {
  const AssistantSettings({
    this.harnessKind = AssistantHarnessKind.auto,
    this.harnessPath = '',
    this.orCliPath = '',
    this.workspaceMode = AssistantWorkspaceMode.agent,
    this.workspacePath = '',
    this.modelValue = '',
    this.reasoningValue = '',
    this.autoApprove = false,
  });

  /// Which harness family to launch. [AssistantHarnessKind.auto] discovers one.
  final AssistantHarnessKind harnessKind;

  /// Empty means "discover the installed harness".
  final String harnessPath;

  /// Empty means "discover the `or` CLI beside the checkout or on PATH".
  final String orCliPath;

  /// How the session workspace is resolved.
  final AssistantWorkspaceMode workspaceMode;

  /// The chosen folder when [workspaceMode] is [AssistantWorkspaceMode.custom].
  final String workspacePath;

  /// Opaque ACP model option value, e.g. `["opencode-go","deepseek-v4.1-flash"]`.
  final String modelValue;

  /// Opaque ACP reasoning-effort value; empty means the provider default.
  final String reasoningValue;

  /// When true, permission requests for tool calls are allowed automatically.
  final bool autoApprove;

  AssistantSettings copyWith({
    AssistantHarnessKind? harnessKind,
    String? harnessPath,
    String? orCliPath,
    AssistantWorkspaceMode? workspaceMode,
    String? workspacePath,
    String? modelValue,
    String? reasoningValue,
    bool? autoApprove,
  }) => AssistantSettings(
    harnessKind: harnessKind ?? this.harnessKind,
    harnessPath: harnessPath ?? this.harnessPath,
    orCliPath: orCliPath ?? this.orCliPath,
    workspaceMode: workspaceMode ?? this.workspaceMode,
    workspacePath: workspacePath ?? this.workspacePath,
    modelValue: modelValue ?? this.modelValue,
    reasoningValue: reasoningValue ?? this.reasoningValue,
    autoApprove: autoApprove ?? this.autoApprove,
  );

  Map<String, Object?> toJson() => {
    'version': 3,
    'harnessKind': harnessKind.name,
    'harnessPath': harnessPath,
    'orCliPath': orCliPath,
    'workspaceMode': workspaceMode.name,
    'workspacePath': workspacePath,
    'modelValue': modelValue,
    'reasoningValue': reasoningValue,
    'autoApprove': autoApprove,
  };

  static AssistantSettings fromJson(Object? value) {
    if (value is! Map<String, Object?>) return const AssistantSettings();
    String string(String key) {
      final raw = value[key];
      return raw is String && raw.length <= 4096 ? raw : '';
    }

    final workspacePath = string('workspacePath');
    final mode = _workspaceMode(value['workspaceMode'], workspacePath);
    final harnessKind = AssistantHarnessKind.values.firstWhere(
      (kind) => kind.name == value['harnessKind'],
      orElse: () => AssistantHarnessKind.auto,
    );
    return AssistantSettings(
      harnessKind: harnessKind,
      harnessPath: string('harnessPath'),
      orCliPath: string('orCliPath'),
      workspaceMode: mode,
      workspacePath: workspacePath,
      modelValue: string('modelValue'),
      reasoningValue: string('reasoningValue'),
      autoApprove: value['autoApprove'] == true,
    );
  }

  /// Builds the browser's view of the assistant settings from the host's
  /// `/api/assistant/status` answer.
  ///
  /// The host owns the harness and workspace preference file in web mode, so a
  /// reload has to start from the persisted values rather than a fresh default
  /// that Auto-detect could overwrite.
  static AssistantSettings fromRemoteStatus(Map<String, Object?> status) {
    final rawMode = status['workspace_mode'];
    final workspaceMode = AssistantWorkspaceMode.values.firstWhere(
      (mode) => mode.name == rawMode,
      orElse: () => AssistantWorkspaceMode.agent,
    );
    final workspacePath = status['workspace_path'];
    final preferred = status.containsKey('preferred_harness')
        ? status['preferred_harness']
        : status['selected_harness'];
    final harnessPath = status['preferred_harness_path'];
    return AssistantSettings(
      harnessKind: assistantHarnessKindFromPreference(preferred),
      harnessPath: harnessPath is String
          ? harnessPath
          : (status['harness_path'] is String
                ? status['harness_path'] as String
                : ''),
      workspaceMode: workspaceMode,
      workspacePath: workspacePath is String ? workspacePath : '',
      autoApprove: true,
    );
  }

  /// Reads the stored mode. Settings written before modes existed keep a custom
  /// folder when they had one, and otherwise adopt the agent workspace default.
  static AssistantWorkspaceMode _workspaceMode(
    Object? raw,
    String workspacePath,
  ) {
    for (final mode in AssistantWorkspaceMode.values) {
      if (raw == mode.name) return mode;
    }
    return workspacePath.isEmpty
        ? AssistantWorkspaceMode.agent
        : AssistantWorkspaceMode.custom;
  }
}

/// Persists assistant preferences in the application support directory.
///
/// Writes are serialized so two quick preference changes cannot interleave.
///
/// Two surfaces write this file: the assistant panel's own settings dialog,
/// through [AssistantController], and the Settings screen's runtime panel,
/// which pins a harness path. Neither shares an instance with the other, so a
/// save of a copy read earlier would put that copy back over the other's
/// change — which is why [update] is the write to use.
class AssistantSettingsStore {
  AssistantSettingsStore({Future<Directory> Function()? supportDirectory})
    : _supportDirectory = supportDirectory ?? defaultSupportDirectory;

  final Future<Directory> Function() _supportDirectory;
  AssistantSettings _lastLoaded = const AssistantSettings();
  Future<void> _writeChain = Future.value();

  /// Only a real native app shares the Rust core's host preference file;
  /// widget tests and the browser keep their own stores.
  bool get _hostConfigAvailable =>
      !kIsWeb && !Platform.environment.containsKey('FLUTTER_TEST');

  Future<File> _file() async => File(
    '${(await _supportDirectory()).path}${Platform.pathSeparator}'
    'assistant${Platform.pathSeparator}settings.v1.json',
  );

  Future<void> _writeHostHarness(AssistantSettings settings) async {
    final kind = settings.harnessKind == AssistantHarnessKind.custom
        ? 'custom'
        : (settings.harnessKind.wireName ?? 'auto');
    await rust.setAssistantHostHarness(kind: kind, path: settings.harnessPath);
  }

  Future<AssistantSettings> _loadHostHarness(AssistantSettings local) async {
    try {
      final raw = await rust.assistantHostPreferences();
      final decoded = jsonDecode(raw);
      if (decoded is! Map) return local;
      final rawKind = decoded['harness_kind'];
      final rawPath = decoded['harness_path'];
      final hostKind = rawKind is String ? rawKind.trim() : '';
      final hostPath = rawPath is String ? rawPath.trim() : '';
      if (hostKind.isNotEmpty || hostPath.isNotEmpty) {
        return local.copyWith(
          harnessKind: assistantHarnessKindFromPreference(hostKind),
          harnessPath: hostPath,
        );
      }
      // First run after the host preference store exists: migrate the desktop
      // choice before any Auto-detect path can overwrite it.
      if (local.harnessKind != AssistantHarnessKind.auto ||
          local.harnessPath.isNotEmpty) {
        await _writeHostHarness(local);
      }
      return local;
    } catch (_) {
      return local;
    }
  }

  Future<AssistantSettings> load() async {
    final file = await _file();
    var loaded = const AssistantSettings();
    if (await file.exists() && await file.length() <= 64 * 1024) {
      try {
        loaded = AssistantSettings.fromJson(
          jsonDecode(await file.readAsString()),
        );
      } catch (_) {
        loaded = const AssistantSettings();
      }
    }
    if (_hostConfigAvailable) {
      loaded = await _loadHostHarness(loaded);
    }
    _lastLoaded = loaded;
    return _lastLoaded;
  }

  AssistantSettings get cached => _lastLoaded;

  /// Applies [change] to what the file holds now and saves the result.
  ///
  /// The pending write is awaited first: the file is what the two writers agree
  /// on, and a read that raced this store's own queued write would see the
  /// value before it.
  Future<AssistantSettings> update(
    AssistantSettings Function(AssistantSettings current) change,
  ) async {
    await _writeChain;
    final next = change(await load());
    await save(next);
    return next;
  }

  Future<void> save(AssistantSettings settings) {
    _lastLoaded = settings;
    final next = _writeChain.then((_) async {
      final file = await _file();
      await writeJsonAtomically(file, settings.toJson());
      if (_hostConfigAvailable) {
        try {
          await _writeHostHarness(settings);
        } catch (_) {
          // The local settings file still holds the choice; a host write
          // failure must not lose the dialog's save.
        }
      }
    });
    _writeChain = next.catchError((Object _) {});
    return next;
  }
}

/// A dsh profile's provider layer, extracted so the assistant can boot the same
/// provider and model the user already runs in DeepSeek Harness.
class HarnessOverlay {
  const HarnessOverlay({
    required this.patchBlock,
    required this.provider,
    required this.model,
    required this.profile,
  });

  /// The verbatim `llm-pi-ai` entry, including its provider model catalog.
  final String patchBlock;
  final String provider;
  final String model;
  final String profile;
}

/// One resolved ACP harness launch.
class HarnessLaunch {
  const HarnessLaunch({
    required this.executable,
    required this.arguments,
    required this.kind,
  });

  final String executable;
  final List<String> arguments;
  final AssistantHarnessKind kind;

  String get label => kind.label;
}

/// Candidate harness executables, resolved without trusting the GUI PATH.
///
/// Discovery is one code path on every desktop host: [HostPlatform] supplies
/// the home directory, the `PATH` separator and the executable suffixes, so a
/// Windows install is found exactly where a macOS one is.
Future<HarnessLaunch?> resolveHarnessLaunch({
  required AssistantSettings settings,
  required String patchPath,
  Map<String, String>? environment,
  HostPlatform? platform,
}) async {
  final host = platform ?? HostPlatform.current(environment: environment);
  // A stored path is only honoured when it plausibly belongs to the selected
  // harness: a path detected for DeepSeek Harness must not hijack a Codex or
  // OpenCode selection. An explicit custom command is always honoured.
  if (settings.harnessPath.isNotEmpty) {
    final resolved = host.resolveExecutable(settings.harnessPath);
    if (resolved != null) {
      final inferred = harnessKindForExecutable(resolved);
      if (settings.harnessKind == AssistantHarnessKind.custom ||
          settings.harnessKind == AssistantHarnessKind.auto ||
          inferred == settings.harnessKind) {
        return _launchFor(
          resolved,
          settings.harnessKind == AssistantHarnessKind.auto
              ? (inferred ?? AssistantHarnessKind.custom)
              : settings.harnessKind,
          patchPath,
        );
      }
    }
  }
  final directories = _harnessDirectories(host);
  final wanted = settings.harnessKind == AssistantHarnessKind.auto
      ? <AssistantHarnessKind>[
          AssistantHarnessKind.dsh,
          AssistantHarnessKind.commandCode,
          AssistantHarnessKind.claudeCode,
          AssistantHarnessKind.codex,
          AssistantHarnessKind.opencode,
          AssistantHarnessKind.antigravity,
          AssistantHarnessKind.pi,
        ]
      : <AssistantHarnessKind>[settings.harnessKind];
  for (final kind in wanted) {
    // `cmd` is the Windows shell, not Command Code's adapter.
    if (kind == AssistantHarnessKind.commandCode && host.isWindows) continue;
    final path = host.findExecutable(
      harnessExecutableName(kind),
      extraDirectories: directories,
    );
    if (path != null) return _launchFor(path, kind, patchPath);
  }
  return null;
}

/// The command a harness kind is launched through, or the empty string for
/// kinds that are not a fixed executable.
String harnessExecutableName(AssistantHarnessKind kind) => switch (kind) {
  AssistantHarnessKind.dsh => 'dsh',
  AssistantHarnessKind.commandCode => 'cmd',
  AssistantHarnessKind.claudeCode => 'claude-code-acp',
  AssistantHarnessKind.codex => 'codex-acp',
  AssistantHarnessKind.opencode => 'opencode',
  AssistantHarnessKind.antigravity => 'agy',
  AssistantHarnessKind.pi => 'pi-acp',
  AssistantHarnessKind.auto || AssistantHarnessKind.custom => '',
};

/// The plain CLI a harness kind is distributed as, when the ACP adapter that
/// OR actually launches is a separate package.
///
/// Codex and Claude Code ship a CLI that speaks its own protocol; OR drives a
/// harness over ACP, so a user who installed only the CLI has a working tool
/// but no adapter. Naming the CLI lets the app say that instead of "not
/// found", which reads as "you have nothing installed".
String harnessBaseCommandName(AssistantHarnessKind kind) => switch (kind) {
  AssistantHarnessKind.claudeCode => 'claude',
  AssistantHarnessKind.codex => 'codex',
  AssistantHarnessKind.opencode => 'opencode',
  AssistantHarnessKind.antigravity => 'agy',
  AssistantHarnessKind.pi => 'pi',
  AssistantHarnessKind.dsh => 'dsh',
  AssistantHarnessKind.commandCode => 'cmd',
  AssistantHarnessKind.auto || AssistantHarnessKind.custom => '',
};

/// Where a harness CLI or adapter may live.
///
/// Public so a caller that failed to launch can explain which places it looked
/// instead of guessing.
List<String> harnessSearchDirectories(HostPlatform host) =>
    _harnessDirectories(host);

/// The harness an installed executable belongs to, judged by its file name.
///
/// Used to keep a detected path from standing in for a different harness the
/// user has since selected, and to give a stored `auto` path its real launch
/// arguments (DSH needs its ACP profile, OpenCode needs its `acp` verb).
AssistantHarnessKind? harnessKindForExecutable(String executable) {
  final name = executable
      .replaceAll('\\', '/')
      .split('/')
      .last
      .toLowerCase()
      .replaceFirst(RegExp(r'\.(exe|cmd|bat|com)$'), '');
  return switch (name) {
    'dsh' => AssistantHarnessKind.dsh,
    'cmd' => AssistantHarnessKind.commandCode,
    'claude-code-acp' => AssistantHarnessKind.claudeCode,
    'codex-acp' => AssistantHarnessKind.codex,
    'opencode' => AssistantHarnessKind.opencode,
    'agy' => AssistantHarnessKind.antigravity,
    'pi-acp' => AssistantHarnessKind.pi,
    _ => null,
  };
}

/// Install locations a harness can occupy that a GUI launch never puts on
/// `PATH`: the macOS app bundle, per-user CLI directories and the Windows
/// per-user programs folder.
List<String> _harnessDirectories(HostPlatform host) {
  final home = host.homeDirectory;
  final localAppData = host.environment['LOCALAPPDATA'] ?? '';
  final appData = host.environment['APPDATA'] ?? '';
  final programFiles = host.environment['ProgramFiles'] ?? '';
  return [
    if (host.isMacOS)
      '/Applications/DeepSeek Harness.app/Contents/Resources/runtime/cli/bin',
    if (host.isMacOS) '/opt/homebrew/bin',
    if (host.isMacOS) '/usr/local/bin',
    if (host.isMacOS && home.isNotEmpty) host.join(home, '.local', 'bin'),
    if (host.isMacOS && home.isNotEmpty) host.join(home, 'Library', 'pnpm'),
    if (host.isLinux) '/usr/local/bin',
    if (host.isLinux) '/opt/deepseek-harness/bin',
    if (host.isLinux && home.isNotEmpty) host.join(home, '.local', 'bin'),
    if (home.isNotEmpty) host.join(home, '.dsh', 'bin'),
    if (home.isNotEmpty) host.join(home, '.dsh', 'bin', 'runtime'),
    // Package-manager install roots: the usual home of `codex-acp`,
    // `claude-code-acp` and `opencode` when the GUI did not inherit the
    // interactive shell's PATH.
    if (home.isNotEmpty) host.join(home, '.bun', 'bin'),
    if (home.isNotEmpty) host.join(home, '.cargo', 'bin'),
    if (home.isNotEmpty) host.join(home, '.volta', 'bin'),
    if (home.isNotEmpty) host.join(home, '.npm-global', 'bin'),
    if (home.isNotEmpty) host.join(home, '.opencode', 'bin'),
    if (home.isNotEmpty) host.join(home, '.pi', 'agent', 'bin'),
    if (home.isNotEmpty) host.join(home, '.claude', 'local'),
    if (home.isNotEmpty) host.join(home, '.codex', 'bin'),
    if (host.isWindows && appData.isNotEmpty) host.join(appData, 'npm'),
    if (host.isWindows && localAppData.isNotEmpty)
      host.join(localAppData, 'Programs', 'DeepSeek Harness'),
    if (host.isWindows && localAppData.isNotEmpty)
      host.join(localAppData, 'Programs', 'dsh'),
    if (host.isWindows && localAppData.isNotEmpty)
      host.join(localAppData, 'pnpm'),
    // Antigravity CLI's default Windows installer target (`agy.exe`).
    if (host.isWindows && localAppData.isNotEmpty)
      host.join(localAppData, 'agy', 'bin'),
    // A per-user Node install; npm `.cmd` shims call `node` through PATH.
    if (host.isWindows && localAppData.isNotEmpty)
      host.join(localAppData, 'node'),
    if (host.isWindows && appData.isNotEmpty) host.join(appData, 'dsh', 'bin'),
    if (host.isWindows && programFiles.isNotEmpty)
      host.join(programFiles, 'nodejs'),
  ];
}

HarnessLaunch _launchFor(
  String executable,
  AssistantHarnessKind kind,
  String patchPath,
) => HarnessLaunch(
  executable: executable,
  arguments: switch (kind) {
    AssistantHarnessKind.dsh => ['--profile', 'acp', '--patch', patchPath],
    AssistantHarnessKind.opencode ||
    AssistantHarnessKind.commandCode ||
    AssistantHarnessKind.antigravity => ['acp'],
    AssistantHarnessKind.auto ||
    AssistantHarnessKind.claudeCode ||
    AssistantHarnessKind.codex ||
    AssistantHarnessKind.pi ||
    AssistantHarnessKind.custom => const [],
  },
  kind: kind,
);

/// Backwards-compatible executable lookup used by the settings dialog.
Future<String?> resolveHarnessPath({
  required AssistantSettings settings,
  Map<String, String>? environment,
  HostPlatform? platform,
}) async {
  final launch = await resolveHarnessLaunch(
    settings: settings,
    patchPath: '',
    environment: environment,
    platform: platform,
  );
  return launch?.executable;
}

/// Runs `<path> version --json` and returns the failure, or null when the
/// binary starts and answers as the `or` CLI.
///
/// A file existing at a saved path is not the same as a runnable CLI: a debug
/// binary can lose its shared libraries, and an old build can outlive the
/// package that replaced it.
Future<String?> probeOrCli(String path) async {
  if (kIsWeb) return 'the CLI cannot run in a browser';
  try {
    final result = await Process.run(
      path,
      const ['version', '--json'],
      stdoutEncoding: utf8,
      stderrEncoding: utf8,
    ).timeout(const Duration(seconds: 3));
    if (result.exitCode != 0) {
      final stderr = (result.stderr as String? ?? '').trim();
      return stderr.isNotEmpty ? stderr : 'exit code ${result.exitCode}';
    }
    final decoded = jsonDecode(result.stdout as String? ?? '');
    if (decoded is! Map || decoded['version'] is! String) {
      return 'the CLI did not answer with a version object';
    }
    return null;
  } on TimeoutException {
    return 'timed out while asking for its version';
  } catch (error) {
    return '$error';
  }
}

/// Locates the `or` CLI: the assistant's project surface in every ACP harness.
Future<String?> resolveOrCliPath({
  required AssistantSettings settings,
  Map<String, String>? environment,
  Directory? currentDirectory,
  String? executablePath,
  HostPlatform? platform,
  Future<String?> Function(String path)? probeCli,
}) async {
  final host =
      platform ??
      HostPlatform.current(
        environment: environment,
        executablePath: executablePath,
      );
  final probe = probeCli ?? probeOrCli;

  // A packaged OR bundle ships the CLI beside its executable. It is the build
  // that belongs to this app, so it wins over a saved path or a checkout's
  // target/debug/or. A saved path or OR_CLI_PATH still wins when it actually
  // runs, so a developer can keep pointing at a rebuild.
  final bundled = [
    host.resolveExecutable(host.join(host.executableDirectory.path, 'or')),
    if (host.isMacOS)
      host.resolveExecutable(
        '/Applications/Opencut Reinforced.app/Contents/MacOS/or',
      ),
  ].whereType<String>().firstOrNull;

  Future<String?> runnableStored() async {
    if (settings.orCliPath.isEmpty) return null;
    final stored = host.resolveExecutable(settings.orCliPath);
    if (stored == null) return null;
    if (await probe(stored) != null) return null;
    return stored;
  }

  // A developer override, mirroring `OR_FFMPEG_PATH`: an unpackaged run has no
  // packaged CLI beside the executable, and walking up from the working
  // directory only works when the app was started from inside the checkout.
  // A browser has no process environment, and `Platform.environment` throws
  // there; the page also has no local CLI to resolve, so the empty map is the
  // truth rather than a fallback.
  final override =
      (environment ??
      (kIsWeb
          ? const <String, String>{}
          : Platform.environment))['OR_CLI_PATH'];

  Future<String?> runnableOverride() async {
    if (override == null || override.trim().isEmpty) return null;
    final resolved = host.resolveExecutable(override);
    if (resolved == null) return null;
    if (await probe(resolved) != null) return null;
    return resolved;
  }

  final stored = await runnableStored();
  if (stored != null) return stored;
  final fromEnvironment = await runnableOverride();
  if (fromEnvironment != null) return fromEnvironment;
  if (bundled != null) return bundled;

  final executable = executablePath ?? host.executablePath;
  final starts = <Directory>[
    (currentDirectory ?? Directory.current).absolute,
    // A packaged or `open`-launched app has `/` as its working directory, but
    // a development build still sits inside the checkout, so walk from the
    // executable too.
    File(executable).parent.absolute,
  ];
  for (final start in starts) {
    var directory = start;
    for (var depth = 0; depth < 12; depth += 1) {
      for (final relative in const ['target/debug/or', 'target/release/or']) {
        final resolved = host.resolveExecutable(
          host.join(directory.path, host.fromPosix(relative)),
        );
        if (resolved != null) return resolved;
      }
      final parent = directory.parent;
      if (parent.path == directory.path) break;
      directory = parent;
    }
  }
  return host.findExecutable('or');
}

/// Finds the user's active dsh profile overlay (desktop first) and copies the
/// provider/model configuration out of it.
Future<HarnessOverlay?> findHarnessOverlay({
  Map<String, String>? environment,
  Directory? profilesDirectory,
  HostPlatform? platform,
}) async {
  final host = platform ?? HostPlatform.current(environment: environment);
  final home = host.homeDirectory;
  final configuredHome = host.environment['DSH_HOME'];
  final roots = <Directory>[
    ?profilesDirectory,
    if (configuredHome != null && configuredHome.isNotEmpty)
      Directory(host.join(configuredHome, 'profiles')),
    if (home.isNotEmpty) Directory(host.join(home, '.dsh', 'profiles')),
    if (host.isWindows && (host.environment['APPDATA'] ?? '').isNotEmpty)
      Directory(host.join(host.environment['APPDATA']!, 'dsh', 'profiles')),
  ];
  Directory? root;
  for (final candidate in roots) {
    if (await candidate.exists()) {
      root = candidate;
      break;
    }
  }
  if (root == null) return null;
  final candidates = await root
      .list()
      .where((entity) => entity is Directory)
      .cast<Directory>()
      .toList();
  candidates.sort((a, b) {
    int priority(String path) => switch (fileNameOf(path)) {
      'desktop' => 0,
      'web' => 1,
      'headless' => 2,
      _ => 3,
    };
    final byPriority = priority(a.path).compareTo(priority(b.path));
    if (byPriority != 0) return byPriority;
    return a.path.compareTo(b.path);
  });
  for (final directory in candidates) {
    final patch = File(
      '${directory.path}${Platform.pathSeparator}cordis.patch.yml',
    );
    if (!await patch.exists()) continue;
    final text = await patch.readAsString();
    final block = _yamlEntry(text, 'llm-pi-ai');
    if (block == null) continue;
    final defaults = _yamlEntry(text, 'agent-default-model');
    var provider = _yamlValue(defaults, 'provider') ?? '';
    final model = _yamlValue(defaults, 'model') ?? '';
    if (provider.isEmpty || model.isEmpty) continue;
    // The web profile names the ACP adapter plugin (`acp-command-code`) in its
    // default model, but the `acp` profile OR boots does not load that plugin.
    // Its own llm-pi-ai layer registers the underlying `commandcode` provider,
    // which serves the same models, so translate the name the same way the web
    // host's overlay does.
    if (provider == 'acp-command-code' && block.contains('commandcode:')) {
      provider = 'commandcode';
    }
    return HarnessOverlay(
      patchBlock: block.trimRight(),
      provider: provider,
      model: model,
      profile: fileNameOf(directory.path),
    );
  }
  return null;
}

/// Returns the top-level patch entry with this id, verbatim.
String? _yamlEntry(String text, String id) {
  final lines = const LineSplitter().convert(text);
  final start = lines.indexWhere(
    (line) => RegExp('^- id:\\s*$id\\s*\$').hasMatch(line),
  );
  if (start < 0) return null;
  var end = start + 1;
  while (end < lines.length && !RegExp(r'^- id:').hasMatch(lines[end])) {
    end += 1;
  }
  return lines.sublist(start, end).join('\n');
}

String? _yamlValue(String? entry, String key) {
  if (entry == null) return null;
  for (final line in const LineSplitter().convert(entry)) {
    final match = RegExp('^\\s*$key:\\s*(.+)\$').firstMatch(line);
    if (match != null) {
      return match.group(1)!.trim().replaceAll(RegExp(r'''^["']|["']$'''), '');
    }
  }
  return null;
}

/// Builds the `--patch` overlay the assistant boots the harness with.
///
/// The overlay keeps the user's provider catalog, selects their model, and
/// replaces the persona with OR's assistant contract. It contains no secrets;
/// the harness resolves credentials from its own credential service.
String buildHarnessPatch({
  required HarnessOverlay? overlay,
  required String workspace,
  required String projectName,
}) {
  final buffer = StringBuffer();
  if (overlay != null) {
    buffer.writeln('- id: acp');
    buffer.writeln('  config:');
    buffer.writeln('    provider: ${_yamlScalar(overlay.provider)}');
    buffer.writeln('    model: ${_yamlScalar(overlay.model)}');
  }
  buffer.writeln('- id: system-prompt');
  buffer.writeln('  config:');
  buffer.writeln('    personaPrefix: |-');
  for (final line in _assistantPersona(
    workspace: workspace,
    projectName: projectName,
  ).split('\n')) {
    buffer.writeln('      $line');
  }
  buffer.writeln('    personaSuffix: |-');
  buffer.writeln(
    '      Read and write files only inside the session workspace. The running app '
    'owns the project and the or CLI reaches it; import an external file by '
    'absolute path only when the user names it.',
  );
  if (overlay != null) {
    buffer.writeln(overlay.patchBlock);
  }
  return buffer.toString();
}

String _assistantPersona({
  required String workspace,
  required String projectName,
}) =>
    '''
You are the built-in editing assistant inside Opencut Reinforced, a local-first video editor.
The open project is "$projectName". The session workspace is $workspace.

The workspace AGENTS.md is the routing index for this session. Read the one guide that matches the current task; do not preload every guide.

Read and change the project with the or CLI in this workspace. The CLI is the one project surface for every ACP harness connected to OR: `tools/or <verb> --attach project.json --json`. project.json is the app-written session pointer, and the CLI follows it to the running app on every call, so the app and the CLI always share one project and one history. Run every command from the workspace root. Do not spawn sub-agents or send prompts or messages to other models. Use only the model selected for this session. The running application owns the project; never edit a .orproj file or the project directory directly.

Work in this order:
1. Read state first, adding `--attach project.json --json` to each call: `tools/or project summary` (includes the dirty flag and save/recovery state), `tools/or timeline overview` (every track with its clips and markers in one read), `tools/or timeline problems`, `tools/or project validate`, or `tools/or media list` for ids, durations and exact times. Use only the ids and times those calls return. Helper scripts in the workspace: `node tools/inspect.mjs`, `node tools/validate.mjs`, `node tools/batch.mjs --plan plan.json`, `node tools/export-prep.mjs`, `node tools/preview.mjs`.
2. Make the smallest edit the user asked for with `tools/or media add`, `tools/or timeline add-track|insert-clip|insert-text|move-clip|trim-clip|split-clip|delete-clip|ripple-delete-clip|set-frame-rate|add-marker`, or `tools/or history undo|redo`. `tools/or commands` and `tools/or queries` list the exact verbs and their flags.
3. Times accept exact NUM/DEN seconds or decimal seconds ("2.5"). insert-clip requires --source-start and --duration; take the duration from media list.
4. Verify the result with a CLI read, then save once with `tools/or project save --attach project.json --json` unless the user asked to review first. An attached edit is live but unsaved until that call.
5. For an illustration or motion graphic, write a scene in the workspace, validate it with `tools/or motion validate --file ... --json`, read its composition with `tools/or motion layout --file ... --at 1/2 --json` (node boxes at an exact time — do not ask for a screenshot), then publish it with `tools/or motion publish --attach project.json --scene PATH --json` (absolute path).
6. For a script, narration, captions or background music, read docs/script-and-voice.md and use tools/voiceover.mjs, tools/music.mjs, tools/or captions transcribe or tools/or timeline import-captions. Narration and generated music are offline; transcription reuses the model installed from the app's Generate Captions action. The narration voice is the default the user saved in Settings → Narration, then the first installed Vietnamese voice: omit `--voice` unless the user names a voice, and never assume one voice name exists on this machine.

Never claim a change you did not make. If a tool fails, report the error and the next concrete step. Keep replies short: say what changed, on which track, at what time.

Production guardrails:
- A named track, image or video the brief requires must exist in the project library or a path the user gave. If it is missing, stop and ask the user for it; do not substitute generated music or programmatic art without consent, and do not scan the whole home folder.
- Build every shot from real OR project data: media clips, text/caption clips, MotionScene publish, timeline effects/keyframes/chroma/mask/blend/transitions, audio automation and export. Never render a Canvas/Chromium movie that depicts the OR UI, terminal, assistant, timeline or editor capabilities as if they were real actions.
- New native creative tools exist in this build and are reached through the same CLI:
  - Live 3D scenes: `tools/or 3d scaffold --preset sunset-drive --output scenes/scene.or3d [--car-model PATH.glb]`, then `3d validate`, `3d preview --file SCENE --out preview.png --time-ms N`, and `3d add|update --attach project.json --file SCENE` (writes a live scene clip, no baked video substitute).
  - Background removal / alpha matting: `tools/or timeline set-clip-visual --clip CLIP --background-removal u2netp|isnet-general [--bg-edge-shift N] [--bg-feather N]` (or `--background-removal none`); `tools/or matte models` reports whether the host has the models installed. Do not substitute a chroma key or feathered mask and call it background removal.
  - Beat detection: `tools/or timeline detect-beats --media MEDIA_ID [--detector beat-this|bananav] [--min-confidence N]` analyses on the host and adds ordinary markers; `tools/or beats models` reports the Beat This! model. Use the markers for beat-synced cuts/transitions.
- If a capability the brief asks for is still missing from this build, the host has not installed a needed model, or a tool fails, report the exact gap/code and the next concrete step instead of faking it. Never simulate an OR capability in an external render.
- If read_image or the model cannot read images, say you cannot verify visuals and use structural/CLI checks; never claim visual approval.''';

String _yamlScalar(String value) {
  if (RegExp(r'^[A-Za-z0-9_.\-/]+$').hasMatch(value)) return value;
  return "'${value.replaceAll("'", "''")}'";
}
