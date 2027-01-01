import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/acp_client.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/assistant/assistant_panel.dart';
import 'package:or_app/assistant/assistant_settings.dart';
import 'package:or_app/design/or_theme.dart';

const _flash = '["deepseek","deepseek-v4.1-flash"]';
const _pro = '["deepseek","deepseek-v4.1-pro"]';
const _lite = '["deepseek","deepseek-v4.1-lite"]';

class _ControlClient implements AssistantClient {
  _ControlClient({
    required this.onUpdate,
    required this.onPermissionRequest,
    this.startNumber = 1,
    this.usageQueue = const [],
    this.initialConfigOptions,
    this.throwOnStart,
  });

  final void Function(String? sessionId, Map<String, Object?> update) onUpdate;
  final Future<String?> Function(
    String? sessionId,
    Map<String, Object?> request,
  )
  onPermissionRequest;
  final int startNumber;
  final List<AssistantTokenUsage?> usageQueue;
  final List<Map<String, Object?>>? initialConfigOptions;
  final AcpException? throwOnStart;
  int _usageIndex = 0;
  int _number = 0;
  bool _initialized = false;
  final Map<String, AssistantSessionSummary> _sessions = {};
  final Map<String, List<Map<String, Object?>>> _configs = {};
  final List<String> configWrites = [];
  final List<String> prompts = [];
  String? failModelValue;
  String? failReasoningValue;
  AcpException? selectSessionFailure;

  @override
  String? sessionId;

  @override
  List<Map<String, Object?>> configOptions = const [];

  @override
  Map<String, Object?>? agentInfo;

  @override
  String get label => 'Control harness';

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

  List<Map<String, Object?>> _configFor(String modelValue) {
    final models = [
      {'value': _flash, 'name': 'DeepSeek V4.1 Flash'},
      {'value': _pro, 'name': 'DeepSeek V4.1 Pro'},
      {'value': _lite, 'name': 'DeepSeek V4.1 Lite'},
    ];
    final config = <Map<String, Object?>>[
      {
        'id': 'model',
        'currentValue': modelValue,
        'options': [
          {'group': 'deepseek', 'name': 'DeepSeek', 'options': models},
        ],
      },
    ];
    if (modelValue != _lite) {
      final values = modelValue == _pro
          ? const ['low', 'high']
          : const ['low', 'medium', 'high'];
      const names = {'low': 'Low', 'medium': 'Medium', 'high': 'High'};
      final current = modelValue == _pro ? 'low' : 'medium';
      config.add({
        'id': 'reasoning_effort',
        'currentValue': current,
        'options': [
          for (final value in values) {'value': value, 'name': names[value]!},
        ],
      });
    }
    return config;
  }

