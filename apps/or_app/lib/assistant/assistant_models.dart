import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' show Color;

import '../design/or_colors.dart';

/// One line in the assistant transcript.
enum AssistantEntryKind { user, assistant, thought, tool, error, note }

enum AssistantToolState { pending, running, done, failed }

class AssistantImage {
  const AssistantImage({required this.bytes, required this.mimeType});

  final Uint8List bytes;
  final String mimeType;

  String get extension => switch (mimeType) {
    'image/jpeg' => 'jpg',
    'image/webp' => 'webp',
    'image/gif' => 'gif',
    _ => 'png',
  };
}

class AssistantEntry {
  AssistantEntry({
    required this.id,
    required this.kind,
    this.text = '',
    this.title = '',
    this.toolName = '',
    this.toolKind = '',
    this.state = AssistantToolState.done,
    this.detail = '',
    this.images = const [],
    this.expanded = false,
    this.retryText = '',
  });

  final String id;
  final AssistantEntryKind kind;
  String text;
  String title;
  String toolName;
  String toolKind;
  AssistantToolState state;
  String detail;
  List<AssistantImage> images;
  bool expanded;

  /// The prompt text to send again when an error bubble offers Retry.
  String retryText;

  bool get isStreamingText =>
      kind == AssistantEntryKind.assistant ||
      kind == AssistantEntryKind.thought;

  /// A bash tool that returned immediately after starting a detached job. The
  /// tool call itself finished, but the job is still running elsewhere.
  bool get isBackgroundJob =>
      kind == AssistantEntryKind.tool &&
      detail.trimLeft().toLowerCase().startsWith('started background job');
}

class AssistantPermissionOption {
  const AssistantPermissionOption({
    required this.optionId,
    required this.name,
    required this.kind,
  });

  final String optionId;
  final String name;
  final String kind;

  bool get isAllow => kind.startsWith('allow');
}

class AssistantPermissionRequest {
  const AssistantPermissionRequest({
    required this.id,
    required this.title,
    required this.detail,
    required this.options,
  });

  final int id;
  final String title;
  final String detail;
  final List<AssistantPermissionOption> options;
}

class AssistantModelChoice {
  const AssistantModelChoice({
    required this.value,
    required this.name,
    this.group = '',
    this.description = '',
    this.providerName = '',
    this.providerId = '',
    this.modelId = '',
  });

  final String value;
  final String name;

  /// The provider group label advertised by the harness, retained for callers
  /// that read the original field name.
  final String group;
  final String description;
  final String providerName;
  final String providerId;
  final String modelId;

  String get providerLabel {
    if (providerName.isNotEmpty) return providerName;
    if (group.isNotEmpty) return group;
    return assistantModelIdentity(value).providerId;
  }

  String get modelIdentifier {
    if (modelId.isNotEmpty) return modelId;
    return assistantModelIdentity(value).modelId;
  }
}

/// Splits an opaque ACP model value into the provider id and model id it
/// carries. DSH uses `["provider","model"]`; older/shared overlays sometimes
/// use `provider/model`. The original value is never changed — this is for
/// displaying the choice, while the ACP call keeps the opaque string intact.
({String providerId, String modelId}) assistantModelIdentity(String value) {
  final trimmed = value.trim();
  if (trimmed.startsWith('[')) {
    try {
      final decoded = jsonDecode(trimmed);
      if (decoded is List &&
          decoded.length >= 2 &&
          decoded[0] is String &&
          decoded[1] is String) {
        return (
          providerId: decoded[0] as String,
          modelId: decoded[1] as String,
        );
      }
    } catch (_) {
      // Fall through to the path spelling.
    }
  }
  final slash = trimmed.indexOf('/');
  if (slash > 0 && slash < trimmed.length - 1) {
    return (
      providerId: trimmed.substring(0, slash),
      modelId: trimmed.substring(slash + 1),
    );
  }
  return (providerId: '', modelId: trimmed);
}

/// Actual token counts reported by the harness for a session or one turn.
///
/// Every field is nullable on purpose: an absent number is "the provider did
/// not report this", never zero. OR never estimates a count to fill one in.
class AssistantTokenUsage {
  const AssistantTokenUsage({
    this.inputTokens,
    this.outputTokens,
    this.totalTokens,
    this.thoughtTokens,
    this.cachedReadTokens,
    this.cachedWriteTokens,
  });

  static const empty = AssistantTokenUsage();

  final int? inputTokens;
  final int? outputTokens;
  final int? totalTokens;
  final int? thoughtTokens;
  final int? cachedReadTokens;
  final int? cachedWriteTokens;

  bool get isReported =>
      inputTokens != null ||
      outputTokens != null ||
      totalTokens != null ||
      thoughtTokens != null ||
      cachedReadTokens != null ||
      cachedWriteTokens != null;

  int? get effectiveTotal {
    if (totalTokens != null) return totalTokens;
    if (inputTokens != null && outputTokens != null) {
      return inputTokens! + outputTokens!;
    }
    return null;
  }

