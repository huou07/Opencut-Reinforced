import 'dart:convert';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

import 'assistant_models.dart';

/// One assistant session's durable configuration and usage metadata.
///
/// This is deliberately narrower than a transcript: the ACP harness owns the
/// conversation state while it lives, and the workspace spec keeps transcripts
/// out of project files. What has to survive an app restart is the information
/// the panel shows for an older session — its name, model and reasoning
/// selection, and the provider-reported token usage — so it can be read again
/// without pretending a dead ACP session can answer prompts.
class AssistantStoredSession {
  const AssistantStoredSession({
    required this.id,
    required this.name,
    this.model = '',
    this.modelName = '',
    this.provider = '',
    this.reasoning = '',
    this.reasoningName = '',
    this.selectedModel = '',
    this.selectedReasoning = '',
    this.createdAt = 0,
    this.updatedAt = 0,
    this.messageCount = 0,
    this.usage = AssistantTokenUsage.empty,
    this.usageTurns = const [],
    this.contextUsed,
    this.contextSize,
    this.configOptions = const [],
  });

  factory AssistantStoredSession.fromJson(Map<String, Object?> json) {
    final rawOptions = json['config_options'];
    final rawTurns = json['usage_turns'];
    return AssistantStoredSession(
      id: (json['session_id'] as String?) ?? '',
      name: (json['name'] as String?) ?? '',
      model: (json['model'] as String?) ?? '',
      modelName: (json['model_name'] as String?) ?? '',
      provider: (json['provider'] as String?) ?? '',
      reasoning: (json['reasoning'] as String?) ?? '',
      reasoningName: (json['reasoning_name'] as String?) ?? '',
      selectedModel: (json['selected_model'] as String?) ?? '',
      selectedReasoning: (json['selected_reasoning'] as String?) ?? '',
      createdAt: (json['created_at'] as num?)?.toInt() ?? 0,
      updatedAt: (json['updated_at'] as num?)?.toInt() ?? 0,
      messageCount: (json['message_count'] as num?)?.toInt() ?? 0,
      usage:
          AssistantTokenUsage.fromWire(json['usage']) ??
          AssistantTokenUsage.empty,
      usageTurns: [
        if (rawTurns is List)
          for (final turn in rawTurns) AssistantUsageTurn.fromWire(turn),
      ],
      contextUsed: (json['context_used'] as num?)?.toInt(),
      contextSize: (json['context_size'] as num?)?.toInt(),
      configOptions: [
        if (rawOptions is List)
          for (final option in rawOptions)
            if (option is Map)
              option.map((key, value) => MapEntry(key.toString(), value)),
      ],
    );
  }

  final String id;
  final String name;
  final String model;
  final String modelName;
  final String provider;
  final String reasoning;
  final String reasoningName;
  final String selectedModel;
  final String selectedReasoning;
  final int createdAt;
  final int updatedAt;
  final int messageCount;
  final AssistantTokenUsage usage;
  final List<AssistantUsageTurn> usageTurns;
  final int? contextUsed;
  final int? contextSize;
  final List<Map<String, Object?>> configOptions;

  Map<String, Object?> toJson() => {
    'session_id': id,
    'name': name,
    if (model.isNotEmpty) 'model': model,
    if (modelName.isNotEmpty) 'model_name': modelName,
    if (provider.isNotEmpty) 'provider': provider,
    if (reasoning.isNotEmpty) 'reasoning': reasoning,
    if (reasoningName.isNotEmpty) 'reasoning_name': reasoningName,
    if (selectedModel.isNotEmpty) 'selected_model': selectedModel,
    'selected_reasoning': selectedReasoning,
    'created_at': createdAt,
    'updated_at': updatedAt,
    'message_count': messageCount,
    if (usage.isReported) 'usage': usage.toJson(),
    if (usageTurns.isNotEmpty)
      'usage_turns': [for (final turn in usageTurns) turn.toJson()],
    if (contextUsed != null) 'context_used': contextUsed,
    if (contextSize != null) 'context_size': contextSize,
    if (configOptions.isNotEmpty) 'config_options': configOptions,
  };
}

/// Persists desktop assistant session metadata in the application support
/// directory. Browser sessions are persisted by the host's own service instead.
class AssistantSessionStore {
  AssistantSessionStore({Future<Directory> Function()? supportDirectory})
    : _supportDirectory = supportDirectory ?? getApplicationSupportDirectory;

  final Future<Directory> Function() _supportDirectory;

  static const int _maxBytes = 2 * 1024 * 1024;
  static const int maxSessions = 40;
  static const int maxTurnsPerSession = 256;

  Future<File> _file() async => File(
    '${(await _supportDirectory()).path}${Platform.pathSeparator}'
    'assistant${Platform.pathSeparator}sessions.desktop.v1.json',
  );

  Future<List<AssistantStoredSession>> load() async {
    try {
      final file = await _file();
      if (!file.existsSync() || file.lengthSync() > _maxBytes) {
        return const [];
      }
      final decoded = jsonDecode(file.readAsStringSync());
      if (decoded is! Map) return const [];
      final raw = decoded['sessions'];
      if (raw is! List) return const [];
      final sessions = <AssistantStoredSession>[];
      for (final item in raw) {
        if (item is! Map) continue;
        final session = AssistantStoredSession.fromJson(
          item.map((key, value) => MapEntry(key.toString(), value)),
        );
        if (session.id.isEmpty) continue;
        sessions.add(session);
        if (sessions.length >= maxSessions) break;
      }
      return sessions;
    } catch (_) {
      // A damaged convenience file must never stop the assistant from opening.
      return const [];
    }
  }

  Future<void> save(List<AssistantStoredSession> sessions) async {
    final bounded = sessions.length > maxSessions
        ? sessions.sublist(sessions.length - maxSessions)
        : sessions;
    final encoded = [
      for (final session in bounded)
        {
          ...session.toJson(),
          if (session.usageTurns.length > maxTurnsPerSession)
            'usage_turns': [
              for (final turn in session.usageTurns.sublist(
                session.usageTurns.length - maxTurnsPerSession,
              ))
                turn.toJson(),
            ],
        },
    ];
    try {
      final file = await _file();
      file.parent.createSync(recursive: true);
      final temporary = File(
        '${file.path}.tmp-$pid-${DateTime.now().microsecondsSinceEpoch}',
      );
      temporary.writeAsStringSync(
        jsonEncode({'version': 1, 'sessions': encoded}),
        flush: true,
      );
      temporary.renameSync(file.path);
    } catch (_) {
      // Persistence is a convenience for reading old sessions later; it must
      // never break the live assistant.
    }
  }
}
