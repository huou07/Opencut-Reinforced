import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/acp_client.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/assistant/assistant_panel.dart';
import 'package:or_app/assistant/assistant_settings.dart';
import 'package:or_app/design/or_theme.dart';

class _FakeAssistantClient implements AssistantClient {
  _FakeAssistantClient({
    required this.onUpdate,
    required this.onPermissionRequest,
  });

  final void Function(String? sessionId, Map<String, Object?> update) onUpdate;
  final Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )
  onPermissionRequest;

  final Map<String, AssistantSessionSummary> _sessions = {};
  final Map<String, List<Map<String, Object?>>> _configs = {};
  final List<String> prompts = [];
  final List<String> configWrites = [];
  int _number = 0;

  @override
  String? sessionId;

  @override
  List<Map<String, Object?>> configOptions = const [];

  @override
  Map<String, Object?>? agentInfo;

  @override
  String get label => 'Fake harness';

  @override
  String get workspace => '/tmp';

  @override
  bool get isRunning => sessionId != null;

  @override
  void configureRemoteHarness({String? kind, String? path}) {}

  @override
  Future<Map<String, Object?>> remoteStatus() async => const {};

  @override
  Future<Map<String, Object?>> installAcpAdapter({
    required String kind,
    bool connect = true,
  }) async => const {};

  @override
  String get remoteHarnessPath => '';

  @override
  String get remoteOverlayProfile => '';

  @override
  String get remoteWorkspaceMode => 'agent';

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

  @override
  Future<void> start({
    required String executable,
    required List<String> arguments,
    required String workingDirectory,
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    await newSession(cwd: cwd, mcpServers: mcpServers);
  }

  @override
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    _number++;
    final id = 'session-$_number';
    final now = DateTime.now().millisecondsSinceEpoch;
    _sessions[id] = AssistantSessionSummary(
      id: id,
      name: 'Session $_number',
      active: true,
      status: 'ready',
      createdAt: now,
      updatedAt: now,
    );
    sessionId = id;
    configOptions = [
      {
        'id': 'model',
        'currentValue': 'provider/model-$_number',
        'options': [
          {'value': 'provider/model-1', 'name': 'Model 1'},
          {'value': 'provider/model-2', 'name': 'Model 2'},
        ],
      },
    ];
    _configs[id] = configOptions;
  }

  @override
  Future<List<AssistantSessionSummary>> listSessions() async => _sessions.values
      .map(
        (session) => session.copyWith(
          active: session.id == sessionId,
          busy: session.busy,
        ),
      )
      .toList(growable: false);

  @override
  Future<void> selectSession(String id) async {
    if (!_sessions.containsKey(id)) {
      throw const AcpException(
        'That assistant session is no longer open.',
        'ASSISTANT_SESSION_UNKNOWN',
      );
    }
    sessionId = id;
    configOptions = _configs[id] ?? const [];
  }

  @override
  Future<void> renameSession(String id, String name) async {
    final existing = _sessions[id]!;
    _sessions[id] = existing.copyWith(name: name);
  }

  @override
  Future<List<Map<String, Object?>>> sessionHistory(String sessionId) async =>
      const [];

  @override
  Future<void> deleteSession(String id) async {
    final order = _sessions.keys.toList();
    final index = order.indexOf(id);
    if (index < 0) return;
    _sessions.remove(id);
    _configs.remove(id);
    if (sessionId == id) {
      final remaining = _sessions.keys.toList();
      if (remaining.isEmpty) {
        sessionId = null;
        configOptions = const [];
      } else {
        sessionId = index < remaining.length
            ? remaining[index]
            : remaining[index - 1];
        configOptions = _configs[sessionId] ?? const [];
      }
    }
  }

  @override
  Future<void> closeSession() async {
    final id = sessionId;
    if (id != null) await deleteSession(id);
  }

  @override
  Future<void> setConfigOption(String configId, String value) async {
    configWrites.add('$configId=$value');
    final id = sessionId;
    if (id == null) return;
    final updated = <Map<String, Object?>>[
      for (final option in configOptions)
        if (option['id'] == configId)
          {...option, 'currentValue': value}
        else
          option,
    ];
    _configs[id] = updated;
    configOptions = updated;
  }

  @override
  Future<AssistantTokenUsage?> prompt(String text) async {
    prompts.add(text);
    return promptUsage;
  }

  AssistantTokenUsage? promptUsage;

  @override
  void cancel() {}

  @override
  Future<void> dispose() async {
    sessionId = null;
  }

  void emit(String sessionId, Map<String, Object?> update) {
    onUpdate(sessionId, update);
  }
}