  static int? _count(Map<String, Object?> json, List<String> keys) {
    for (final key in keys) {
      final raw = json[key];
      if (raw is int) return raw < 0 ? 0 : raw;
      if (raw is num) {
        final value = raw.toInt();
        return value < 0 ? 0 : value;
      }
    }
    return null;
  }

  static AssistantTokenUsage? fromWire(Object? raw) {
    if (raw is! Map) return null;
    final json = raw.map((key, value) => MapEntry(key.toString(), value));
    final usage = AssistantTokenUsage(
      inputTokens: _count(json, const [
        'inputTokens',
        'input_tokens',
        'promptTokens',
        'prompt_tokens',
      ]),
      outputTokens: _count(json, const [
        'outputTokens',
        'output_tokens',
        'completionTokens',
        'completion_tokens',
      ]),
      totalTokens: _count(json, const ['totalTokens', 'total_tokens']),
      thoughtTokens: _count(json, const [
        'thoughtTokens',
        'thought_tokens',
        'reasoningTokens',
        'reasoning_tokens',
      ]),
      cachedReadTokens: _count(json, const [
        'cachedReadTokens',
        'cached_read_tokens',
        'cacheReadTokens',
        'cache_read_tokens',
      ]),
      cachedWriteTokens: _count(json, const [
        'cachedWriteTokens',
        'cached_write_tokens',
        'cacheWriteTokens',
        'cache_write_tokens',
      ]),
    );
    return usage.isReported ? usage : null;
  }

  Map<String, Object?> toJson() => {
    if (inputTokens != null) 'inputTokens': inputTokens,
    if (outputTokens != null) 'outputTokens': outputTokens,
    if (totalTokens != null) 'totalTokens': totalTokens,
    if (thoughtTokens != null) 'thoughtTokens': thoughtTokens,
    if (cachedReadTokens != null) 'cachedReadTokens': cachedReadTokens,
    if (cachedWriteTokens != null) 'cachedWriteTokens': cachedWriteTokens,
  };
}

/// One prompt turn's share of usage.
class AssistantUsageTurn {
  const AssistantUsageTurn({required this.index, required this.usage, this.at});

  final int index;
  final AssistantTokenUsage usage;
  final int? at;

  factory AssistantUsageTurn.fromWire(Object? raw) {
    final map = raw is Map
        ? raw.map((key, value) => MapEntry(key.toString(), value))
        : const <String, Object?>{};
    final usage =
        AssistantTokenUsage.fromWire(map) ?? AssistantTokenUsage.empty;
    final indexRaw = map['index'];
    final atRaw = map['at'];
    return AssistantUsageTurn(
      index: indexRaw is num ? indexRaw.toInt() : 0,
      usage: usage,
      at: atRaw is num ? atRaw.toInt() : null,
    );
  }

  Map<String, Object?> toJson() => {
    'index': index,
    ...usage.toJson(),
    if (at != null) 'at': at,
  };
}

/// What the editor is showing, sent along with a prompt so the agent can act
/// on "this clip" without guessing.
class AssistantEditorContext {
  const AssistantEditorContext({
    this.clipId,
    this.clipLabel,
    this.trackKind,
    this.playheadSeconds,
    this.selectionLabel,
  });

  final String? clipId;
  final String? clipLabel;
  final String? trackKind;
  final double? playheadSeconds;
  final String? selectionLabel;

  bool get isEmpty => clipId == null && playheadSeconds == null;

  @override
  bool operator ==(Object other) =>
      other is AssistantEditorContext &&
      other.clipId == clipId &&
      other.clipLabel == clipLabel &&
      other.trackKind == trackKind &&
      other.playheadSeconds == playheadSeconds &&
      other.selectionLabel == selectionLabel;

  @override
  int get hashCode => Object.hash(
    clipId,
    clipLabel,
    trackKind,
    playheadSeconds,
    selectionLabel,
  );

  String toPromptAppendix() {
    final parts = <String>[];
    if (clipId != null) {
      parts.add(
        'selected clip $clipId${clipLabel == null ? '' : ' ($clipLabel)'}'
        '${trackKind == null ? '' : ' on a $trackKind track'}',
      );
    }
    if (playheadSeconds != null) {
      parts.add('playhead at ${playheadSeconds!.toStringAsFixed(3)} s');
    }
    if (parts.isEmpty) return '';
    return '\n\n[Editor context: ${parts.join('; ')}.]';
  }
}

/// How often a playhead-only move reaches the assistant panel.
///
/// The panel rebuilds on every controller notification while playback reports
/// a new playhead every frame. The status row shows hundredths of a second, so
/// a quarter second keeps "this moment" meaningful without rebuilding the
/// transcript sixty times a second.
const Duration assistantPlayheadRefreshInterval = Duration(milliseconds: 250);

/// Whether [next] says anything different from [current], ignoring a playhead
/// move that arrived inside [assistantPlayheadRefreshInterval].
bool _movedOnlyPlayhead(
  AssistantEditorContext current,
  AssistantEditorContext next,
) =>
    current.clipId == next.clipId &&
    current.clipLabel == next.clipLabel &&
    current.trackKind == next.trackKind &&
    current.selectionLabel == next.selectionLabel;