  @override
  Future<void> start({
    required String executable,
    required List<String> arguments,
    required String workingDirectory,
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    final failure = throwOnStart;
    if (failure != null) throw failure;
    await newSession(cwd: cwd, mcpServers: mcpServers);
  }

  @override
  Future<void> newSession({
    required String cwd,
    required List<Map<String, Object?>> mcpServers,
  }) async {
    if (!_initialized) {
      _initialized = true;
      _number = startNumber;
    }
    final id = 'control-session-${_number++}';
    _sessions[id] = AssistantSessionSummary(
      id: id,
      name: 'Session $id',
      active: true,
      status: 'ready',
      createdAt: DateTime.now().millisecondsSinceEpoch,
      updatedAt: DateTime.now().millisecondsSinceEpoch,
    );
    sessionId = id;
    configOptions = initialConfigOptions ?? _configFor(_flash);
    _configs[id] = configOptions;
  }

  @override
  Future<void> selectSession(String id) async {
    final failure = selectSessionFailure;
    if (failure != null) throw failure;
    if (!_sessions.containsKey(id)) {
      throw const AcpException('No such session.', 'ASSISTANT_SESSION_UNKNOWN');
    }
    sessionId = id;
    configOptions = _configs[id] ?? const [];
  }

  @override
  Future<void> renameSession(String id, String name) async {
    _sessions[id] = _sessions[id]!.copyWith(name: name);
  }

  @override
  Future<void> deleteSession(String id) async {
    _sessions.remove(id);
    _configs.remove(id);
  }

  @override
  Future<void> closeSession() async {
    final id = sessionId;
    if (id != null) await deleteSession(id);
  }

  @override
  Future<List<AssistantSessionSummary>> listSessions() async => [
    for (final session in _sessions.values)
      session.copyWith(active: session.id == sessionId),
  ];

  @override
  Future<List<Map<String, Object?>>> sessionHistory(String sessionId) async =>
      const [];

  @override
  Future<void> setConfigOption(String configId, String value) async {
    configWrites.add('$configId=$value');
    final id = sessionId!;
    if (configId == 'model') {
      if (failModelValue == value) {
        throw const AcpException(
          'This task is locked to another model.',
          'MODEL_LOCKED',
        );
      }
      // The harness starts a newly selected model at its own default before
      // the controller reapplies a still-supported reasoning preference.
      configOptions = _configFor(value);
      _configs[id] = configOptions;
      return;
    }
    if (configId == 'reasoning_effort') {
      if (failReasoningValue == value) {
        throw const AcpException(
          'That reasoning level is not supported.',
          'ACP_ERROR',
        );
      }
      final modelValue =
          configOptions.firstWhere(
                (option) => option['id'] == 'model',
              )['currentValue']!
              as String;
      final options = _configFor(modelValue);
      final reasoning = options
          .where((option) => option['id'] == 'reasoning_effort')
          .firstOrNull;
      if (reasoning == null ||
          !(reasoning['options']! as List).any(
            (item) => (item as Map)['value'] == value,
          )) {
        throw const AcpException(
          'That reasoning level is not supported.',
          'ACP_ERROR',
        );
      }
      reasoning['currentValue'] = value;
      configOptions = options;
      _configs[id] = configOptions;
    }
  }

  @override
  Future<AssistantTokenUsage?> prompt(String text) async {
    prompts.add(text);
    if (_usageIndex >= usageQueue.length) return null;
    return usageQueue[_usageIndex++];
  }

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

Future<(_ControlClient, AssistantController)> _attached({
  Directory? support,
  int startNumber = 1,
  List<AssistantTokenUsage?> usageQueue = const [],
}) async {
  final directory =
      support ?? Directory.systemTemp.createTempSync('or-assistant-controls-');
  late _ControlClient fake;
  final controller = AssistantController(
    supportDirectory: () async => directory,
    settingsStore: AssistantSettingsStore(
      supportDirectory: () async => directory,
    ),
    clientFactory:
        ({required onUpdate, required onPermissionRequest, required onExit}) {
          fake = _ControlClient(
            onUpdate: onUpdate,
            onPermissionRequest: onPermissionRequest,
            startNumber: startNumber,
            usageQueue: usageQueue,
          );
          return fake;
        },
  );
  await controller.debugAttachClient();
  return (fake, controller);
}

Future<void> _mount(
  WidgetTester tester,
  AssistantController controller, {
  Size size = const Size(320, 720),
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: SizedBox(
          width: size.width,
          height: size.height,
          child: AssistantPanel(controller: controller),
        ),
      ),
    ),
  );
  await tester.pump();
}

