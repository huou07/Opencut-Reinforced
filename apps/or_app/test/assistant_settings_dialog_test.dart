import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/acp_client.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/assistant/assistant_settings.dart';
import 'package:or_app/assistant/assistant_settings_dialog.dart';
import 'package:or_app/design/or_theme.dart';

void main() {
  testWidgets('settings offer the agent, project and custom workspaces', (
    tester,
  ) async {
    late Directory support;
    late AssistantController controller;
    // testWidgets runs in a fake-async zone, so real filesystem work belongs in
    // runAsync or its futures never complete.
    await tester.runAsync(() async {
      support = await Directory.systemTemp.createTemp('or-settings-');
      controller = AssistantController(
        supportDirectory: () async => support,
        settingsStore: AssistantSettingsStore(
          supportDirectory: () async => support,
        ),
      );
      await controller.initialize();
    });
    addTearDown(() async {
      controller.dispose();
      // A store write started by dispose may still be landing in the temp
      // folder when the recursive delete starts; retry briefly instead of
      // turning a cleanup race into a suite failure.
      for (var attempt = 0; attempt < 20; attempt++) {
        try {
          await support.delete(recursive: true);
          break;
        } on FileSystemException {
          if (attempt == 19) rethrow;
          await Future<void>.delayed(const Duration(milliseconds: 25));
        }
      }
    });

    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Builder(
          builder: (context) => TextButton(
            key: const ValueKey('open-settings'),
            onPressed: () => showAssistantSettingsDialog(
              context: context,
              controller: controller,
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('open-settings')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));

    expect(
      find.byKey(const ValueKey('assistant-settings-workspace-mode')),
      findsOneWidget,
    );
    expect(find.text('Agent workspace'), findsOneWidget);
    expect(find.textContaining(controller.agentWorkspacePath), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey('assistant-settings-workspace-mode')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('Project folder'), findsWidgets);

    await tester.tap(find.text('Project folder').last);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.textContaining('project folder'), findsOneWidget);

    await tester.tap(find.text('Cancel'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(controller.settings.workspaceMode, AssistantWorkspaceMode.agent);
  });

  testWidgets(
    'settings harness menu lists new harnesses without ACP suffixes',
    (tester) async {
      late Directory support;
      late AssistantController controller;
      await tester.runAsync(() async {
        support = await Directory.systemTemp.createTemp('or-settings-menu-');
        controller = AssistantController(
          supportDirectory: () async => support,
          settingsStore: AssistantSettingsStore(
            supportDirectory: () async => support,
          ),
        );
        await controller.initialize();
      });
      addTearDown(() async {
        controller.dispose();
        try {
          await support.delete(recursive: true);
        } on FileSystemException {
          // A pending preference write may land after the test ends.
        }
      });

      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Builder(
            builder: (context) => TextButton(
              key: const ValueKey('open-settings-menu'),
              onPressed: () => showAssistantSettingsDialog(
                context: context,
                controller: controller,
              ),
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(const ValueKey('open-settings-menu')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.tap(
        find.byKey(const ValueKey('assistant-settings-harness-kind')),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));

      expect(find.text('Antigravity'), findsWidgets);
      expect(find.text('Pi'), findsWidgets);
      expect(find.textContaining('(ACP)'), findsNothing);
      expect(find.text('Custom ACP command'), findsOneWidget);
    },
  );

  testWidgets(
    'a CLI without its ACP adapter offers Install ACP & Connect in one step',
    (tester) async {
      late Directory support;
      late AssistantController controller;
      final installRequests = <String>[];
      final sharedStatus = <String, Object?>{
        'sandboxed': false,
        'harnesses': [
          {
            'kind': 'codex',
            'label': 'Codex',
            'available': false,
            'missing_adapter': true,
            'adapter_command': 'codex-acp',
            'base_command': 'codex',
            'acp_installable': true,
            'acp_install': {
              'package': '@agentclientprotocol/codex-acp',
              'command': 'codex-acp',
              'installed': false,
            },
          },
        ],
      };
      await tester.runAsync(() async {
        support = await Directory.systemTemp.createTemp('or-settings-acp-');
        controller = AssistantController(
          supportDirectory: () async => support,
          settingsStore: AssistantSettingsStore(
            supportDirectory: () async => support,
          ),
          useHostAssistant: true,
          clientFactory:
              ({
                required onUpdate,
                required onPermissionRequest,
                required onExit,
              }) => _MissingAdapterClient(
                onUpdate,
                onPermissionRequest,
                installRequests,
                sharedStatus,
              ),
        );
        await controller.initialize();
      });
      addTearDown(() async {
        controller.dispose();
        try {
          await support.delete(recursive: true);
        } on FileSystemException {
          // A pending preference write may land after the test ends.
        }
      });

      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Builder(
            builder: (context) => TextButton(
              key: const ValueKey('open-settings-acp'),
              onPressed: () => showAssistantSettingsDialog(
                context: context,
                controller: controller,
              ),
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(const ValueKey('open-settings-acp')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump(const Duration(milliseconds: 400));

      // The status named a CLI without its adapter: the direct action is on
      // screen instead of only a manual-install sentence.
      expect(
        find.byKey(const ValueKey('assistant-settings-install-acp')),
        findsOneWidget,
      );
      expect(find.text('Install ACP & Connect'), findsOneWidget);

      await tester.ensureVisible(
        find.byKey(const ValueKey('assistant-settings-install-acp')),
      );
      await tester.pump();
      await tester.tap(
        find.byKey(const ValueKey('assistant-settings-install-acp')),
      );
      await tester.pump();
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 200));
      }

      expect(
        installRequests,
        ['codex'],
        reason:
            'the action installs the adapter for the harness the host named',
      );
      // After a successful install the status was refreshed and the action
      // went away because the harness is now available.
      expect(
        find.byKey(const ValueKey('assistant-settings-install-acp')),
        findsNothing,
      );
    },
  );
}

/// A host-backed client whose status reports one CLI that is installed but
/// whose ACP adapter is missing (OR-installable), and whose install call
/// records the harness kind it was asked to install.
class _MissingAdapterClient implements AssistantClient {
  _MissingAdapterClient(
    this.onUpdate,
    this.onPermissionRequest,
    this.installRequests,
    this.status,
  );
  final void Function(String? sessionId, Map<String, Object?> update) onUpdate;
  final Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )
  onPermissionRequest;

  final List<String> installRequests;

  /// The host's status, shared across every client the factory creates: the
  /// real host keeps one state, so a status read after the install sees the
  /// adapter as available.
  final Map<String, Object?> status;

  @override
  Future<Map<String, Object?>> remoteStatus() async => status;

  @override
  Future<Map<String, Object?>> installAcpAdapter({
    required String kind,
    bool connect = true,
  }) async {
    installRequests.add(kind);
    status['harnesses'] = [
      {
        'kind': 'codex',
        'label': 'Codex',
        'available': true,
        'path': '/data/assistant/adapters/bin/codex-acp',
        'missing_adapter': false,
        'acp_installable': true,
      },
    ];
    return {
      'ok': true,
      'kind': kind,
      'installed': {'kind': kind, 'installed': true},
      'connected': false,
    };
  }

  @override
  String? sessionId;
  @override
  List<Map<String, Object?>> configOptions = const [];
  @override
  Map<String, Object?>? agentInfo;
  @override
  bool get isRunning => false;
  @override
  String get label => 'Codex';
  @override
  String get workspace => '';
  @override
  Future<void> start({
    required String executable,
    required List<String> arguments,
    required String workingDirectory,
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {}
  @override
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {}
  @override
  Future<void> closeSession() async {}
  @override
  Future<void> setConfigOption(String configId, String value) async {}
  @override
  Future<AssistantTokenUsage?> prompt(String text) async => null;
  @override
  void cancel() {}
  @override
  Future<void> dispose() async {}
  @override
  Future<List<AssistantSessionSummary>> listSessions() async => const [];
  @override
  Future<void> selectSession(String sessionId) async {}
  @override
  Future<void> renameSession(String sessionId, String name) async {}
  @override
  Future<void> deleteSession(String sessionId) async {}
  @override
  Future<List<Map<String, Object?>>> sessionHistory(String sessionId) async =>
      const [];
  @override
  void configureRemoteHarness({String? kind, String? path}) {}
  @override
  String get remoteHarnessPath => '';
  @override
  String get remoteOverlayProfile => '';
  @override
  String get remoteWorkspaceMode => '';
  @override
  String get remoteWorkspacePath => '';
  @override
  Future<void> changeWorkspace({
    required String mode,
    required String path,
  }) async {}
  @override
  Future<void> answerPermissionEvent({
    required String sessionId,
    required Object requestId,
    required String? optionId,
  }) async {}
}
