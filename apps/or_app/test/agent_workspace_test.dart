import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/agent_workspace.dart';
import 'package:or_app/support/host_platform.dart';

/// A POSIX host, described explicitly so the wrapper-format assertions hold
/// when the suite runs on Windows too.
const _posixHost = HostPlatform(
  isWindows: false,
  isMacOS: false,
  isLinux: true,
  environment: {'HOME': '/home/ana'},
  executablePath: '/usr/bin/or_app',
);

void main() {
  AgentWorkspaceBundle bundle(
    int version,
    Map<String, String> files, {
    String fingerprint = '',
  }) => AgentWorkspaceBundle(
    version: version,
    files: files,
    fingerprint: fingerprint,
  );

  test('a bundle refuses paths that escape the workspace', () {
    for (final path in const [
      '/etc/passwd',
      '../outside.md',
      'docs/../../outside.md',
      r'docs\windows.md',
      'docs//empty.md',
      '',
    ]) {
      expect(
        () => AgentWorkspaceBundle.fromJson({
          'version': 1,
          'fingerprint': 'abc',
          'files': {path: 'x'},
        }),
        throwsFormatException,
        reason: path,
      );
    }
    expect(isSafeWorkspacePath('docs/guide.md'), isTrue);
    expect(
      isSafeWorkspacePath('.agents/skills/or-timeline-edit/SKILL.md'),
      isTrue,
    );
  });

  test(
    'install writes the framework files and the agent work folders',
    () async {
      final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
      addTearDown(() => root.delete(recursive: true));
      final workspace = await AgentWorkspace.install(
        directory: root,
        bundle: bundle(1, {
          'AGENTS.md': '# index\n',
          'docs/guide.md': '# guide\n',
        }),
      );

      expect(File('${root.path}/AGENTS.md').readAsStringSync(), '# index\n');
      expect(
        File('${root.path}/docs/guide.md').readAsStringSync(),
        '# guide\n',
      );
      expect(Directory('${root.path}/work').existsSync(), isTrue);
      expect(Directory('${root.path}/scenes').existsSync(), isTrue);
      expect(workspace.path, root.path);

      final manifest = jsonDecode(
        File('${root.path}/$agentWorkspaceManifestName').readAsStringSync(),
      );
      expect(manifest['version'], 1);
    },
  );

  test(
    'a same-version install keeps edits and restores a deleted file',
    () async {
      final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
      addTearDown(() => root.delete(recursive: true));
      final files = {'AGENTS.md': '# index\n', 'docs/guide.md': '# guide\n'};
      await AgentWorkspace.install(directory: root, bundle: bundle(1, files));
      File('${root.path}/AGENTS.md').writeAsStringSync('# edited by agent\n');
      File('${root.path}/docs/guide.md').deleteSync();

      await AgentWorkspace.install(directory: root, bundle: bundle(1, files));

      expect(
        File('${root.path}/AGENTS.md').readAsStringSync(),
        '# edited by agent\n',
      );
      expect(File('${root.path}/docs/guide.md').existsSync(), isTrue);
    },
  );

  test(
    'a changed fingerprint refreshes a same-version bundle without losing work',
    () async {
      final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
      addTearDown(() => root.delete(recursive: true));
      await AgentWorkspace.install(
        directory: root,
        bundle: bundle(1, {
          'AGENTS.md': '# old guide\n',
        }, fingerprint: 'old-digest'),
      );
      File('${root.path}/AGENTS.md').writeAsStringSync('# edited by agent\n');
      File('${root.path}/work/notes.md').writeAsStringSync('keep me\n');

      await AgentWorkspace.install(
        directory: root,
        bundle: bundle(1, {
          'AGENTS.md': '# new guide\n',
        }, fingerprint: 'new-digest'),
      );

      expect(
        File('${root.path}/AGENTS.md').readAsStringSync(),
        '# new guide\n',
      );
      expect(
        File('${root.path}/work/notes.md').readAsStringSync(),
        'keep me\n',
      );
      final manifest = jsonDecode(
        File('${root.path}/$agentWorkspaceManifestName').readAsStringSync(),
      );
      expect(manifest['fingerprint'], 'new-digest');
    },
  );

  test(
    'a new bundle version refreshes framework files but not agent work',
    () async {
      final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
      addTearDown(() => root.delete(recursive: true));
      await AgentWorkspace.install(
        directory: root,
        bundle: bundle(1, {'AGENTS.md': '# old\n'}),
      );
      File('${root.path}/AGENTS.md').writeAsStringSync('# edited by agent\n');
      File('${root.path}/work/notes.md').writeAsStringSync('keep me\n');

      await AgentWorkspace.install(
        directory: root,
        bundle: bundle(2, {'AGENTS.md': '# new\n'}),
      );

      expect(File('${root.path}/AGENTS.md').readAsStringSync(), '# new\n');
      expect(
        File('${root.path}/work/notes.md').readAsStringSync(),
        'keep me\n',
      );
    },
  );

  test('runtime files bind the workspace to the app', () async {
    final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
    addTearDown(() => root.delete(recursive: true));
    final workspace = await AgentWorkspace.install(
      directory: root,
      bundle: bundle(1, {'AGENTS.md': '# index\n'}),
    );

    await workspace.writeProjectMarker(
      projectName: 'Demo',
      projectPath: '/tmp/demo.orproj',
      descriptorPath: '/tmp/demo.or-session',
    );
    final marker = jsonDecode(
      File('${root.path}/project.json').readAsStringSync(),
    );
    expect(marker['project_name'], 'Demo');
    expect(marker['project_path'], '/tmp/demo.orproj');
    expect(marker['app_support_path'], root.parent.path);
    // The CLI resolves the app-level motion library from this marker, so the
    // project must carry the folder the app actually uses.
    expect(
      marker['motion_library_path'],
      '${root.parent.path}${Platform.pathSeparator}motion-library',
    );

    final cli = '/tmp/or build/or';
    await workspace.writeOrCli(cli, platform: _posixHost);
    final wrapper = File('${root.path}/tools/or').readAsStringSync();
    expect(wrapper, startsWith('#!/bin/sh\n'));
    expect(wrapper, contains(cli));
    expect(wrapper, contains(r'"$@"'));
  });

  test('a CLI path with spaces and quotes is shell-quoted', () async {
    final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
    addTearDown(() => root.delete(recursive: true));
    final workspace = await AgentWorkspace.install(
      directory: root,
      bundle: bundle(1, {'AGENTS.md': '# index\n'}),
    );

    await workspace.writeOrCli(
      "/tmp/vibecode projects/it's or",
      platform: _posixHost,
    );
    final wrapper = File('${root.path}/tools/or').readAsStringSync();
    expect(wrapper, contains(r"'/tmp/vibecode projects/it'\''s or'"));
  });

  test('a launcher whose CLI is gone says so and fails', () async {
    final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
    addTearDown(() => root.delete(recursive: true));
    final workspace = await AgentWorkspace.install(
      directory: root,
      bundle: bundle(1, {'AGENTS.md': '# index\n'}),
    );

    // A checkouts move and builds are deleted; the recorded path then points at
    // nothing. A launcher that execs the dead path reports whatever `sh` decides,
    // which a script cannot read as "the CLI is missing".
    await workspace.writeOrCli(
      '${root.path}/build/or-that-was-deleted',
      platform: _posixHost,
    );
    final run = await Process.run('sh', [
      '${root.path}/tools/or',
      'project',
      'summary',
    ]);
    expect(run.exitCode, 127);
    expect(run.stderr, contains('the or CLI is missing at'));
    expect(run.stderr, contains('or-that-was-deleted'));
  });

  test('an empty CLI path still yields a launcher that fails loudly', () async {
    final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
    addTearDown(() => root.delete(recursive: true));
    final workspace = await AgentWorkspace.install(
      directory: root,
      bundle: bundle(1, {'AGENTS.md': '# index\n'}),
    );

    // A settings file that lost its CLI path, or a connection that ran before
    // the path was resolved, must not produce a launcher that quietly succeeds.
    await workspace.writeOrCli('', platform: _posixHost);
    final wrapper = File('${root.path}/tools/or');
    expect(wrapper.readAsStringSync(), isNotEmpty);
    final run = await Process.run('sh', [wrapper.path, 'version']);
    expect(run.exitCode, 127);
    expect(run.stderr, contains('the or CLI is missing at'));

    // Writing twice through a rename leaves the previous launcher readable and
    // no scratch file behind.
    await workspace.writeOrCli('/first/or', platform: _posixHost);
    await workspace.writeOrCli('/second/or', platform: _posixHost);
    expect(wrapper.readAsStringSync(), contains('/second/or'));
    final leftovers = root
        .listSync(recursive: true)
        .whereType<File>()
        .where((file) => file.path.endsWith('.tmp'))
        .toList();
    expect(leftovers, isEmpty, reason: 'the atomic write leaves no scratch');
  }, skip: Platform.isWindows ? 'POSIX launcher' : null);

  test('a Windows workspace gets a batch wrapper the agent can run', () async {
    final root = await Directory.systemTemp.createTemp('or-agent-workspace-');
    addTearDown(() => root.delete(recursive: true));
    final workspace = await AgentWorkspace.install(
      directory: root,
      bundle: bundle(1, {'AGENTS.md': '# index\n'}),
    );

    const windows = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {'USERPROFILE': r'C:\Users\ana'},
      executablePath: r'C:\Program Files\Opencut Reinforced\or_app.exe',
    );
    await workspace.writeOrCli(r'C:\Tools\or.exe', platform: windows);

    expect(File('${root.path}/tools/or').existsSync(), isFalse);
    final wrapper = File('${root.path}/tools/or.cmd').readAsStringSync();
    expect(wrapper, startsWith('@echo off'));
    expect(wrapper, contains(r'C:\Tools\or.exe'));
    expect(wrapper, contains(r'%*'));

    // Same launcher contract as or_os_adapter_winx86::workspace_cli_launcher:
    // BOM-less, first two lines ASCII, `chcp 65001` before any Unicode path,
    // and the path quoted in the `if not exist` test and the error line so a
    // folder with `&` or `)` does not end the block.
    final bytes = File('${root.path}/tools/or.cmd').readAsBytesSync();
    expect(bytes.sublist(0, 3), isNot([0xEF, 0xBB, 0xBF]));
    expect(wrapper, startsWith('@echo off\r\nchcp 65001>nul\r\n'));
    await workspace.writeOrCli(
      r'C:\Nguyễn Văn A & (test)\or.exe',
      platform: windows,
    );
    final hostile = File('${root.path}/tools/or.cmd').readAsStringSync();
    expect(hostile, contains('echo tools/or: the or CLI is missing at "'));
    expect(hostile, contains(r'C:\Nguyễn Văn A & (test)\or.exe" 1>&2'));
  });

  test('the bundled asset carries the index, guides and skills', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    final bundle = await loadAgentWorkspaceBundle();
    expect(bundle.version, greaterThanOrEqualTo(1));
    expect(bundle.files['AGENTS.md'], contains('Routing'));
    expect(bundle.files['docs/timeline-editing.md'], isNotNull);
    expect(
      bundle.files['.agents/skills/or-timeline-edit/SKILL.md'],
      contains('name: or-timeline-edit'),
    );
    expect(bundle.files['tools/or'], isNull);
  });
}