/// The context to publish now, or null when this update says nothing new.
///
/// A selection change publishes immediately, and so does any move while the
/// transport is not [streaming] (a scrub or a frame step must reach the panel
/// at once). Only a playhead-only move during playback waits until
/// [sinceLastPublish] has reached [assistantPlayheadRefreshInterval].
AssistantEditorContext? assistantContextToPublish({
  required AssistantEditorContext? current,
  required AssistantEditorContext next,
  required bool streaming,
  required Duration sinceLastPublish,
}) {
  if (current == next) return null;
  if (current != null &&
      streaming &&
      _movedOnlyPlayhead(current, next) &&
      sinceLastPublish < assistantPlayheadRefreshInterval) {
    return null;
  }
  return next;
}

/// One conversation the assistant panel can list, select and manage.
///
/// A session is an ACP conversation owned either by the local harness process
/// or by the host behind the Web surface. The name is OR's own label; the ACP
/// id is the harness's identity, and neither doubles as the other.
class AssistantSessionSummary {
  const AssistantSessionSummary({
    required this.id,
    required this.name,
    this.active = false,
    this.busy = false,
    this.status = 'ready',
    this.model = '',
    this.modelName = '',
    this.provider = '',
    this.reasoning = '',
    this.reasoningName = '',
    this.createdAt = 0,
    this.updatedAt = 0,
    this.messageCount = 0,
    this.usage = AssistantTokenUsage.empty,
    this.usageTurns = const [],
    this.contextUsed,
    this.contextSize,
    this.offline = false,
  });

  factory AssistantSessionSummary.fromJson(Map<String, Object?> json) {
    final id = json['session_id'];
    final name = json['name'];
    final busy = json['busy'] == true;
    final rawStatus = json['status'];
    final offline = json['offline'] == true || rawStatus == 'offline';
    final status = rawStatus is String && rawStatus.isNotEmpty
        ? rawStatus
        : (busy ? 'working' : 'ready');
    final rawTurns = json['usage_turns'];
    return AssistantSessionSummary(
      id: id is String ? id : '',
      name: name is String && name.isNotEmpty
          ? name
          : (id is String && id.isNotEmpty ? 'Session' : ''),
      active: json['active'] == true,
      busy: busy || status == 'working',
      status: status,
      model: (json['model'] as String?) ?? '',
      modelName: (json['model_name'] as String?) ?? '',
      provider: (json['provider'] as String?) ?? '',
      reasoning: (json['reasoning'] as String?) ?? '',
      reasoningName: (json['reasoning_name'] as String?) ?? '',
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
      offline: offline,
    );
  }

  final String id;
  final String name;
  final bool active;
  final bool busy;
  final String status;

  /// The model id (`deepseek-v4.1-flash`), kept separate from the display name
  /// so two similar models can always be told apart by provider and id.
  final String model;
  final String modelName;
  final String provider;
  final String reasoning;
  final String reasoningName;
  final int createdAt;
  final int updatedAt;
  final int messageCount;
  final AssistantTokenUsage usage;
  final List<AssistantUsageTurn> usageTurns;
  final int? contextUsed;
  final int? contextSize;
  final bool offline;

  bool get isWorking => busy || status == 'working';
  bool get isOffline => offline || status == 'offline' || status == 'stopped';

  AssistantSessionSummary copyWith({
    String? name,
    bool? active,
    bool? busy,
    String? status,
    String? model,
    String? modelName,
    String? provider,
    String? reasoning,
    String? reasoningName,
    int? updatedAt,
    int? messageCount,
    AssistantTokenUsage? usage,
    List<AssistantUsageTurn>? usageTurns,
    int? contextUsed,
    int? contextSize,
    bool? offline,
  }) => AssistantSessionSummary(
    id: id,
    name: name ?? this.name,
    active: active ?? this.active,
    busy: busy ?? this.busy,
    status: status ?? this.status,
    model: model ?? this.model,
    modelName: modelName ?? this.modelName,
    provider: provider ?? this.provider,
    reasoning: reasoning ?? this.reasoning,
    reasoningName: reasoningName ?? this.reasoningName,
    createdAt: createdAt,
    updatedAt: updatedAt ?? this.updatedAt,
    messageCount: messageCount ?? this.messageCount,
    usage: usage ?? this.usage,
    usageTurns: usageTurns ?? this.usageTurns,
    contextUsed: contextUsed ?? this.contextUsed,
    contextSize: contextSize ?? this.contextSize,
    offline: offline ?? this.offline,
  );
}

/// Connection state shown in the panel header and empty states.
enum AssistantConnectionState { idle, connecting, ready, error, stopped }

class AssistantHarnessFailure implements Exception {
  const AssistantHarnessFailure(this.message, {this.hint});

  final String message;
  final String? hint;

  @override
  String toString() => message;
}

Color assistantStateColor(AssistantConnectionState state) => switch (state) {
  AssistantConnectionState.ready => OrColors.success,
  AssistantConnectionState.connecting => OrColors.ai,
  AssistantConnectionState.error => OrColors.danger,
  AssistantConnectionState.stopped => OrColors.textMuted,
  AssistantConnectionState.idle => OrColors.textMuted,
};
