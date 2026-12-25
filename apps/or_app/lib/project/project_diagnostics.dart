import 'project_gateway.dart';

/// One error, warning or informational finding from `project.validate`.
class ProjectDiagnosticItem {
  const ProjectDiagnosticItem({
    required this.level,
    required this.code,
    required this.message,
    this.trackId,
    this.clipId,
    this.at,
    this.rangeStart,
    this.rangeDuration,
  });

  final String level;
  final String code;
  final String message;
  final String? trackId;
  final String? clipId;
  final String? at;
  final String? rangeStart;
  final String? rangeDuration;
}

/// The read-only result of validating the open project.
class ProjectDiagnostics {
  const ProjectDiagnostics({
    required this.ok,
    required this.errors,
    required this.warnings,
    required this.info,
    required this.missingMedia,
    this.duration,
    this.canvasWidth,
    this.canvasHeight,
    this.frameRate,
  });

  final bool ok;
  final List<ProjectDiagnosticItem> errors;
  final List<ProjectDiagnosticItem> warnings;
  final List<ProjectDiagnosticItem> info;
  final List<String> missingMedia;
  final String? duration;
  final int? canvasWidth;
  final int? canvasHeight;
  final String? frameRate;

  bool get isEmpty => errors.isEmpty && warnings.isEmpty && info.isEmpty;

  static ProjectDiagnostics fromQueryResult(Map<String, Object?> result) {
    final raw = result['project_validate'];
    if (raw is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'PROJECT_VALIDATE_UNREADABLE',
        'the host did not describe the project validation result',
      );
    }
    List<ProjectDiagnosticItem> items(String key) {
      final list = raw[key];
      if (list is! List) return const [];
      return [
        for (final entry in list)
          if (entry is Map<String, Object?>) _item(entry),
      ];
    }

    final missing = raw['missing_media'];
    return ProjectDiagnostics(
      ok: raw['ok'] == true,
      errors: items('errors'),
      warnings: items('warnings'),
      info: items('info'),
      missingMedia: missing is List
          ? [for (final id in missing) id.toString()]
          : const [],
      duration: _rationalText(raw['duration']),
      canvasWidth: raw['canvas_width'] is int
          ? raw['canvas_width']! as int
          : null,
      canvasHeight: raw['canvas_height'] is int
          ? raw['canvas_height']! as int
          : null,
      frameRate: _rateText(raw['frame_rate']),
    );
  }

  static ProjectDiagnosticItem _item(Map<String, Object?> raw) {
    final range = raw['range'];
    final rangeMap = range is Map<String, Object?> ? range : null;
    return ProjectDiagnosticItem(
      level: raw['level'] is String ? raw['level']! as String : '',
      code: raw['code'] is String ? raw['code']! as String : '',
      message: raw['message'] is String ? raw['message']! as String : '',
      trackId: raw['track_id'] is String ? raw['track_id']! as String : null,
      clipId: raw['clip_id'] is String ? raw['clip_id']! as String : null,
      at: _rationalText(raw['at']),
      rangeStart: _rationalText(rangeMap?['start']),
      rangeDuration: _rationalText(rangeMap?['duration']),
    );
  }

  static String? _rationalText(Object? value) {
    if (value is! Map<String, Object?>) return null;
    final numerator = value['numerator'];
    final denominator = value['denominator'];
    if (numerator is! int || denominator is! int || denominator == 0) {
      return null;
    }
    return '$numerator/$denominator';
  }

  static String? _rateText(Object? value) {
    if (value is! Map<String, Object?>) return null;
    final numerator = value['numerator'];
    final denominator = value['denominator'];
    if (numerator is! int || denominator is! int || denominator == 0) {
      return null;
    }
    return '$numerator/$denominator';
  }
}

/// Optional gateway surface for the read-only project check.
///
/// Kept separate from [ProjectGateway] so a lightweight test or platform gateway
/// does not have to implement diagnostics it never renders.
abstract interface class ProjectDiagnosticsGateway {
  Future<ProjectDiagnostics> loadProjectDiagnostics(
    ProjectSessionHandle session,
  );
}
