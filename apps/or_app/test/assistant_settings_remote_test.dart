import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_remote_client.dart';
import 'package:or_app/assistant/assistant_settings.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _SettingsTransport implements RemoteProjectTransport {
  final List<(String, Map<String, Object?>)> posts = [];

  @override
  Future<Map<String, Object?>> get(String path) async => const {};

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    posts.add((path, body));
    if (path == '/api/assistant/connect') {
      return {'session_id': 'session-1', 'config_options': const []};
    }
    return const {'session_id': null};
  }

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

void main() {
  test('a host status answer restores the saved harness and workspace', () {
    final settings = AssistantSettings.fromRemoteStatus({
      'preferred_harness': 'command-code',
      'preferred_harness_path': '',
      'workspace_mode': 'custom',
      'workspace_path': '/tmp/project',
      'selected_harness': 'dsh',
    });
    expect(settings.harnessKind, AssistantHarnessKind.commandCode);
    expect(settings.workspaceMode, AssistantWorkspaceMode.custom);
    expect(settings.workspacePath, '/tmp/project');
    expect(settings.autoApprove, isTrue);

    final enumSpelling = AssistantSettings.fromRemoteStatus({
      'preferred_harness': 'claudeCode',
    });
    expect(enumSpelling.harnessKind, AssistantHarnessKind.claudeCode);

    final auto = AssistantSettings.fromRemoteStatus({
      'preferred_harness': null,
      'selected_harness': 'dsh',
    });
    expect(auto.harnessKind, AssistantHarnessKind.auto);

    // Older hosts without preferred_harness still report the live selection.
    final fallback = AssistantSettings.fromRemoteStatus({
      'selected_harness': 'pi',
    });
    expect(fallback.harnessKind, AssistantHarnessKind.pi);

    final unknown = AssistantSettings.fromRemoteStatus({
      'preferred_harness': 'future-harness',
    });
    expect(unknown.harnessKind, AssistantHarnessKind.auto);
  });

  test(
    'remote connect and workspace carry an explicit auto or chosen kind',
    () async {
      final transport = _SettingsTransport();
      final client = RemoteAssistantClient(
        transport: transport,
        onUpdate: (_, _) {},
        onPermissionRequest: (_, _) async => null,
        onExit: (_, _) {},
      );

      client.configureRemoteHarness(kind: 'opencode', path: '');
      await client.start(
        executable: '',
        arguments: const [],
        workingDirectory: '',
        cwd: '',
        mcpServers: const [],
      );
      expect(transport.posts[0].$1, '/api/assistant/connect');
      expect(transport.posts[0].$2['harness'], 'opencode');
      expect(transport.posts[0].$2['harness_kind'], 'opencode');

      await client.changeWorkspace(mode: 'agent', path: '');
      expect(transport.posts.last.$1, '/api/assistant/workspace');
      expect(transport.posts.last.$2['harness_kind'], 'opencode');

      // Selecting Auto-detect clears the stored kind explicitly instead of
      // omitting the field, so the host knows to reset its saved preference.
      client.configureRemoteHarness(kind: null, path: '');
      await client.changeWorkspace(mode: 'agent', path: '');
      expect(transport.posts.last.$2.containsKey('harness'), isFalse);
      expect(transport.posts.last.$2['harness_kind'], 'auto');
      await client.dispose();
    },
  );
}
