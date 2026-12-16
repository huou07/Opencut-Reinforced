import 'dart:typed_data';

/// The host's installed local-speech engine, as the browser sees it.
///
/// Desktop windows use the engine manager that holds the child process
/// directly. A browser cannot spawn that process, so the host owns it and this
/// typed snapshot is the page's view of the manager.
class LocalTtsEngineInfo {
  const LocalTtsEngineInfo({
    required this.id,
    required this.label,
    required this.description,
    required this.repository,
    required this.homepage,
    required this.baseUrl,
    required this.engineDirectory,
    required this.installable,
    required this.installed,
    required this.uvAvailable,
    required this.running,
    required this.healthy,
    required this.owned,
    required this.starting,
    required this.installing,
    this.installError,
    this.error,
    this.logTail = '',
  });

  final String id;
  final String label;
  final String description;
  final String repository;
  final String homepage;
  final String baseUrl;
  final String engineDirectory;
  final bool installable;
  final bool installed;
  final bool uvAvailable;
  final bool running;
  final bool healthy;
  final bool owned;
  final bool starting;
  final bool installing;
  final String? installError;
  final String? error;
  final String logTail;

  factory LocalTtsEngineInfo.fromJson(Map<String, Object?> json) {
    String text(String key) {
      final value = json[key];
      return value is String ? value : '';
    }

    bool flag(String key) => json[key] == true;

    String? optional(String key) {
      final value = json[key];
      final result = value is String ? value : '';
      return result.isEmpty ? null : result;
    }

    return LocalTtsEngineInfo(
      id: text('id'),
      label: text('label'),
      description: text('description'),
      repository: text('repository'),
      homepage: text('homepage'),
      baseUrl: text('base_url'),
      engineDirectory: text('engine_directory'),
      installable: flag('installable'),
      installed: flag('installed'),
      uvAvailable: flag('uv_available'),
      running: flag('running'),
      healthy: flag('healthy'),
      owned: flag('owned'),
      starting: flag('starting'),
      installing: flag('installing'),
      installError: optional('install_error'),
      error: optional('error'),
      logTail: text('log_tail'),
    );
  }
}

/// The host-side controls for the local speech engine.
///
/// Only the browser gateway implements this; the desktop window already has the
/// engine's real process in its own manager.
abstract interface class LocalTtsEngineGateway {
  Future<List<LocalTtsEngineInfo>> fetchLocalTtsEngines();
  Future<List<LocalTtsEngineInfo>> installLocalTtsEngine(String engineId);
  Future<List<LocalTtsEngineInfo>> startLocalTtsEngine(
    String engineId, {
    String command = '',
  });
  Future<List<LocalTtsEngineInfo>> stopLocalTtsEngine(String engineId);
  Future<String> enrollLocalTtsVoice({
    required String engineId,
    required String name,
    required String filename,
    required Uint8List clip,
    bool denoise = true,
  });
}
