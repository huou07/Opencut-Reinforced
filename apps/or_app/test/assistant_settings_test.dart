import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:or_app/assistant/assistant_settings.dart';
import 'package:or_app/support/host_platform.dart';

void main() {
  Future<String?> runnable(String _) async => null;
  Future<String?> broken(String _) async => 'libavutil.so.60: cannot open';

  test('settings round-trip and reject malformed fields', () {
    const settings = AssistantSettings(
      harnessPath: '/opt/dsh',
      orCliPath: '/repo/target/debug/or',
      workspaceMode: AssistantWorkspaceMode.custom,
      workspacePath: '/tmp/workspace',
      modelValue: '["opencode-go","deepseek-v4.1-flash"]',
      reasoningValue: 'high',
      autoApprove: true,
    );
    final decoded = AssistantSettings.fromJson(settings.toJson());
    expect(decoded.harnessPath, settings.harnessPath);
    expect(decoded.modelValue, settings.modelValue);
    expect(decoded.workspaceMode, AssistantWorkspaceMode.custom);
    expect(decoded.workspacePath, '/tmp/workspace');
    expect(decoded.autoApprove, isTrue);
    expect(decoded.harnessKind, AssistantHarnessKind.auto);

    final malformed = AssistantSettings.fromJson({
      'harnessPath': 7,
      'autoApprove': 'yes',
    });
    expect(malformed.harnessPath, '');
    expect(malformed.autoApprove, isFalse);
  });

  test(
    'older settings keep a chosen folder and otherwise use the agent workspace',
    () {
      final chosen = AssistantSettings.fromJson({'workspacePath': '/tmp/old'});
      expect(chosen.workspaceMode, AssistantWorkspaceMode.custom);
      expect(chosen.workspacePath, '/tmp/old');

      final fresh = AssistantSettings.fromJson({});
      expect(fresh.workspaceMode, AssistantWorkspaceMode.agent);

      final invalid = AssistantSettings.fromJson({
        'workspaceMode': 'elsewhere',
      });
      expect(invalid.workspaceMode, AssistantWorkspaceMode.agent);
    },
  );

  test(
    'the desktop overlay supplies the provider catalog and selected model',
    () async {
      final directory = await Directory.systemTemp.createTemp('or-overlay-');
      addTearDown(() => directory.delete(recursive: true));
      final desktop = Directory('${directory.path}/desktop')
        ..createSync(recursive: true);
      File('${desktop.path}/cordis.patch.yml').writeAsStringSync('''
- id: agent-default-model
  config:
    provider: opencode-go
    model: deepseek-v4.1-flash
- id: llm-pi-ai
  name: "@deepseek-ai/dsh-llm-pi-ai"
  config:
    providers:
      opencode-go:
        apiKeyEnv: OPENCODE_GO_API_KEY
        models:
          - id: deepseek-v4.1-flash
            name: DeepSeek V4.1 Flash
- id: web
  config:
    searchProvider: ddg
''');

      final overlay = await findHarnessOverlay(profilesDirectory: directory);
      expect(overlay, isNotNull);
      expect(overlay!.provider, 'opencode-go');
      expect(overlay.model, 'deepseek-v4.1-flash');
      expect(overlay.patchBlock, contains('apiKeyEnv: OPENCODE_GO_API_KEY'));
      expect(overlay.patchBlock, isNot(contains('searchProvider')));

      final patch = buildHarnessPatch(
        overlay: overlay,
        workspace: '/tmp/project',
        projectName: 'Demo',
      );
      expect(patch, contains('- id: acp'));
      expect(patch, contains('provider: opencode-go'));
      expect(patch, contains('model: deepseek-v4.1-flash'));
      expect(patch, contains('- id: system-prompt'));
      expect(patch, contains('tools/or <verb> --attach project.json --json'));
      expect(patch, contains('tools/or project summary'));
      expect(patch, contains('tools/or timeline overview'));
      expect(patch, contains('Do not spawn sub-agents'));
      // The CLI is the one surface: the persona names no MCP tools.
      expect(patch, isNot(contains('mcp__or__')));
      expect(patch, contains('- id: llm-pi-ai'));
      expect(patch, isNot(contains('searchProvider')));
    },
  );

  test(
    'Antigravity and Pi are registered with clean labels and launch args',
    () {
      final labels = {
        for (final kind in AssistantHarnessKind.values) kind: kind.label,
      };
      for (final label in labels.values) {
        expect(label, isNot(contains('(ACP)')));
      }
      expect(labels[AssistantHarnessKind.antigravity], 'Antigravity');
      expect(labels[AssistantHarnessKind.pi], 'Pi');
      expect(labels[AssistantHarnessKind.commandCode], 'Command Code');
      expect(labels[AssistantHarnessKind.claudeCode], 'Claude Code');
      expect(labels[AssistantHarnessKind.codex], 'Codex');
      expect(labels[AssistantHarnessKind.opencode], 'OpenCode');

      expect(AssistantHarnessKind.antigravity.wireName, 'antigravity');
      expect(AssistantHarnessKind.pi.wireName, 'pi');
      expect(harnessExecutableName(AssistantHarnessKind.antigravity), 'agy');
      expect(harnessExecutableName(AssistantHarnessKind.pi), 'pi-acp');
      expect(harnessBaseCommandName(AssistantHarnessKind.antigravity), 'agy');
      expect(harnessBaseCommandName(AssistantHarnessKind.pi), 'pi');
      expect(
        harnessDownloadUrl(AssistantHarnessKind.antigravity),
        contains('antigravity.google'),
      );
      expect(harnessDownloadUrl(AssistantHarnessKind.pi), contains('pi'));
      expect(
        harnessKindForExecutable('/tmp/bin/agy'),
        AssistantHarnessKind.antigravity,
      );
      expect(
        harnessKindForExecutable('C:\\bin\\pi-acp.cmd'),
        AssistantHarnessKind.pi,
      );
    },
  );

  test(
    'Antigravity and Pi are detected and launched with their ACP modes',
    () async {
      final root = await Directory.systemTemp.createTemp('or-harness-new-');
      addTearDown(() => root.delete(recursive: true));
      final bin = Directory('${root.path}/bin')..createSync();
      final host = _localHost(root, bin);
      final agy = File(_binary(host, bin, 'agy'))..writeAsStringSync('');
      final piAcp = File(_binary(host, bin, 'pi-acp'))..writeAsStringSync('');

      final antigravity = await resolveHarnessLaunch(
        settings: const AssistantSettings(
          harnessKind: AssistantHarnessKind.antigravity,
        ),
        patchPath: '${root.path}/agents.patch.yml',
        environment: host.environment,
        platform: host,
      );
      expect(antigravity, isNotNull);
      expect(antigravity!.executable, agy.path);
      expect(antigravity.kind, AssistantHarnessKind.antigravity);
      expect(antigravity.arguments, ['acp']);

      final pi = await resolveHarnessLaunch(
        settings: const AssistantSettings(harnessKind: AssistantHarnessKind.pi),
        patchPath: '${root.path}/agents.patch.yml',
        environment: host.environment,
        platform: host,
      );
      expect(pi, isNotNull);
      expect(pi!.executable, piAcp.path);
      expect(pi.kind, AssistantHarnessKind.pi);
      expect(pi.arguments, isEmpty);

      final missing = await resolveHarnessLaunch(
        settings: const AssistantSettings(
          harnessKind: AssistantHarnessKind.antigravity,
        ),
        patchPath: '${root.path}/agents.patch.yml',
        environment: {'HOME': '${root.path}/empty', 'PATH': ''},
        platform: _localHost(root, Directory('${root.path}/empty/bin')),
      );
      expect(missing, isNull);
    },
  );

  test('a Windows harness path resolves with its .exe suffix', () async {
    final root = await Directory.systemTemp.createTemp('or-harness-win-');
    addTearDown(() => root.delete(recursive: true));
    final harness = File('${root.path}/dsh.exe')..writeAsStringSync('');
    const windows = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {'USERPROFILE': r'C:\Users\ana', 'PATH': ''},
      executablePath: r'C:\or\or_app.exe',
    );

    final launch = await resolveHarnessLaunch(
      settings: AssistantSettings(harnessPath: '${root.path}/dsh'),
      patchPath: '${root.path}/agents.patch.yml',
      environment: windows.environment,
      platform: windows,
    );
    expect(launch, isNotNull);
    expect(launch!.executable, harness.path);
    expect(launch.kind, AssistantHarnessKind.dsh);
  });

  test(
    'Windows harness search includes the Antigravity CLI default folder',
    () {
      const windows = HostPlatform(
        isWindows: true,
        isMacOS: false,
        isLinux: false,
        environment: {
          'USERPROFILE': r'C:\Users\ana',
          'LOCALAPPDATA': r'C:\Users\ana\AppData\Local',
          'APPDATA': r'C:\Users\ana\AppData\Roaming',
          'PATH': '',
        },
        executablePath: r'C:\or\or_app.exe',
      );
      final directories = harnessSearchDirectories(windows);
      expect(
        directories,
        contains(r'C:\Users\ana\AppData\Local\agy\bin'),
        reason: 'the Antigravity CLI installer puts agy.exe here on Windows',
      );
      expect(
        directories,
        contains(r'C:\Users\ana\AppData\Local\node'),
        reason:
            'npm .cmd shims call node through PATH; a per-user Node lives here',
      );
    },
  );

  test('a harness on PATH is found without a configured path', () async {
    final root = await Directory.systemTemp.createTemp('or-harness-path-');
    addTearDown(() => root.delete(recursive: true));
    final bin = Directory('${root.path}/bin')..createSync();
    final host = _localHost(root, bin);
    final harness = File(_binary(host, bin, 'dsh'))..writeAsStringSync('');

    final launch = await resolveHarnessLaunch(
      settings: const AssistantSettings(),
      patchPath: '${root.path}/agents.patch.yml',
      environment: host.environment,
      platform: host,
    );
    expect(launch, isNotNull);
    expect(launch!.executable, harness.path);
  });

  test('a stored DeepSeek path does not hijack another selection', () async {
    final root = await Directory.systemTemp.createTemp('or-harness-hijack-');
    addTearDown(() => root.delete(recursive: true));
    final bin = Directory('${root.path}/bin')..createSync();
    final host = _localHost(root, bin);
    final dsh = File(_binary(host, bin, 'dsh'))..writeAsStringSync('');
    final codex = File(_binary(host, bin, 'codex-acp'))..writeAsStringSync('');

    final launch = await resolveHarnessLaunch(
      settings: AssistantSettings(
        harnessKind: AssistantHarnessKind.codex,
        harnessPath: dsh.path,
      ),
      patchPath: '${root.path}/agents.patch.yml',
      environment: host.environment,
      platform: host,
    );
    expect(launch, isNotNull);
    expect(launch!.kind, AssistantHarnessKind.codex);
    expect(launch.executable, codex.path);
  });

  test('an explicit selection discovers its own executable', () async {
    final root = await Directory.systemTemp.createTemp('or-harness-pick-');
    addTearDown(() => root.delete(recursive: true));
    final bin = Directory('${root.path}/bin')..createSync();
    final host = _localHost(root, bin);
    File(_binary(host, bin, 'dsh')).writeAsStringSync('');
    File(_binary(host, bin, 'opencode')).writeAsStringSync('');

    final launch = await resolveHarnessLaunch(
      settings: const AssistantSettings(
        harnessKind: AssistantHarnessKind.opencode,
      ),
      patchPath: '${root.path}/agents.patch.yml',
      environment: host.environment,
      platform: host,
    );
    expect(launch, isNotNull);
    // The host may already carry its own copy in a system directory; either way
    // the selection must resolve to OpenCode and not to the installed DSH.
    expect(launch!.kind, AssistantHarnessKind.opencode);
    expect(p.basename(launch.executable), 'opencode${host.executableSuffix}');
    expect(launch.arguments, ['acp']);
  });

  test('no harness anywhere resolves to no launch', () async {
    final root = await Directory.systemTemp.createTemp('or-harness-none-');
    addTearDown(() => root.delete(recursive: true));
    final host = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': root.path, 'PATH': ''},
      executablePath: '${root.path}/or_app',
    );
    final launch = await resolveHarnessLaunch(
      settings: const AssistantSettings(),
      patchPath: '${root.path}/agents.patch.yml',
      environment: host.environment,
      platform: host,
    );
    expect(launch, isNull);
  });

  test('a packaged app finds the CLI beside its executable', () async {
    final root = await Directory.systemTemp.createTemp('or-cli-bundle-');
    addTearDown(() => root.delete(recursive: true));
    final macos = Directory(
      '${root.path}/Opencut Reinforced.app/Contents/MacOS',
    )..createSync(recursive: true);
    final executable = '${macos.path}/or_app';
    File(executable).writeAsStringSync('');
    final cli = File('${macos.path}/or')
      ..writeAsStringSync('#!/bin/sh\nexit 0\n');

    final resolved = await resolveOrCliPath(
      settings: const AssistantSettings(),
      environment: const {'PATH': ''},
      currentDirectory: root,
      executablePath: executable,
    );
    expect(
      resolved != null && p.equals(resolved, cli.path),
      isTrue,
      reason: 'resolved $resolved from ${cli.path}',
    );
  });

  test(
    'an explicit CLI path wins and a missing one resolves to null',
    () async {
      final root = await Directory.systemTemp.createTemp('or-cli-explicit-');
      addTearDown(() => root.delete(recursive: true));
      final cli = File('${root.path}/or')..writeAsStringSync('');

      expect(
        await resolveOrCliPath(
          settings: AssistantSettings(orCliPath: cli.path),
          environment: const {'PATH': ''},
          currentDirectory: root,
          executablePath: '${root.path}/or_app',
          probeCli: runnable,
        ),
        cli.path,
      );
      // A stored path that cannot run does not win: it falls through to
      // detection, so the answer is anything but the broken path.
      final brokenCli = File('${root.path}/broken-or')..writeAsStringSync('');
      final stale = await resolveOrCliPath(
        settings: AssistantSettings(orCliPath: brokenCli.path),
        environment: const {'PATH': ''},
        currentDirectory: root,
        executablePath: '${root.path}/or_app',
        probeCli: broken,
      );
      expect(stale, isNot(brokenCli.path));
    },
  );

  test(
    'a packaged app prefers its bundled CLI over a stale saved debug CLI',
    () async {
      final root = await Directory.systemTemp.createTemp('or-cli-stale-');
      addTearDown(() => root.delete(recursive: true));
      final appDir = Directory('${root.path}/opt/opencut-reinforced')
        ..createSync(recursive: true);
      final executable = '${appDir.path}/or_app';
      File(executable).writeAsStringSync('');
      final bundled = File('${appDir.path}/or')
        ..writeAsStringSync('#!/bin/sh\nexit 0\n');
      final debugDir = Directory('${root.path}/checkout/target/debug')
        ..createSync(recursive: true);
      final debugCli = File('${debugDir.path}/or')..writeAsStringSync('');

      final resolved = await resolveOrCliPath(
        settings: AssistantSettings(orCliPath: debugCli.path),
        environment: const {'PATH': ''},
        currentDirectory: Directory('${root.path}/checkout'),
        executablePath: executable,
        probeCli: broken,
      );
      expect(resolved, bundled.path);
    },
  );

  test('an unpackaged run can point at the CLI it built', () async {
    final root = await Directory.systemTemp.createTemp('or-cli-override-');
    addTearDown(() => root.delete(recursive: true));
    final cli = File('${root.path}/or')..writeAsStringSync('');

    final resolved = await resolveOrCliPath(
      settings: const AssistantSettings(),
      environment: {'PATH': '', 'OR_CLI_PATH': cli.path},
      currentDirectory: root,
      executablePath: '${root.path}/or_app',
      probeCli: runnable,
    );
    expect(resolved, cli.path);

    // A stale override names nothing and must not block the next rung: the CLI
    // sitting beside the executable still answers.
    final besideExecutable = File('${root.path}/beside/app/or');
    besideExecutable.parent.createSync(recursive: true);
    besideExecutable.writeAsStringSync('');
    final stale = await resolveOrCliPath(
      settings: const AssistantSettings(),
      environment: {'PATH': '', 'OR_CLI_PATH': '${root.path}/missing-or'},
      currentDirectory: root,
      executablePath: '${besideExecutable.parent.path}/or_app',
    );
    expect(
      stale != null && p.equals(stale, besideExecutable.path),
      isTrue,
      reason: 'resolved $stale',
    );

    // A saved path can outlive the build it named. It used to disable the
    // assistant outright; now it falls through to detection. The stale path is
    // built under the temporary root on purpose: a literal path from an
    // installed package would exist on a machine that has that package, and
    // then this case would assert the opposite of what it names.
    final staleSaved =
        '${root.path}/gone/Opencut Reinforced.app/Contents/MacOS/or';
    final movedStored = await resolveOrCliPath(
      settings: AssistantSettings(orCliPath: staleSaved),
      environment: {'PATH': ''},
      currentDirectory: besideExecutable.parent,
      executablePath: '${besideExecutable.parent.path}/or_app',
      probeCli: runnable,
    );
    expect(
      movedStored != null && p.equals(movedStored, besideExecutable.path),
      isTrue,
      reason: 'resolved $movedStored',
    );
  });

  test('no overlay still yields a usable assistant persona patch', () {
    final patch = buildHarnessPatch(
      overlay: null,
      workspace: '/tmp/project',
      projectName: 'Demo',
    );
    expect(patch, contains('- id: system-prompt'));
    expect(patch, isNot(contains('- id: acp')));
  });
  test(
    'the harness kind survives a round-trip and older files default to auto',
    () {
      const settings = AssistantSettings(
        harnessPath: '/opt/opencode',
        harnessKind: AssistantHarnessKind.opencode,
      );
      final decoded = AssistantSettings.fromJson(settings.toJson());
      expect(decoded.harnessKind, AssistantHarnessKind.opencode);
      expect(decoded.harnessPath, '/opt/opencode');

      expect(
        AssistantSettings.fromJson({'version': 2}).harnessKind,
        AssistantHarnessKind.auto,
      );
    },
  );

  test('a custom harness launches without DSH-only arguments', () async {
    final launch = await resolveHarnessLaunch(
      settings: AssistantSettings(
        harnessPath: Platform.resolvedExecutable,
        harnessKind: AssistantHarnessKind.custom,
      ),
      patchPath: '/tmp/patch.yml',
      environment: const {'PATH': '/usr/bin:/bin'},
    );
    expect(launch, isNotNull);
    expect(launch!.executable, Platform.resolvedExecutable);
    expect(launch.arguments, isEmpty);
    expect(launch.kind, AssistantHarnessKind.custom);
  });
}

/// The host rules of the machine running the suite, with a temporary `PATH`.
///
/// Windows must use its real rules: describing a POSIX host there splits
/// `C:\...` at its drive colon and cannot find anything, which is a test
/// artifact rather than a product defect. The POSIX hosts stay simulated and
/// exclude the system install folders, so a harness installed on the developer
/// machine cannot satisfy the assertion instead of the temporary `PATH` entry.
HostPlatform _localHost(Directory root, Directory bin) {
  if (Platform.isWindows) {
    return HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {'USERPROFILE': root.path, 'PATH': bin.path},
      executablePath: p.join(root.path, 'or_app.exe'),
    );
  }
  return HostPlatform(
    isWindows: false,
    isMacOS: false,
    isLinux: true,
    environment: {'HOME': root.path, 'PATH': bin.path},
    executablePath: p.join(root.path, 'or_app'),
  );
}

String _binary(HostPlatform host, Directory bin, String name) =>
    p.join(bin.path, '$name${host.executableSuffix}');
