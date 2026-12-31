import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_settings.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  Future<(AssistantController, Directory)> controllerWithSupport() async {
    final support = await Directory.systemTemp.createTemp('or-assistant-');
    addTearDown(() => support.delete(recursive: true));
    final controller = AssistantController(
      supportDirectory: () async => support,
      settingsStore: AssistantSettingsStore(
        supportDirectory: () async => support,
      ),
    );
    addTearDown(controller.dispose);
    return (controller, support);
  }

  test(
    'host-backed mode also installs the agent workspace and its project marker',
    () async {
      final support = await Directory.systemTemp.createTemp(
        'or-assistant-host-',
      );
      addTearDown(() => support.delete(recursive: true));
      final controller = AssistantController(
        supportDirectory: () async => support,
        useHostAssistant: true,
      );
      addTearDown(controller.dispose);
      await controller.initialize();
      // The workspace install starts in the background on the host-backed
      // load; give the file writes a moment to land.
      final workspace = Directory(
        '${support.path}${Platform.pathSeparator}agent-workspace',
      );
      for (var attempt = 0; attempt < 100; attempt++) {
        if (File('${workspace.path}${Platform.pathSeparator}AGENTS.md')
                .existsSync() &&
            File('${workspace.path}${Platform.pathSeparator}.or-workspace.json')
                .existsSync()) {
          break;
        }
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
      expect(
        File('${workspace.path}${Platform.pathSeparator}AGENTS.md')
            .existsSync(),
        isTrue,
        reason: 'host-backed startup must install the agent workspace under app support',
      );
      expect(
        File('${workspace.path}${Platform.pathSeparator}.or-workspace.json')
            .existsSync(),
        isTrue,
      );
      expect(controller.hostBacked, isTrue);

      await controller.updateProject(
        descriptorPath: '/tmp/demo-host.or-session',
        projectPath: '/tmp/demo-host.orproj',
        projectName: 'Host Demo',
      );
      final marker = jsonDecode(
        File('${workspace.path}${Platform.pathSeparator}project.json')
            .readAsStringSync(),
      ) as Map<String, Object?>;
      expect(marker['project_name'], 'Host Demo');
      expect(marker['project_path'], '/tmp/demo-host.orproj');
      expect(marker['descriptor_path'], '/tmp/demo-host.or-session');
    },
  );

  test('the agent workspace is the default session folder', () async {
    final (controller, support) = await controllerWithSupport();
    await controller.initialize();

    expect(controller.workspaceMode, AssistantWorkspaceMode.agent);
    expect(
      controller.workspace,
      '${support.path}${Platform.pathSeparator}agent-workspace',
    );
    expect(
      File('${controller.workspace}${Platform.pathSeparator}AGENTS.md')
          .existsSync(),
      isTrue,
    );
    expect(
      File(
        '${controller.workspace}${Platform.pathSeparator}docs'
        '${Platform.pathSeparator}timeline-editing.md',
      ).existsSync(),
      isTrue,
    );
  });

  test(
    'opening a project records it without moving the agent workspace',
    () async {
      final (controller, _) = await controllerWithSupport();
      await controller.initialize();
      final workspace = controller.workspace;

      await controller.updateProject(
        descriptorPath: '/tmp/demo.or-session',
        projectPath: '/tmp/demo.orproj',
        projectName: 'Demo',
      );

      expect(controller.workspace, workspace);
      final marker = jsonDecode(
        File('$workspace${Platform.pathSeparator}project.json')
            .readAsStringSync(),
      );
      expect(marker['project_name'], 'Demo');
      expect(marker['project_path'], '/tmp/demo.orproj');
    },
  );

  test(
    'a stored custom workspace is used instead of the agent workspace',
    () async {
      final (controller, support) = await controllerWithSupport();
      final custom = Directory('${support.path}/chosen')
        ..createSync(recursive: true);
      final store = AssistantSettingsStore(
        supportDirectory: () async => support,
      );
      await store.save(
        AssistantSettings(
          workspaceMode: AssistantWorkspaceMode.custom,
          workspacePath: custom.path,
        ),
      );
      await controller.initialize();

      expect(controller.workspaceMode, AssistantWorkspaceMode.custom);
      expect(controller.workspace, custom.path);
    },
  );

  test('the project folder mode follows the open project', () async {
    final (controller, support) = await controllerWithSupport();
    final store = AssistantSettingsStore(supportDirectory: () async => support);
    await store.save(
      const AssistantSettings(workspaceMode: AssistantWorkspaceMode.project),
    );
    await controller.initialize();
    await controller.updateProject(
      descriptorPath: '/tmp/demo.or-session',
      projectPath: '/tmp/demo-folder/demo.orproj',
      projectName: 'Demo',
    );

    expect(controller.workspace, '/tmp/demo-folder');
  });

  test('a settings change persists the workspace mode', () async {
    final (controller, support) = await controllerWithSupport();
    await controller.initialize();

    await controller.updateSettings(
      (current) =>
          current.copyWith(workspaceMode: AssistantWorkspaceMode.project),
    );

    expect(controller.workspaceMode, AssistantWorkspaceMode.project);
    final store = AssistantSettingsStore(supportDirectory: () async => support);
    final stored = await store.load();
    expect(stored.workspaceMode, AssistantWorkspaceMode.project);
    expect(stored.workspacePath, '');
  });

  test('a settings change keeps a harness path pinned elsewhere', () async {
    final (controller, support) = await controllerWithSupport();
    await controller.initialize();

    // The Settings screen's runtime panel pins a harness through its own store,
    // after the controller read the file at start-up.
    await AssistantSettingsStore(supportDirectory: () async => support)
        .update((current) => current.copyWith(harnessPath: '/opt/dsh/bin/dsh'));

    await controller.updateSettings(
      (current) => current.copyWith(
        workspaceMode: AssistantWorkspaceMode.project,
        autoApprove: true,
      ),
    );

    final stored = await AssistantSettingsStore(
      supportDirectory: () async => support,
    ).load();
    expect(stored.workspaceMode, AssistantWorkspaceMode.project);
    expect(stored.autoApprove, isTrue);
    expect(
      stored.harnessPath,
      '/opt/dsh/bin/dsh',
      reason: 'the harness the runtime panel pinned must survive',
    );
    expect(controller.settings.harnessPath, '/opt/dsh/bin/dsh');
  });
}