void main() {
  Future<(_FakeAssistantClient, AssistantController)> attached() async {
    late _FakeAssistantClient fake;
    final support = Directory.systemTemp.createTempSync('or-assist-sessions-');
    final controller = AssistantController(
      supportDirectory: () async => support,
      settingsStore: AssistantSettingsStore(
        supportDirectory: () async => support,
      ),
      clientFactory:
          ({required onUpdate, required onPermissionRequest, required onExit}) {
            fake = _FakeAssistantClient(
              onUpdate: onUpdate,
              onPermissionRequest: onPermissionRequest,
            );
            return fake;
          },
    );
    addTearDown(() {
      if (support.existsSync()) support.deleteSync(recursive: true);
    });
    await controller.debugAttachClient();
    return (fake, controller);
  }

  Map<String, Object?> chunk(String text) => {
    'sessionUpdate': 'agent_message_chunk',
    'content': {'type': 'text', 'text': text},
  };

  test(
    'a messageId stream folds into one assistant entry and paragraph',
    () async {
      final (fake, controller) = await attached();
      addTearDown(controller.dispose);
      final session = controller.activeSessionId;
      await controller.send('hello');
      Map<String, Object?> part(String text) => {
        'sessionUpdate': 'agent_message_chunk',
        'messageId': 'message-1',
        'content': {'type': 'text', 'text': text},
      };
      for (final text in [
        'Hi',
        '! I',
        "'m here",
        ' with you.',
        '\n\nSecond paragraph.',
      ]) {
        fake.emit(session, part(text));
      }
      expect(
        controller.entries
            .where((entry) => entry.kind == AssistantEntryKind.assistant)
            .length,
        1,
      );
      expect(
        controller.entries.last.text,
        "Hi! I'm here with you.\n\nSecond paragraph.",
      );

      // A new messageId starts a new assistant entry instead of appending to the old one.
      fake.emit(session, {
        'sessionUpdate': 'agent_message_chunk',
        'messageId': 'message-2',
        'content': {'type': 'text', 'text': 'Another.'},
      });
      final assistants = controller.entries
          .where((entry) => entry.kind == AssistantEntryKind.assistant)
          .toList();
      expect(assistants.length, 2);
      expect(assistants.last.text, 'Another.');
    },
  );

  test(
    'switching sessions keeps each transcript and the ACP context',
    () async {
      final (fake, controller) = await attached();
      addTearDown(controller.dispose);
      expect(controller.sessions.length, 1);
      final firstId = controller.activeSessionId;

      await controller.send('first prompt');
      expect(fake.prompts.single, 'first prompt');
      fake.emit(firstId, chunk('first answer'));
      expect(controller.entries.last.text, 'first answer');

      await controller.newConversation();
      final secondId = controller.activeSessionId;
      expect(secondId, isNot(firstId));
      expect(controller.sessions.length, 2);
      expect(controller.entries, isEmpty);

      await controller.send('second prompt');
      fake.emit(secondId, chunk('second answer'));
      expect(controller.entries.last.text, 'second answer');

      await controller.switchSession(firstId);
      expect(controller.activeSessionId, firstId);
      expect(controller.entries.map((e) => e.text), [
        'first prompt',
        'first answer',
      ]);
      expect(fake.sessionId, firstId);

      await controller.switchSession(secondId);
      expect(controller.entries.last.text, 'second answer');
      expect(controller.sessions.map((s) => s.messageCount), [1, 1]);
    },
  );

  test(
    'rename and delete a session, and deleting the last starts a new one',
    () async {
      final (_, controller) = await attached();
      addTearDown(controller.dispose);
      final firstId = controller.activeSessionId;
      await controller.newConversation();
      final secondId = controller.activeSessionId;

      expect(await controller.renameSession(secondId, 'Episode edit'), isTrue);
      expect(
        controller.sessions.firstWhere((s) => s.id == secondId).name,
        'Episode edit',
      );
      expect(await controller.renameSession(secondId, '   '), isFalse);

      expect(await controller.deleteSession(secondId), isTrue);
      expect(controller.sessions.length, 1);
      expect(controller.activeSessionId, firstId);

      expect(await controller.deleteSession(firstId), isTrue);
      expect(controller.sessions.length, 1);
      expect(controller.activeSessionId, isNot(firstId));
    },
  );

  test('a model change lands on the active session only', () async {
    final (fake, controller) = await attached();
    addTearDown(controller.dispose);
    await controller.newConversation();
    await controller.setModel('provider/model-1');
    expect(fake.configWrites, contains('model=provider/model-1'));
    expect(controller.selectedModel, 'provider/model-1');
  });

  testWidgets('the sessions sheet lists, switches, renames and adds sessions', (
    tester,
  ) async {
    final (_, controller) = await attached();
    addTearDown(controller.dispose);
    await controller.newConversation();
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: SizedBox(
            width: 390,
            height: 800,
            child: AssistantPanel(controller: controller),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(
      find.byKey(const ValueKey('assistant-session-selector')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('assistant-session-selector')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      find.byKey(const ValueKey('assistant-sessions-sheet')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('assistant-sessions-list')),
      findsOneWidget,
    );
    expect(find.text('Session 1'), findsOneWidget);
    expect(find.text('Session 2'), findsWidgets);

    final firstId = controller.sessions.first.id;
    await tester.tap(find.byKey(ValueKey('assistant-session-row-$firstId')));
    await tester.pump(const Duration(milliseconds: 400));
    expect(controller.sessions.first.active, isTrue);

    await tester.tap(find.byKey(const ValueKey('assistant-session-selector')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await tester.tap(find.byKey(ValueKey('assistant-session-rename-$firstId')));
    await tester.pump(const Duration(milliseconds: 400));
    await tester.enterText(
      find.byKey(const ValueKey('assistant-session-rename-input')),
      'Renamed session',
    );
    await tester.tap(
      find.byKey(const ValueKey('assistant-session-rename-save')),
    );
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('Renamed session'), findsOneWidget);

    final countBefore = controller.sessions.length;
    await tester.tap(find.byKey(const ValueKey('assistant-session-new')));
    await tester.pump(const Duration(milliseconds: 400));
    expect(controller.sessions.length, countBefore + 1);
  });
}
