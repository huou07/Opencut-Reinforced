import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../support/host_platform.dart';

/// The bundles asset written by `tooling/or-agent-workspace/build.mjs`.
const String agentWorkspaceAssetPath = 'assets/agent_workspace/bundle.json';

/// The folder the assistant uses by default, under application support.
const String agentWorkspaceDirectoryName = 'agent-workspace';

/// Records the installed bundle version so an app upgrade can refresh the
/// framework files without touching the agent's own work.
const String agentWorkspaceManifestName = '.or-workspace.json';

/// One versioned set of workspace framework files.
class AgentWorkspaceBundle {
  const AgentWorkspaceBundle({
    required this.version,
    required this.files,
    this.fingerprint = '',
  });

  final int version;
  final Map<String, String> files;

  /// Content digest of [files], written by the workspace bundler. Refreshes an
  /// existing install when the shipped guides change without a version bump.
  final String fingerprint;

  static AgentWorkspaceBundle fromJson(Object? value) {
    if (value is! Map) {
      throw const FormatException(
        'the agent workspace bundle is not an object',
      );
    }
    final version = value['version'];
    final rawFiles = value['files'];
    final fingerprint = value['fingerprint'];
    if (version is! int ||
        version < 1 ||
        rawFiles is! Map ||
        fingerprint is! String ||
        fingerprint.isEmpty) {
      throw const FormatException('the agent workspace bundle is malformed');
    }
    final files = <String, String>{};
    for (final entry in rawFiles.entries) {
      final path = entry.key;
      final content = entry.value;
      if (path is! String || content is! String) {
        throw const FormatException('an agent workspace file is malformed');
      }
      if (!isSafeWorkspacePath(path)) {
        throw FormatException(
          'the agent workspace bundle has an unsafe path: $path',
        );
      }
      files[path] = content;
    }
    if (files.isEmpty) {
      throw const FormatException('the agent workspace bundle is empty');
    }
    return AgentWorkspaceBundle(
      version: version,
      files: Map.unmodifiable(files),
      fingerprint: fingerprint,
    );
  }
}

/// A relative path inside the workspace: no absolute root, no parent segment and
/// no platform separator, so an asset can never escape the workspace folder.
bool isSafeWorkspacePath(String path) {
  if (path.isEmpty || path.startsWith('/') || path.contains('\\')) return false;
  if (path.contains('\u0000')) return false;
  for (final segment in path.split('/')) {
    if (segment.isEmpty || segment == '.' || segment == '..') return false;
  }
  return true;
}

Future<AgentWorkspaceBundle> loadAgentWorkspaceBundle({
  AssetBundle? assetBundle,
}) async {
  final text = await (assetBundle ?? rootBundle).loadString(
    agentWorkspaceAssetPath,
  );
  return AgentWorkspaceBundle.fromJson(jsonDecode(text));
}

/// The installed agent workspace: its folder, the framework files it owns, and
/// the small runtime files that bind it to the running app.
class AgentWorkspace {
  AgentWorkspace._({required this.directory, required this.bundle});

  final Directory directory;
  final AgentWorkspaceBundle bundle;

  String get path => directory.path;

  /// Installs the bundle into [directory].
  ///
  /// A file is written when it is missing, and every framework file is replaced
  /// when the bundle version changed. Files the agent created (under `work/` or
  /// anywhere else) are never deleted or overwritten because the bundle does not
  /// list them.
  static Future<AgentWorkspace> install({
    required Directory directory,
    required AgentWorkspaceBundle bundle,
  }) async {
    await directory.create(recursive: true);
    final manifest = File(_join(directory.path, agentWorkspaceManifestName));
    var installedVersion = 0;
    var installedFingerprint = '';
    try {
      if (await manifest.exists()) {
        final decoded = jsonDecode(await manifest.readAsString());
        if (decoded is Map && decoded['version'] is int) {
          installedVersion = decoded['version'] as int;
        }
        if (decoded is Map && decoded['fingerprint'] is String) {
          installedFingerprint = decoded['fingerprint'] as String;
        }
      }
    } catch (_) {
      // An unreadable manifest is treated as an absent installation.
    }

    final refresh =
        installedVersion != bundle.version ||
        installedFingerprint != bundle.fingerprint;
    for (final entry in bundle.files.entries) {
      final file = File(_join(directory.path, entry.key));
      if (!refresh && await file.exists()) continue;
      await file.parent.create(recursive: true);
      await file.writeAsString(entry.value);
    }
    for (final name in const ['work', 'scenes']) {
      await Directory(_join(directory.path, name)).create(recursive: true);
    }
    await manifest.writeAsString(
      jsonEncode({
        'version': bundle.version,
        'fingerprint': bundle.fingerprint,
        'file_count': bundle.files.length,
      }),
    );
    return AgentWorkspace._(directory: directory, bundle: bundle);
  }

  /// Records the open project so the agent can name it without calling a tool.
  Future<File> writeProjectMarker({
    required String projectName,
    required String projectPath,
    required String descriptorPath,
  }) => _writeJson('project.json', {
    'version': 1,
    'project_name': projectName,
    'project_path': projectPath,
    'descriptor_path': descriptorPath,
    // The workspace lives directly under application support, so the installed
    // tools can find non-secret app preferences (the narration voice) without
    // guessing a bundle identifier or duplicating a product constant.
    'app_support_path': directory.parent.path,
    // The app-level motion library sits beside the workspace. The CLI resolves
    // it from the pointer it attaches through, so carrying it here is what makes
    // `tools/or motion asset ... --attach project.json` work without --library.
    'motion_library_path':
        '${directory.parent.path}${Platform.pathSeparator}motion-library',
  });

