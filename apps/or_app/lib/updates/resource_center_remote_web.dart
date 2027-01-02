import 'package:web/web.dart' as web;

import '../project/project_gateway.dart';
import '../project/web_surface_transport.dart';
import 'github_release.dart';

final WebSurfaceTransport _transport = WebSurfaceTransport();

Never _failed(Object error, String fallback) {
  if (error is ProjectGatewayException) {
    throw GithubReleaseException(error.message);
  }
  throw GithubReleaseException(fallback);
}

Future<Map<String, Object?>> fetchRuntimeJson() async {
  try {
    return await _transport.get('/api/runtime');
  } on Object catch (error) {
    _failed(error, 'The host runtime could not be inspected.');
  }
}

Future<Map<String, Object?>> fetchAssistantStatusJson() async {
  try {
    return await _transport.get('/api/assistant/status');
  } on Object catch (error) {
    _failed(error, 'The host harnesses could not be inspected.');
  }
}

Future<Map<String, Object?>> installSpeechRuntimeJson() async {
  try {
    return await _transport.post('/api/runtime/speech/install', const {});
  } on Object catch (error) {
    _failed(error, 'The speech engine could not be installed.');
  }
}

Future<Map<String, Object?>> addSpeechRuntimeJson(String source) async {
  try {
    return await _transport.post('/api/runtime/speech/add', {'source': source});
  } on Object catch (error) {
    _failed(error, 'Those runtime files could not be copied.');
  }
}

Future<Map<String, Object?>> removeSpeechRuntimeJson() async {
  try {
    return await _transport.post('/api/runtime/speech/remove', const {});
  } on Object catch (error) {
    _failed(error, 'The installed files could not be removed.');
  }
}

Future<String?> chooseHostPath(String prompt) async {
  final value = web.window.prompt(prompt, '');
  final path = value?.trim() ?? '';
  return path.isEmpty ? null : path;
}

Future<void> saveHostHarnessPath(String path) async {
  try {
    final status = await _transport.get('/api/assistant/status');
    final rawKind = status['preferred_harness'];
    final kind = rawKind is String && rawKind.isNotEmpty ? rawKind : 'auto';
    final rawMode = status['workspace_mode'];
    final mode = rawMode is String && rawMode.isNotEmpty ? rawMode : 'agent';
    final rawPath = status['workspace_path'];
    final workspacePath = rawPath is String ? rawPath : '';
    await _transport.post('/api/assistant/workspace', {
      'harness_kind': kind,
      'harness_path': path,
      'mode': mode,
      'path': workspacePath,
    });
  } on Object catch (error) {
    _failed(error, 'That harness could not be saved.');
  }
}

Future<void> openExternalUrl(String url) async {
  web.window.open(url, '_blank');
}