void main() {
  testWidgets(
    'the model picker shows full names, provider and id, and sends the exact value',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final (fake, controller) = await _attached();
      addTearDown(controller.dispose);
      await _mount(tester, controller);

      expect(find.text('DeepSeek V4.1 Flash'), findsOneWidget);
      expect(find.textContaining('ID: deepseek-v4.1-flash'), findsOneWidget);
      final modelButton = find.byKey(const ValueKey('assistant-model'));
      final modelTexts = tester.widgetList<Text>(
        find.descendant(of: modelButton, matching: find.byType(Text)),
      );
      expect(
        modelTexts.any(
          (text) =>
              text.data == 'DeepSeek V4.1 Flash' &&
              text.overflow != TextOverflow.ellipsis &&
              text.maxLines == null,
        ),
        isTrue,
      );

      final semantics = tester.ensureSemantics();
      await tester.tap(modelButton);
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('assistant-choice-dialog')),
        findsOneWidget,
      );
      expect(find.text('DeepSeek V4.1 Flash'), findsWidgets);
      expect(find.text('DeepSeek V4.1 Pro'), findsWidgets);
      expect(find.textContaining('ID: deepseek-v4.1-flash'), findsWidgets);
      expect(find.textContaining('ID: deepseek-v4.1-pro'), findsWidgets);
      expect(
        tester
            .getSemantics(
              find.byKey(const ValueKey('assistant-choice-option-0')),
            )
            .flagsCollection
            .isSelected,
        ui.Tristate.isTrue,
      );
      expect(
        tester
            .getSemantics(
              find.byKey(const ValueKey('assistant-choice-option-1')),
            )
            .flagsCollection
            .isSelected,
        ui.Tristate.isFalse,
      );

      await tester.drag(
        find.byKey(const ValueKey('assistant-choice-list')),
        const Offset(0, -80),
      );
      await tester.pump();
      expect(controller.selectedModel, _flash);
      await tester.tap(find.byKey(const ValueKey('assistant-choice-close')));
      await tester.pumpAndSettle();
      expect(controller.selectedModel, _flash);
      expect(fake.configWrites, isEmpty);

      await tester.tap(find.byKey(const ValueKey('assistant-model')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('assistant-choice-option-1')));
      await tester.pumpAndSettle();
      semantics.dispose();

      expect(controller.selectedModel, _pro);
      expect(fake.configWrites, contains('model=$_pro'));
      expect(find.text('DeepSeek V4.1 Pro'), findsOneWidget);
      expect(find.textContaining('ID: deepseek-v4.1-pro'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'reasoning choices follow the model and unsupported models say so',
    (tester) async {
      final (fake, controller) = await _attached();
      addTearDown(controller.dispose);
      await _mount(tester, controller);

      expect(find.text('Medium'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('assistant-reasoning')));
      await tester.pumpAndSettle();
      expect(find.text('Low'), findsOneWidget);
      expect(find.text('Medium'), findsWidgets);
      expect(find.text('High'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('assistant-choice-option-2')));
      await tester.pumpAndSettle();
      expect(controller.selectedReasoning, 'high');
      expect(fake.configWrites, contains('reasoning_effort=high'));

      await tester.tap(find.byKey(const ValueKey('assistant-model')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('assistant-choice-option-1')));
      await tester.pumpAndSettle();
      expect(controller.selectedReasoning, 'high');
      expect(controller.reasoningChoices.map((choice) => choice.value), [
        'low',
        'high',
      ]);
      expect(fake.configWrites, contains('model=$_pro'));
      expect(fake.configWrites.last, 'reasoning_effort=high');

      await tester.tap(find.byKey(const ValueKey('assistant-model')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('assistant-choice-option-2')));
      await tester.pumpAndSettle();
      expect(controller.selectedModel, _lite);
      expect(controller.reasoningChoices, isEmpty);
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('assistant-reasoning')),
          matching: find.text('Reasoning: not supported'),
        ),
        findsOneWidget,
      );
      expect(fake.configWrites.last, 'model=$_lite');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'reasoning shows and sends the advertised value including provider default',
    (tester) async {
      final (fake, controller) = await _attached();
      addTearDown(controller.dispose);
      await _mount(tester, controller);
      // Simulate DSH's provider-default option alongside the advertised efforts.
      fake.configOptions = [
        {
          'id': 'model',
          'currentValue': _flash,
          'options': [
            {
              'group': 'deepseek',
              'name': 'DeepSeek',
              'options': [
                {'value': _flash, 'name': 'DeepSeek V4.1 Flash'},
              ],
            },
          ],
        },
        {
          'id': 'reasoning_effort',
          'currentValue': '',
          'options': [
            {'value': '', 'name': 'Provider default'},
            {'value': 'low', 'name': 'Low'},
            {'value': 'medium', 'name': 'Medium'},
            {'value': 'high', 'name': 'High'},
          ],
        },
      ];
      fake.emit(controller.activeSessionId, {
        'sessionUpdate': 'config_option_update',
        'configOptions': fake.configOptions,
      });
      await tester.pump();
      expect(controller.selectedReasoning, '');
      expect(find.text('Provider default'), findsOneWidget);
      await controller.setReasoning('high');
      await tester.pump();
      expect(fake.configWrites, contains('reasoning_effort=high'));
      expect(controller.selectedReasoning, 'high');
      expect(find.text('High'), findsOneWidget);
      expect(controller.settings.reasoningValue, 'high');
      await tester.pump(const Duration(milliseconds: 300));
    },
  );

  test(
    'reasoning option is read and written through its advertised id',
    () async {
      final (fake, controller) = await _attached();
      addTearDown(controller.dispose);
      fake.configOptions = [
        {
          'id': 'model',
          'currentValue': _flash,
          'options': [
            {'value': _flash, 'name': 'DeepSeek V4.1 Flash'},
          ],
        },
        {
          'id': 'thought_effort',
          'category': 'thought_level',
          'currentValue': 'low',
          'options': [
            {'value': 'low', 'name': 'Low'},
            {'value': 'high', 'name': 'High'},
          ],
        },
      ];
      fake.emit(controller.activeSessionId, {
        'sessionUpdate': 'config_option_update',
        'configOptions': fake.configOptions,
      });
      expect(controller.reasoningChoices.map((choice) => choice.value), [
        'low',
        'high',
      ]);
      expect(controller.selectedReasoning, 'low');
      await controller.setReasoning('high');
      expect(fake.configWrites, contains('thought_effort=high'));
    },
  );

  testWidgets(
    'a refused reasoning or model selection is reverted and reported',
    (tester) async {
      final (fake, controller) = await _attached();
      addTearDown(controller.dispose);
      await _mount(tester, controller);

      fake.failReasoningValue = 'high';
      await controller.setReasoning('high');
      expect(controller.selectedReasoning, 'medium');
      expect(controller.selectionError, contains('not supported'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('assistant-selection-error')),
        findsOneWidget,
      );

      fake.failModelValue = _pro;
      await controller.setModel(_pro);
      expect(controller.selectedModel, _flash);
      expect(controller.selectionError, contains('locked'));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Pi-shaped model and thought options render, switch and survive malformed updates',
    (tester) async {
      final (fake, controller) = await _attached();
      addTearDown(controller.dispose);
      await _mount(tester, controller);
      fake.configOptions = [
        {
          'id': 'model',
          'category': 'model',
          'currentValue': 'commandcode/deepseek/deepseek-v4.1-flash',
          'options': [
            {
              'value': 'commandcode/deepseek/deepseek-v4.1-flash',
              'name': 'commandcode/DeepSeek V4.1 Flash 1214',
              'description': null,
            },
            {
              'value': 'commandcode/meta/muse-ember-1.1',
              'name': 'commandcode/Muse Ember 1.1',
              'description': null,
            },
          ],
        },
        {
          'id': 'thought_level',
          'category': 'thought_level',
          'currentValue': 'medium',
          'options': [
            {'value': 'off', 'name': 'Thinking: off'},
            {'value': 'medium', 'name': 'Thinking: medium'},
            {'value': 'high', 'name': 'Thinking: high'},
          ],
        },
      ];
      fake.emit(controller.activeSessionId, {
        'sessionUpdate': 'config_option_update',
        'configOptions': fake.configOptions,
      });
      await tester.pump();
      expect(controller.modelChoices.map((choice) => choice.value), [
        'commandcode/deepseek/deepseek-v4.1-flash',
        'commandcode/meta/muse-ember-1.1',
      ]);
      expect(controller.reasoningChoices.map((choice) => choice.value), [
        'off',
        'medium',
        'high',
      ]);
      expect(find.text('commandcode/DeepSeek V4.1 Flash 1214'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('assistant-model')));
      await tester.pumpAndSettle();
      expect(find.text('commandcode/Muse Ember 1.1'), findsWidgets);
      await tester.tap(find.byKey(const ValueKey('assistant-choice-option-1')));
      await tester.pumpAndSettle();
      expect(
        fake.configWrites,
        contains('model=commandcode/meta/muse-ember-1.1'),
      );

      // Empty, malformed and partially-shaped discovery responses degrade to
      // no choices instead of throwing in the stream listener.
      fake.emit(controller.activeSessionId, {
        'sessionUpdate': 'config_option_update',
        'configOptions': const [],
      });
      await tester.pump();
      expect(controller.modelChoices, isEmpty);
      expect(controller.selectedModel, isEmpty);
      expect(controller.reasoningChoices, isEmpty);
      expect(controller.selectedReasoning, isEmpty);

      for (final options in <List<Map<String, Object?>>>[
        [
          {'id': 'model', 'currentValue': 'x', 'options': 'not-a-list'},
        ],
        [
          {
            'id': 'model',
            'currentValue': 'x',
            'options': [
              'not-a-map',
              {'value': 7, 'name': 'wrong type'},
              {'options': 'not-a-list'},
            ],
          },
        ],
      ]) {
        fake.emit(controller.activeSessionId, {
          'sessionUpdate': 'config_option_update',
          'configOptions': options,
        });
        await tester.pump();
        expect(tester.takeException(), isNull);
      }
      await tester.pump(const Duration(milliseconds: 300));
    },
  );

  testWidgets(
    'session token usage accumulates, shows each turn, and survives restart',
    (tester) async {
      final support = Directory.systemTemp.createTempSync('or-usage-session-');
      addTearDown(() {
        if (support.existsSync()) support.deleteSync(recursive: true);
      });
      final (fake, controller) = await _attached(
        support: support,
        usageQueue: const [
          AssistantTokenUsage(
            inputTokens: 100,
            outputTokens: 20,
            totalTokens: 120,
            thoughtTokens: 10,
            cachedReadTokens: 5,
          ),
          AssistantTokenUsage(
            inputTokens: 160,
            outputTokens: 40,
            totalTokens: 200,
            thoughtTokens: 15,
            cachedReadTokens: 8,
          ),
          null,
        ],
      );
      addTearDown(controller.dispose);
      await _mount(tester, controller);
      await controller.send('first');
      await controller.send('second');
      await controller.send('third');
      expect(fake.prompts.length, 3);
      expect(controller.tokenUsage.inputTokens, 160);
      expect(controller.tokenUsage.outputTokens, 40);
      expect(controller.tokenUsage.totalTokens, 200);
      expect(controller.tokenUsage.thoughtTokens, 15);
      expect(controller.tokenUsage.cachedReadTokens, 8);
      expect(controller.tokenUsageTurns.length, 2);
      expect(controller.tokenUsageTurns[1].usage.inputTokens, 60);
      expect(controller.tokenUsageTurns[1].usage.outputTokens, 20);
      expect(controller.tokenUsageTurns[1].usage.totalTokens, 80);
      await tester.pumpAndSettle();
      expect(find.text('Input 160 · Output 40 · Total 200'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('assistant-usage')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('assistant-usage-dialog')),
        findsOneWidget,
      );
      expect(find.text('160'), findsOneWidget);
      expect(find.text('40'), findsOneWidget);
      expect(find.text('200'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('assistant-usage-turn-1')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('assistant-usage-turn-2')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('assistant-usage-close')));
      await tester.pumpAndSettle();

      final oldId = controller.activeSessionId;
      await controller.setModel(_pro);
      await controller.setReasoning('high');
      await controller.debugFlushSessionStore();
      final beforeDispose = controller.sessions.single;
      expect(beforeDispose.usage.totalTokens, 200);
      expect(beforeDispose.model, 'deepseek-v4.1-pro');
      expect(beforeDispose.reasoning, 'high');

      // A fresh process only has its one new session; the old one is restored
      // from the session store with its usage and selection.
      final (_, reopened) = await _attached(support: support, startNumber: 100);
      addTearDown(reopened.dispose);
      final restored = reopened.sessions.firstWhere(
        (session) => session.id == oldId,
      );
      expect(restored.offline, isTrue);
      expect(restored.usage.inputTokens, 160);
      expect(restored.usage.outputTokens, 40);
      expect(restored.usage.totalTokens, 200);
      expect(restored.usageTurns.length, 2);
      expect(restored.modelName, 'DeepSeek V4.1 Pro');
      expect(restored.reasoningName, 'High');
      await reopened.switchSession(oldId);
      await _mount(tester, reopened);
      expect(reopened.selectedModel, _pro);
      expect(reopened.selectedReasoning, 'high');
      expect(
        find.byKey(const ValueKey('assistant-offline-note')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a harness with no usage reports says so instead of inventing counts',
    (tester) async {
      final (_, controller) = await _attached();
      addTearDown(controller.dispose);
      await controller.send('no usage');
      await _mount(tester, controller);
      expect(find.text('Tokens: not reported'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('assistant-usage')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('assistant-usage-unreported')),
        findsOneWidget,
      );
      expect(find.text('Not reported'), findsWidgets);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'switching harness refreshes models and a failed connect reports auth',
    (tester) async {
      if (Platform.isWindows) return;
      final support = Directory.systemTemp.createTempSync('or-harness-switch-');
      addTearDown(() {
        if (support.existsSync()) support.deleteSync(recursive: true);
      });
      final bin = Directory('${support.path}/bin')..createSync();
      final orScript = File('${bin.path}/or')
        ..writeAsStringSync(
          "#!/bin/sh\n"
          "if [ \"\$1\" = version ]; then printf '{\"version\":\"0.1.2\"}\\n'; exit 0; fi\n"
          "exit 1\n",
        );
      final agyScript = File('${bin.path}/agy')
        ..writeAsStringSync('#!/bin/sh\nexit 0\n');
      final piScript = File('${bin.path}/pi-acp')
        ..writeAsStringSync('#!/bin/sh\nexit 0\n');
      for (final script in [orScript, agyScript, piScript]) {
        Process.runSync('chmod', ['+x', script.path]);
      }
      final store = AssistantSettingsStore(
        supportDirectory: () async => support,
      );
      await tester.runAsync(
        () => store.save(
          AssistantSettings(
            harnessKind: AssistantHarnessKind.custom,
            harnessPath: Platform.resolvedExecutable,
            orCliPath: orScript.path,
          ),
        ),
      );
      const oldModel = '["old","model-one"]';
      const piModel = 'commandcode/deepseek/deepseek-v4.1-flash';
      List<Map<String, Object?>> optionsFor(String value, String name) => [
        {
          'id': 'model',
          'category': 'model',
          'currentValue': value,
          'options': [
            {'value': value, 'name': name},
          ],
        },
      ];
      var calls = 0;
      final controller = AssistantController(
        supportDirectory: () async => support,
        settingsStore: store,
        clientFactory:
            ({
              required onUpdate,
              required onPermissionRequest,
              required onExit,
            }) {
              calls += 1;
              final failure = calls == 3
                  ? const AcpException('Authentication required', 'ACP_ERROR')
                  : null;
              return _ControlClient(
                onUpdate: onUpdate,
                onPermissionRequest: onPermissionRequest,
                initialConfigOptions: calls == 1
                    ? optionsFor(oldModel, 'Old model')
                    : optionsFor(piModel, 'commandcode/DeepSeek V4.1 Flash'),
                throwOnStart: failure,
              );
            },
      );
      addTearDown(controller.dispose);
      await tester.runAsync(() async {
        await controller.initialize();
        await controller.debugAttachClient();
        expect(controller.modelChoices.single.value, oldModel);

        final switched = await controller.updateSettings(
          (current) => current.copyWith(
            harnessKind: AssistantHarnessKind.antigravity,
            harnessPath: agyScript.path,
          ),
        );
        expect(switched, isTrue);
        expect(controller.state, AssistantConnectionState.ready);
        expect(controller.modelChoices.map((choice) => choice.value), [
          piModel,
        ]);
        expect(
          controller.modelChoices.any((choice) => choice.value == oldModel),
          isFalse,
        );

        await controller.updateSettings(
          (current) => current.copyWith(
            harnessKind: AssistantHarnessKind.pi,
            harnessPath: piScript.path,
          ),
        );
        expect(controller.state, AssistantConnectionState.error);
        expect(controller.errorMessage, contains('Authentication required'));
        expect(controller.errorHint, contains('Sign in'));
      });
    },
  );

  testWidgets('sending a prompt clears the composer and ignores the IME echo', (
    tester,
  ) async {
    final (fake, controller) = await _attached();
    addTearDown(controller.dispose);
    await _mount(tester, controller);
    final composer = find.byKey(const ValueKey('assistant-composer'));
    final field = tester.widget<TextField>(composer);
    final input = field.controller!;

    await tester.tap(composer);
    await tester.pump();
    // Vietnamese Telex: an active composing range when the prompt is sent.
    input.value = const TextEditingValue(
      text: 'thêm tiêu đề',
      selection: TextSelection.collapsed(offset: 12),
      composing: TextRange(start: 4, end: 12),
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('assistant-send')));
    await tester.pump();
    expect(fake.prompts, isNotEmpty);
    expect(input.text, isEmpty);
    expect(input.value.composing, TextRange.empty);

    // Next frame: the DOM/IME writes the committed sentence back through
    // updateEditingValue (`controller.value = echo`). The composer must stay
    // empty instead of showing a copy of the sent prompt.
    input.value = const TextEditingValue(
      text: 'thêm tiêu đề',
      selection: TextSelection.collapsed(offset: 12),
      composing: TextRange(start: 0, end: 12),
    );
    await tester.pump();
    expect(input.text, isEmpty);

    // A partially re-composed prefix is swallowed as well.
    input.value = const TextEditingValue(
      text: 'thêm tiêu',
      selection: TextSelection.collapsed(offset: 8),
    );
    await tester.pump();
    expect(input.text, isEmpty);

    // Typing a new prompt is accepted normally.
    await tester.enterText(composer, 'tiếp theo');
    await tester.pump();
    expect(input.text, 'tiếp theo');
    expect(tester.takeException(), isNull);
  });

  testWidgets('sending with the enter key clears the composer too', (
    tester,
  ) async {
    final (fake, controller) = await _attached();
    addTearDown(controller.dispose);
    await _mount(tester, controller);
    final composer = find.byKey(const ValueKey('assistant-composer'));
    final input = tester.widget<TextField>(composer).controller!;
    await tester.tap(composer);
    await tester.pump();
    await tester.enterText(composer, 'Xin chào');
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(fake.prompts.single, contains('Xin chào'));
    expect(input.text, isEmpty);
  });

  testWidgets('a refused send keeps the text in the composer', (tester) async {
    final (fake, controller) = await _attached();
    addTearDown(controller.dispose);
    await _mount(tester, controller);
    // The client is on another session and cannot switch back, so the prompt
    // never leaves the device.
    fake.sessionId = 'somewhere-else';
    fake.selectSessionFailure = const AcpException(
      'No such session.',
      'ASSISTANT_SESSION_UNKNOWN',
    );
    final composer = find.byKey(const ValueKey('assistant-composer'));
    final input = tester.widget<TextField>(composer).controller!;
    await tester.tap(composer);
    await tester.pump();
    await tester.enterText(composer, 'giữ lại tôi');
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('assistant-send')));
    await tester.pump();
    expect(fake.prompts, isEmpty);
    expect(input.text, 'giữ lại tôi');
  });
}