  /// Records the `or` CLI beside the app build for `tools/or`.
  Future<File> writeOrCli(String orCliPath, {HostPlatform? platform}) async {
    await writeOrWrapper(orCliPath, platform: platform);
    return _writeJson('or-cli.json', {'version': 1, 'or_cli_path': orCliPath});
  }

  /// Writes the `tools/or` wrapper in the host's own command format.
  ///
  /// Every platform gets a runnable launcher: a POSIX shell script named
  /// `tools/or`, and a batch shim named `tools/or.cmd` on Windows, which both
  /// `cmd` and PowerShell resolve when the agent types `tools/or`. The file is
  /// regenerated on every connection, so a checkout move or a rebuilt CLI is
  /// picked up without editing the workspace.
  Future<File> writeOrWrapper(
    String orCliPath, {
    HostPlatform? platform,
  }) async {
    final host = platform ?? HostPlatform.current();
    final file = File(
      _join(path, host.isWindows ? 'tools/or.cmd' : 'tools/or'),
    );
    await file.parent.create(recursive: true);
    // Written through a sibling and renamed, because the file is a launcher: a
    // truncating write interrupted mid-connection leaves a zero-byte `tools/or`
    // that exits 0 for every command, and a script cannot tell that apart from
    // a command that changed the project.
    await _writeAtomically(
      file,
      host.isWindows ? _batchShim(orCliPath) : _posixShim(orCliPath),
    );
    if (!host.isWindows) {
      try {
        await rust.setFileExecutable(path: file.path);
      } catch (_) {
        // The wrapper still works through `sh tools/or` if the mode cannot be set.
      }
    }
    return file;
  }

  Future<File> _writeJson(String name, Map<String, Object?> value) async {
    final file = File(_join(path, name));
    await file.parent.create(recursive: true);
    await _writeAtomically(file, jsonEncode(value));
    return file;
  }

  /// Replaces [file] with [content] in one step.
  ///
  /// The runtime files this workspace writes are read by the agent between
  /// connections, so a reader must see either the previous content or the new
  /// content — never a truncated file.
  static Future<void> _writeAtomically(File file, String content) async {
    if (content.isEmpty) {
      throw ArgumentError.value(
        content,
        'content',
        'a workspace file must not be empty',
      );
    }
    final temporary = File('${file.path}.$pid.tmp');
    await temporary.writeAsString(content, flush: true);
    await temporary.rename(file.path);
  }
}

String _join(String root, String relative) =>
    '$root${Platform.pathSeparator}${relative.replaceAll('/', Platform.pathSeparator)}';

/// A POSIX launcher that forwards every argument verbatim.
///
/// The target is checked first: a checkout that was moved or rebuilt leaves the
/// recorded path dead, and `exec` on a missing file would exit 0 in a `sh` that
/// does not stop on error, which reads as a command that did nothing wrong.
String _posixShim(String executable) {
  final quoted = _shellQuote(executable);
  return '#!/bin/sh\n'
      '# Generated by Opencut Reinforced; rewritten on every assistant connection.\n'
      'target=$quoted\n'
      'if [ ! -x "\$target" ]; then\n'
      "  printf 'tools/or: the or CLI is missing at %s\\\\n' \"\$target\" >&2\n"
      '  exit 127\n'
      'fi\n'
      'exec "\$target" "\$@"\n';
}

/// A Windows batch launcher. `%*` forwards the arguments unchanged, and the
/// `rem` line mirrors the POSIX shim's provenance note.
///
/// The bytes are BOM-less UTF-8 whose first two lines are pure ASCII: a
/// byte-order mark makes cmd.exe reject `@echo off`, and `chcp 65001` before
/// any Unicode path makes cmd decode the rest as UTF-8 so a user folder with
/// Vietnamese diacritics works. `%` is doubled because a batch file expands
/// it; the path is quoted in the `if not exist` test, the error line and the
/// invocation — an unquoted path containing `&` or `)` inside the block would
/// end it at that character. `or_os_adapter_winx86` writes the same launcher
/// on connect (`workspace_cli_launcher`).
String _batchShim(String executable) {
  final path = executable.replaceAll('%', '%%');
  return '@echo off\r\n'
      'chcp 65001>nul\r\n'
      'rem Generated by Opencut Reinforced; rewritten on every assistant connection.\r\n'
      'if not exist "$path" (\r\n'
      '  echo tools/or: the or CLI is missing at "$path" 1>&2\r\n'
      '  exit /b 127\r\n'
      ')\r\n'
      '"$path" %*\r\n';
}

String _shellQuote(String value) {
  if (!value.contains(RegExp(r'''[\s'"$`\\!*?()&|;<>]'''))) return value;
  return "'${value.replaceAll("'", "'\\''")}'";
}

/// Installs (or refreshes) the bundled agent workspace under the host's
/// application-support folder (`HostPlatform.appSupportDirectory`, which
/// follows `OR_DATA_ROOT` and is the same tree the Rust bridge's
/// `app_support_root()` resolves).
///
/// Used by the `--headless-web` startup: it runs no Dart controller, so without
/// this the host-backed Assistant would fall back to `$HOME` with no
/// `AGENTS.md` and no `tools/or`. The Rust side writes `tools/or`,
/// `or-cli.json` and `project.json` on connect once the workspace exists.
Future<AgentWorkspace> installAgentWorkspaceInAppSupport({
  Future<Directory> Function()? supportDirectory,
}) async {
  final support = supportDirectory != null
      ? await supportDirectory()
      : await defaultSupportDirectory();
  final bundle = await loadAgentWorkspaceBundle();
  return AgentWorkspace.install(
    directory: Directory(
      '${support.path}${Platform.pathSeparator}$agentWorkspaceDirectoryName',
    ),
    bundle: bundle,
  );
}
