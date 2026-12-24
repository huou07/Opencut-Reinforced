import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_remote_client.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Transport implements RemoteProjectTransport {
  final List<(String, Map<String, Object?>)> posts = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path.startsWith('/api/assistant/sessions')) {
      return {
        'sessions': [
          {
            'session_id': 'live-1',
            'name': 'Live',
            'active': true,
            'status': 'ready',
            'model': 'deepseek-v4.1-flash',
            'model_name': 'DeepSeek V4.1 Flash',
            'provider': 'deepseek',
            'reasoning': 'high',
            'reasoning_name': 'High',
            'usage': {
              'inputTokens': 100,
              'outputTokens': 20,
              'totalTokens': 120,
            },
            'usage_turns': [
              {
                'index': 1,
                'inputTokens': 100,
                'outputTokens': 20,
                'totalTokens': 120,
              },
            ],
            'context_used': 4096,
            'context_size': 128000,
          },
        ],
        'saved_sessions': [
          {
            'session_id': 'saved-1',
            'name': 'Saved',
            'model': 'deepseek-v4.1-pro',
            'model_name': 'DeepSeek V4.1 Pro',
            'provider': 'deepseek',
            'reasoning': 'high',
            'reasoning_name': 'High',
            'usage': {
              'inputTokens': 300,
              'outputTokens': 50,
              'totalTokens': 350,
            },
          },
        ],
      };
    }
    return const {};
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    posts.add((path, body));
    if (path == '/api/assistant/prompt') {
      return {
        'ok': true,
        'session_id': 'live-1',
        'usage': {
          'inputTokens': 160,
          'outputTokens': 40,
          'totalTokens': 200,
          'thoughtTokens': 15,
        },
      };
    }
    if (path == '/api/assistant/config') {
      return {
        'config_options': [
          {'id': 'model', 'currentValue': body['value'], 'options': const []},
          {
            'id': 'reasoning_effort',
            'currentValue': 'high',
            'options': const [
              {'value': 'low', 'name': 'Low'},
              {'value': 'high', 'name': 'High'},
            ],
          },
        ],
      };
    }
    return const {};
  }

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

void main() {
  test(
    'remote sessions merge archived usage and carry exact config to the host',
    () async {
      final transport = _Transport();
      final client = RemoteAssistantClient(
        transport: transport,
        onUpdate: (_, _) {},
        onPermissionRequest: (_, _) async => null,
        onExit: (_, _) {},
      )..sessionId = 'live-1';

      final sessions = await client.listSessions();
      expect(sessions.map((session) => session.id), ['live-1', 'saved-1']);
      final live = sessions[0];
      expect(live.modelName, 'DeepSeek V4.1 Flash');
      expect(live.usage.totalTokens, 120);
      expect(live.usageTurns.single.usage.totalTokens, 120);
      expect(live.reasoningName, 'High');
      final saved = sessions[1];
      expect(saved.offline, isTrue);
      expect(saved.usage.inputTokens, 300);
      expect(saved.usage.totalTokens, 350);
      expect(saved.reasoning, 'high');

      final usage = await client.prompt('hello');
      expect(usage?.inputTokens, 160);
      expect(usage?.outputTokens, 40);
      expect(usage?.totalTokens, 200);
      expect(usage?.thoughtTokens, 15);

      await client.setConfigOption('reasoning_effort', 'high');
      final config = transport.posts.last;
      expect(config.$1, '/api/assistant/config');
      expect(config.$2['config_id'], 'reasoning_effort');
      expect(config.$2['value'], 'high');
      expect(config.$2['session_id'], 'live-1');
      expect(client.configOptions[1]['currentValue'], 'high');
    },
  );
}
